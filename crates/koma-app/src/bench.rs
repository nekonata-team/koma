use std::cell::RefCell;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use makepad_widgets::{
    makepad_platform::{frame_trace::drawn_frames, studio::AppToStudio},
    Cx, Event,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Metric {
    TerminalSignal,
    WebPump,
    StateSave,
}

struct Capture {
    metric: Metric,
    first_draw: u64,
    samples: Vec<(Duration, u64)>,
}

thread_local! {
    static CAPTURE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

pub(crate) fn active(metric: Metric) -> bool {
    CAPTURE.with_borrow(|capture| {
        capture
            .as_ref()
            .is_some_and(|capture| capture.metric == metric)
    })
}

pub(crate) fn measure(metric: Metric) -> Option<Instant> {
    active(metric).then(Instant::now)
}

pub(crate) fn record(elapsed: Duration, units: u64) {
    CAPTURE.with_borrow_mut(|capture| {
        if let Some(capture) = capture {
            capture.samples.push((elapsed, units));
        }
    });
}

pub(crate) fn handle(event: &Event) -> bool {
    let Event::Custom(message) = event else {
        return false;
    };
    let metric = match message.as_str() {
        "koma-bench:start:terminal" => Metric::TerminalSignal,
        "koma-bench:start:web" => Metric::WebPump,
        "koma-bench:start:save" => Metric::StateSave,
        "koma-bench:finish" => {
            let capture = CAPTURE.take();
            let mut output = format!(
                "koma-bench:result\n{}\n",
                drawn_frames() - capture.as_ref().map_or(0, |capture| capture.first_draw),
            );
            if let Some(capture) = capture {
                for (elapsed, units) in capture.samples {
                    let _ = writeln!(output, "{},{}", elapsed.as_nanos(), units);
                }
            }
            Cx::send_studio_message(AppToStudio::Custom(output));
            return true;
        }
        _ => return false,
    };
    CAPTURE.set(Some(Capture {
        metric,
        first_draw: drawn_frames(),
        samples: Vec::new(),
    }));
    true
}
