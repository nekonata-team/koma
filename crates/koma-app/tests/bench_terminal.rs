//! Measures PTY output handling under simultaneous terminal output.
#![cfg(unix)]

use std::time::Instant;

use koma_ipc::protocol::{IpcCommand, IpcPayload, TerminalCommand, TerminalNewArgs};

#[path = "support/bench.rs"]
mod bench;
mod support;

use bench::percentiles_us;
use support::{write_test_ghostty_config, TestApp};

#[test]
#[ignore = "run via `just bench::terminal-output`"]
fn terminal_output() {
    for terminals in [1, 8] {
        let (app, ids) = prepare_terminals(terminals);
        app.start_measurement("terminal");
        let started = Instant::now();
        std::fs::write(app.tmp.join("emit"), "").unwrap();
        for id in ids {
            app.wait_for_text(Some(&id), "\nPTY-DONE");
        }
        let completion_ms = started.elapsed().as_secs_f64() * 1000.0;
        let samples = app.finish_measurement();
        let bytes: u64 = samples.entries.iter().map(|&(_, bytes)| bytes).sum();
        assert!(bytes > 0, "expected PTY output processed on Signal");
        let (p50, p95) = percentiles_us(samples.entries.iter().map(|&(ns, _)| ns));
        println!(
            "terminal-output terminals={terminals} signals={} signal_bytes={bytes} p50_us={p50:.1} p95_us={p95:.1} completion_ms={completion_ms:.1}",
            samples.entries.len()
        );
    }
}

fn prepare_terminals(terminals: usize) -> (TestApp, Vec<String>) {
    let app = TestApp::spawn_configured("terminal-bench", |tmp, _| {
        write_test_ghostty_config(tmp);
        std::fs::write(tmp.join("config.toml"), "[terminal]\nshell = \"/bin/sh\"\n").unwrap();
    });
    let mut ids = Vec::new();
    for _ in 0..terminals {
        let IpcPayload::KomaId { koma_id } = app
            .ipc(IpcCommand::Terminal(TerminalCommand::New(TerminalNewArgs {
                cwd: Some(app.tmp.display().to_string()),
                run: Some(concat!(
                        "printf '%s-%s\\n' PTY READY; while [ ! -f emit ]; do sleep 0.01; done; ",
                    "awk 'BEGIN { for (i = 0; i < 8192; ++i) ",
                    "print \"abcdefghijklmnopqrstuvwxyz ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789\" }'; ",
                        "printf '%s-%s\\n' PTY DONE"
                ).into()),
                ..Default::default()
            })))
            .unwrap()
        else {
            panic!("expected terminal Koma ID");
        };
        app.wait_for_text(Some(&koma_id), "\nPTY-READY");
        ids.push(koma_id);
    }
    (app, ids)
}
