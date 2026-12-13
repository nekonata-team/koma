//! Measures `Event::Draw` time and `draw_terminal` call count when one visible
//! terminal updates continuously alongside idle sibling terminals.
#![cfg(unix)]

use koma_ipc::protocol::{
    IpcCommand, IpcPayload, KomaPlacement, KomaTextArgs, SheetCommand, TerminalCommand,
    TerminalNewArgs,
};
use makepad_studio_protocol::{AppToStudio, StudioToApp};

#[path = "support/bench.rs"]
mod bench;
mod support;

use bench::percentiles_us;
use support::{write_test_ghostty_config, TestApp};

const WARMUP_UPDATES: usize = 8;
const MEASURED_UPDATES: usize = 64;

#[test]
#[ignore = "performance benchmark (run via `just bench::terminal-draw`)"]
fn terminal_single_update_draw() {
    for terminals in [1, 4] {
        let (app, active_id) = prepare_visible_terminals(terminals);
        app.flush_setup_ticks();

        for step in 0..WARMUP_UPDATES {
            drive_single_update(&app, &active_id, step);
        }

        app.start_measurement("terminal-draw");
        for step in 0..MEASURED_UPDATES {
            drive_single_update(&app, &active_id, WARMUP_UPDATES + step);
        }
        let samples = app.finish_measurement();
        assert!(
            samples.entries.len() >= MEASURED_UPDATES,
            "expected at least {MEASURED_UPDATES} draw samples, got {}",
            samples.entries.len()
        );
        let n = samples.entries.len();
        let drawn_sum: u64 = samples.entries.iter().map(|&(_, drawn)| drawn).sum();
        let (p50, p95) = percentiles_us(samples.entries.iter().map(|&(ns, _)| ns));
        println!(
            "terminal-draw visible={terminals} samples={n} drawn_terminals_mean={:.2} p50_us={p50:.1} p95_us={p95:.1}",
            drawn_sum as f64 / n as f64,
        );
    }
}

fn prepare_visible_terminals(terminals: usize) -> (TestApp, String) {
    let app = TestApp::spawn_configured(&format!("term-draw-{terminals}"), |tmp, _| {
        write_test_ghostty_config(tmp);
        std::fs::write(tmp.join("config.toml"), "[terminal]\nshell = \"/bin/sh\"\n").unwrap();
    });
    let IpcPayload::SheetList { sheets } = app.ipc(IpcCommand::Sheet(SheetCommand::List)).unwrap()
    else {
        panic!("expected Sheet list");
    };
    let sheet = sheets.iter().find(|sheet| sheet.is_active).unwrap();

    let mut first_id = None;
    for index in 0..terminals {
        let run = if index == 0 {
            concat!(
                "i=0; while [ \"$i\" -lt 25 ]; do ",
                "echo 'Koma terminal single-update draw benchmark fixture line'; i=$((i+1)); ",
                "done; echo DRAW-READY; ",
                "while IFS= read -r line; do echo \"tick:$line\"; done"
            )
        } else {
            concat!(
                "i=0; while [ \"$i\" -lt 25 ]; do ",
                "echo 'Koma idle sibling terminal benchmark fixture line'; i=$((i+1)); ",
                "done; echo DRAW-READY; ",
                "while :; do sleep 60; done"
            )
        };
        let IpcPayload::KomaId { koma_id } = app
            .ipc(IpcCommand::Terminal(TerminalCommand::New(
                TerminalNewArgs {
                    run: Some(run.into()),
                    placement: Some(KomaPlacement::EndOf(sheet.id.clone())),
                    width: Some(300.0),
                    ..Default::default()
                },
            )))
            .unwrap()
        else {
            panic!("expected terminal Koma ID");
        };
        app.wait_for_text(Some(&koma_id), "\nDRAW-READY");
        if first_id.is_none() {
            first_id = Some(koma_id);
        }
    }
    (app, first_id.unwrap())
}

fn drive_single_update(app: &TestApp, active_id: &str, step: usize) {
    let marker = format!("S{step:03}");
    app.ipc(IpcCommand::Terminal(TerminalCommand::Run(KomaTextArgs {
        koma_id: Some(active_id.into()),
        text: marker.clone(),
    })))
    .unwrap();
    app.wait_for_text(Some(active_id), &format!("tick:{marker}"));
    app.send_batch(vec![StudioToApp::Tick]);
    app.wait_for_host_reply("TickDone after terminal update", |msg| {
        matches!(msg, AppToStudio::TickDone)
    });
}
