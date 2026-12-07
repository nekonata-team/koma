use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{HeaderValue, Request, StatusCode};
use axum::response::Response;
use koma_ipc::protocol::{IpcRequest, IpcResponse};
use makepad_micro_serde::{DeJson, SerJson};
use serde_json::json;
use tower::ServiceExt;

use super::*;

const VERSION: &str = "2026-07-28";
const LEGACY_VERSION: &str = "2025-11-25";

fn legacy_post(message: Value, session_id: Option<&HeaderValue>) -> Request<Body> {
    let mut request = Request::post("/mcp")
        .header("host", "127.0.0.1")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream");
    if let Some(session_id) = session_id {
        request = request
            .header("mcp-protocol-version", LEGACY_VERSION)
            .header("mcp-session-id", session_id);
    }
    request.body(Body::from(message.to_string())).unwrap()
}

fn post(method: &str, name: Option<&str>, arguments: Value) -> Request<Body> {
    let mut params = json!({
        "_meta": {
            "io.modelcontextprotocol/protocolVersion": VERSION,
            "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
            "io.modelcontextprotocol/clientCapabilities": {},
        }
    });
    let mut request = Request::post("/mcp")
        .header("host", "127.0.0.1")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", VERSION)
        .header("mcp-method", method);
    if let Some(name) = name {
        request = request.header("mcp-name", name);
        params["name"] = json!(name);
        params["arguments"] = arguments;
    }
    request
        .body(Body::from(
            json!({
                "jsonrpc": "2.0", "id": 1, "method": method, "params": params,
            })
            .to_string(),
        ))
        .unwrap()
}

#[tokio::test]
async fn http_lists_and_calls_tools_over_ipc_for_both_versions() {
    let socket = std::env::temp_dir().join(format!("koma-mcp-{}.sock", std::process::id()));
    let listener = UnixListener::bind(&socket).unwrap();
    let _socket_cleanup = SocketCleanup(socket.clone());
    let app = router(Some(socket.to_string_lossy().into_owned()), None, false);

    let discovery = result(&app, post("server/discover", None, Value::Null)).await;
    assert_eq!(
        discovery["supportedVersions"],
        json!([VERSION, LEGACY_VERSION])
    );
    let tools = result(&app, post("tools/list", None, Value::Null)).await;
    let mut names: Vec<_> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "overview",
            "read_page",
            "read_terminal",
            "screenshot_page",
            "screenshot_terminal",
            "snapshot_page"
        ]
    );

    let mut missing_version = post("tools/list", None, Value::Null);
    missing_version.headers_mut().remove("mcp-protocol-version");
    assert_eq!(
        app.clone().oneshot(missing_version).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    let mut untrusted = post("tools/list", None, Value::Null);
    untrusted
        .headers_mut()
        .insert("origin", "https://example.test".parse().unwrap());
    assert_eq!(
        app.clone().oneshot(untrusted).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let initialize = legacy_post(
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": LEGACY_VERSION,
                "clientInfo": { "name": "test", "version": "1" },
                "capabilities": {},
            },
        }),
        None,
    );
    let response = app.clone().oneshot(initialize).await.unwrap();
    let session_id = response.headers()["mcp-session-id"].clone();
    assert_eq!(
        response_result(response).await["protocolVersion"],
        LEGACY_VERSION
    );
    let initialized = legacy_post(
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        Some(&session_id),
    );
    assert_eq!(
        app.clone().oneshot(initialized).await.unwrap().status(),
        StatusCode::ACCEPTED
    );
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let response = app
        .clone()
        .oneshot(legacy_post(list.clone(), Some(&session_id)))
        .await
        .unwrap();
    let legacy_tools = response_result(response).await;
    assert_eq!(legacy_tools["tools"], tools["tools"]);

    for version in [VERSION, LEGACY_VERSION, "2025-06-18"] {
        let mut request = legacy_post(list.clone(), None);
        request
            .headers_mut()
            .insert("mcp-protocol-version", version.parse().unwrap());
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
    }

    let worker = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            assert_eq!(
                IpcRequest::deserialize_json(&request).unwrap(),
                IpcRequest::new(IpcCommand::Terminal(TerminalCommand::Text(
                    TerminalTextArgs {
                        koma_id: Some("koma-1".into()),
                        lines: Some(50),
                    }
                ))),
            );
            let response = IpcResponse::Ok(IpcPayload::Text {
                koma_id: "koma-1".into(),
                text: "first\nsecond".into(),
            });
            writeln!(stream, "{}", response.serialize_json()).unwrap();
        }
    });
    let read = post(
        "tools/call",
        Some("read_terminal"),
        json!({"koma_id": "koma-1", "lines": 50}),
    );
    let legacy_read = legacy_post(
        json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "read_terminal", "arguments": { "koma_id": "koma-1", "lines": 50 } },
        }),
        Some(&session_id),
    );
    let modern_result = result(&app, read).await;
    let legacy_result = response_result(app.oneshot(legacy_read).await.unwrap()).await;
    for response in [modern_result, legacy_result] {
        assert_eq!(
            response["structuredContent"],
            json!({"koma_id": "koma-1", "text": "first\nsecond"})
        );
    }
    worker.join().unwrap();
}

#[tokio::test]
async fn failed_tool_call_returns_mcp_error() {
    let missing =
        std::env::temp_dir().join(format!("koma-mcp-missing-{}.sock", std::process::id()));
    let app = router(Some(missing.to_string_lossy().into_owned()), None, false);
    let response = result(&app, post("tools/call", Some("overview"), json!({}))).await;
    assert_eq!(response["isError"], json!(true));
    assert!(!response["content"][0]["text"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn read_page_within_and_snapshot_page_forward_args() {
    let socket = std::env::temp_dir().join(format!("koma-mcp-web-{}.sock", std::process::id()));
    let listener = UnixListener::bind(&socket).unwrap();
    let _socket_cleanup = SocketCleanup(socket.clone());
    let app = router(Some(socket.to_string_lossy().into_owned()), None, false);

    let worker = std::thread::spawn(move || {
        let expected = [
            (
                IpcCommand::Web(WebCommand::Read(WebReadArgs {
                    koma_id: Some("koma-2".into()),
                    within: Some("main".into()),
                })),
                IpcResponse::Ok(IpcPayload::WebRead(koma_ipc::protocol::WebReadData {
                    koma_id: "koma-2".into(),
                    title: Some("Title".into()),
                    url: Some("https://example.test".into()),
                    markdown: Some("# Body".into()),
                })),
            ),
            (
                IpcCommand::Web(WebCommand::Snapshot(WebSnapshotArgs {
                    koma_id: Some("koma-2".into()),
                    within: Some("@e1".into()),
                    full: true,
                })),
                IpcResponse::Ok(IpcPayload::WebSnapshot(
                    koma_ipc::protocol::WebSnapshotData {
                        koma_id: "koma-2".into(),
                        snapshot: Some("link \"Home\" @e2".into()),
                    },
                )),
            ),
        ];
        for (expected_cmd, response) in expected {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            assert_eq!(
                IpcRequest::deserialize_json(&request).unwrap(),
                IpcRequest::new(expected_cmd),
            );
            writeln!(stream, "{}", response.serialize_json()).unwrap();
        }
    });

    let read_res = result(
        &app,
        post(
            "tools/call",
            Some("read_page"),
            json!({"koma_id": "koma-2", "within": "main"}),
        ),
    )
    .await;
    assert_eq!(
        read_res["structuredContent"],
        json!({
            "koma_id": "koma-2",
            "title": "Title",
            "url": "https://example.test",
            "markdown": "# Body",
        })
    );

    let snap_res = result(
        &app,
        post(
            "tools/call",
            Some("snapshot_page"),
            json!({"koma_id": "koma-2", "within": "@e1", "full": true}),
        ),
    )
    .await;
    assert_eq!(
        snap_res["structuredContent"],
        json!({
            "koma_id": "koma-2",
            "snapshot": "link \"Home\" @e2",
        })
    );
    worker.join().unwrap();
}

#[tokio::test]
async fn unsafe_tools_are_only_available_when_enabled() {
    let disabled = router(None, None, false);
    let enabled = router(None, None, true);
    let tools = result(&enabled, post("tools/list", None, Value::Null)).await;
    let names = tools["tools"].as_array().unwrap();
    assert_eq!(names.len(), 13);
    for name in [
        "run_web_script",
        "run_terminal_command",
        "create_terminal",
        "open_page",
        "create_sheet",
        "close_koma",
        "close_sheet",
    ] {
        assert!(names.iter().any(|tool| tool["name"] == name));
        let response = disabled
            .clone()
            .oneshot(post("tools/call", Some(name), json!({})))
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        let message: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(message["error"]["message"], "tool not found", "{message}");
    }

    for (name, args) in [
        ("run_web_script", json!({"koma_id": "", "script": ""})),
        (
            "run_terminal_command",
            json!({"koma_id": "", "command": ""}),
        ),
        ("close_koma", json!({"koma_id": " "})),
        ("close_sheet", json!({"sheet_id": " "})),
        ("read_page", json!({"koma_id": " "})),
        ("read_page", json!({"koma_id": "koma-1", "within": " "})),
        ("open_page", json!({"url": ""})),
        ("create_sheet", json!({"label": "   "})),
    ] {
        let response = result(&enabled, post("tools/call", Some(name), args)).await;
        assert_eq!(response["isError"], true, "{name}");
        assert!(
            response["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("must not be empty"),
            "{name}: {response}"
        );
    }

    let unknown = result(
        &enabled,
        post(
            "tools/call",
            Some("read_page"),
            json!({"koma_id": "koma-1", "selector": "main"}),
        ),
    )
    .await;
    assert_eq!(unknown["isError"], true);
    assert!(
        unknown["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("unknown field"),
        "{unknown}"
    );
}

#[tokio::test]
async fn tool_schemas_and_annotations_are_published() {
    let app = router(None, None, true);
    let tools = result(&app, post("tools/list", None, Value::Null)).await;
    let tools = tools["tools"].as_array().unwrap();
    let find = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap();

    for name in [
        "overview",
        "read_page",
        "snapshot_page",
        "read_terminal",
        "screenshot_page",
        "screenshot_terminal",
    ] {
        assert_eq!(
            find(name)["annotations"]["readOnlyHint"],
            json!(true),
            "{name}"
        );
    }
    for name in [
        "close_koma",
        "close_sheet",
        "run_web_script",
        "run_terminal_command",
    ] {
        assert_eq!(
            find(name)["annotations"]["destructiveHint"],
            json!(true),
            "{name}"
        );
    }
    for name in [
        "overview",
        "read_page",
        "snapshot_page",
        "read_terminal",
        "create_terminal",
        "open_page",
        "create_sheet",
        "close_koma",
        "close_sheet",
        "run_web_script",
        "run_terminal_command",
    ] {
        assert!(
            find(name).get("outputSchema").is_some(),
            "{name} missing outputSchema"
        );
    }
    let read_page = find("read_page");
    assert_eq!(
        read_page["inputSchema"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        read_page["inputSchema"]["properties"]["koma_id"]["minLength"],
        json!(1)
    );
}

#[tokio::test]
async fn screenshot_terminal_returns_png_image() {
    let socket = std::env::temp_dir().join(format!("koma-mcp-shot-{}.sock", std::process::id()));
    let listener = UnixListener::bind(&socket).unwrap();
    let _socket_cleanup = SocketCleanup(socket.clone());
    let app = router(Some(socket.to_string_lossy().into_owned()), None, false);
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut request = String::new();
        BufReader::new(&stream).read_line(&mut request).unwrap();
        assert_eq!(
            IpcRequest::deserialize_json(&request).unwrap(),
            IpcRequest::new(IpcCommand::Terminal(TerminalCommand::ScreenshotPng(
                KomaTarget {
                    koma_id: Some("koma-2".into()),
                }
            )))
        );
        let response = IpcResponse::Ok(IpcPayload::TerminalScreenshotPng {
            base64: "iVBORw0KGgo=".into(),
        });
        writeln!(stream, "{}", response.serialize_json()).unwrap();
    });
    let response = result(
        &app,
        post(
            "tools/call",
            Some("screenshot_terminal"),
            json!({"koma_id": "koma-2"}),
        ),
    )
    .await;
    assert_eq!(
        response["content"],
        json!([{"type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png"}])
    );
    worker.join().unwrap();
}

#[tokio::test]
async fn create_and_close_tools_forward_arguments() {
    use koma_ipc::protocol::WebKomaData;

    let socket = std::env::temp_dir().join(format!("koma-mcp-create-{}.sock", std::process::id()));
    let listener = UnixListener::bind(&socket).unwrap();
    let _socket_cleanup = SocketCleanup(socket.clone());
    let app = router(Some(socket.to_string_lossy().into_owned()), None, true);
    let worker = std::thread::spawn(move || {
        let expected = [
            (
                IpcCommand::Sheet(SheetCommand::New {
                    label: "Review".into(),
                    focus: false,
                }),
                IpcPayload::SheetId {
                    sheet_id: "sheet-2".into(),
                },
            ),
            (
                IpcCommand::Terminal(TerminalCommand::New(TerminalNewArgs {
                    cwd: Some("/tmp".into()),
                    placement: Some(KomaPlacement::EndOf("sheet-2".into())),
                    ..Default::default()
                })),
                IpcPayload::KomaId {
                    koma_id: "koma-2".into(),
                },
            ),
            (
                IpcCommand::Web(WebCommand::New(WebNewArgs {
                    url: "https://example.test".into(),
                    placement: Some(KomaPlacement::EndOf("sheet-2".into())),
                    wait: true,
                    ..Default::default()
                })),
                IpcPayload::WebKoma(WebKomaData {
                    koma_id: "koma-3".into(),
                    url: Some("https://example.test/loaded".into()),
                }),
            ),
            (
                IpcCommand::Koma(KomaCommand::Close {
                    koma_id: "koma-2".into(),
                }),
                IpcPayload::KomaId {
                    koma_id: "koma-2".into(),
                },
            ),
            (
                IpcCommand::Koma(KomaCommand::Close {
                    koma_id: "koma-3".into(),
                }),
                IpcPayload::KomaId {
                    koma_id: "koma-3".into(),
                },
            ),
            (
                IpcCommand::Sheet(SheetCommand::Close(SheetCloseArgs {
                    sheet_id: Some("sheet-2".into()),
                    force: false,
                })),
                IpcPayload::Ack,
            ),
        ];
        for (command, payload) in expected {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            assert_eq!(
                IpcRequest::deserialize_json(&request).unwrap(),
                IpcRequest::new(command)
            );
            writeln!(stream, "{}", IpcResponse::Ok(payload).serialize_json()).unwrap();
        }
    });

    for (tool, args, expected) in [
        (
            "create_sheet",
            json!({"label": "Review"}),
            json!({"sheet_id": "sheet-2"}),
        ),
        (
            "create_terminal",
            json!({"cwd": "/tmp", "sheet_id": "sheet-2"}),
            json!({"koma_id": "koma-2"}),
        ),
        (
            "open_page",
            json!({"url": "https://example.test", "sheet_id": "sheet-2"}),
            json!({"koma_id": "koma-3", "url": "https://example.test/loaded"}),
        ),
        (
            "close_koma",
            json!({"koma_id": "koma-2"}),
            json!({"koma_id": "koma-2"}),
        ),
        (
            "close_koma",
            json!({"koma_id": "koma-3"}),
            json!({"koma_id": "koma-3"}),
        ),
        (
            "close_sheet",
            json!({"sheet_id": "sheet-2"}),
            json!({"ok": true}),
        ),
    ] {
        let response = result(&app, post("tools/call", Some(tool), args)).await;
        assert_eq!(response["structuredContent"], expected, "{tool}");
    }
    worker.join().unwrap();
}

#[tokio::test]
async fn run_terminal_command_forwards_command_and_returns_target() {
    let socket = std::env::temp_dir().join(format!("koma-mcp-run-{}.sock", std::process::id()));
    let listener = UnixListener::bind(&socket).unwrap();
    let _socket_cleanup = SocketCleanup(socket.clone());
    let app = router(Some(socket.to_string_lossy().into_owned()), None, true);
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut request = String::new();
        BufReader::new(&stream).read_line(&mut request).unwrap();
        assert_eq!(
            IpcRequest::deserialize_json(&request).unwrap(),
            IpcRequest::new(IpcCommand::Terminal(TerminalCommand::Run(KomaTextArgs {
                koma_id: Some("koma-2".into()),
                text: "printf '%s\\n' 'hello'".into(),
            }))),
        );
        let response = IpcResponse::Ok(IpcPayload::KomaId {
            koma_id: "koma-2".into(),
        });
        writeln!(stream, "{}", response.serialize_json()).unwrap();
    });
    let response = result(
        &app,
        post(
            "tools/call",
            Some("run_terminal_command"),
            json!({
                "koma_id": "koma-2", "command": "printf '%s\\n' 'hello'",
            }),
        ),
    )
    .await;
    assert_eq!(response["structuredContent"], json!({"koma_id": "koma-2"}));
    worker.join().unwrap();
}

#[tokio::test]
async fn web_script_reads_input_and_captures_json_output() {
    let command = std::process::Command::new("cat");
    let result = web_script::run_source(command, r#"["result", 42]"#)
        .await
        .unwrap();
    assert_eq!(result, json!(["result", 42]));
}

#[tokio::test]
async fn web_script_failure_includes_stderr() {
    let mut command = std::process::Command::new("sh");
    command.args(["-c", "echo 'ReferenceError: boom' >&2; exit 1"]);
    let err = web_script::run_source(command, "").await.unwrap_err();
    assert!(
        err.contains("ReferenceError: boom"),
        "unexpected error: {err}"
    );
}

#[tokio::test]
async fn log_http_error_preserves_oversized_error_body() {
    let payload = "x".repeat(MAX_ERROR_LOG_BODY_BYTES + 128);
    let expected = payload.clone();
    let app = axum::Router::new()
        .route(
            "/err",
            axum::routing::get(move || async move {
                axum::response::Response::builder()
                    .status(StatusCode::INTERNAL_SERVER_ERROR)
                    .header(axum::http::header::CONTENT_LENGTH, payload.len())
                    .body(Body::from(payload))
                    .unwrap()
            }),
        )
        .layer(axum::middleware::from_fn(log_http_error));
    let response = app
        .oneshot(Request::get("/err").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let body = to_bytes(response.into_body(), MAX_ERROR_LOG_BODY_BYTES + 1024)
        .await
        .unwrap();
    assert_eq!(body.as_ref(), expected.as_bytes());
}

async fn result(app: &axum::Router, request: Request<Body>) -> Value {
    let response = app.clone().oneshot(request).await.unwrap();
    assert!(!response.headers().contains_key("mcp-session-id"));
    response_result(response).await
}

async fn response_result(response: Response) -> Value {
    let status = response.status();
    let is_sse = response
        .headers()
        .get("content-type")
        .is_some_and(|value| value == "text/event-stream");
    let body = tokio::time::timeout(
        Duration::from_secs(5),
        to_bytes(response.into_body(), 256 * 1024),
    )
    .await
    .unwrap()
    .unwrap();
    let body = std::str::from_utf8(&body).unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    let json = if is_sse {
        body.lines()
            .find_map(|line| {
                line.strip_prefix("data:")
                    .map(str::trim)
                    .filter(|data| !data.is_empty())
            })
            .expect("SSE stream must contain a response")
    } else {
        body
    };
    let message: Value = serde_json::from_str(json).unwrap();
    assert!(message.get("error").is_none(), "{message}");
    message["result"].clone()
}

struct SocketCleanup(std::path::PathBuf);

impl Drop for SocketCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
