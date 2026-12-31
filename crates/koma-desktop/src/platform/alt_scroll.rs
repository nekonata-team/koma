//! Native Alt+scrollWheel interception so horizontal strip scrolling does not
//! break across `WebContentsView` boundaries on macOS.

use std::sync::{Mutex, OnceLock};

const MAX_ALT_SCROLL_DELTA: f64 = 2000.0;
const LINE_SCROLL_SCALE: f64 = 32.0;

// NSEventPhase bitmask values from <AppKit/NSEvent.h>.
pub const PHASE_NONE: u64 = 0;
pub const PHASE_BEGAN: u64 = 1 << 0;
pub const PHASE_CHANGED: u64 = 1 << 2;
pub const PHASE_ENDED: u64 = 1 << 3;
pub const PHASE_CANCELLED: u64 = 1 << 4;
pub const PHASE_MAY_BEGIN: u64 = 1 << 5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelSample {
    pub alt_only: bool,
    pub precise: bool,
    pub scrolling_delta_x: f64,
    pub scrolling_delta_y: f64,
    pub phase: u64,
    pub momentum_phase: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WheelDecision {
    PassThrough,
    Consume { delta: Option<f64> },
}

/// Tracks a macOS scroll gesture across `phase` and `momentumPhase` so an
/// Alt+scroll gesture continues smoothly across view boundaries and momentum.
#[derive(Debug, Default)]
pub struct AltScrollGestureState {
    active_gesture: bool,
    expect_momentum: bool,
    active_momentum: bool,
}

impl AltScrollGestureState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn process(&mut self, enabled: bool, sample: WheelSample) -> WheelDecision {
        if !enabled {
            self.reset();
            return WheelDecision::PassThrough;
        }
        if !self.should_consume(sample) {
            return WheelDecision::PassThrough;
        }
        WheelDecision::Consume {
            delta: compute_scroll_delta(sample),
        }
    }

    fn should_consume(&mut self, sample: WheelSample) -> bool {
        // Non-trackpad wheel events carry no phase information.
        if sample.phase == PHASE_NONE && sample.momentum_phase == PHASE_NONE {
            self.reset();
            return sample.alt_only;
        }

        if sample.phase != PHASE_NONE {
            self.active_momentum = false;
            if sample.phase & (PHASE_MAY_BEGIN | PHASE_BEGAN) != 0 {
                self.expect_momentum = false;
                self.active_gesture = sample.alt_only;
                return self.active_gesture;
            }
            if sample.phase & (PHASE_ENDED | PHASE_CANCELLED) != 0 {
                let was_active = self.active_gesture;
                self.active_gesture = false;
                self.expect_momentum = was_active && (sample.phase & PHASE_ENDED != 0);
                return was_active;
            }
            self.active_gesture |= sample.alt_only;
            return self.active_gesture;
        }

        // Momentum phase after fingers leave the trackpad.
        if sample.momentum_phase & PHASE_BEGAN != 0 {
            self.active_momentum = self.expect_momentum || sample.alt_only;
            self.expect_momentum = false;
            return self.active_momentum;
        }
        if sample.momentum_phase & (PHASE_ENDED | PHASE_CANCELLED) != 0 {
            let was_active = self.active_momentum;
            self.active_momentum = false;
            self.expect_momentum = false;
            return was_active;
        }
        self.active_momentum
    }
}

pub fn compute_scroll_delta(sample: WheelSample) -> Option<f64> {
    let scale = if sample.precise {
        1.0
    } else {
        LINE_SCROLL_SCALE
    };
    // Cocoa scrollingDelta is inverted relative to DOM WheelEvent delta.
    let dx = -sample.scrolling_delta_x * scale;
    let dy = -sample.scrolling_delta_y * scale;
    let raw = if dy.abs() >= dx.abs() { dy } else { dx };
    (raw.is_finite() && raw != 0.0).then(|| raw.clamp(-MAX_ALT_SCROLL_DELTA, MAX_ALT_SCROLL_DELTA))
}

type DeltaWaiter = Box<dyn FnOnce(Option<f64>) + Send>;

struct AltScrollChannel {
    enabled: bool,
    closed: bool,
    pending: Option<f64>,
    waiter: Option<DeltaWaiter>,
    gesture: AltScrollGestureState,
}

impl Default for AltScrollChannel {
    fn default() -> Self {
        Self {
            enabled: true,
            closed: false,
            pending: None,
            waiter: None,
            gesture: AltScrollGestureState::default(),
        }
    }
}

impl AltScrollChannel {
    #[cfg(any(target_os = "macos", test))]
    fn push_delta(&mut self, delta: f64) -> Option<(DeltaWaiter, Option<f64>)> {
        if self.closed {
            return None;
        }
        let combined = (self.pending.take().unwrap_or(0.0) + delta)
            .clamp(-MAX_ALT_SCROLL_DELTA, MAX_ALT_SCROLL_DELTA);
        if let Some(waiter) = self.waiter.take() {
            return Some((waiter, Some(combined)));
        }
        self.pending = Some(combined);
        None
    }

    fn take_or_wait(&mut self, waiter: DeltaWaiter) -> Option<(DeltaWaiter, Option<f64>)> {
        if let Some(delta) = self.pending.take() {
            return Some((waiter, Some(delta)));
        }
        if self.closed {
            return Some((waiter, None));
        }
        self.waiter.replace(waiter).map(|prev| (prev, None))
    }

    fn close(&mut self) -> Option<(DeltaWaiter, Option<f64>)> {
        self.closed = true;
        self.pending = None;
        self.gesture.reset();
        self.waiter.take().map(|waiter| (waiter, None))
    }
}

fn channel() -> &'static Mutex<AltScrollChannel> {
    static CHANNEL: OnceLock<Mutex<AltScrollChannel>> = OnceLock::new();
    CHANNEL.get_or_init(|| Mutex::new(AltScrollChannel::default()))
}

pub fn set_enabled(enabled: bool) {
    if let Ok(mut ch) = channel().lock() {
        ch.enabled = enabled;
        if !enabled {
            ch.gesture.reset();
        }
    }
}

pub fn next_delta(complete: impl FnOnce(Option<f64>) + Send + 'static) {
    let waiter: DeltaWaiter = Box::new(complete);
    let ready = if let Ok(mut ch) = channel().lock() {
        ch.take_or_wait(waiter)
    } else {
        Some((waiter, None))
    };
    if let Some((waiter, value)) = ready {
        waiter(value);
    }
}

pub fn install(native_view_handle: &[u8]) -> bool {
    #[cfg(target_os = "macos")]
    {
        if let Ok(mut ch) = channel().lock() {
            ch.closed = false;
            ch.pending = None;
            ch.gesture.reset();
        }
        macos::install(native_view_handle)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = native_view_handle;
        false
    }
}

pub fn uninstall() {
    #[cfg(target_os = "macos")]
    macos::uninstall();

    let ready = channel().lock().ok().and_then(|mut ch| ch.close());
    if let Some((waiter, value)) = ready {
        waiter(value);
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{channel, WheelDecision, WheelSample};
    use std::ffi::{c_char, c_void};
    use std::mem::transmute;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::OnceLock;

    const NS_EVENT_MASK_SCROLL_WHEEL: u64 = 1 << 22;
    const MOD_CONTROL: u64 = 1 << 18;
    const MOD_OPTION: u64 = 1 << 19;
    const MOD_COMMAND: u64 = 1 << 20;
    const BLOCK_IS_GLOBAL: i32 = 1 << 28;

    #[link(name = "AppKit", kind = "framework")]
    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
        #[cfg(target_arch = "x86_64")]
        fn objc_msgSend_fpret();
        static _NSConcreteGlobalBlock: [*const c_void; 32];
    }

    #[repr(C)]
    struct BlockDescriptor {
        reserved: usize,
        size: usize,
    }

    #[repr(C)]
    struct GlobalBlock {
        isa: *const c_void,
        flags: i32,
        reserved: i32,
        invoke: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
        descriptor: *const BlockDescriptor,
    }

    // SAFETY: GlobalBlock is immutable after init and matches Apple's global block ABI.
    unsafe impl Send for GlobalBlock {}
    // SAFETY: GlobalBlock is immutable after init and matches Apple's global block ABI.
    unsafe impl Sync for GlobalBlock {}

    static DESCRIPTOR: BlockDescriptor = BlockDescriptor {
        reserved: 0,
        size: std::mem::size_of::<GlobalBlock>(),
    };
    static TARGET_WINDOW: AtomicUsize = AtomicUsize::new(0);
    static MONITOR_HANDLE: AtomicUsize = AtomicUsize::new(0);

    struct Selectors {
        ns_event: usize,
        window: usize,
        modifier_flags: usize,
        has_precise: usize,
        delta_x: usize,
        delta_y: usize,
        phase: usize,
        momentum_phase: usize,
        add_monitor: usize,
        remove_monitor: usize,
    }

    fn sels() -> &'static Selectors {
        static SELS: OnceLock<Selectors> = OnceLock::new();
        SELS.get_or_init(|| {
            // SAFETY: All class and selector names are static NUL-terminated C strings.
            unsafe {
                Selectors {
                    ns_event: objc_getClass(c"NSEvent".as_ptr()) as usize,
                    window: sel_registerName(c"window".as_ptr()) as usize,
                    modifier_flags: sel_registerName(c"modifierFlags".as_ptr()) as usize,
                    has_precise: sel_registerName(c"hasPreciseScrollingDeltas".as_ptr()) as usize,
                    delta_x: sel_registerName(c"scrollingDeltaX".as_ptr()) as usize,
                    delta_y: sel_registerName(c"scrollingDeltaY".as_ptr()) as usize,
                    phase: sel_registerName(c"phase".as_ptr()) as usize,
                    momentum_phase: sel_registerName(c"momentumPhase".as_ptr()) as usize,
                    add_monitor: sel_registerName(
                        c"addLocalMonitorForEventsMatchingMask:handler:".as_ptr(),
                    ) as usize,
                    remove_monitor: sel_registerName(c"removeMonitor:".as_ptr()) as usize,
                }
            }
        })
    }

    fn global_block() -> *const c_void {
        static BLOCK: OnceLock<GlobalBlock> = OnceLock::new();
        let block = BLOCK.get_or_init(|| GlobalBlock {
            // SAFETY: Taking the address of `_NSConcreteGlobalBlock` does not dereference it.
            isa: unsafe { _NSConcreteGlobalBlock.as_ptr().cast::<c_void>() },
            flags: BLOCK_IS_GLOBAL,
            reserved: 0,
            invoke: handle_scroll_event,
            descriptor: &DESCRIPTOR,
        });
        std::ptr::from_ref(block).cast::<c_void>()
    }

    unsafe fn msg0<R>(obj: *mut c_void, sel: usize) -> R {
        // SAFETY: Caller ensures `obj` responds to `sel` with return type `R` on the main thread.
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> R =
            unsafe { transmute(objc_msgSend as *const c_void) };
        // SAFETY: Valid Objective-C message send on the AppKit main thread.
        unsafe { f(obj, sel as *mut c_void) }
    }

    unsafe fn msg_f64(obj: *mut c_void, sel: usize) -> f64 {
        #[cfg(target_arch = "x86_64")]
        let sym = objc_msgSend_fpret as *const c_void;
        #[cfg(not(target_arch = "x86_64"))]
        let sym = objc_msgSend as *const c_void;
        // SAFETY: Caller ensures `obj` responds to `sel` returning CGFloat (`f64` on 64-bit).
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> f64 = unsafe { transmute(sym) };
        // SAFETY: Valid Objective-C message send on the AppKit main thread.
        unsafe { f(obj, sel as *mut c_void) }
    }

    unsafe extern "C" fn handle_scroll_event(
        _block: *mut c_void,
        event: *mut c_void,
    ) -> *mut c_void {
        let target_window = TARGET_WINDOW.load(Ordering::Relaxed);
        if event.is_null() || target_window == 0 {
            return event;
        }
        let s = sels();
        // SAFETY: `event` is a valid scroll-wheel `NSEvent*` passed by AppKit on the main thread.
        let event_window: *mut c_void = unsafe { msg0(event, s.window) };
        if event_window as usize != target_window {
            return event;
        }

        // SAFETY: `event` is a scroll-wheel `NSEvent*` responding to all scroll/modifier getters.
        let (flags, precise, dx, dy, phase, momentum_phase) = unsafe {
            (
                msg0::<u64>(event, s.modifier_flags),
                msg0::<i8>(event, s.has_precise) != 0,
                msg_f64(event, s.delta_x),
                msg_f64(event, s.delta_y),
                msg0::<u64>(event, s.phase),
                msg0::<u64>(event, s.momentum_phase),
            )
        };

        let sample = WheelSample {
            alt_only: (flags & MOD_OPTION) != 0 && (flags & (MOD_CONTROL | MOD_COMMAND)) == 0,
            precise,
            scrolling_delta_x: dx,
            scrolling_delta_y: dy,
            phase,
            momentum_phase,
        };

        let (decision, ready) = {
            let Ok(mut ch) = channel().lock() else {
                return event;
            };
            let enabled = ch.enabled;
            let decision = ch.gesture.process(enabled, sample);
            let ready = match decision {
                WheelDecision::Consume { delta: Some(d) } => ch.push_delta(d),
                WheelDecision::Consume { delta: None } | WheelDecision::PassThrough => None,
            };
            (decision, ready)
        };

        if let Some((waiter, value)) = ready {
            waiter(value);
        }
        match decision {
            WheelDecision::PassThrough => event,
            WheelDecision::Consume { .. } => std::ptr::null_mut(),
        }
    }

    pub fn install(native_view_handle: &[u8]) -> bool {
        let Ok(bytes) = <[u8; std::mem::size_of::<usize>()]>::try_from(native_view_handle) else {
            return false;
        };
        let ns_view = usize::from_ne_bytes(bytes) as *mut c_void;
        if ns_view.is_null() {
            return false;
        }
        uninstall();

        let s = sels();
        if s.ns_event == 0 {
            return false;
        }
        // SAFETY: Electron's `BrowserWindow.getNativeWindowHandle()` returns an `NSView*` on macOS.
        let ns_window: *mut c_void = unsafe { msg0(ns_view, s.window) };
        if ns_window.is_null() {
            return false;
        }
        TARGET_WINDOW.store(ns_window as usize, Ordering::Relaxed);

        type AddFn =
            unsafe extern "C" fn(*mut c_void, *mut c_void, u64, *const c_void) -> *mut c_void;
        // SAFETY: `NSEvent` responds to `addLocalMonitorForEventsMatchingMask:handler:`.
        let add: AddFn = unsafe { transmute(objc_msgSend as *const c_void) };
        // SAFETY: Called on the Electron/AppKit main thread with a valid global block.
        let monitor = unsafe {
            add(
                s.ns_event as *mut c_void,
                s.add_monitor as *mut c_void,
                NS_EVENT_MASK_SCROLL_WHEEL,
                global_block(),
            )
        };
        if monitor.is_null() {
            TARGET_WINDOW.store(0, Ordering::Relaxed);
            return false;
        }
        MONITOR_HANDLE.store(monitor as usize, Ordering::Relaxed);
        true
    }

    pub fn uninstall() {
        TARGET_WINDOW.store(0, Ordering::Relaxed);
        let monitor = MONITOR_HANDLE.swap(0, Ordering::Relaxed) as *mut c_void;
        let s = sels();
        if monitor.is_null() || s.ns_event == 0 {
            return;
        }
        type RemoveFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);
        // SAFETY: `NSEvent` responds to `removeMonitor:` taking the monitor handle.
        let remove: RemoveFn = unsafe { transmute(objc_msgSend as *const c_void) };
        // SAFETY: `monitor` is a valid non-null handle returned by `addLocalMonitor...`.
        unsafe {
            remove(
                s.ns_event as *mut c_void,
                s.remove_monitor as *mut c_void,
                monitor,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn wheel(alt: bool, precise: bool, dy: f64, phase: u64, momentum: u64) -> WheelSample {
        WheelSample {
            alt_only: alt,
            precise,
            scrolling_delta_x: 0.0,
            scrolling_delta_y: dy,
            phase,
            momentum_phase: momentum,
        }
    }

    #[test]
    fn mouse_wheel_scales_and_inverts_cocoa_delta() {
        let mut s = AltScrollGestureState::default();
        assert_eq!(
            s.process(true, wheel(true, false, -2.0, PHASE_NONE, PHASE_NONE)),
            WheelDecision::Consume { delta: Some(64.0) }
        );
        assert_eq!(
            s.process(true, wheel(false, false, -2.0, PHASE_NONE, PHASE_NONE)),
            WheelDecision::PassThrough
        );
    }

    #[test]
    fn trackpad_alt_gesture_carries_through_momentum_after_alt_release() {
        let mut s = AltScrollGestureState::default();
        let seq = [
            (
                wheel(true, true, -12.0, PHASE_BEGAN, PHASE_NONE),
                Some(12.0),
            ),
            (
                wheel(false, true, -8.0, PHASE_CHANGED, PHASE_NONE),
                Some(8.0),
            ),
            (wheel(false, true, 0.0, PHASE_ENDED, PHASE_NONE), None),
            (wheel(false, true, -5.0, PHASE_NONE, PHASE_BEGAN), Some(5.0)),
            (
                wheel(false, true, -2.0, PHASE_NONE, PHASE_CHANGED),
                Some(2.0),
            ),
            (wheel(false, true, 0.0, PHASE_NONE, PHASE_ENDED), None),
        ];
        for (sample, delta) in seq {
            assert_eq!(s.process(true, sample), WheelDecision::Consume { delta });
        }
    }

    #[test]
    fn non_alt_momentum_is_not_hijacked_if_alt_pressed_mid_coast() {
        let mut s = AltScrollGestureState::default();
        let seq = [
            wheel(false, true, -10.0, PHASE_BEGAN, PHASE_NONE),
            wheel(false, true, 0.0, PHASE_ENDED, PHASE_NONE),
            wheel(false, true, -6.0, PHASE_NONE, PHASE_BEGAN),
            wheel(true, true, -3.0, PHASE_NONE, PHASE_CHANGED),
        ];
        for sample in seq {
            assert_eq!(s.process(true, sample), WheelDecision::PassThrough);
        }
    }

    #[test]
    fn disabled_monitor_resets_active_gesture() {
        let mut s = AltScrollGestureState::default();
        assert_eq!(
            s.process(true, wheel(true, true, -10.0, PHASE_BEGAN, PHASE_NONE)),
            WheelDecision::Consume { delta: Some(10.0) }
        );
        assert_eq!(
            s.process(false, wheel(true, true, -10.0, PHASE_CHANGED, PHASE_NONE)),
            WheelDecision::PassThrough
        );
        assert_eq!(
            s.process(true, wheel(false, true, -10.0, PHASE_CHANGED, PHASE_NONE)),
            WheelDecision::PassThrough
        );
    }

    #[test]
    fn channel_coalesces_deltas_and_closes_waiter() {
        let mut ch = AltScrollChannel::default();
        assert!(ch.push_delta(15.0).is_none());
        assert!(ch.push_delta(25.0).is_none());

        let got = Arc::new(Mutex::new(Vec::new()));
        let push = |out: &Arc<Mutex<Vec<Option<f64>>>>| {
            let out = Arc::clone(out);
            Box::new(move |v| {
                if let Ok(mut g) = out.lock() {
                    g.push(v);
                }
            }) as DeltaWaiter
        };
        if let Some((w, v)) = ch.take_or_wait(push(&got)) {
            w(v);
        }
        assert!(ch.take_or_wait(push(&got)).is_none());
        if let Some((w, v)) = ch.close() {
            w(v);
        }
        assert_eq!(
            got.lock().map(|g| g.clone()).unwrap_or_default(),
            vec![Some(40.0), None]
        );
    }
}
