use std::cell::Cell;
use std::time::Duration;

thread_local! {
    static SIGNAL: Cell<Option<(Duration, usize)>> = const { Cell::new(None) };
}

pub fn begin_signal() {
    SIGNAL.set(Some((Duration::ZERO, 0)));
}

pub fn finish_signal() -> (Duration, usize) {
    SIGNAL.take().unwrap_or_default()
}

pub(crate) fn collecting() -> bool {
    SIGNAL.get().is_some()
}

pub(crate) fn record(elapsed: Duration, bytes: usize) {
    if let Some((total_time, total_bytes)) = SIGNAL.get() {
        SIGNAL.set(Some((total_time + elapsed, total_bytes + bytes)));
    }
}
