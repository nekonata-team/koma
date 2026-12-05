//! Measures synchronous workspace saves during mode toggles.
#![cfg(unix)]

use koma_ipc::protocol::{IpcCommand, IpcPayload, SheetCommand};
use makepad_studio_protocol::{KeyCode, KeyEvent, KeyModifiers, StudioToApp};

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
        koma_app::data::persistence::save(&tmp.join("profiles/default"), &state).unwrap();
    });
    measure_toggles(&app, "overview", |app, _| {
        assert_eq!(
            app.ipc(IpcCommand::Sheet(SheetCommand::OverviewToggle))
                .unwrap(),
            IpcPayload::Ack
        );
        app.tick();
    });
    measure_toggles(&app, "koma-mode", |app, index| {
        let key = KeyEvent {
            key_code: KeyCode::Comma,
            modifiers: KeyModifiers {
                control: true,
                ..Default::default()
            },
            time: f64::from(index + 1),
            ..Default::default()
        };
        app.send_batch(vec![StudioToApp::KeyDown(key), StudioToApp::KeyUp(key)]);
        app.tick();
    });
}

fn measure_toggles(app: &TestApp, mode: &str, toggle: impl Fn(&TestApp, u32)) {
    const WARMUP: u32 = 4;
    const TOGGLES: u32 = 64;
    for index in 0..WARMUP {
        toggle(app, index);
    }
    app.start_measurement("save");
    for index in WARMUP..WARMUP + TOGGLES {
        toggle(app, index);
    }
    let samples = app.finish_measurement();
    let saves: u64 = samples.entries.iter().map(|&(_, saved)| saved).sum();
    assert_eq!(saves as usize, samples.entries.len(), "a save failed");

    print!("state-save mode={mode} toggles={TOGGLES} saves={saves}");
    if saves > 0 {
        let (p50, p95) = percentiles_us(samples.entries.into_iter().map(|(ns, _)| ns));
        print!(" p50_us={p50:.1} p95_us={p95:.1}");
    }
    println!();
}
