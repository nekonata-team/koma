//! Compares the Web runtime with one and several pages while one page updates.
#![cfg(unix)]

use std::time::{Duration, Instant};

use koma_ipc::protocol::{
    IpcCommand, IpcPayload, KomaCommand, WebCommand, WebEvalArgs, WebNavigateArgs, WebNewArgs,
};
use makepad_app_host::hub::send_to_app;
use makepad_studio_protocol::{RemoteScroll, StudioToApp};

#[path = "support/bench.rs"]
mod bench;
mod support;

use bench::{percentiles_tail_us, percentiles_us};
use support::{write_test_ghostty_config, TestApp, POLL_INTERVAL};

const UPDATES: u64 = 24;
const INTERVAL_MS: u64 = 40;
const SCROLL_STEPS: usize = 60;
const SCROLL_INTERVAL: Duration = Duration::from_millis(8);
const FAST_POLL: Duration = Duration::from_millis(4);
const RESIZE_WIDTHS: [f64; 5] = [700.0, 900.0, 1150.0, 800.0, 620.0];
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
    measure_scroll_stream();
    measure_koma_resize();
}

fn measure_scroll_stream() {
    let app = TestApp::spawn_configured("web-bench-scroll", |tmp, _| {
        write_test_ghostty_config(tmp);
    });
    let page = app.tmp.join("scroll.html");
    std::fs::write(
        &page,
        format!(
            r##"<!doctype html><title>{PAGE_TITLE}</title>
<style>
  html, body {{ margin: 0; height: 12000px;
    background: repeating-linear-gradient(180deg, #1b2028 0 60px, #2b3442 60px 120px); }}
</style>"##
        ),
    )
    .unwrap();
    let url = format!("file://{}", page.display().to_string().replace(' ', "%20"));
    let id = open_web_koma(&app, &url, Some(900.0));
    app.wait_for_pages(std::slice::from_ref(&id), PAGE_TITLE);
    focus(&app, &id);
    run_for(&app, Duration::from_millis(300));

    app.start_measurement("web-frame");
    for step in 0..SCROLL_STEPS {
        app.send_batch(vec![
            StudioToApp::Scroll(RemoteScroll {
                time: step as f64 * 0.008,
                sy: 120.0,
                x: 400.0,
                y: 300.0,
                ..Default::default()
            }),
            StudioToApp::Tick,
        ]);
        std::thread::sleep(SCROLL_INTERVAL);
    }
    pump_fast(&app, Duration::from_millis(200));
    let samples = app.finish_measurement();
    let scroll_y: f64 = eval(&app, &id, "window.scrollY").parse().unwrap();
    assert!(scroll_y > 0.0, "expected page to scroll");
    assert!(
        !samples.entries.is_empty(),
        "expected frame gap samples during scroll"
    );
    let (p50, p95, p99, max) = percentiles_tail_us(samples.entries.iter().map(|&(ns, _)| ns));
    println!(
        "web-scroll steps={SCROLL_STEPS} frames={} scroll_y={scroll_y:.0} gap_p50_ms={:.2} gap_p95_ms={:.2} gap_p99_ms={:.2} gap_max_ms={:.2}",
        samples.entries.len(),
        p50 / 1000.0,
        p95 / 1000.0,
        p99 / 1000.0,
        max / 1000.0,
    );
}

fn measure_koma_resize() {
    let app = TestApp::spawn_configured("web-bench-resize", |tmp, _| {
        write_test_ghostty_config(tmp);
    });
    let page = app.tmp.join("resize.html");
    std::fs::write(
        &page,
        format!(
            r##"<!doctype html><title>{PAGE_TITLE}</title>
<style>
  html, body {{ margin: 0; height: 100%;
    background: linear-gradient(90deg, #1f2937, #3b82f6); }}
</style>"##
        ),
    )
    .unwrap();
    let url = format!("file://{}", page.display().to_string().replace(' ', "%20"));
    let id = open_web_koma(&app, &url, Some(600.0));
    app.wait_for_pages(std::slice::from_ref(&id), PAGE_TITLE);
    focus(&app, &id);
    run_for(&app, Duration::from_millis(300));

    app.start_measurement("web-resize");
    let mut prev_inner_w: i64 = eval(&app, &id, "window.innerWidth").parse().unwrap();
    for &width in &RESIZE_WIDTHS {
        app.ipc(IpcCommand::Koma(KomaCommand::Resize {
            koma_id: id.clone(),
            width,
        }))
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.tick();
            let current_w: i64 = eval(&app, &id, "window.innerWidth").parse().unwrap();
            if current_w != prev_inner_w {
                prev_inner_w = current_w;
                break;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for resize to {width}"
            );
            std::thread::sleep(FAST_POLL);
        }
        pump_fast(&app, Duration::from_millis(120));
    }
    let samples = app.finish_measurement();
    assert_eq!(
        samples.entries.len(),
        RESIZE_WIDTHS.len(),
        "expected a resize follow-up sample for every resize step"
    );
    let (p50, p95, _, max) = percentiles_tail_us(samples.entries.iter().map(|&(ns, _)| ns));
    println!(
        "web-resize steps={} p50_ms={:.2} p95_ms={:.2} max_ms={:.2}",
        samples.entries.len(),
        p50 / 1000.0,
        p95 / 1000.0,
        max / 1000.0,
    );
}

fn open_web_koma(app: &TestApp, url: &str, width: Option<f64>) -> String {
    let IpcPayload::WebKoma(page) = app
        .ipc(IpcCommand::Web(WebCommand::New(WebNewArgs {
            url: url.into(),
            width,
            ..Default::default()
        })))
        .unwrap()
    else {
        panic!("expected Web Koma ID");
    };
    page.koma_id
}

fn pump_fast(app: &TestApp, interval: Duration) {
    let started = Instant::now();
    while started.elapsed() < interval {
        app.tick();
        std::thread::sleep(FAST_POLL);
    }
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
