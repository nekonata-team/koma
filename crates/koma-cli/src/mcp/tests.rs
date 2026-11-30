use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use koma_ipc::protocol::{IpcRequest, IpcResponse};
use makepad_micro_serde::{DeJson, SerJson};
use tower::ServiceExt;

use super::*;

const VERSION: &str = "2026-07-28";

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
async fn stateless_http_lists_and_calls_tools_over_ipc() {
    let socket = std::env::temp_dir().join(format!("koma-mcp-{}.sock", std::process::id()));
    let listener = UnixListener::bind(&socket).unwrap();
    let _socket_cleanup = SocketCleanup(socket.clone());
    let app = router(Some(socket.to_string_lossy().into_owned()), None);

    let discovery = result(&app, post("server/discover", None, Value::Null)).await;
    assert_eq!(discovery["supportedVersions"], json!([VERSION]));
    let tools = result(&app, post("tools/list", None, Value::Null)).await;
    let mut names: Vec<_> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["overview", "read_page", "read_terminal"]);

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

    let worker = std::thread::spawn(move || {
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
    });
    let read = post(
        "tools/call",
        Some("read_terminal"),
        json!({"koma_id": "koma-1", "lines": 50}),
    );
    let response = result(&app, read).await;
    assert_eq!(
        response["structuredContent"],
        json!({"koma_id": "koma-1", "text": "first\nsecond"})
    );
    worker.join().unwrap();
}

async fn result(app: &axum::Router, request: Request<Body>) -> Value {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    assert!(!response.headers().contains_key("mcp-session-id"));
    let body = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let message: Value = serde_json::from_slice(&body).unwrap();
    assert!(message.get("error").is_none(), "{message}");
    message["result"].clone()
}

struct SocketCleanup(std::path::PathBuf);

impl Drop for SocketCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
