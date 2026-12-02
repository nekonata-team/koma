//! Headless benchmark for horizontal Sheet scrolling.
#![cfg(unix)]

use std::time::{Duration, Instant};

use koma_ipc::protocol::{
    IpcCommand, IpcPayload, KomaPlacement, SheetCommand, TerminalCommand, TerminalNewArgs,
};
use makepad_app_host::hub::HubEvent;
use makepad_studio_protocol::{AppToStudio, RemoteScroll, StudioToApp};

mod support;

use support::{write_test_ghostty_config, TestApp};

const WARMUP_DRAWS: usize = 12;
const MEASURED_DRAWS: usize = 64;
const VISIBLE_TERMINALS: u64 = 2;
const SAMPLES_FILE: &str = "sheet-draw.csv";

#[test]
#[ignore = "performance benchmark (run via `just bench::sheet-scroll`)"]
fn sheet_scroll_perf() {
    for terminal_count in [2, 12] {
        let app = start_sheet_with_terminals(terminal_count);
        replay_horizontal_scroll(&app);
        print_draw_summary(&app, terminal_count);
    }
}

fn start_sheet_with_terminals(terminal_count: u64) -> TestApp {
    let app = TestApp::spawn_configured(&format!("sheet-perf-{terminal_count}"), |tmp, cmd| {
        write_test_ghostty_config(tmp);
        std::fs::write(tmp.join("config.toml"), "[terminal]\nshell = \"/bin/sh\"\n").unwrap();
        cmd.env("KOMA_PERF_SHEET_DRAW", tmp.join(SAMPLES_FILE));
    });
    let IpcPayload::SheetList { sheets } = app.ipc(IpcCommand::Sheet(SheetCommand::List)).unwrap()
    else {
        panic!("expected Sheet list");
    };
    let sheet = sheets.iter().find(|sheet| sheet.is_active).unwrap();
    assert_eq!(sheet.koma_count, 0);

    for _ in 0..terminal_count {
        let IpcPayload::KomaId { koma_id } = app
            .ipc(IpcCommand::Terminal(TerminalCommand::New(
                TerminalNewArgs {
                    run: Some(
                        concat!(
                            "i=0; while [ \"$i\" -lt 25 ]; do ",
                            "echo 'Koma terminal performance fixture'; i=$((i+1)); ",
                            "done; echo PERF-READY"
                        )
                        .into(),
                    ),
                    placement: Some(KomaPlacement::EndOf(sheet.id.clone())),
                    width: Some(900.0),
                    ..Default::default()
                },
            )))
            .unwrap()
        else {
            panic!("expected terminal Koma ID");
        };
        app.wait_for_text(Some(&koma_id), "\nPERF-READY");
    }
    app
}

fn replay_horizontal_scroll(app: &TestApp) {
    // This reply follows the setup ticks already sent on this connection.
    app.send_batch(vec![StudioToApp::A11yRead {
        req: 1,
        window: 0,
        present: false,
    }]);
    app.wait_for_host_reply("setup barrier", |msg| {
        matches!(msg, AppToStudio::A11yReadDone { req: 1, .. })
    });

    for step in 0..(WARMUP_DRAWS + MEASURED_DRAWS) {
        app.send_batch(vec![
            StudioToApp::Scroll(RemoteScroll {
                time: step as f64 * 0.016,
                sx: if step % 2 == 0 { 80.0 } else { -80.0 },
                x: 320.0,
                y: 300.0,
                ..Default::default()
            }),
            StudioToApp::Tick,
        ]);
        // The headless host has no swapchain. TickDone follows the CPU draw beat.
        app.wait_for_host_reply("TickDone after scroll", |msg| {
            matches!(msg, AppToStudio::TickDone)
        });
    }
}

fn print_draw_summary(app: &TestApp, terminal_count: u64) {
    let samples = std::fs::read_to_string(app.tmp.join(SAMPLES_FILE))
        .expect("expected draw samples after replaying the scroll");
    let mut times = Vec::new();
    let mut drawn_total = 0;
    for line in samples.lines().skip(1) {
        let mut columns = line.split(',').map(|value| value.parse::<u64>().unwrap());
        times.push(columns.next().unwrap());
        let visible = columns.next().unwrap();
        let drawn = columns.next().unwrap();
        assert_eq!(
            visible, VISIBLE_TERMINALS,
            "expected the same two visible Komas"
        );
        assert!((visible..=terminal_count).contains(&drawn));
        drawn_total += drawn;
    }
    times.sort_unstable();
    let n = times.len();
    assert_eq!(
        n, MEASURED_DRAWS,
        "expected a sample for every measured draw"
    );
    println!(
        "sheet-scroll terminals={terminal_count} samples={n} visible={VISIBLE_TERMINALS} drawn_mean={:.2} p50_us={:.1} p95_us={:.1}",
        drawn_total as f64 / n as f64,
        times[n.div_ceil(2) - 1] as f64 / 1000.0,
        times[(n * 95).div_ceil(100) - 1] as f64 / 1000.0,
    );
}

impl TestApp {
    fn wait_for_host_reply(&self, expected: &str, matches: impl Fn(&AppToStudio) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "timed out waiting for {expected}");
            match self.hub.rx.recv_timeout(remaining) {
                Ok(HubEvent::FromApp { msgs, .. }) if msgs.iter().any(&matches) => return,
                Ok(HubEvent::Disconnected { .. }) => panic!("app disconnected before {expected}"),
                Ok(_) => {}
                Err(err) => panic!("waiting for {expected}: {err}"),
            }
        }
    }
}
