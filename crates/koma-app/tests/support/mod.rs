#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test harness panics directly on setup and IPC failures"
)]
#![allow(
    dead_code,
    reason = "Shared across multiple integration test and benchmark binaries that each use a subset of helpers"
)]

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use koma_ipc::protocol::{
    IpcCommand, IpcPayload, IpcRequest, TerminalCommand, TerminalTextArgs, WorkspaceCommand,
};
use koma_ipc::transport::send_request;
use makepad_app_host::hub::{send_to_app, AppHub, HubEvent};
use makepad_app_host::launch;
use makepad_platform::ime::HostedImeState;
use makepad_platform::Cx;
use makepad_studio_protocol::{AppToStudio, ScreenshotRequest, StudioToApp};

#[cfg(target_os = "macos")]
struct TestSwapchainSurface(makepad_apple_sys::IOSurfaceRef);

#[cfg(target_os = "macos")]
impl Drop for TestSwapchainSurface {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an owned IOSurfaceRef returned by `IOSurfaceCreate`.
            unsafe { makepad_apple_sys::CFRelease(self.0 as *const std::ffi::c_void) };
        }
    }
}

#[cfg(target_os = "macos")]
fn create_iosurface_swapchain(
    window_id: usize,
    width: u32,
    height: u32,
) -> (
    TestSwapchainSurface,
    makepad_studio_protocol::SharedSwapchain,
) {
    use makepad_apple_sys::{
        class, msg_send, sel, sel_impl, str_to_nsstring, IOSurfaceCreate, IOSurfaceGetID, ObjcId,
    };
    use makepad_studio_protocol::{PresentableImageId, SharedPresentableImage, SharedSwapchain};
    // SAFETY: Standard Foundation/IOSurface Objective-C & C API calls with valid
    // dictionary keys/values and balanced retain/release of `props` and `surface`.
    unsafe {
        let props: ObjcId = msg_send![class!(NSMutableDictionary), new];
        let set_u64 = |key: &str, value: u64| {
            let num: ObjcId = msg_send![class!(NSNumber), numberWithUnsignedLongLong: value];
            let () = msg_send![props, setObject: num forKey: str_to_nsstring(key)];
        };
        set_u64("IOSurfaceWidth", u64::from(width));
        set_u64("IOSurfaceHeight", u64::from(height));
        set_u64("IOSurfaceBytesPerElement", 4);
        set_u64("IOSurfaceBytesPerRow", (u64::from(width) * 4 + 15) & !15);
        set_u64("IOSurfacePixelFormat", 0x4247_5241); // 'BGRA'
        let yes: ObjcId = msg_send![class!(NSNumber), numberWithBool: true];
        let () = msg_send![props, setObject: yes forKey: str_to_nsstring("IOSurfaceIsGlobal")];
        let surface = IOSurfaceCreate(props);
        let () = msg_send![props, release];
        assert!(
            !surface.is_null(),
            "IOSurfaceCreate({width}x{height}) failed"
        );
        let iosurface_id = IOSurfaceGetID(surface);
        let swapchain = SharedSwapchain {
            window_id,
            alloc_width: width,
            alloc_height: height,
            presentable_images: [SharedPresentableImage {
                id: PresentableImageId::alloc(),
                iosurface_id,
            }],
        };
        (TestSwapchainSurface(surface), swapchain)
    }
}

pub const POLL_INTERVAL: Duration = Duration::from_millis(15);

pub struct TestApp {
    _cx: Cx,
    pub hub: AppHub,
    pub sender: Sender<Vec<u8>>,
    child: Child,
    pub tmp: PathBuf,
    sock_str: String,
    ime_visible: Cell<Option<bool>>,
    next_screenshot_id: Cell<u64>,
    #[cfg(target_os = "macos")]
    swapchain_surface: std::cell::RefCell<Option<TestSwapchainSurface>>,
}

impl Drop for TestApp {
    fn drop(&mut self) {
        send_to_app(&self.sender, vec![StudioToApp::Kill]);
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.tmp);
    }
}

impl TestApp {
    pub fn spawn_configured(name: &str, prepare: impl FnOnce(&Path, &mut Command)) -> Self {
        let (app, _) = Self::launch(name, prepare);
        app.wait_ready();
        app
    }

    pub fn launch(name: &str, prepare: impl FnOnce(&Path, &mut Command)) -> (Self, Instant) {
        let cx = Cx::new(Box::new(|_, _| {}));
        let hub = AppHub::start(cx.thread_spawner()).expect("start AppHub");

        let tmp = std::env::temp_dir().join(format!("koma-e2e-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let sock_path = tmp.join("koma.sock");
        let sock_str = sock_path.display().to_string();

        let mut cmd = Command::new(env!("CARGO_BIN_EXE_koma-app"));
        cmd.arg("--stdin-loop")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .env("MAKEPAD_HIDE_WINDOWS", "1")
            .env("KOMA_GHOSTTY_CONFIG", tmp.join("config.ghostty"))
            .env("KOMA_CONFIG", tmp.join("config.toml"))
            .env("KOMA_STATE_DIR", &tmp)
            .env("KOMA_SOCKET", &sock_str);
        prepare(&tmp, &mut cmd);
        launch::configure(&mut cmd, hub.port, 1, "koma-app");

        let started = Instant::now();
        let child = cmd.spawn().expect("spawn koma-app");
        let deadline = Instant::now() + Duration::from_secs(15);
        let sender = loop {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for --stdin-loop connect"
            );
            if let Ok(HubEvent::Connected { sender, .. }) =
                hub.rx.recv_timeout(Duration::from_millis(200))
            {
                break sender;
            }
        };

        let app = Self {
            _cx: cx,
            hub,
            sender,
            child,
            tmp,
            sock_str,
            ime_visible: Cell::new(None),
            next_screenshot_id: Cell::new(1),
            #[cfg(target_os = "macos")]
            swapchain_surface: std::cell::RefCell::new(None),
        };

        app.send_batch(vec![
            StudioToApp::WindowGeomChange {
                screen_origin: None,
                dpi_factor: 1.0,
                window_id: 0,
                left: 0.0,
                top: 0.0,
                width: 1280.0,
                height: 760.0,
            },
            StudioToApp::Tick,
        ]);

        (app, started)
    }

    #[cfg(target_os = "macos")]
    pub fn kill(&mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }

    pub fn wait_ready(&self) {
        self.wait_until(
            Duration::from_secs(15),
            "IPC server did not become ready in time",
            || {
                Path::new(&self.sock_str).exists()
                    && send_request(
                        &self.sock_str,
                        &IpcRequest::new(IpcCommand::Workspace(WorkspaceCommand::Health)),
                    )
                    .is_ok_and(|r| r.is_ok())
            },
        );
    }

    pub fn send_batch(&self, msgs: Vec<StudioToApp>) {
        send_to_app(&self.sender, msgs);
    }

    fn record_ime_from_msgs(&self, msgs: &[AppToStudio]) {
        for msg in msgs {
            if let AppToStudio::Custom(json) = msg {
                if let Some(state) = HostedImeState::parse(json) {
                    self.ime_visible.set(Some(state.visible));
                }
            }
        }
    }

    pub fn ime_visible(&self) -> Option<bool> {
        self.ime_visible.get()
    }

    fn drain_hub(&self) {
        while let Ok(ev) = self.hub.rx.try_recv() {
            if let HubEvent::FromApp { msgs, .. } = ev {
                self.record_ime_from_msgs(&msgs);
            }
        }
    }

    pub fn tick(&self) {
        self.drain_hub();
        self.send_batch(vec![StudioToApp::Tick]);
        let deadline = Instant::now() + Duration::from_secs(5);
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match self.hub.rx.recv_timeout(remaining) {
                Ok(HubEvent::FromApp { msgs, .. }) => {
                    self.record_ime_from_msgs(&msgs);
                    if msgs.iter().any(|msg| matches!(msg, AppToStudio::TickDone)) {
                        return;
                    }
                }
                Ok(HubEvent::Disconnected { .. }) | Err(_) => return,
                Ok(_) => {}
            }
        }
    }

    pub fn ipc(&self, command: IpcCommand) -> Result<IpcPayload, String> {
        send_request(&self.sock_str, &IpcRequest::new(command))
            .unwrap()
            .into_result()
    }

    #[cfg(target_os = "macos")]
    pub fn attach_swapchain(&self, width_px: u32, height_px: u32) {
        let (surface, swapchain) = create_iosurface_swapchain(0, width_px, height_px);
        *self.swapchain_surface.borrow_mut() = Some(surface);
        self.send_batch(vec![StudioToApp::Swapchain(swapchain), StudioToApp::Tick]);
    }

    pub fn screenshot(&self) -> (u32, u32, Vec<u8>) {
        let request_id = self.next_screenshot_id.get();
        self.next_screenshot_id.set(request_id + 1);
        self.drain_hub();
        self.send_batch(vec![
            StudioToApp::Screenshot(ScreenshotRequest {
                request_id,
                kind_id: 0,
            }),
            StudioToApp::Tick,
        ]);
        let deadline = Instant::now() + Duration::from_secs(10);
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            let wait = remaining.min(Duration::from_millis(50));
            match self.hub.rx.recv_timeout(wait) {
                Ok(HubEvent::FromApp { msgs, .. }) => {
                    self.record_ime_from_msgs(&msgs);
                    for msg in msgs {
                        if let AppToStudio::Screenshot(resp) = msg {
                            if resp.request_ids.contains(&request_id) && !resp.png.is_empty() {
                                return (resp.width, resp.height, resp.png);
                            }
                        }
                    }
                }
                Ok(HubEvent::Disconnected { .. }) => {
                    panic!("koma-app disconnected while waiting for screenshot");
                }
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    self.send_batch(vec![StudioToApp::Tick]);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    panic!("AppHub channel closed while waiting for screenshot");
                }
            }
        }
        panic!("timed out waiting for screenshot response {request_id}");
    }

    pub fn wait_until(
        &self,
        timeout: Duration,
        message: &str,
        mut predicate: impl FnMut() -> bool,
    ) {
        let deadline = Instant::now() + timeout;
        loop {
            self.tick();
            if predicate() {
                return;
            }
            assert!(Instant::now() < deadline, "{message}");
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    pub fn wait_for_text(&self, koma_id: Option<&str>, expected: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            self.tick();
            let outcome = self.ipc(IpcCommand::Terminal(TerminalCommand::Text(
                TerminalTextArgs {
                    koma_id: koma_id.map(str::to_owned),
                    lines: Some(100),
                },
            )));
            if let Ok(IpcPayload::Text { text, .. }) = outcome {
                if text.contains(expected) {
                    return text;
                }
                assert!(
                    Instant::now() < deadline,
                    "missing terminal output {expected:?}: {text}"
                );
            } else {
                assert!(
                    Instant::now() < deadline,
                    "missing terminal output {expected:?}: {outcome:?}"
                );
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }
}

pub fn write_test_ghostty_config(tmp: &Path) {
    std::fs::write(
        tmp.join("config.ghostty"),
        "font-size = 13\nfont-variation-bold = wght=700\nadjust-cell-height = 25%\nbackground = 223344",
    )
    .unwrap();
}
