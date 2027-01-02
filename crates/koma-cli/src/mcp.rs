use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use std::{
    borrow::Cow,
    net::Ipv4Addr,
    num::{NonZeroU64, NonZeroUsize},
};

use koma_ipc::protocol::{
    IpcCommand, IpcPayload, KomaCommand, KomaPlacement, KomaTarget, KomaTextArgs, SheetCloseArgs,
    SheetCommand, TerminalCommand, TerminalNewArgs, TerminalTextArgs, WebCommand, WebNewArgs,
    WebReadArgs, WebSnapshotArgs,
};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::IntoCallToolResult;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResponse, CallToolResult, ContentBlock, Implementation, ProtocolVersion,
    ServerCapabilities, ServerConfig,
};
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::{schemars, tool, tool_handler, tool_router, ServerHandler};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{send_cli_request, web_screenshot, web_script, CliEnv};

#[cfg(test)]
mod tests;

struct NonBlankString(String);

impl NonBlankString {
    fn into_inner(self) -> String {
        self.0
    }
}

impl<'de> Deserialize<'de> for NonBlankString {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        if value.trim().is_empty() {
            return Err(serde::de::Error::custom("must not be empty"));
        }
        Ok(Self(value))
    }
}

impl schemars::JsonSchema for NonBlankString {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("NonBlankString")
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "minLength": 1
        })
    }
}

const DEFAULT_READ_PAGE_MAX_CHARS: usize = 10_000;
const MAX_WEB_SCRIPT_TIMEOUT_SECONDS: u64 = 300;

struct WebScriptTimeoutSeconds(NonZeroU64);

impl WebScriptTimeoutSeconds {
    fn into_duration(self) -> Duration {
        Duration::from_secs(self.0.get())
    }
}

impl<'de> Deserialize<'de> for WebScriptTimeoutSeconds {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u64::deserialize(deserializer)?;
        let Some(secs) =
            NonZeroU64::new(value).filter(|s| s.get() <= MAX_WEB_SCRIPT_TIMEOUT_SECONDS)
        else {
            return Err(serde::de::Error::custom(format!(
                "must be between 1 and {MAX_WEB_SCRIPT_TIMEOUT_SECONDS}"
            )));
        };
        Ok(Self(secs))
    }
}

impl schemars::JsonSchema for WebScriptTimeoutSeconds {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("WebScriptTimeoutSeconds")
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "integer",
            "minimum": 1,
            "maximum": MAX_WEB_SCRIPT_TIMEOUT_SECONDS
        })
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageArgs {
    /// Web Koma ID from overview.
    koma_id: NonBlankString,
    /// CSS selector or @eN ref to limit the read scope.
    within: Option<NonBlankString>,
    /// Maximum number of Markdown characters to return. Defaults to 10000.
    max_chars: Option<NonZeroUsize>,
    /// Character offset into the Markdown to start reading from. Defaults to 0.
    offset: Option<usize>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct SnapshotArgs {
    /// Web Koma ID from overview.
    koma_id: NonBlankString,
    /// CSS selector or @eN ref to limit the snapshot scope.
    within: Option<NonBlankString>,
    /// Include non-interactive visible semantic elements.
    full: Option<bool>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct TerminalArgs {
    /// Terminal Koma ID from overview.
    koma_id: NonBlankString,
    /// Number of trailing lines to read. Omit to read the visible screen.
    lines: Option<NonZeroUsize>,
    /// Join soft-wrapped lines into logical lines. Defaults to false.
    unwrap: Option<bool>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct KomaIdArgs {
    /// Koma ID from overview.
    koma_id: NonBlankString,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct SheetIdArgs {
    /// Sheet ID from overview or create_sheet.
    sheet_id: NonBlankString,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct WebScriptArgs {
    /// Web Koma ID from overview.
    koma_id: NonBlankString,
    /// Node.js module source with a default function receiving { page, snapshot }.
    script: NonBlankString,
    /// Execution timeout in seconds (1-300). Defaults to 30.
    timeout_seconds: Option<WebScriptTimeoutSeconds>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct TerminalRunArgs {
    /// Terminal Koma ID from overview.
    koma_id: NonBlankString,
    /// Command to send to the Terminal Koma.
    command: NonBlankString,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct TerminalPressArgs {
    /// Terminal Koma ID from overview.
    koma_id: NonBlankString,
    /// Key or chord to press (e.g. Escape, Enter, Tab, Up, Down, Left, Right, ctrl+c, shift+tab).
    key: NonBlankString,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateTerminalArgs {
    /// Absolute working directory on the Koma host. Omit to use Koma's default.
    cwd: Option<NonBlankString>,
    /// Append to this Sheet. Omit to use the active Sheet.
    sheet_id: Option<NonBlankString>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateWebArgs {
    /// URL to open on the Koma host.
    url: NonBlankString,
    /// Append to this Sheet. Omit to use the active Sheet.
    sheet_id: Option<NonBlankString>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateSheetArgs {
    /// Display name for the new Sheet.
    label: NonBlankString,
}

#[derive(Serialize)]
struct OkOutput {
    ok: bool,
}

#[derive(Serialize)]
struct OverviewOutput {
    sheets: Vec<crate::output::SheetOutput>,
}

#[derive(Serialize)]
struct WebReadOutput {
    koma_id: String,
    title: Option<String>,
    url: Option<String>,
    markdown: Option<String>,
    truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_offset: Option<usize>,
    total_chars: usize,
}

#[derive(Serialize)]
struct WebSnapshotOutput {
    koma_id: String,
    snapshot: Option<String>,
}

#[derive(Serialize)]
struct TerminalTextOutput {
    koma_id: String,
    text: String,
}

#[derive(Serialize)]
struct SheetIdOutput {
    sheet_id: String,
}

#[derive(Serialize)]
struct KomaIdOutput {
    koma_id: String,
}

#[derive(Serialize)]
struct WebKomaOutput {
    koma_id: String,
    url: Option<String>,
}

#[derive(Serialize)]
struct WebScriptOutput {
    result: Value,
}

struct ToolError {
    tool: &'static str,
    message: String,
}

impl IntoCallToolResult for ToolError {
    fn into_call_tool_result(self) -> Result<CallToolResponse, rmcp::ErrorData> {
        eprintln!(
            "{} MCP tool '{}' failed: {}",
            utc_timestamp(),
            self.tool,
            self.message
        );
        Ok(CallToolResult::error(vec![ContentBlock::text(self.message)]).into())
    }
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
        description = "List ordered Sheets and their Komas, including the active Sheet and focused Koma in each Sheet. Terminal Komas carry cwd when known; status (program state such as blocked/working, with kind) and unread_count appear when present.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn overview(&self) -> Result<CallToolResult, ToolError> {
        self.request_json(
            "overview",
            IpcCommand::Sheet(SheetCommand::Overview),
            |payload| match payload {
                IpcPayload::Overview { sheets } => Ok(OverviewOutput {
                    sheets: sheets
                        .into_iter()
                        .map(crate::output::SheetOutput::from)
                        .collect(),
                }),
                _ => Err("Unexpected response from Koma".into()),
            },
        )
        .await
    }

    #[tool(
        description = "Read the title, URL and Markdown of an open Web Koma (omits page nav/aside/header/footer unless within is set). Supports offset and max_chars pagination.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn read_page(
        &self,
        Parameters(args): Parameters<PageArgs>,
    ) -> Result<CallToolResult, ToolError> {
        let max_chars = args
            .max_chars
            .map_or(DEFAULT_READ_PAGE_MAX_CHARS, NonZeroUsize::get);
        let offset = args.offset.unwrap_or(0);
        self.request_json(
            "read_page",
            IpcCommand::Web(WebCommand::Read(WebReadArgs {
                koma_id: Some(args.koma_id.into_inner()),
                within: args.within.map(NonBlankString::into_inner),
            })),
            move |payload| match payload {
                IpcPayload::WebRead(page) => {
                    let (markdown, truncated, next_offset, total_chars) =
                        paginate_markdown(page.markdown, offset, max_chars);
                    Ok(WebReadOutput {
                        koma_id: page.koma_id,
                        title: page.title,
                        url: page.url,
                        markdown,
                        truncated,
                        next_offset,
                        total_chars,
                    })
                }
                _ => Err("Unexpected response from Koma".into()),
            },
        )
        .await
    }

    #[tool(
        description = "Capture a structured snapshot (headings, links, buttons, inputs with @eN refs) of an open Web Koma.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn snapshot_page(
        &self,
        Parameters(args): Parameters<SnapshotArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.request_json(
            "snapshot_page",
            IpcCommand::Web(WebCommand::Snapshot(WebSnapshotArgs {
                koma_id: Some(args.koma_id.into_inner()),
                within: args.within.map(NonBlankString::into_inner),
                full: args.full.unwrap_or(false),
            })),
            |payload| match payload {
                IpcPayload::WebSnapshot(page) => Ok(WebSnapshotOutput {
                    koma_id: page.koma_id,
                    snapshot: page.snapshot,
                }),
                _ => Err("Unexpected response from Koma".into()),
            },
        )
        .await
    }

    #[tool(
        description = "Read screen text or trailing lines from an open Terminal Koma.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn read_terminal(
        &self,
        Parameters(args): Parameters<TerminalArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.request_json(
            "read_terminal",
            IpcCommand::Terminal(TerminalCommand::Text(TerminalTextArgs {
                koma_id: Some(args.koma_id.into_inner()),
                lines: args.lines.map(NonZeroUsize::get),
                unwrap: args.unwrap.unwrap_or(false),
            })),
            |payload| match payload {
                IpcPayload::Text { koma_id, text } => Ok(TerminalTextOutput { koma_id, text }),
                _ => Err("Unexpected response from Koma".into()),
            },
        )
        .await
    }

    #[tool(
        description = "Capture the viewport of an open Web Koma and return it as a PNG image.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn screenshot_page(
        &self,
        Parameters(args): Parameters<KomaIdArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.screenshot(
            "screenshot_page",
            args.koma_id.into_inner(),
            |target| IpcCommand::Web(WebCommand::ScriptTarget(target)),
            |payload| match payload {
                IpcPayload::WebScriptTarget(target) => web_screenshot::capture_png_base64(&target),
                _ => Err("Expected a Web Koma screenshot target from Koma".into()),
            },
        )
        .await
    }

    #[tool(
        description = "Capture an open Terminal Koma and return it as a PNG image.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn screenshot_terminal(
        &self,
        Parameters(args): Parameters<KomaIdArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.screenshot(
            "screenshot_terminal",
            args.koma_id.into_inner(),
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
    #[tool(
        description = "Create a Terminal Koma and return its koma_id.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_terminal(
        &self,
        Parameters(args): Parameters<CreateTerminalArgs>,
    ) -> Result<CallToolResult, ToolError> {
        let cwd = match args.cwd {
            Some(cwd) => {
                let raw = cwd.into_inner();
                if !std::path::Path::new(&raw).is_absolute() {
                    return Err(ToolError {
                        tool: "create_terminal",
                        message: format!("cwd must be an absolute path: {raw}"),
                    });
                }
                Some(raw)
            }
            None => None,
        };
        self.request_json(
            "create_terminal",
            IpcCommand::Terminal(TerminalCommand::New(TerminalNewArgs {
                cwd,
                placement: args
                    .sheet_id
                    .map(|id| KomaPlacement::EndOf(id.into_inner())),
                ..Default::default()
            })),
            expect_koma_id,
        )
        .await
    }

    #[tool(
        description = "Open a URL in a new Web Koma, wait for it to load, and return its koma_id and URL.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn open_page(
        &self,
        Parameters(args): Parameters<CreateWebArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.request_json(
            "open_page",
            IpcCommand::Web(WebCommand::New(WebNewArgs {
                url: args.url.into_inner(),
                placement: args
                    .sheet_id
                    .map(|id| KomaPlacement::EndOf(id.into_inner())),
                wait: true,
                ..Default::default()
            })),
            |payload| match payload {
                IpcPayload::WebKoma(web) => Ok(WebKomaOutput {
                    koma_id: web.koma_id,
                    url: web.url,
                }),
                _ => Err("Unexpected response from Koma".into()),
            },
        )
        .await
    }

    #[tool(
        description = "Create an empty Sheet without switching to it and return its sheet_id.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_sheet(
        &self,
        Parameters(args): Parameters<CreateSheetArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.request_json(
            "create_sheet",
            IpcCommand::Sheet(SheetCommand::New {
                label: args.label.into_inner(),
                focus: false,
            }),
            |payload| match payload {
                IpcPayload::SheetId { sheet_id } => Ok(SheetIdOutput { sheet_id }),
                _ => Err("Unexpected response from Koma".into()),
            },
        )
        .await
    }

    #[tool(
        description = "Close the Koma with the given koma_id. Closing a terminal can interrupt its running process.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn close_koma(
        &self,
        Parameters(args): Parameters<KomaIdArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.request_json(
            "close_koma",
            IpcCommand::Koma(KomaCommand::Close {
                koma_id: args.koma_id.into_inner(),
            }),
            expect_koma_id,
        )
        .await
    }

    #[tool(
        description = "Close the Sheet with the given sheet_id. The Sheet must be empty.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn close_sheet(
        &self,
        Parameters(args): Parameters<SheetIdArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.request_json(
            "close_sheet",
            IpcCommand::Sheet(SheetCommand::Close(SheetCloseArgs {
                sheet_id: Some(args.sheet_id.into_inner()),
                force: false,
            })),
            |payload| match payload {
                IpcPayload::Ack => Ok(OkOutput { ok: true }),
                _ => Err("Unexpected response from Koma".into()),
            },
        )
        .await
    }

    #[tool(
        description = "Run a Node.js module as the server user with Playwright access to an open Web Koma. Returns its JSON result.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn run_web_script(
        &self,
        Parameters(args): Parameters<WebScriptArgs>,
    ) -> Result<CallToolResult, ToolError> {
        let script = args.script.into_inner();
        let timeout = args.timeout_seconds.map_or(
            web_script::DEFAULT_TIMEOUT,
            WebScriptTimeoutSeconds::into_duration,
        );
        let command = self
            .request(
                IpcCommand::Web(WebCommand::ScriptTarget(KomaTarget {
                    koma_id: Some(args.koma_id.into_inner()),
                })),
                |payload| match payload {
                    IpcPayload::WebScriptTarget(target) => {
                        web_script::command(Path::new("-"), target)
                    }
                    _ => Err("Expected a Web Koma script target from Koma".into()),
                },
            )
            .await
            .map_err(|message| ToolError {
                tool: "run_web_script",
                message,
            })?;
        let value = web_script::run_source(command, &script, timeout)
            .await
            .map_err(|message| ToolError {
                tool: "run_web_script",
                message,
            })?;
        json_text_result("run_web_script", &WebScriptOutput { result: value })
    }

    #[tool(
        description = "Send a command followed by Enter to an open Terminal Koma. Returns once sent. Use read_terminal to inspect output.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn run_terminal_command(
        &self,
        Parameters(args): Parameters<TerminalRunArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.request_json(
            "run_terminal_command",
            IpcCommand::Terminal(TerminalCommand::Run(KomaTextArgs {
                koma_id: Some(args.koma_id.into_inner()),
                text: args.command.into_inner(),
            })),
            expect_koma_id,
        )
        .await
    }

    #[tool(
        description = "Press a single key or modifier chord in an open Terminal Koma (e.g. Enter, Tab, Backspace, Esc, Space, Up, Down, Left, Right, Home, End, PageUp, PageDown, F1-F12, ctrl+c, shift+tab). Returns once sent. Use read_terminal to inspect output.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn press_terminal_key(
        &self,
        Parameters(args): Parameters<TerminalPressArgs>,
    ) -> Result<CallToolResult, ToolError> {
        self.request_json(
            "press_terminal_key",
            IpcCommand::Terminal(TerminalCommand::Press(KomaTextArgs {
                koma_id: Some(args.koma_id.into_inner()),
                text: args.key.into_inner(),
            })),
            expect_koma_id,
        )
        .await
    }
}

fn paginate_markdown(
    markdown: Option<String>,
    offset: usize,
    max_chars: usize,
) -> (Option<String>, bool, Option<usize>, usize) {
    let Some(text) = markdown else {
        return (None, false, None, 0);
    };
    let total_chars = text.chars().count();
    if offset >= total_chars {
        return (Some(String::new()), false, None, total_chars);
    }
    let slice: String = text.chars().skip(offset).take(max_chars).collect();
    let end = offset.saturating_add(max_chars).min(total_chars);
    let truncated = end < total_chars;
    let next_offset = truncated.then_some(end);
    (Some(slice), truncated, next_offset, total_chars)
}

fn json_text_result<T: Serialize>(
    tool: &'static str,
    value: &T,
) -> Result<CallToolResult, ToolError> {
    let text = serde_json::to_string(value).map_err(|error| ToolError {
        tool,
        message: format!("Failed to serialize response: {error}"),
    })?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

fn expect_koma_id(payload: IpcPayload) -> Result<KomaIdOutput, String> {
    match payload {
        IpcPayload::KomaId { koma_id } => Ok(KomaIdOutput { koma_id }),
        _ => Err("Expected a Koma ID from Koma".into()),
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

    async fn request_json<T: Serialize + Send + 'static>(
        &self,
        tool: &'static str,
        command: IpcCommand,
        handle: impl FnOnce(IpcPayload) -> Result<T, String> + Send + 'static,
    ) -> Result<CallToolResult, ToolError> {
        let output = self
            .request(command, handle)
            .await
            .map_err(|message| ToolError { tool, message })?;
        json_text_result(tool, &output)
    }

    async fn screenshot(
        &self,
        tool: &'static str,
        koma_id: String,
        command: impl FnOnce(KomaTarget) -> IpcCommand,
        capture: impl FnOnce(IpcPayload) -> Result<String, String> + Send + 'static,
    ) -> Result<CallToolResult, ToolError> {
        self.request(
            command(KomaTarget {
                koma_id: Some(koma_id),
            }),
            capture,
        )
        .await
        .map(|data| CallToolResult::success(vec![ContentBlock::image(data, "image/png")]))
        .map_err(|message| ToolError { tool, message })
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
