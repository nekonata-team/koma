//! Compares the Web runtime with one and several pages while one page updates.
#![cfg(unix)]

use std::time::{Duration, Instant};

use koma_ipc::protocol::{
    IpcCommand, IpcPayload, KomaCommand, WebCommand, WebEvalArgs, WebNavigateArgs, WebNewArgs,
};
use makepad_app_host::hub::send_to_app;
use makepad_studio_protocol::StudioToApp;

#[path = "support/bench.rs"]
mod bench;
mod support;

use bench::percentiles_us;
use support::{write_test_ghostty_config, TestApp, POLL_INTERVAL};

const UPDATES: u64 = 24;
const INTERVAL_MS: u64 = 40;
const PAGE_TITLE: &str = "Koma benchmark";
const DONE_TITLE: &str = "Koma benchmark done";

#[test]
#[ignore = "run via `just bench::web-update`"]
fn web_update() {
    for pages in [1, 8] {
        let (app, ids, url) = prepare_pages(pages, None);
        app.wait_for_pages(&ids, PAGE_TITLE);
        run_for(&app, Duration::from_millis(250));

        app.start_measurement("web");
        run_for(&app, Duration::from_millis(UPDATES * INTERVAL_MS));
        print_web_summary(&app, pages, 0);

        app.start_measurement("web");
        app.ipc(IpcCommand::Web(WebCommand::Navigate(WebNavigateArgs {
            koma_id: Some(ids[0].clone()),
            url: format!("{url}#animate"),
            wait: false,
        })))
        .unwrap();
        app.wait_for_pages(&ids[..1], DONE_TITLE);
        print_web_summary(&app, pages, UPDATES);
    }
    measure_offscreen_animation();
}

fn measure_offscreen_animation() {
    let (app, ids, _) = prepare_pages(2, Some(1280.0));
    app.wait_for_pages(&ids, PAGE_TITLE);
    let animated = &ids[1];
    focus(&app, animated);
    run_for(&app, Duration::from_millis(500));
    eval(
        &app,
        animated,
        r#"(() => {
            window.benchFrames = 0;
            const redraw = () => {
                document.documentElement.style.background = ++window.benchFrames % 2 ? '#222' : '#fff';
                requestAnimationFrame(redraw);
            };
            requestAnimationFrame(redraw);
            return true;
        })()"#,
    );

    for (phase, target) in [
        ("visible", animated),
        ("offscreen", &ids[0]),
        ("revealed", animated),
    ] {
        let reveal_started = Instant::now();
        focus(&app, target);
        if phase == "revealed" {
            let before = animation_frames(&app, animated);
            app.wait_until(Duration::from_secs(5), "animation did not resume", || {
                animation_frames(&app, animated) > before
            });
            println!(
                "web-offscreen resume_ms={:.1}",
                reveal_started.elapsed().as_secs_f64() * 1000.0
            );
        }
        run_for(&app, Duration::from_millis(500));
        let before = animation_frames(&app, animated);
        app.start_measurement("web");
        println!("web-offscreen phase={phase} begin");
        run_for(&app, Duration::from_secs(3));
        let samples = app.finish_measurement();
        let animation_frames = animation_frames(&app, animated) - before;
        println!(
            "web-offscreen phase={phase} animation_frames={animation_frames} app_frames={}",
            samples.frames,
        );
        if phase == "offscreen" {
            assert_eq!(animation_frames, 0, "offscreen animation kept running");
        } else {
            assert!(animation_frames > 0 && samples.frames > 0);
        }
    }
}

fn animation_frames(app: &TestApp, id: &str) -> u64 {
    eval(app, id, "window.benchFrames").parse().unwrap()
}

fn eval(app: &TestApp, id: &str, script: &str) -> String {
    let command = IpcCommand::Web(WebCommand::Eval(WebEvalArgs {
        koma_id: Some(id.into()),
        script: script.into(),
    }));
    std::thread::scope(|scope| {
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let sender = app.sender.clone();
        scope.spawn(move || {
            while stopped.recv_timeout(POLL_INTERVAL)
                == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            {
                send_to_app(&sender, vec![StudioToApp::Tick]);
            }
        });
        let reply = app.ipc(command);
        drop(stop);
        let IpcPayload::WebEval { value, .. } = reply.unwrap() else {
            panic!("expected Web Eval result");
        };
        value
    })
}

fn focus(app: &TestApp, id: &str) {
    app.ipc(IpcCommand::Koma(KomaCommand::Focus { koma_id: id.into() }))
        .unwrap();
}

fn run_for(app: &TestApp, interval: Duration) {
    let started = Instant::now();
    app.wait_until(interval + Duration::from_secs(5), "tick interval", || {
        started.elapsed() >= interval
    });
}

fn prepare_pages(pages: usize, width: Option<f64>) -> (TestApp, Vec<String>, String) {
    let app = TestApp::spawn_configured("web-bench", |tmp, _| {
        write_test_ghostty_config(tmp);
    });
    let page = app.tmp.join("updates.html");
    std::fs::write(
        &page,
        format!(
            r##"<!doctype html><title>{PAGE_TITLE}</title>
<script>
  function animate() {{
    if (location.hash !== "#animate") return;
    let updates = 0;
    const timer = setInterval(() => {{
      document.documentElement.style.background = ++updates % 2 ? "#222" : "#fff";
      if (updates === {UPDATES}) {{
        clearInterval(timer);
        document.title = "{DONE_TITLE}";
      }}
    }}, {INTERVAL_MS});
  }}
  addEventListener("hashchange", animate);
  animate();
</script>"##,
        ),
    )
    .unwrap();
    let url = format!("file://{}", page.display().to_string().replace(' ', "%20"));
    let ids: Vec<_> = (0..pages)
        .map(|_| {
            let IpcPayload::WebKoma(page) = app
                .ipc(IpcCommand::Web(WebCommand::New(WebNewArgs {
                    url: url.clone(),
                    width,
                    ..Default::default()
                })))
                .unwrap()
            else {
                panic!("expected Web Koma ID");
            };
            page.koma_id
        })
        .collect();
    focus(&app, &ids[0]);
    (app, ids, url)
}

fn print_web_summary(app: &TestApp, pages: usize, updates: u64) {
    let samples = app.finish_measurement();
    let changes: u64 = samples.entries.iter().map(|&(_, changed)| changed).sum();
    let (p50, p95) = percentiles_us(samples.entries.iter().map(|&(ns, _)| ns));
    print!(
        "web-update pages={pages} updates={updates} pumps={} changes={changes} frames={} p50_us={p50:.1} p95_us={p95:.1}",
        samples.entries.len(),
        samples.frames,
    );
    if updates > 0 {
        assert!(
            changes > 0 && samples.frames > 0,
            "expected Web-driven redraws"
        );
        print!(
            " frames_per_update={:.2}",
            samples.frames as f64 / updates as f64
        );
    }
    println!();
}
