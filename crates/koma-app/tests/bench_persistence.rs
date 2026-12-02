//! Measures synchronous workspace saves during Overview mode toggles.
#![cfg(unix)]

use koma_ipc::protocol::{IpcCommand, IpcPayload, SheetCommand};

#[path = "support/bench.rs"]
mod bench;
mod support;

use bench::{percentiles_us, workspace_with_terminals};
use support::{write_test_ghostty_config, TestApp};

#[test]
#[ignore = "run via `just bench::state-save`"]
fn state_save() {
    let app = TestApp::spawn_configured("state-bench", |tmp, _| {
        write_test_ghostty_config(tmp);
        std::fs::write(tmp.join("config.toml"), "[terminal]\nshell = \"/bin/sh\"\n").unwrap();
        let state = workspace_with_terminals(8);
        koma_app::persistence::save(&tmp.join("profiles/default"), &state).unwrap();
    });
    toggle_overview(&app, 4);

    app.start_measurement("save");
    toggle_overview(&app, 64);
    let samples = app.finish_measurement();
    let saves: u64 = samples.entries.iter().map(|&(_, saved)| saved).sum();
    assert_eq!(saves as usize, samples.entries.len(), "a save failed");

    print_save_summary(saves, samples.entries);
}

fn toggle_overview(app: &TestApp, times: usize) {
    for _ in 0..times {
        assert_eq!(
            app.ipc(IpcCommand::Sheet(SheetCommand::OverviewToggle))
                .unwrap(),
            IpcPayload::Ack
        );
        app.tick();
    }
}

fn print_save_summary(saves: u64, samples: Vec<(u64, u64)>) {
    print!("state-save toggles=64 saves={saves}");
    if saves > 0 {
        let (p50, p95) = percentiles_us(samples.into_iter().map(|(ns, _)| ns));
        print!(" p50_us={p50:.1} p95_us={p95:.1}");
    }
    println!();
}
