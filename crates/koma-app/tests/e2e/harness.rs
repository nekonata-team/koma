#![allow(
    dead_code,
    reason = "harness helpers may only be used by OS-specific E2E tests"
)]

use std::cell::Cell;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use koma_core::model::WorkspaceState;
use koma_ipc::protocol::{
    DrawerCommand, DrawerItemSummary, IpcCommand, IpcPayload, KomaCommand, KomaFocusedData,
    KomaListArgs, KomaPlacement, KomaSummary, KomaTarget, KomaTextArgs, NotificationCommand,
    NotificationListArgs, NotificationSummary, SheetCommand, SheetListEntry, SheetSummary,
    TerminalCommand, TerminalNewArgs, TerminalTextArgs, WebCommand, WebEvalArgs, WebKomaData,
    WebNewArgs, WebReadArgs, WebReadData, WebReloadArgs, WorkspaceCommand, WorkspaceEndpoint,
};
use makepad_app_host::hub::send_to_app;
use makepad_studio_protocol::{
    KeyCode, KeyEvent, KeyModifiers, PinchPhase, RemoteMouseDown, RemoteMouseMove, RemoteMouseUp,
    RemotePinch, RemoteScroll, StudioToApp, TextInputEvent,
};

use crate::support::{write_test_ghostty_config, TestApp};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
pub const WEB_TIMEOUT: Duration = Duration::from_secs(10);

pub struct E2eApp {
    inner: TestApp,
    clock: Cell<f64>,
}

impl E2eApp {
    /// Starts `koma-app` with the standard test Ghostty config.
    pub fn start(name: &str) -> Self {
        Self::start_with(name, write_test_ghostty_config)
    }

    /// Starts `koma-app` without pre-populating any config or state files.
    pub fn start_bare(name: &str) -> Self {
        Self::start_with(name, |_| {})
    }

    /// Starts `koma-app` after preparing the temporary state directory.
    pub fn start_with(name: &str, prepare: impl FnOnce(&Path)) -> Self {
        Self::start_configured(name, |tmp, _| prepare(tmp))
    }

    /// Starts `koma-app` with full control over the temporary directory and child `Command`.
    pub fn start_configured(name: &str, prepare: impl FnOnce(&Path, &mut Command)) -> Self {
        Self {
            inner: TestApp::spawn_configured(name, prepare),
            clock: Cell::new(1.0),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn kill(&mut self) {
        self.inner.kill();
    }

    pub fn tmp(&self) -> &Path {
        &self.inner.tmp
    }

    pub fn profile_dir(&self) -> PathBuf {
        self.inner.tmp.join("profiles/default")
    }

    pub fn next_time(&self, step: f64) -> f64 {
        let now = self.clock.get();
        self.clock.set(now + step);
        now
    }

    pub fn tick(&self) {
        self.inner.tick();
    }

    pub fn ticks(&self, count: usize) {
        for _ in 0..count {
            self.inner.tick();
        }
    }

    pub fn send_batch(&self, msgs: Vec<StudioToApp>) {
        self.inner.send_batch(msgs);
    }

    pub fn ime_visible(&self) -> Option<bool> {
        self.inner.ime_visible()
    }

    pub fn screenshot(&self) -> (u32, u32, Vec<u8>) {
        self.inner.screenshot()
    }

    pub fn set_window_geom(&self, width: f64, height: f64, dpi_factor: f64) {
        self.send_batch(vec![
            StudioToApp::WindowGeomChange {
                screen_origin: None,
                dpi_factor,
                window_id: 0,
                left: 0.0,
                top: 0.0,
                width,
                height,
            },
            StudioToApp::Tick,
        ]);
        #[cfg(target_os = "macos")]
        self.inner.attach_swapchain(
            (width * dpi_factor).round().max(1.0) as u32,
            (height * dpi_factor).round().max(1.0) as u32,
        );
    }

    pub fn wait_until(&self, timeout: Duration, message: &str, predicate: impl FnMut() -> bool) {
        self.inner.wait_until(timeout, message, predicate);
    }

    pub fn wait_for_text(&self, koma_id: Option<&str>, expected: &str) -> String {
        self.inner.wait_for_text(koma_id, expected)
    }

    pub fn start_ticker(&self) -> TickerGuard {
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let sender = self.inner.sender.clone();
        let handle = std::thread::spawn(move || {
            while stop_rx.recv_timeout(Duration::from_millis(16)) == Err(RecvTimeoutError::Timeout)
            {
                send_to_app(&sender, vec![StudioToApp::Tick]);
            }
        });
        TickerGuard {
            stop_tx: Some(stop_tx),
            handle: Some(handle),
        }
    }

    // --- Input helpers ---

    pub fn key_down(&self, key_code: KeyCode, modifiers: KeyModifiers) {
        let time = self.next_time(0.05);
        self.send_batch(vec![StudioToApp::KeyDown(KeyEvent {
            key_code,
            modifiers,
            is_repeat: false,
            time,
        })]);
    }

    pub fn key_up(&self, key_code: KeyCode, modifiers: KeyModifiers) {
        let time = self.next_time(0.05);
        self.send_batch(vec![StudioToApp::KeyUp(KeyEvent {
            key_code,
            modifiers,
            is_repeat: false,
            time,
        })]);
    }

    pub fn press_key(&self, key_code: KeyCode) {
        let time = self.next_time(0.1);
        let event = KeyEvent {
            key_code,
            time,
            ..Default::default()
        };
        self.send_batch(vec![
            StudioToApp::KeyDown(event),
            StudioToApp::KeyUp(event),
            StudioToApp::Tick,
        ]);
    }

    pub fn press_primary(&self, key_code: KeyCode) {
        self.press_primary_with_shift(key_code, false);
    }

    pub fn press_primary_shift(&self, key_code: KeyCode) {
        self.press_primary_with_shift(key_code, true);
    }

    fn press_primary_with_shift(&self, key_code: KeyCode, shift: bool) {
        let time = self.next_time(0.1);
        self.send_batch(vec![
            StudioToApp::KeyDown(KeyEvent {
                key_code,
                modifiers: KeyModifiers {
                    logo: cfg!(target_os = "macos"),
                    control: !cfg!(target_os = "macos"),
                    shift,
                    ..Default::default()
                },
                time,
                ..Default::default()
            }),
            StudioToApp::Tick,
        ]);
    }

    pub fn press_koma(&self, key_code: KeyCode) {
        self.press_koma_with_shift(key_code, false);
    }

    pub fn press_koma_shift(&self, key_code: KeyCode) {
        self.press_koma_with_shift(key_code, true);
    }

    fn press_koma_with_shift(&self, key_code: KeyCode, shift: bool) {
        let time = self.next_time(0.1);
        let modifiers = KeyModifiers {
            shift,
            ..Default::default()
        };
        self.send_batch(vec![
            StudioToApp::KeyDown(KeyEvent {
                key_code: KeyCode::Comma,
                modifiers: KeyModifiers {
                    control: true,
                    ..Default::default()
                },
                is_repeat: false,
                time,
            }),
            StudioToApp::KeyDown(KeyEvent {
                key_code,
                modifiers,
                is_repeat: false,
                time: time + 0.05,
            }),
            StudioToApp::KeyUp(KeyEvent {
                key_code,
                modifiers,
                is_repeat: false,
                time: time + 0.06,
            }),
            StudioToApp::Tick,
        ]);
    }

    pub fn type_text(&self, input: &str) {
        self.send_batch(vec![StudioToApp::TextInput(TextInputEvent {
            input: input.into(),
            ..Default::default()
        })]);
        self.tick();
    }

    pub fn type_and_enter(&self, input: &str) {
        let time = self.next_time(0.1);
        let enter = KeyEvent {
            key_code: KeyCode::ReturnKey,
            time,
            ..Default::default()
        };
        self.send_batch(vec![
            StudioToApp::TextInput(TextInputEvent {
                input: input.into(),
                ..Default::default()
            }),
            StudioToApp::KeyDown(enter),
            StudioToApp::KeyUp(enter),
            StudioToApp::Tick,
        ]);
    }

    pub fn ime_commit(&self, preedit: &str, committed: &str) {
        self.send_batch(vec![
            text_event(preedit, true),
            text_event(committed, false),
            StudioToApp::Tick,
        ]);
    }

    pub fn ime_commits_and_enter(&self, pairs: &[(&str, &str)]) {
        let mut events = Vec::with_capacity(pairs.len() * 2 + 2);
        for &(preedit, committed) in pairs {
            events.push(text_event(preedit, true));
            events.push(text_event(committed, false));
        }
        let time = self.next_time(0.1);
        events.push(StudioToApp::KeyDown(KeyEvent {
            key_code: KeyCode::ReturnKey,
            modifiers: KeyModifiers::default(),
            is_repeat: false,
            time,
        }));
        events.push(StudioToApp::Tick);
        self.send_batch(events);
    }

    pub fn move_mouse(&self, x: f64, y: f64) {
        let time = self.next_time(0.05);
        self.send_batch(vec![
            StudioToApp::MouseMove(RemoteMouseMove {
                time,
                x,
                y,
                modifiers: Default::default(),
            }),
            StudioToApp::Tick,
        ]);
    }

    pub fn click(&self, x: f64, y: f64) {
        let t = self.next_time(0.1);
        self.send_batch(vec![
            StudioToApp::MouseMove(RemoteMouseMove {
                x,
                y,
                time: t,
                ..Default::default()
            }),
            StudioToApp::MouseDown(RemoteMouseDown {
                x,
                y,
                time: t + 0.02,
                button_raw_bits: 1,
                ..Default::default()
            }),
        ]);
        self.tick();
        self.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
            x,
            y,
            time: t + 0.05,
            button_raw_bits: 1,
            ..Default::default()
        })]);
    }

    pub fn click_fast(&self, x: f64, y: f64) {
        let t = self.next_time(0.1);
        self.send_batch(vec![
            StudioToApp::MouseDown(RemoteMouseDown {
                x,
                y,
                time: t,
                button_raw_bits: 1,
                ..Default::default()
            }),
            StudioToApp::MouseUp(RemoteMouseUp {
                x,
                y,
                time: t + 0.01,
                button_raw_bits: 1,
                ..Default::default()
            }),
        ]);
    }

    pub fn click_with_hold(&self, x: f64, y: f64, hold: Duration) {
        self.click_button_with_hold(x, y, 1, hold);
    }

    pub fn middle_click_with_hold(&self, x: f64, y: f64, hold: Duration) {
        self.click_button_with_hold(x, y, 4, hold);
    }

    fn click_button_with_hold(&self, x: f64, y: f64, button_raw_bits: u32, hold: Duration) {
        let t = self.next_time(0.2);
        self.send_batch(vec![
            StudioToApp::MouseMove(RemoteMouseMove {
                x,
                y,
                time: t,
                ..Default::default()
            }),
            StudioToApp::MouseDown(RemoteMouseDown {
                x,
                y,
                time: t + 0.05,
                button_raw_bits,
                ..Default::default()
            }),
        ]);
        std::thread::sleep(hold);
        self.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
            x,
            y,
            time: t + 0.1,
            button_raw_bits,
            ..Default::default()
        })]);
    }

    pub fn right_click_with_hold(&self, x: f64, y: f64, hold: Duration) {
        let t = self.next_time(0.2);
        self.send_batch(vec![StudioToApp::MouseDown(RemoteMouseDown {
            x,
            y,
            time: t,
            button_raw_bits: 2,
            ..Default::default()
        })]);
        std::thread::sleep(hold);
        self.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
            x,
            y,
            time: t + 0.15,
            button_raw_bits: 2,
            ..Default::default()
        })]);
    }

    pub fn scroll(&self, x: f64, y: f64, sx: f64, sy: f64) {
        let time = self.next_time(0.1);
        self.send_batch(vec![
            StudioToApp::Tick,
            StudioToApp::Scroll(RemoteScroll {
                time,
                sx,
                sy,
                x,
                y,
                ..Default::default()
            }),
            StudioToApp::Tick,
        ]);
    }

    pub fn pinch_once(&self, start_x: f64, update_x: f64, y: f64, scale: f64) {
        let t = self.next_time(0.3);
        let event = |phase, x, scale, time| {
            StudioToApp::Pinch(RemotePinch {
                phase,
                x,
                y,
                scale,
                time,
                ..Default::default()
            })
        };
        self.send_batch(vec![
            event(PinchPhase::Begin, start_x, 1.0, t),
            event(PinchPhase::Update, update_x, scale, t + 0.1),
            event(PinchPhase::End, update_x, 1.0, t + 0.2),
            StudioToApp::Tick,
        ]);
    }

    pub fn pinch_repeated(&self, x: f64, y: f64, scale: f64, steps: usize) {
        let t = self.next_time(0.5);
        let event = |phase, scale| {
            StudioToApp::Pinch(RemotePinch {
                phase,
                scale,
                x,
                y,
                time: t,
                ..Default::default()
            })
        };
        self.send_batch(vec![event(PinchPhase::Begin, 1.0)]);
        for _ in 0..steps {
            self.send_batch(vec![event(PinchPhase::Update, scale)]);
            std::thread::sleep(Duration::from_millis(16));
        }
        self.send_batch(vec![event(PinchPhase::End, 1.0)]);
    }

    // --- Typed IPC helpers ---

    pub fn ipc(&self, command: IpcCommand) -> Result<IpcPayload, String> {
        self.inner.ipc(command)
    }

    pub fn inspect(&self) -> WorkspaceEndpoint {
        let IpcPayload::WorkspaceEndpoint(endpoint) = self
            .ipc(IpcCommand::Workspace(WorkspaceCommand::Inspect))
            .unwrap()
        else {
            panic!("expected WorkspaceEndpoint payload");
        };
        endpoint
    }

    pub fn overview(&self) -> Vec<SheetSummary> {
        let IpcPayload::Overview { sheets } =
            self.ipc(IpcCommand::Sheet(SheetCommand::Overview)).unwrap()
        else {
            panic!("expected Overview payload");
        };
        sheets
    }

    pub fn sheet_list(&self) -> Vec<SheetListEntry> {
        let IpcPayload::SheetList { sheets } =
            self.ipc(IpcCommand::Sheet(SheetCommand::List)).unwrap()
        else {
            panic!("expected SheetList payload");
        };
        sheets
    }

    pub fn new_sheet(&self, label: &str, focus: bool) -> String {
        let IpcPayload::SheetId { sheet_id } = self
            .ipc(IpcCommand::Sheet(SheetCommand::New {
                label: label.into(),
                focus,
            }))
            .unwrap()
        else {
            panic!("expected SheetId payload");
        };
        sheet_id
    }

    pub fn focus_sheet(&self, sheet_index: usize) {
        self.ipc(IpcCommand::Sheet(SheetCommand::Focus { sheet_index }))
            .unwrap();
    }

    pub fn new_terminal(&self, args: TerminalNewArgs) -> String {
        let IpcPayload::KomaId { koma_id } = self
            .ipc(IpcCommand::Terminal(TerminalCommand::New(args)))
            .unwrap()
        else {
            panic!("expected KomaId payload");
        };
        koma_id
    }

    pub fn new_terminal_default(&self) -> String {
        self.new_terminal(TerminalNewArgs::default())
    }

    pub fn terminal_send(&self, koma_id: &str, text: &str) {
        self.ipc(IpcCommand::Terminal(TerminalCommand::Send(KomaTextArgs {
            koma_id: Some(koma_id.into()),
            text: text.into(),
        })))
        .unwrap();
    }

    pub fn terminal_press(&self, koma_id: &str, key: &str) {
        self.ipc(IpcCommand::Terminal(TerminalCommand::Press(KomaTextArgs {
            koma_id: Some(koma_id.into()),
            text: key.into(),
        })))
        .unwrap();
    }

    pub fn terminal_run(&self, koma_id: &str, command: &str) {
        self.ipc(IpcCommand::Terminal(TerminalCommand::Run(KomaTextArgs {
            koma_id: Some(koma_id.into()),
            text: command.into(),
        })))
        .unwrap();
    }

    pub fn terminal_kill(&self, koma_id: &str, signal: &str) {
        self.ipc(IpcCommand::Terminal(TerminalCommand::Kill(KomaTextArgs {
            koma_id: Some(koma_id.into()),
            text: signal.into(),
        })))
        .unwrap();
    }

    pub fn terminal_text(&self, koma_id: Option<&str>, lines: Option<usize>) -> String {
        let IpcPayload::Text { text, .. } = self
            .ipc(IpcCommand::Terminal(TerminalCommand::Text(
                TerminalTextArgs {
                    koma_id: koma_id.map(str::to_owned),
                    lines,
                },
            )))
            .unwrap()
        else {
            panic!("expected Text payload");
        };
        text
    }

    pub fn koma_list(&self, sheet_id: Option<&str>) -> Vec<KomaSummary> {
        let IpcPayload::KomaList { komas, .. } = self
            .ipc(IpcCommand::Koma(KomaCommand::List(KomaListArgs {
                sheet_id: sheet_id.map(str::to_owned),
            })))
            .unwrap()
        else {
            panic!("expected KomaList payload");
        };
        komas
    }

    pub fn focused_koma(&self) -> KomaFocusedData {
        let IpcPayload::KomaFocused(focused) =
            self.ipc(IpcCommand::Koma(KomaCommand::Focused)).unwrap()
        else {
            panic!("expected KomaFocused payload");
        };
        focused
    }

    pub fn focused_koma_id(&self) -> String {
        self.focused_koma()
            .koma
            .expect("expected a focused Koma")
            .id
    }

    pub fn focus_koma(&self, koma_id: &str) {
        self.ipc(IpcCommand::Koma(KomaCommand::Focus {
            koma_id: koma_id.into(),
        }))
        .unwrap();
    }

    pub fn close_koma(&self, koma_id: &str) {
        self.ipc(IpcCommand::Koma(KomaCommand::Close {
            koma_id: koma_id.into(),
        }))
        .unwrap();
    }

    pub fn koma_exists(&self, koma_id: &str) -> bool {
        let IpcPayload::KomaExists { exists, .. } = self
            .ipc(IpcCommand::Koma(KomaCommand::Exists {
                koma_id: koma_id.into(),
            }))
            .unwrap()
        else {
            panic!("expected KomaExists payload");
        };
        exists
    }

    pub fn resize_koma(&self, koma_id: &str, width: f64) -> f64 {
        let IpcPayload::KomaResized { width, .. } = self
            .ipc(IpcCommand::Koma(KomaCommand::Resize {
                koma_id: koma_id.into(),
                width,
            }))
            .unwrap()
        else {
            panic!("expected KomaResized payload");
        };
        width
    }

    pub fn move_koma(&self, koma_id: &str, placement: KomaPlacement) -> Result<IpcPayload, String> {
        self.ipc(IpcCommand::Koma(KomaCommand::Move {
            koma_id: koma_id.into(),
            placement,
        }))
    }

    pub fn drawer_list(&self) -> Vec<DrawerItemSummary> {
        let IpcPayload::DrawerList { items } =
            self.ipc(IpcCommand::Drawer(DrawerCommand::List)).unwrap()
        else {
            panic!("expected DrawerList payload");
        };
        items
    }

    pub fn new_web(&self, args: WebNewArgs) -> WebKomaData {
        let IpcPayload::WebKoma(data) = self.ipc(IpcCommand::Web(WebCommand::New(args))).unwrap()
        else {
            panic!("expected WebKoma payload");
        };
        data
    }

    pub fn web_read(&self, koma_id: &str) -> WebReadData {
        let IpcPayload::WebRead(data) = self
            .ipc(IpcCommand::Web(WebCommand::Read(WebReadArgs {
                koma_id: Some(koma_id.into()),
                within: None,
            })))
            .unwrap()
        else {
            panic!("expected WebRead payload");
        };
        data
    }

    pub fn web_reload(&self, koma_id: &str) {
        self.ipc(IpcCommand::Web(WebCommand::Reload(WebReloadArgs {
            koma_id: Some(koma_id.into()),
            koma_api: None,
            wait: true,
        })))
        .unwrap();
    }

    pub fn web_url(&self, koma_id: &str) -> Result<(String, String), String> {
        match self.ipc(IpcCommand::Web(WebCommand::Url(KomaTarget {
            koma_id: Some(koma_id.into()),
        })))? {
            IpcPayload::WebUrl { url, title, .. } => Ok((url, title)),
            other => panic!("expected WebUrl payload, got {other:?}"),
        }
    }

    pub fn web_eval(&self, koma_id: &str, script: &str) -> Result<String, String> {
        match self.ipc(IpcCommand::Web(WebCommand::Eval(WebEvalArgs {
            koma_id: Some(koma_id.into()),
            script: script.into(),
        })))? {
            IpcPayload::WebEval { value, .. } => Ok(value),
            other => panic!("expected WebEval payload, got {other:?}"),
        }
    }

    pub fn wait_web_eval(&self, koma_id: &str, script: &str) -> String {
        let deadline = Instant::now() + WEB_TIMEOUT;
        loop {
            if let Ok(value) = self.web_eval(koma_id, script) {
                return value;
            }
            assert!(Instant::now() < deadline, "eval failed: {script}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn wait_web_title(&self, koma_id: &str, expected_title: &str) {
        self.wait_until(
            WEB_TIMEOUT,
            &format!("page title did not become {expected_title:?}"),
            || matches!(self.web_url(koma_id), Ok((_, title)) if title == expected_title),
        );
    }

    pub fn wait_web_title_via_eval(&self, koma_id: &str, expected_title: &str) {
        let deadline = Instant::now() + WEB_TIMEOUT;
        let expr = format!("document.title === '{expected_title}'");
        while self.wait_web_eval(koma_id, &expr) != "true" {
            assert!(
                Instant::now() < deadline,
                "page title did not become {expected_title:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn notifications(&self, koma_id: &str) -> Vec<NotificationSummary> {
        let IpcPayload::NotificationList { notifications } = self
            .ipc(IpcCommand::Notification(NotificationCommand::List(
                NotificationListArgs {
                    koma_id: Some(koma_id.into()),
                    ..Default::default()
                },
            )))
            .unwrap()
        else {
            panic!("expected NotificationList payload");
        };
        notifications
    }

    pub fn load_saved_state(&self) -> Option<WorkspaceState> {
        koma_app::data::persistence::load(&self.profile_dir()).unwrap()
    }
}

pub struct TickerGuard {
    stop_tx: Option<Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for TickerGuard {
    fn drop(&mut self) {
        drop(self.stop_tx.take());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Minimal single-threaded HTTP server for Web E2E fixtures.
///
/// The handler receives the raw HTTP request bytes and returns `(html_body, should_stop)`.
pub struct TestHttpServer {
    addr: SocketAddr,
    handle: Option<JoinHandle<()>>,
}

impl TestHttpServer {
    pub fn start(mut handler: impl FnMut(&[u8]) -> (String, bool) + Send + 'static) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            for mut stream in listener.incoming().map_while(Result::ok) {
                stream
                    .set_read_timeout(Some(Duration::from_millis(500)))
                    .unwrap();
                let mut request = [0; 4096];
                let Ok(size) = stream.read(&mut request) else {
                    continue;
                };
                let (body, should_stop) = handler(&request[..size]);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                if should_stop {
                    break;
                }
            }
        });
        Self {
            addr,
            handle: Some(handle),
        }
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    pub fn join(mut self) {
        if let Some(handle) = self.handle.take() {
            handle.join().unwrap();
        }
    }
}

fn text_event(input: &str, replace_last: bool) -> StudioToApp {
    StudioToApp::TextInput(TextInputEvent {
        input: input.into(),
        replace_last,
        was_paste: false,
        ..Default::default()
    })
}
