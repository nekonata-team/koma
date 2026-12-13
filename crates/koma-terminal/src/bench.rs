use std::cell::Cell;
use std::time::Duration;

thread_local! {
    static SIGNAL: Cell<Option<(Duration, usize)>> = const { Cell::new(None) };
    static DRAW_COUNT: Cell<Option<u64>> = const { Cell::new(None) };
}

pub fn begin_signal() {
    SIGNAL.set(Some((Duration::ZERO, 0)));
}

pub fn finish_signal() -> (Duration, usize) {
    SIGNAL.take().unwrap_or_default()
}

pub fn begin_draw() {
    DRAW_COUNT.set(Some(0));
}

pub fn finish_draw() -> u64 {
    DRAW_COUNT.take().unwrap_or(0)
}

pub(crate) fn record_draw() {
    if let Some(count) = DRAW_COUNT.get() {
        DRAW_COUNT.set(Some(count + 1));
    }
}

pub(crate) fn collecting() -> bool {
    SIGNAL.get().is_some()
}

pub(crate) fn record(elapsed: Duration, bytes: usize) {
    if let Some((total_time, total_bytes)) = SIGNAL.get() {
        SIGNAL.set(Some((total_time + elapsed, total_bytes + bytes)));
    }
}
