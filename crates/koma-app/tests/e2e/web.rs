use std::time::{Duration, Instant};

use koma_ipc::protocol::WebNewArgs;
use makepad_studio_protocol::{KeyCode, KeyModifiers};

use crate::harness::{E2eApp, TestHttpServer, DEFAULT_TIMEOUT, WEB_TIMEOUT};

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn browser_profile_is_released_when_koma_is_killed() {
    // Given: Browser Host がテスト用の永続 Profile を使用している
    let mut app = E2eApp::start_configured("host-exit", |tmp, cmd| {
        cmd.env("MAKEPAD_CEF_PROFILE_DIR", tmp.join("browser"));
    });
    let ticker = app.start_ticker();
    let page = app.tmp().join("page.html");
    std::fs::write(&page, "<title>Profile test</title>").unwrap();
    app.new_web(WebNewArgs {
        url: page.display().to_string(),
        wait: true,
        ..Default::default()
    });
    drop(ticker);
    let lock = std::fs::File::open(app.tmp().join("browser/MakepadProfileLock")).unwrap();
    assert!(matches!(
        lock.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));

    // When: Browser Host に終了を通知せず Koma を強制終了する
    app.kill();

    // Then: 次の起動で同じ Profile を取得できる
    let deadline = Instant::now() + DEFAULT_TIMEOUT;
    while let Err(err) = lock.try_lock() {
        assert!(matches!(err, std::fs::TryLockError::WouldBlock), "{err}");
        assert!(
            Instant::now() < deadline,
            "Browser Host still owns the profile"
        );
        std::thread::sleep(crate::support::POLL_INTERVAL);
    }
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_popup_notifications_survive_navigation() {
    // Given: /source からポップアップを開き、/popup で Notification と postMessage を行う HTTP サーバー
    let mut navigation = 0usize;
    let server = TestHttpServer::start(move |request| {
        let body = if request.starts_with(b"GET /source ") {
            r#"<!doctype html><title>Open popup</title>
<button style="display:block;width:280px;height:200px">Open</button>
<script>
window.openerMessages = [];
window.addEventListener('message', (event) => {
  window.openerMessages.push(event.data);
});
document.querySelector('button').onclick = () => {
  window.child = window.open(window.openBlank ? '' : '/popup', '_blank', 'popup,width=500,height=600');
};
</script>"#
                .into()
        } else if request.starts_with(b"GET /popup ") {
            navigation += 1;
            format!(
                r#"<!doctype html><title>Popup {navigation}</title>
<script>
window.komaInjectionAtStart = {{
  notification: globalThis.Notification?.name ?? 'absent',
  webNavigation: !!window.__komaWebNavigation,
}};
if (window.opener) {{
  window.opener.postMessage('popup-' + {navigation}, '*');
}}
</script>"#
            )
        } else {
            String::new()
        };
        (body, navigation == 3)
    });

    let app = E2eApp::start("popup-notifications");
    let ticker = app.start_ticker();

    let source_url = server.url("/source");
    let source = app.new_web(WebNewArgs {
        url: source_url.clone(),
        focus: true,
        wait: true,
        ..Default::default()
    });
    assert_eq!(source.url.as_deref(), Some(source_url.as_str()));
    app.wait_web_title(&source.koma_id, "Open popup");

    let read = app.web_read(&source.koma_id);
    assert_eq!(read.koma_id, source.koma_id);
    assert_eq!(read.title.as_deref(), Some("Open popup"));

    let open_popup = |label: &str| -> String {
        app.click_fast(100.0, 125.0);
        let mut popup = None;
        app.wait_until(WEB_TIMEOUT, &format!("{label} did not open"), || {
            popup = app
                .koma_list(None)
                .into_iter()
                .find(|koma| koma.id != source.koma_id)
                .map(|koma| koma.id);
            popup.is_some()
        });
        popup.unwrap()
    };

    let addr = server.addr();
    let assert_notification = |id: &str, nav: usize| {
        let title = format!("Popup {nav}");
        let script = format!(
            r#"document.title === '{title}' && window.komaInjectionAtStart?.notification === 'KomaNotification' && window.komaInjectionAtStart?.webNavigation === true && globalThis.Notification?.name === 'KomaNotification' && (new Notification('{title}'), true)"#
        );
        app.wait_until(
            DEFAULT_TIMEOUT,
            &format!("{title} has no notification bridge"),
            || app.web_eval(id, &script).as_deref() == Ok("true"),
        );
        app.wait_until(
            DEFAULT_TIMEOUT,
            &format!("{title} did not postMessage opener"),
            || {
                app.web_eval(
                    &source.koma_id,
                    &format!("window.openerMessages.includes('popup-{nav}')"),
                )
                .as_deref()
                    == Ok("true")
            },
        );
        app.wait_until(
            DEFAULT_TIMEOUT,
            &format!("{title} notification was not delivered"),
            || {
                app.notifications(id)
                    .iter()
                    .any(|n| n.title == format!("{addr} — {title}"))
            },
        );
    };

    // When / Then: 初回ポップアップ・リロード後・about:blank 経由の遷移すべてで通知ブリッジと opener 連携が機能する
    let popup = open_popup("initial popup");
    assert_notification(&popup, 1);

    app.web_reload(&popup);
    assert_notification(&popup, 2);

    app.close_koma(&popup);
    app.focus_koma(&source.koma_id);
    app.web_eval(&source.koma_id, "window.openBlank = true")
        .unwrap();

    let blank = open_popup("blank popup");
    app.wait_until(
        DEFAULT_TIMEOUT,
        "popup did not open at about:blank",
        || matches!(app.web_url(&blank), Ok((url, _)) if url == "about:blank"),
    );
    app.web_eval(&source.koma_id, "window.child.location = '/popup'")
        .unwrap();
    assert_notification(&blank, 3);

    drop(ticker);
    server.join();
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_window_open_about_blank_without_popup_feature_navigates() {
    // Given: popup 指定なしの window.open('about:blank') 直後に /target へ遷移させるページ
    let mut target_served = false;
    let server = TestHttpServer::start(move |request| {
        let body = if request.starts_with(b"GET /source ") {
            r#"<!doctype html><title>Open blank</title>
<button style="display:block;width:280px;height:200px">Open</button>
<script>
document.querySelector('button').onclick = () => {
  const child = window.open('about:blank', '_blank');
  child.location.href = '/target';
};
</script>"#
        } else if request.starts_with(b"GET /target ") {
            target_served = true;
            r#"<!doctype html><title>Blank target</title><p>loaded</p>"#
        } else {
            ""
        };
        (body.into(), target_served)
    });

    let app = E2eApp::start("about-blank-window-open");
    let ticker = app.start_ticker();

    let source = app.new_web(WebNewArgs {
        url: server.url("/source"),
        focus: true,
        wait: true,
        ..Default::default()
    });
    app.wait_web_title(&source.koma_id, "Open blank");

    // When: ボタンをクリックして子ウィンドウを開く
    app.click_fast(100.0, 125.0);

    // Then: 新しい Web Koma が開き、/target ("Blank target") へ遷移する
    let mut popup_id = None;
    app.wait_until(WEB_TIMEOUT, "about:blank window did not open", || {
        popup_id = app
            .koma_list(None)
            .into_iter()
            .find(|koma| koma.id != source.koma_id)
            .map(|koma| koma.id);
        popup_id.is_some()
    });
    let popup_id = popup_id.unwrap();
    let expected_url = server.url("/target");
    app.wait_until(
        WEB_TIMEOUT,
        "about:blank child did not navigate to /target",
        || matches!(app.web_url(&popup_id), Ok((url, title)) if url == expected_url && title == "Blank target"),
    );

    drop(ticker);
    server.join();
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_zoom() {
    // Given: 同一ローカル HTML を開いた 2 つの Web Koma (a, b)
    let app = E2eApp::start_bare("web-zoom");
    let _ticker = app.start_ticker();

    let html = app.tmp().join("zoom.html");
    std::fs::write(&html, "<!doctype html><title>Zoom test</title>").unwrap();
    let url = html.display().to_string();
    let a = app
        .new_web(WebNewArgs {
            url: url.clone(),
            ..Default::default()
        })
        .koma_id;
    let b = app
        .new_web(WebNewArgs {
            url,
            ..Default::default()
        })
        .koma_id;

    let wait_number = |id: &str, expr: &str, accept: &dyn Fn(f64) -> bool| {
        let deadline = Instant::now() + WEB_TIMEOUT;
        loop {
            let outcome = app.web_eval(
                id,
                &format!("document.title === 'Zoom test' ? ({expr}) : null"),
            );
            if let Ok(value) = &outcome {
                if let Ok(number) = value.parse::<f64>() {
                    if accept(number) {
                        return number;
                    }
                }
            }
            assert!(Instant::now() < deadline, "{id} {expr}: {outcome:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };

    let width = wait_number(&a, "innerWidth", &|_| true);
    let base = wait_number(&b, "visualViewport.scale", &|_| true);

    // When / Then: ピンチ拡大・縮小は対象 Koma の visualViewport だけを変え、他 Koma や innerWidth に影響しない
    app.pinch_repeated(280.0, 300.0, 1.13, 7);
    let enlarged = wait_number(&a, "visualViewport.scale", &|s| s > 1.1);
    assert_eq!(wait_number(&a, "innerWidth", &|_| true), width);
    assert_eq!(wait_number(&b, "visualViewport.scale", &|_| true), base);
    assert!(wait_number(&a, "visualViewport.offsetLeft", &|_| true) > 20.0);
    assert!(wait_number(&a, "visualViewport.offsetTop", &|_| true) > 20.0);

    app.pinch_repeated(280.0, 300.0, 0.86, 7);
    wait_number(&a, "visualViewport.scale", &|s| s < enlarged - 0.1);

    // When / Then: Primary+= / - はページズーム（innerWidth）だけを変え、Primary+0 で両方リセットされる
    app.pinch_repeated(280.0, 300.0, 1.13, 7);
    let visual = wait_number(&a, "visualViewport.scale", &|s| s > 1.1);
    let other_width = wait_number(&b, "innerWidth", &|_| true);

    app.focus_koma(&a);
    app.press_primary(KeyCode::Equals);
    let zoomed_width = |value: f64| (value - width / 1.1).abs() <= 1.0;
    wait_number(&a, "innerWidth", &zoomed_width);
    assert_eq!(wait_number(&b, "innerWidth", &|_| true), other_width);
    assert!((wait_number(&a, "visualViewport.scale", &|_| true) - visual).abs() < 0.01);

    app.press_primary(KeyCode::Minus);
    wait_number(&a, "innerWidth", &|v| v == width);
    app.press_primary(KeyCode::Equals);
    wait_number(&a, "innerWidth", &zoomed_width);
    app.press_primary(KeyCode::Key0);
    wait_number(&a, "innerWidth", &|v| v == width);
    wait_number(&a, "visualViewport.scale", &|s| s == base);

    app.pinch_repeated(280.0, 300.0, 1.13, 7);
    wait_number(&a, "visualViewport.scale", &|s| s > 1.1);
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_key_up_does_not_retrigger_key_down() {
    // Given: keydown / keyup を記録する入力欄付きページを開いてフォーカスした Web Koma
    let app = E2eApp::start_bare("web-keyup");
    let _ticker = app.start_ticker();

    let html = app.tmp().join("keyup.html");
    std::fs::write(
        &html,
        r#"<!doctype html><title>KeyUp test</title>
<input id="t" value="abcdef" autofocus />
<div style="height: 3000px"></div>
<script>
window.__log = [];
for (const ev of ['keydown', 'keyup']) {
  window.addEventListener(ev, (e) => {
    window.__log.push(ev + ':' + e.key);
  });
}
</script>"#,
    )
    .unwrap();

    let id = app
        .new_web(WebNewArgs {
            url: html.display().to_string(),
            ..Default::default()
        })
        .koma_id;
    app.wait_web_title_via_eval(&id, "KeyUp test");
    app.focus_koma(&id);
    std::thread::sleep(Duration::from_millis(200));

    let eval = |script: &str| app.wait_web_eval(&id, script);
    let wait_log_len = |expected: usize| {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if eval("window.__log.length").parse::<usize>() == Ok(expected) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {expected} key events, got {}",
                eval("JSON.stringify(window.__log)"),
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };

    // When / Then 1: ArrowRight は KeyDown でキャレットを 1 進め、KeyUp で二重発火しない
    eval("(() => { const t = document.getElementById('t'); t.focus(); t.setSelectionRange(0, 0); window.__log = []; return 0; })()");
    app.key_down(KeyCode::ArrowRight, KeyModifiers::default());
    wait_log_len(1);
    assert_eq!(eval("document.getElementById('t').selectionStart"), "1");
    app.key_up(KeyCode::ArrowRight, KeyModifiers::default());
    wait_log_len(2);
    assert_eq!(eval("document.getElementById('t').selectionStart"), "1");
    assert_eq!(
        eval("JSON.stringify(window.__log)"),
        r#""[\"keydown:ArrowRight\",\"keyup:ArrowRight\"]""#,
    );

    // When / Then 2: ArrowDown は KeyDown で 1 回だけスクロールし、KeyUp で再スクロールしない
    eval("(() => { document.getElementById('t').blur(); window.scrollTo(0, 0); window.__log = []; return 0; })()");
    app.key_down(KeyCode::ArrowDown, KeyModifiers::default());
    wait_log_len(1);
    let y_down = {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut prev = 0.0;
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let cur: f64 = eval("window.scrollY").parse().unwrap();
            if cur > 0.0 && cur == prev {
                break cur;
            }
            prev = cur;
            assert!(Instant::now() < deadline, "ArrowDown scroll did not settle");
        }
    };
    app.key_up(KeyCode::ArrowDown, KeyModifiers::default());
    wait_log_len(2);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        eval("window.scrollY").parse::<f64>().unwrap(),
        y_down,
        "ArrowDown KeyUp must not scroll again"
    );
    assert_eq!(
        eval("JSON.stringify(window.__log)"),
        r#""[\"keydown:ArrowDown\",\"keyup:ArrowDown\"]""#,
    );

    // When / Then 3: 機能キーと修飾キーでも KeyUp が keyup として届く
    for (expected_key, key_code, modifiers) in [
        ("Escape", KeyCode::Escape, KeyModifiers::default()),
        ("Home", KeyCode::Home, KeyModifiers::default()),
        ("Delete", KeyCode::Delete, KeyModifiers::default()),
        ("F1", KeyCode::F1, KeyModifiers::default()),
        (
            "ArrowRight",
            KeyCode::ArrowRight,
            KeyModifiers {
                alt: true,
                ..Default::default()
            },
        ),
    ] {
        eval("(() => { window.__log = []; return 0; })()");
        app.key_down(key_code, modifiers);
        wait_log_len(1);
        app.key_up(key_code, modifiers);
        wait_log_len(2);
        assert_eq!(
            eval("JSON.stringify(window.__log)"),
            format!(r#""[\"keydown:{expected_key}\",\"keyup:{expected_key}\"]""#),
            "unexpected DOM events for {expected_key}",
        );
    }

    eval("(() => { window.__log = []; return 0; })()");
    let ctrl = KeyModifiers {
        control: true,
        ..Default::default()
    };
    app.key_down(KeyCode::KeyA, ctrl);
    wait_log_len(1);
    app.key_up(KeyCode::KeyA, ctrl);
    wait_log_len(2);
    assert_eq!(
        eval("window.__log[window.__log.length - 1]"),
        r#""keyup:a""#,
        "Ctrl+KeyA KeyUp must dispatch keyup",
    );
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_links_remain_clickable_after_right_click_context_menu() {
    // Given: 画面全体がリンクになった source.html と遷移先 target.html
    let app = E2eApp::start_bare("web-right-click");
    let _ticker = app.start_ticker();

    let target = app.tmp().join("target.html");
    std::fs::write(
        &target,
        r##"<!doctype html><title>Target page</title>
<style>html,body{margin:0;width:100%;height:100%}#tbtn{display:block;width:100%;height:100%;font-size:24px}</style>
<a id="tbtn" href="#ok">Target Link</a>
<script>
window.__log = [];
for (const ev of ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click']) {
  document.getElementById('tbtn').addEventListener(ev, (e) => {
    window.__log.push(ev + ':b=' + e.button + ',bs=' + e.buttons);
  });
}
</script>"##,
    )
    .unwrap();

    let html = app.tmp().join("source.html");
    std::fs::write(
        &html,
        r##"<!doctype html><title>RightClick test</title>
<style>html,body{margin:0;width:100%;height:100%}#lnk{display:block;width:100%;height:100%;font-size:24px}</style>
<a id="lnk" href="target.html">Open target</a>
<script>
window.__log = [];
const lnk = document.getElementById('lnk');
for (const ev of ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'contextmenu', 'click']) {
  lnk.addEventListener(ev, (e) => {
    if (ev === 'click') e.preventDefault();
    window.__log.push(ev + ':b=' + e.button + ',bs=' + e.buttons);
  });
}
</script>"##,
    )
    .unwrap();

    let source_id = app
        .new_web(WebNewArgs {
            url: html.display().to_string(),
            ..Default::default()
        })
        .koma_id;
    app.wait_web_title_via_eval(&source_id, "RightClick test");

    // When 1: 右クリックメニューを開き、メニュー外クリックで閉じた後に同じ Web Koma を左クリックする
    app.right_click_with_hold(200.0, 200.0, Duration::from_millis(150));
    std::thread::sleep(Duration::from_millis(150));
    app.click_with_hold(40.0, 80.0, Duration::from_millis(50));
    std::thread::sleep(Duration::from_millis(150));
    app.click_with_hold(200.0, 200.0, Duration::from_millis(50));
    std::thread::sleep(Duration::from_millis(200));

    // Then 1: 右ボタン押下状態が残らず正常な左クリックが届く
    let log = app.wait_web_eval(&source_id, "JSON.stringify(window.__log || [])");
    assert!(
        log.contains("pointerdown:b=0,bs=1")
            && log.contains("pointerup:b=0,bs=0")
            && log.contains("click:b=0,bs=0"),
        "expected clean left click without stuck right button; log={log}"
    );

    // When 2: リンク上で右クリック → Link (3) → New Koma (1) で新しい Web Koma を開き、その中を左クリックする
    app.right_click_with_hold(300.0, 300.0, Duration::from_millis(150));
    std::thread::sleep(Duration::from_millis(150));
    app.key_down(KeyCode::Key3, KeyModifiers::default());
    std::thread::sleep(Duration::from_millis(100));
    app.key_down(KeyCode::Key1, KeyModifiers::default());

    let mut new_id = None;
    app.wait_until(WEB_TIMEOUT, "new koma did not open", || {
        new_id = app
            .koma_list(None)
            .into_iter()
            .find(|k| k.id != source_id)
            .map(|k| k.id);
        new_id.is_some()
    });
    let new_id = new_id.unwrap();
    app.wait_web_title_via_eval(&new_id, "Target page");
    std::thread::sleep(Duration::from_millis(200));

    app.click_with_hold(900.0, 300.0, Duration::from_millis(50));
    std::thread::sleep(Duration::from_millis(200));

    // Then 2: 新しい Web Koma で pointerup / click が届き #ok へ遷移する
    let new_log = app.wait_web_eval(&new_id, "JSON.stringify(window.__log || [])");
    let hash = app.wait_web_eval(&new_id, "location.hash");
    assert_eq!(hash, "\"#ok\"", "new koma link click failed; log={new_log}");
    assert!(
        new_log.contains("pointerup:b=0,bs=0") && new_log.contains("click:b=0,bs=0"),
        "expected pointerup and click in new koma; log={new_log}"
    );
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_middle_click_opens_new_koma_without_focusing() {
    let app = E2eApp::start_bare("web-middle-click");
    let _ticker = app.start_ticker();

    let target = app.tmp().join("target.html");
    std::fs::write(
        &target,
        "<!doctype html><title>Target page</title><p>Target</p>",
    )
    .unwrap();

    let html = app.tmp().join("source.html");
    std::fs::write(
        &html,
        r##"<!doctype html><title>MiddleClick test</title>
<style>html,body{margin:0;width:100%;height:100%}#lnk{display:block;width:100%;height:100%;font-size:24px}</style>
<a id="lnk" href="target.html">Open target</a>"##,
    )
    .unwrap();

    let source_id = app
        .new_web(WebNewArgs {
            url: html.display().to_string(),
            focus: true,
            ..Default::default()
        })
        .koma_id;
    app.wait_web_title_via_eval(&source_id, "MiddleClick test");

    app.middle_click_with_hold(200.0, 200.0, Duration::from_millis(50));

    let mut new_id = None;
    app.wait_until(
        WEB_TIMEOUT,
        "middle-click did not open a new Web Koma",
        || {
            new_id = app
                .koma_list(None)
                .into_iter()
                .find(|k| k.id != source_id)
                .map(|k| k.id);
            new_id.is_some()
        },
    );
    let new_id = new_id.unwrap();
    let (new_url, _) = app.web_url(&new_id).expect("expected new WebUrl");
    assert!(
        new_url.ends_with("/target.html"),
        "expected new Web Koma to open target.html, got {new_url}"
    );
    assert_eq!(
        app.focused_koma_id(),
        source_id,
        "middle-click should keep focus on the source Koma"
    );
    let (source_url, _) = app.web_url(&source_id).expect("expected source WebUrl");
    assert!(
        source_url.ends_with("/source.html"),
        "source Koma should stay on source.html, got {source_url}"
    );
}
