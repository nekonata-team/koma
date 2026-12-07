use std::path::Path;
use std::sync::Arc;
use std::{borrow::Cow, net::Ipv4Addr, num::NonZeroUsize};

use koma_ipc::protocol::{
    IpcCommand, IpcPayload, KomaCommand, KomaPlacement, KomaSummaryContent, KomaTarget,
    KomaTextArgs, SheetCloseArgs, SheetCommand, TerminalCommand, TerminalNewArgs, TerminalTextArgs,
    WebCommand, WebNewArgs, WebReadArgs, WebSnapshotArgs,
};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, Implementation, ProtocolVersion, ServerCapabilities, ServerConfig,
};
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::{schemars, tool, tool_handler, tool_router, ServerHandler};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{send_cli_request, web_screenshot, web_script, CliEnv};

#[cfg(all(test, unix))]
mod tests;

#[derive(Deserialize, schemars::JsonSchema)]
struct PageArgs {
    /// Web Koma ID from overview.
    koma_id: String,
    /// CSS selector or @eN ref to limit the read scope.
    within: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct SnapshotArgs {
    /// Web Koma ID from overview.
    koma_id: String,
    /// CSS selector or @eN ref to limit the snapshot scope.
    within: Option<String>,
    /// Include non-interactive visible semantic elements.
    full: Option<bool>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct TerminalArgs {
    /// Terminal Koma ID from overview.
    koma_id: String,
    /// Number of trailing lines to read. Omit to read the visible screen.
    lines: Option<NonZeroUsize>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct KomaIdArgs {
    /// Koma ID from overview.
    koma_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct SheetIdArgs {
    /// Sheet ID from overview or create_sheet.
    sheet_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct WebScriptArgs {
    /// Web Koma ID from overview.
    koma_id: String,
    /// Node.js module source with a default function receiving { page, snapshot }.
    script: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct TerminalRunArgs {
    /// Terminal Koma ID from overview.
    koma_id: String,
    /// Command to send to the Terminal Koma.
    command: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct CreateTerminalArgs {
    /// Working directory on the Koma host. Omit to use Koma's default.
    cwd: Option<String>,
    /// Append to this Sheet. Omit to use the active Sheet.
    sheet_id: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct CreateWebArgs {
    /// URL to open on the Koma host.
    url: String,
    /// Append to this Sheet. Omit to use the active Sheet.
    sheet_id: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct CreateSheetArgs {
    /// Display name for the new Sheet.
    label: String,
}

#[derive(Clone)]
struct KomaMcp {
    state: Arc<KomaMcpState>,
}

struct KomaMcpState {
    socket: Option<String>,
    profile_id: Option<String>,
    tool_router: ToolRouter<KomaMcp>,
}

#[tool_router]
impl KomaMcp {
    #[tool(
        description = "List ordered Sheets and their Komas, including the active Sheet and focused Koma in each Sheet."
    )]
    async fn overview(&self) -> CallToolResult {
        self.call_ipc("overview", IpcCommand::Sheet(SheetCommand::Overview))
            .await
    }

    #[tool(
        description = "Read the title, URL and Markdown of an open Web Koma, optionally scoped by selector or @eN ref."
    )]
    async fn read_page(&self, Parameters(args): Parameters<PageArgs>) -> CallToolResult {
        self.call_ipc(
            "read_page",
            IpcCommand::Web(WebCommand::Read(WebReadArgs {
                koma_id: Some(args.koma_id),
                within: args.within,
            })),
        )
        .await
    }

    #[tool(
        description = "Capture a structured snapshot (headings, links, buttons, inputs with @eN refs) of an open Web Koma."
    )]
    async fn snapshot_page(&self, Parameters(args): Parameters<SnapshotArgs>) -> CallToolResult {
        self.call_ipc(
            "snapshot_page",
            IpcCommand::Web(WebCommand::Snapshot(WebSnapshotArgs {
                koma_id: Some(args.koma_id),
                within: args.within,
                full: args.full.unwrap_or(false),
            })),
        )
        .await
    }

    #[tool(description = "Read screen text or trailing lines from an open Terminal Koma.")]
    async fn read_terminal(&self, Parameters(args): Parameters<TerminalArgs>) -> CallToolResult {
        self.call_ipc(
            "read_terminal",
            IpcCommand::Terminal(TerminalCommand::Text(TerminalTextArgs {
                koma_id: Some(args.koma_id),
                lines: args.lines.map(NonZeroUsize::get),
            })),
        )
        .await
    }

    #[tool(description = "Capture the viewport of an open Web Koma and return it as a PNG image.")]
    async fn screenshot_page(&self, Parameters(args): Parameters<KomaIdArgs>) -> CallToolResult {
        self.screenshot(
            "screenshot_page",
            args.koma_id,
            |target| IpcCommand::Web(WebCommand::ScriptTarget(target)),
            |payload| match payload {
                IpcPayload::WebScriptTarget(target) => web_screenshot::capture_png_base64(&target),
                _ => Err("Expected a Web Koma screenshot target from Koma".into()),
            },
        )
        .await
    }

    #[tool(description = "Capture an open Terminal Koma and return it as a PNG image.")]
    async fn screenshot_terminal(
        &self,
        Parameters(args): Parameters<KomaIdArgs>,
    ) -> CallToolResult {
        self.screenshot(
            "screenshot_terminal",
            args.koma_id,
            |target| IpcCommand::Terminal(TerminalCommand::ScreenshotPng(target)),
            |payload| match payload {
                IpcPayload::TerminalScreenshotPng { base64 } => Ok(base64),
                _ => Err("Expected a Terminal Koma screenshot from Koma".into()),
            },
        )
        .await
    }
}

#[tool_router(router = unsafe_tools)]
impl KomaMcp {
    #[tool(description = "Create a Terminal Koma and return its koma_id.")]
    async fn create_terminal(
        &self,
        Parameters(args): Parameters<CreateTerminalArgs>,
    ) -> CallToolResult {
        self.call_ipc(
            "create_terminal",
            IpcCommand::Terminal(TerminalCommand::New(TerminalNewArgs {
                cwd: args.cwd,
                placement: args.sheet_id.map(KomaPlacement::EndOf),
                ..Default::default()
            })),
        )
        .await
    }

    #[tool(
        description = "Open a URL in a new Web Koma, wait for it to load, and return its koma_id and URL."
    )]
    async fn open_page(&self, Parameters(args): Parameters<CreateWebArgs>) -> CallToolResult {
        self.call_ipc(
            "open_page",
            IpcCommand::Web(WebCommand::New(WebNewArgs {
                url: args.url,
                placement: args.sheet_id.map(KomaPlacement::EndOf),
                wait: true,
                ..Default::default()
            })),
        )
        .await
    }

    #[tool(description = "Create an empty Sheet without switching to it and return its sheet_id.")]
    async fn create_sheet(&self, Parameters(args): Parameters<CreateSheetArgs>) -> CallToolResult {
        self.call_ipc(
            "create_sheet",
            IpcCommand::Sheet(SheetCommand::New {
                label: args.label,
                focus: false,
            }),
        )
        .await
    }

    #[tool(
        description = "Close the Koma with the given koma_id. Closing a terminal can interrupt its running process."
    )]
    async fn close_koma(&self, Parameters(args): Parameters<KomaIdArgs>) -> CallToolResult {
        if args.koma_id.trim().is_empty() {
            return Self::tool_result("close_koma", Err("koma_id must not be empty".into()));
        }
        self.call_ipc(
            "close_koma",
            IpcCommand::Koma(KomaCommand::Close {
                koma_id: args.koma_id,
            }),
        )
        .await
    }

    #[tool(description = "Close the Sheet with the given sheet_id. The Sheet must be empty.")]
    async fn close_sheet(&self, Parameters(args): Parameters<SheetIdArgs>) -> CallToolResult {
        if args.sheet_id.trim().is_empty() {
            return Self::tool_result("close_sheet", Err("sheet_id must not be empty".into()));
        }
        self.call_ipc(
            "close_sheet",
            IpcCommand::Sheet(SheetCommand::Close(SheetCloseArgs {
                sheet_id: Some(args.sheet_id),
                force: false,
            })),
        )
        .await
    }

    #[tool(
        description = "Run a Node.js module as the server user with Playwright access to an open Web Koma. Returns its JSON result."
    )]
    async fn run_web_script(&self, Parameters(args): Parameters<WebScriptArgs>) -> CallToolResult {
        let result = async {
            if args.koma_id.trim().is_empty() || args.script.trim().is_empty() {
                return Err("koma_id and script must not be empty".into());
            }
            let command = self
                .request(
                    IpcCommand::Web(WebCommand::ScriptTarget(KomaTarget {
                        koma_id: Some(args.koma_id),
                    })),
                    |payload| match payload {
                        IpcPayload::WebScriptTarget(target) => {
                            web_script::command(Path::new("-"), target)
                        }
                        _ => Err("Expected a Web Koma script target from Koma".into()),
                    },
                )
                .await?;
            let value = web_script::run_source(command, &args.script).await?;
            Ok(json!({ "result": value }))
        }
        .await;
        Self::tool_result("run_web_script", result.map(CallToolResult::structured))
    }

    #[tool(
        description = "Send a command followed by Enter to an open Terminal Koma. Returns once sent. Use read_terminal to inspect output."
    )]
    async fn run_terminal_command(
        &self,
        Parameters(args): Parameters<TerminalRunArgs>,
    ) -> CallToolResult {
        let result = if args.koma_id.trim().is_empty() || args.command.trim().is_empty() {
            Err("koma_id and command must not be empty".into())
        } else {
            self.request(
                IpcCommand::Terminal(TerminalCommand::Run(KomaTextArgs {
                    koma_id: Some(args.koma_id),
                    text: args.command,
                })),
                |payload| match payload {
                    IpcPayload::KomaId { koma_id } => Ok(json!({ "koma_id": koma_id })),
                    _ => Err("Expected a Terminal Koma ID from Koma".into()),
                },
            )
            .await
        };
        Self::tool_result(
            "run_terminal_command",
            result.map(CallToolResult::structured),
        )
    }
}

impl KomaMcp {
    async fn request<T: Send + 'static>(
        &self,
        command: IpcCommand,
        handle: impl FnOnce(IpcPayload) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let state = self.state.clone();
        tokio::task::spawn_blocking(move || {
            let env = CliEnv {
                caller_koma_id: None,
                profile_id: state.profile_id.clone(),
            };
            let response = send_cli_request(state.socket.as_deref(), env.request(command))?;
            handle(response.into_result()?)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    async fn call_ipc(&self, tool: &str, command: IpcCommand) -> CallToolResult {
        let result = self.request(command, format_payload).await;
        Self::tool_result(tool, result.map(CallToolResult::structured))
    }

    async fn screenshot(
        &self,
        tool: &str,
        koma_id: String,
        command: impl FnOnce(KomaTarget) -> IpcCommand,
        capture: impl FnOnce(IpcPayload) -> Result<String, String> + Send + 'static,
    ) -> CallToolResult {
        let result = if koma_id.trim().is_empty() {
            Err("koma_id must not be empty".into())
        } else {
            self.request(
                command(KomaTarget {
                    koma_id: Some(koma_id),
                }),
                capture,
            )
            .await
            .map(|data| CallToolResult::success(vec![ContentBlock::image(data, "image/png")]))
        };
        Self::tool_result(tool, result)
    }

    fn tool_result(tool: &str, result: Result<CallToolResult, String>) -> CallToolResult {
        let error = match result {
            Ok(value) => return value,
            Err(error) => error,
        };
        eprintln!("{} MCP tool '{tool}' failed: {error}", utc_timestamp());
        CallToolResult::error(vec![ContentBlock::text(error)])
    }
}

#[tool_handler(router = self.state.tool_router)]
impl ServerHandler for KomaMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("koma", env!("CARGO_PKG_VERSION")))
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[ProtocolVersion::V_2026_07_28, ProtocolVersion::V_2025_11_25])
    }
}

fn format_payload(payload: IpcPayload) -> Result<Value, String> {
    match payload {
        IpcPayload::Ack => Ok(json!({"ok": true})),
        IpcPayload::Overview { sheets } => {
            let sheets = sheets
                .into_iter()
                .map(|sheet| {
                    let komas = sheet
                        .komas
                        .into_iter()
                        .map(|koma| {
                            let (kind, url) = match koma.content {
                                KomaSummaryContent::Terminal => ("terminal", None),
                                KomaSummaryContent::Web { url } => ("web", Some(url)),
                            };
                            json!({
                                "id": koma.id,
                                "label": koma.label,
                                "is_focused": koma.is_focused,
                                "kind": kind,
                                "url": url,
                            })
                        })
                        .collect::<Vec<_>>();
                    json!({
                        "id": sheet.id,
                        "label": sheet.label,
                        "is_active": sheet.is_active,
                        "komas": komas,
                    })
                })
                .collect::<Vec<_>>();
            Ok(json!({ "sheets": sheets }))
        }
        IpcPayload::WebRead(page) => Ok(json!({
            "koma_id": page.koma_id,
            "title": page.title,
            "url": page.url,
            "markdown": page.markdown,
        })),
        IpcPayload::WebSnapshot(page) => Ok(json!({
            "koma_id": page.koma_id,
            "snapshot": page.snapshot,
        })),
        IpcPayload::Text { koma_id, text } => Ok(json!({ "koma_id": koma_id, "text": text })),
        IpcPayload::SheetId { sheet_id } => Ok(json!({ "sheet_id": sheet_id })),
        IpcPayload::KomaId { koma_id } => Ok(json!({ "koma_id": koma_id })),
        IpcPayload::WebKoma(web) => Ok(json!({ "koma_id": web.koma_id, "url": web.url })),
        _ => Err("Unexpected response from Koma".into()),
    }
}

fn utc_timestamp() -> String {
    jiff::Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

const MAX_ERROR_LOG_BODY_BYTES: usize = 64 * 1024;

async fn log_http_error(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let res = next.run(req).await;
    let status = res.status();
    if !(status.is_client_error() || status.is_server_error()) {
        return res;
    }
    let exceeds_limit = res
        .headers()
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<usize>().ok())
        .is_some_and(|len| len > MAX_ERROR_LOG_BODY_BYTES);
    if exceeds_limit {
        eprintln!(
            "{} MCP HTTP {method} {uri} -> {status} (body exceeds {MAX_ERROR_LOG_BODY_BYTES} bytes)",
            utc_timestamp()
        );
        return res;
    }
    let (mut parts, body) = res.into_parts();
    match axum::body::to_bytes(body, MAX_ERROR_LOG_BODY_BYTES).await {
        Ok(bytes) => {
            let msg = String::from_utf8_lossy(&bytes)
                .trim()
                .replace(['\r', '\n'], " ");
            let suffix = if msg.is_empty() {
                String::new()
            } else {
                format!(": {msg}")
            };
            eprintln!(
                "{} MCP HTTP {method} {uri} -> {status}{suffix}",
                utc_timestamp()
            );
            axum::response::Response::from_parts(parts, axum::body::Body::from(bytes))
        }
        Err(error) => {
            eprintln!(
                "{} MCP HTTP {method} {uri} -> {status} (body omitted: {error})",
                utc_timestamp()
            );
            parts.headers.remove(axum::http::header::CONTENT_LENGTH);
            axum::response::Response::from_parts(parts, axum::body::Body::empty())
        }
    }
}

fn router(
    socket: Option<String>,
    profile_id: Option<String>,
    enable_unsafe_tools: bool,
) -> axum::Router {
    let config = StreamableHttpServerConfig::default()
        .with_stateless_protocol_metadata_required(true)
        .with_json_response(true)
        .enforce_origin_validation();
    let mut tool_router = KomaMcp::tool_router();
    if enable_unsafe_tools {
        tool_router.merge(KomaMcp::unsafe_tools());
    }
    let handler = KomaMcp {
        state: Arc::new(KomaMcpState {
            socket,
            profile_id,
            tool_router,
        }),
    };
    let service = StreamableHttpService::new(
        move || Ok(handler.clone()),
        LocalSessionManager::default().into(),
        config,
    );
    axum::Router::new()
        .route_service("/mcp", service)
        .layer(axum::middleware::from_fn(log_http_error))
}

pub(super) fn run(
    port: u16,
    socket: Option<String>,
    profile_id: Option<String>,
    enable_unsafe_tools: bool,
) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|error| format!("Failed to bind MCP server on 127.0.0.1:{port}: {error}"))?;
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        eprintln!("Koma MCP listening on http://{address}/mcp");
        axum::serve(listener, router(socket, profile_id, enable_unsafe_tools))
            .await
            .map_err(|error| format!("MCP server failed: {error}"))
    })
}
