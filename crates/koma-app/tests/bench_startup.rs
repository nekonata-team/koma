//! Measures startup with an empty profile and a saved mixed workspace.
#![cfg(unix)]

use koma_core::model::KomaContent;
use koma_ipc::protocol::{IpcCommand, IpcPayload, SheetCommand};
use makepad_studio_protocol::AppToStudio;

#[path = "support/bench.rs"]
mod bench;
mod support;

use bench::{percentiles_us, workspace_with_terminals, write_page};
use support::{write_test_ghostty_config, TestApp};

const RUNS: usize = 5;

#[test]
#[ignore = "run via `just bench::startup`"]
fn startup() {
    for restored in [false, true] {
        let mut draws = Vec::new();
        let mut web_ready = Vec::new();
        for _ in 0..RUNS {
            let (first_draw, pages_loaded) = launch_workspace(restored);
            draws.push(first_draw);
            web_ready.extend(pages_loaded);
        }
        let (p50, p95) = percentiles_us(draws);
        print!(
            "startup restored={restored} runs={RUNS} first_draw_p50_ms={:.2} first_draw_p95_ms={:.2}",
            p50 / 1000.0,
            p95 / 1000.0,
        );
        if restored {
            let (p50, p95) = percentiles_us(web_ready);
            print!(
                " web_ready_p50_ms={:.2} web_ready_p95_ms={:.2}",
                p50 / 1000.0,
                p95 / 1000.0,
            );
        }
        println!();
    }
}

fn launch_workspace(restored: bool) -> (u64, Option<u64>) {
    let mut web_ids = Vec::new();
    let (app, launched_at) = TestApp::launch("startup-bench", |tmp, _| {
        write_test_ghostty_config(tmp);
        std::fs::write(tmp.join("config.toml"), "[terminal]\nshell = \"/bin/sh\"\n").unwrap();
        if restored {
            let mut state = workspace_with_terminals(4);
            let url = write_page(tmp);
            web_ids = (0..2)
                .map(|_| {
                    state
                        .insert_koma_after_focused("Web".into(), KomaContent::web(&url))
                        .id
                        .to_string()
                })
                .collect();
            koma_app::data::persistence::save(&tmp.join("profiles/default"), &state).unwrap();
        }
    });
    app.wait_for_host_reply("initial TickDone", |msg| {
        matches!(msg, AppToStudio::TickDone)
    });
    let first_draw = launched_at.elapsed().as_nanos() as u64;
    assert!(
        app.finish_measurement().frames > 0,
        "initial tick did not draw"
    );

    app.wait_ready();
    let IpcPayload::SheetList { sheets } = app.ipc(IpcCommand::Sheet(SheetCommand::List)).unwrap()
    else {
        panic!("expected Sheet list");
    };
    assert_eq!(sheets[0].koma_count, if restored { 6 } else { 0 });
    let pages_loaded = restored.then(|| {
        app.wait_for_pages(&web_ids, "Koma benchmark");
        launched_at.elapsed().as_nanos() as u64
    });
    (first_draw, pages_loaded)
}
