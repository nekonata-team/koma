//! Headless benchmark for scrolling across terminals with dense CJK glyphs and unique ASCII runs.
#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "Benchmark binary panics on setup failure and prints latency metrics to stdout"
)]

use std::fmt::Write as _;

use koma_ipc::protocol::{
    IpcCommand, IpcPayload, KomaPlacement, SheetCommand, TerminalCommand, TerminalNewArgs,
};
use makepad_studio_protocol::{AppToStudio, RemoteScroll, StudioToApp};

#[path = "support/bench.rs"]
mod bench;
mod support;

use bench::percentiles_us;
use support::{write_test_ghostty_config, TestApp};

const TERMINAL_COUNT: usize = 4;
const CJK_PER_TERMINAL: u32 = 700;
const ASCII_TOKENS_PER_TERMINAL: usize = 1500;
const WARMUP_DRAWS: usize = 12;
const MEASURED_DRAWS: usize = 64;
const SAMPLES_FILE: &str = "terminal-glyphs.csv";

#[test]
#[ignore = "performance benchmark (run via `just bench::terminal-glyphs`)"]
fn terminal_glyph_scroll_perf() {
    let app = start_sheet_with_dense_glyph_terminals();
    replay_full_strip_scroll(&app);
    print_summary(&app);
}

fn start_sheet_with_dense_glyph_terminals() -> TestApp {
    let app = TestApp::spawn_configured("terminal-glyphs-perf", |tmp, cmd| {
        write_test_ghostty_config(tmp);
        std::fs::write(tmp.join("config.toml"), "[terminal]\nshell = \"/bin/sh\"\n").unwrap();
        cmd.env("KOMA_PERF_SHEET_DRAW", tmp.join(SAMPLES_FILE));
    });
    let IpcPayload::SheetList { sheets } = app.ipc(IpcCommand::Sheet(SheetCommand::List)).unwrap()
    else {
        panic!("expected Sheet list");
    };
    let sheet = sheets.iter().find(|sheet| sheet.is_active).unwrap();

    for idx in 0..TERMINAL_COUNT {
        let fixture = app.tmp.join(format!("fixture-{idx}.txt"));
        std::fs::write(&fixture, build_fixture(idx)).unwrap();
        let IpcPayload::KomaId { koma_id } = app
            .ipc(IpcCommand::Terminal(TerminalCommand::New(
                TerminalNewArgs {
                    run: Some(format!("cat '{}' && echo GLYPH-READY", fixture.display())),
                    placement: Some(KomaPlacement::EndOf(sheet.id.clone())),
                    width: Some(900.0),
                    ..Default::default()
                },
            )))
            .unwrap()
        else {
            panic!("expected terminal Koma ID");
        };
        app.wait_for_text(Some(&koma_id), "\nGLYPH-READY");
    }
    app
}

fn build_fixture(terminal_idx: usize) -> String {
    let mut out = String::new();
    // Emit enough unique ASCII tokens into scrollback/viewport to exceed the 4096 run_cache cap.
    let token_base = terminal_idx * ASCII_TOKENS_PER_TERMINAL;
    for i in 0..ASCII_TOKENS_PER_TERMINAL {
        let _ = write!(out, "tok{:05x} ", token_base + i);
        if i % 10 == 9 {
            out.push('\n');
        }
    }
    out.push('\n');

    // Fill the visible viewport with distinct CJK kanji (normal + bold) so each terminal brings
    // a large set of outline curves into the shared SlugStore.
    let base = 0x4E00 + terminal_idx as u32 * CJK_PER_TERMINAL;
    for row in 0..24u32 {
        if row % 2 == 1 {
            out.push_str("\x1b[1m");
        }
        let start = row * 28;
        let end = ((row + 1) * 28).min(CJK_PER_TERMINAL);
        for offset in start..end {
            if let Some(ch) = char::from_u32(base + offset) {
                out.push(ch);
            }
        }
        if row % 2 == 1 {
            out.push_str("\x1b[0m");
        }
        let _ = writeln!(
            out,
            " t{terminal_idx}r{row:02} fn_{terminal_idx}_{row:02}()"
        );
    }
    out
}

fn replay_full_strip_scroll(app: &TestApp) {
    app.flush_setup_ticks();

    // Sweep back and forth across all 4 terminals so off-screen terminals repeatedly enter view.
    for step in 0..(WARMUP_DRAWS + MEASURED_DRAWS) {
        let sx = if (step / 12) % 2 == 0 { 160.0 } else { -160.0 };
        app.send_batch(vec![
            StudioToApp::Scroll(RemoteScroll {
                time: step as f64 * 0.016,
                sx,
                x: 320.0,
                y: 300.0,
                ..Default::default()
            }),
            StudioToApp::Tick,
        ]);
        app.wait_for_host_reply("TickDone after scroll", |msg| {
            matches!(msg, AppToStudio::TickDone)
        });
    }
}

fn print_summary(app: &TestApp) {
    let samples = std::fs::read_to_string(app.tmp.join(SAMPLES_FILE))
        .expect("expected draw samples after replaying the scroll");
    let mut times = Vec::new();
    let mut first_epoch = None;
    let mut last_epoch = 0;
    let mut first_blank = None;
    let mut last_blank = 0;
    for line in samples.lines().skip(1) {
        let mut columns = line.split(',').map(|value| value.parse::<u64>().unwrap());
        times.push(columns.next().unwrap());
        let _visible = columns.next().unwrap();
        let _drawn = columns.next().unwrap();
        let epoch = columns.next().unwrap();
        let blank = columns.next().unwrap();
        first_epoch.get_or_insert(epoch);
        last_epoch = epoch;
        first_blank.get_or_insert(blank);
        last_blank = blank;
    }
    let n = times.len();
    assert_eq!(
        n, MEASURED_DRAWS,
        "expected a sample for every measured draw"
    );
    let (p50, p95) = percentiles_us(times);
    let epoch_delta = last_epoch.saturating_sub(first_epoch.unwrap_or(0));
    let blank_delta = last_blank.saturating_sub(first_blank.unwrap_or(0));
    println!(
        "terminal-glyphs terminals={TERMINAL_COUNT} samples={n} p50_us={p50:.1} p95_us={p95:.1} epoch_delta={epoch_delta} blank_frames_delta={blank_delta}",
    );
}
