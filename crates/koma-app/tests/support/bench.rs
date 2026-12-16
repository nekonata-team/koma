// Each benchmark target uses a subset of this shared driver.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "Benchmark driver panics directly on setup and assertion failures"
)]
#![allow(
    dead_code,
    reason = "Shared across multiple benchmark binaries that each use a subset of helpers"
)]

use std::path::Path;
use std::time::{Duration, Instant};

use koma_core::model::{KomaContent, WorkspaceState};
use koma_ipc::protocol::{IpcCommand, IpcPayload, KomaTarget, WebCommand};
use makepad_app_host::hub::HubEvent;
use makepad_studio_protocol::{AppToStudio, StudioToApp};

use crate::support::TestApp;

pub(super) struct Samples {
    pub(super) frames: u64,
    pub(super) entries: Vec<(u64, u64)>,
}

impl TestApp {
    pub(super) fn wait_for_host_reply(
        &self,
        expected: &str,
        matches: impl Fn(&AppToStudio) -> bool,
    ) {
        self.receive_host_reply(expected, |msg| matches(&msg).then_some(()));
    }

    fn receive_host_reply<T>(&self, expected: &str, parse: impl Fn(AppToStudio) -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "timed out waiting for {expected}");
            match self.hub.rx.recv_timeout(remaining) {
                Ok(HubEvent::FromApp { msgs, .. }) => {
                    if let Some(value) = msgs.into_iter().find_map(&parse) {
                        return value;
                    }
                }
                Ok(HubEvent::Disconnected { .. }) => panic!("app disconnected before {expected}"),
                Ok(_) => {}
                Err(err) => panic!("waiting for {expected}: {err}"),
            }
        }
    }

    pub(super) fn flush_setup_ticks(&self) {
        // This reply follows the setup ticks already sent on this connection.
        self.send_batch(vec![StudioToApp::A11yRead {
            req: 1,
            window: 0,
            present: false,
        }]);
        self.wait_for_host_reply("setup barrier", |msg| {
            matches!(msg, AppToStudio::A11yReadDone { req: 1, .. })
        });
    }

    pub(super) fn start_measurement(&self, metric: &str) {
        self.send_batch(vec![StudioToApp::Custom(format!(
            "koma-bench:start:{metric}"
        ))]);
        self.flush_setup_ticks();
    }

    pub(super) fn finish_measurement(&self) -> Samples {
        self.send_batch(vec![StudioToApp::Custom("koma-bench:finish".into())]);
        let result = self.receive_host_reply("benchmark results", |msg| match msg {
            AppToStudio::Custom(text) if text.starts_with("koma-bench:result\n") => Some(text),
            _ => None,
        });
        let mut lines = result.lines().skip(1);
        let frames = lines.next().unwrap().parse().unwrap();
        let entries = lines
            .map(|line| {
                let (elapsed, units) = line.split_once(',').unwrap();
                (elapsed.parse().unwrap(), units.parse().unwrap())
            })
            .collect();
        Samples { frames, entries }
    }

    pub(super) fn wait_for_pages(&self, ids: &[String], expected_title: &str) {
        self.wait_until(Duration::from_secs(15), "CEF fixture did not load", || {
            ids.iter().all(|id| {
                matches!(
                    self.ipc(IpcCommand::Web(WebCommand::Url(KomaTarget {
                        koma_id: Some(id.clone()),
                    }))),
                    Ok(IpcPayload::WebUrl { title, .. }) if title == expected_title
                )
            })
        });
    }
}

pub(super) fn workspace_with_terminals(count: usize) -> WorkspaceState {
    let mut state = WorkspaceState::new();
    for _ in 0..count {
        state.insert_koma_after_focused("Terminal".into(), KomaContent::terminal(None, None));
    }
    state
}

pub(super) fn write_page(tmp: &Path) -> String {
    let page = tmp.join("benchmark.html");
    std::fs::write(
        &page,
        "<!doctype html><script>addEventListener('load', () => { document.title = 'Koma benchmark'; });</script>",
    )
    .unwrap();
    format!("file://{}", page.display().to_string().replace(' ', "%20"))
}

pub(super) fn percentiles_us(samples: impl IntoIterator<Item = u64>) -> (f64, f64) {
    let (p50, p95, _, _) = percentiles_tail_us(samples);
    (p50, p95)
}

pub(super) fn percentiles_tail_us(samples: impl IntoIterator<Item = u64>) -> (f64, f64, f64, f64) {
    let mut samples: Vec<_> = samples.into_iter().collect();
    samples.sort_unstable();
    let n = samples.len();
    assert!(n > 0, "expected at least one benchmark sample");
    let at = |num: usize, den: usize| samples[(n * num).div_ceil(den) - 1] as f64 / 1000.0;
    (
        at(1, 2),
        at(95, 100),
        at(99, 100),
        samples[n - 1] as f64 / 1000.0,
    )
}
