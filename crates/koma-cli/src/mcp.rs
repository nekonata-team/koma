use std::{borrow::Cow, net::Ipv4Addr, num::NonZeroUsize};

use koma_ipc::protocol::{
    IpcCommand, IpcPayload, KomaSummaryContent, SheetCommand, TerminalCommand, TerminalTextArgs,
    WebCommand, WebReadArgs,
};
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

use crate::{send_cli_request, CliEnv};

#[cfg(all(test, unix))]
mod tests;

#[derive(Deserialize, schemars::JsonSchema)]
struct PageArgs {
    /// Web Koma ID from overview.
    koma_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct TerminalArgs {
    /// Terminal Koma ID from overview.
    koma_id: String,
    /// Number of trailing lines to read. Omit to read the visible screen.
    lines: Option<NonZeroUsize>,
}

struct KomaMcp {
    socket: Option<String>,
    profile_id: Option<String>,
}

#[tool_router]
impl KomaMcp {
    #[tool(
        description = "List ordered Sheets and their Komas, including the active Sheet and focused Koma in each Sheet."
    )]
    async fn overview(&self) -> CallToolResult {
        self.read(IpcCommand::Sheet(SheetCommand::Overview)).await
    }

    #[tool(description = "Read the title, URL and Markdown of an open Web Koma.")]
    async fn read_page(&self, Parameters(args): Parameters<PageArgs>) -> CallToolResult {
        self.read(IpcCommand::Web(WebCommand::Read(WebReadArgs {
            koma_id: Some(args.koma_id),
            within: None,
        })))
        .await
    }

    #[tool(description = "Read screen text or trailing lines from an open Terminal Koma.")]
    async fn read_terminal(&self, Parameters(args): Parameters<TerminalArgs>) -> CallToolResult {
        self.read(IpcCommand::Terminal(TerminalCommand::Text(
            TerminalTextArgs {
                koma_id: Some(args.koma_id),
                lines: args.lines.map(NonZeroUsize::get),
            },
        )))
        .await
    }

    async fn read(&self, command: IpcCommand) -> CallToolResult {
        let socket = self.socket.clone();
        let env = CliEnv {
            caller_koma_id: None,
            profile_id: self.profile_id.clone(),
        };
        let result = tokio::task::spawn_blocking(move || {
            let response = send_cli_request(socket.as_deref(), env.request(command))?;
            format_payload(response.into_result()?)
        })
        .await;

        match result {
            Ok(Ok(value)) => CallToolResult::structured(value),
            Ok(Err(error)) => CallToolResult::error(vec![ContentBlock::text(error)]),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error.to_string())]),
        }
    }
}

#[tool_handler]
impl ServerHandler for KomaMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("koma", env!("CARGO_PKG_VERSION")))
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[ProtocolVersion::V_2026_07_28])
    }
}

fn format_payload(payload: IpcPayload) -> Result<Value, String> {
    match payload {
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
        IpcPayload::Text { koma_id, text } => Ok(json!({ "koma_id": koma_id, "text": text })),
        _ => Err("Unexpected response from Koma".into()),
    }
}

fn router(socket: Option<String>, profile_id: Option<String>) -> axum::Router {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_stateless_protocol_metadata_required(true)
        .with_json_response(true)
        .enforce_origin_validation();
    let service = StreamableHttpService::new(
        move || {
            Ok(KomaMcp {
                socket: socket.clone(),
                profile_id: profile_id.clone(),
            })
        },
        LocalSessionManager::default().into(),
        config,
    );
    axum::Router::new().route_service("/mcp", service)
}

pub(super) fn run(
    port: u16,
    socket: Option<String>,
    profile_id: Option<String>,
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
        axum::serve(listener, router(socket, profile_id))
            .await
            .map_err(|error| format!("MCP server failed: {error}"))
    })
}
