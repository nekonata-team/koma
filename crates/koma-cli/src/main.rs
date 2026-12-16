//! `koma` CLI communicating with `koma-app` via IPC.

#![expect(
    clippy::print_stdout,
    reason = "koma CLI writes command output to stdout"
)]

use std::io::IsTerminal;
use std::num::NonZeroU64;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use clap::Parser;
use koma_ipc::protocol::{
    DrawerItemContent, IpcCommand, IpcPayload, IpcRequest, IpcResponse, KomaCommand, KomaSummary,
    KomaSummaryContent, StatusCommand, StatusListArgs, StatusSummary, WorkspaceCommand,
};
use koma_ipc::transport::{resolve_socket_path, send_request};

mod args;
mod mcp;
mod output;
mod web_screenshot;
mod web_script;
mod workspace;

use args::{Args, CliAction, CliEnv};

fn resolve_editor(visual: Option<&str>, editor: Option<&str>) -> String {
    for candidate in [visual, editor] {
        if let Some(val) = candidate.map(str::trim).filter(|s| !s.is_empty()) {
            return val.to_string();
        }
    }
    if cfg!(windows) {
        "notepad".into()
    } else {
        "vi".into()
    }
}

fn run_settings(path_only: bool, json: bool) -> Result<(), String> {
    let path = koma_ipc::workspaces::config_path()
        .ok_or_else(|| "HOME is not set and KOMA_CONFIG is empty".to_string())?;
    if path_only {
        if json {
            output::print_json(&serde_json::json!({
                "path": path.display().to_string(),
            }))?;
        } else {
            println!("{}", path.display());
        }
        return Ok(());
    }

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    if !path.exists() {
        std::fs::write(&path, "# Koma configuration\n")
            .map_err(|e| format!("Failed to create {}: {e}", path.display()))?;
    }

    let metadata = std::fs::metadata(&path)
        .map_err(|e| format!("Failed to inspect {}: {e}", path.display()))?;
    if metadata.permissions().readonly() {
        return Err(format!(
            "Configuration file is read-only: {}",
            path.display()
        ));
    }

    let visual = std::env::var("VISUAL").ok();
    let editor = std::env::var("EDITOR").ok();
    let editor_cmd = resolve_editor(visual.as_deref(), editor.as_deref());
    let mut parts = editor_cmd.split_whitespace();
    let bin = parts
        .next()
        .ok_or_else(|| "Resolved editor command is empty".to_string())?;
    let status = Command::new(bin)
        .args(parts)
        .arg(&path)
        .status()
        .map_err(|e| format!("Failed to launch '{editor_cmd}': {e}"))?;
    if !status.success() {
        return Err(format!("Editor exited with status {status}"));
    }
    Ok(())
}

fn send_cli_request(
    socket_override: Option<&str>,
    mut req: IpcRequest,
) -> Result<IpcResponse, String> {
    let sock = resolve_socket_path(socket_override);
    if socket_override.is_some() && sock != resolve_socket_path(None) {
        req.caller_koma_id = None;
        req.profile_id = None;
    }
    send_request(&sock, &req)
}

fn run(args: Args) -> Result<(), String> {
    let json = args.json || !std::io::stdout().is_terminal();
    let socket_override = args.socket.clone();
    match args.into_action(CliEnv::from_process())? {
        CliAction::Settings { path_only } => run_settings(path_only, json),
        CliAction::SettingsReloadAll => {
            workspace::reload_all()?;
            if json {
                output::print_json(&output::ok_json())
            } else {
                print_ipc_payload(IpcPayload::Ack, false)
            }
        }
        CliAction::WorkspaceList => workspace::list(json),
        CliAction::Mcp {
            port,
            profile_id,
            enable_unsafe_tools,
        } => mcp::run(port, socket_override, profile_id, enable_unsafe_tools),
        CliAction::WebScript {
            request,
            file,
            timeout,
        } => {
            let resp = send_cli_request(socket_override.as_deref(), request)?;
            match resp.into_result()? {
                IpcPayload::WebScriptTarget(target) => web_script::run(&file, timeout, target),
                _ => Err("Expected a Web Koma script target from Koma".into()),
            }
        }
        CliAction::WebScreenshot { request, output } => {
            let resp = send_cli_request(socket_override.as_deref(), request)?;
            let IpcPayload::WebScriptTarget(target) = resp.into_result()? else {
                return Err("Expected a Web Koma target from Koma".into());
            };
            let path = web_screenshot::capture(output.as_deref(), &target)?;
            let path_str = path.display().to_string();
            if json {
                output::print_json(&serde_json::json!({
                    "koma_id": target.koma_id,
                    "path": path_str,
                }))?;
            } else {
                println!("{path_str}");
            }
            Ok(())
        }
        CliAction::StatusWait {
            env,
            koma_id,
            states,
            timeout,
        } => {
            let summary = wait_for_status(
                &koma_id,
                &states,
                timeout,
                STATUS_WAIT_POLL_INTERVAL,
                |command| {
                    send_cli_request(socket_override.as_deref(), env.clone().request(command))?
                        .into_result()
                },
            )?;
            if json {
                output::print_json(&output::StatusOutput::from(summary))?;
            } else {
                print_status_summary(&summary);
            }
            Ok(())
        }
        CliAction::Ipc(req) => {
            let is_health = matches!(req.command, IpcCommand::Workspace(WorkspaceCommand::Health));
            let payload = send_cli_request(socket_override.as_deref(), req)?.into_result()?;
            if json {
                let value = output::payload_json(payload)?;
                return output::print_json(&value);
            }
            print_ipc_payload(payload, is_health)
        }
    }
}

fn print_ipc_payload(payload: IpcPayload, is_health: bool) -> Result<(), String> {
    match payload {
        IpcPayload::Ack => {
            if is_health {
                println!("healthy");
            } else {
                println!("ok");
            }
        }
        IpcPayload::ProfileList { profiles } => {
            for id in profiles {
                println!("{id}");
            }
        }
        IpcPayload::WorkspaceEndpoint(endpoint) => println!("{}", endpoint.socket),
        IpcPayload::Overview { sheets } => {
            for sheet in sheets {
                let mark = if sheet.is_active { "*" } else { " " };
                println!("{mark} {} ({})", sheet.label, sheet.id);
                for b in sheet.komas {
                    print_koma("    ", b);
                }
            }
        }
        IpcPayload::KomaList { komas, .. } => {
            for koma in komas {
                print_koma("", koma);
            }
        }
        IpcPayload::KomaFocused(data) => {
            if let Some(koma) = data.koma {
                print_koma("", koma);
            }
        }
        IpcPayload::KomaExists { exists, .. } => println!("{exists}"),
        IpcPayload::KomaResized { width, .. } => println!("{width}"),
        IpcPayload::KomaResizedAll { width, count, .. } => {
            let unit = if count == 1 { "koma" } else { "komas" };
            println!("Resized {count} {unit} to {width}");
        }
        IpcPayload::SheetList { sheets } => {
            for sheet in sheets {
                let active = if sheet.is_active { "*" } else { " " };
                println!(
                    "{active} {} ({}, {} komas)",
                    sheet.label, sheet.id, sheet.koma_count
                );
            }
        }
        IpcPayload::SheetId { sheet_id } => println!("{sheet_id}"),
        IpcPayload::PresetList { presets } => {
            for p in presets {
                let kind = if p.personal { "personal" } else { "config" };
                println!("[{kind}] {}: {}", p.name, p.komas.join(", "));
            }
        }
        IpcPayload::WebKoma(data) => {
            if let Some(url) = data.url {
                println!("{} -> {url}", data.koma_id);
            } else {
                println!("{}", data.koma_id);
            }
        }
        IpcPayload::KomaId { koma_id } => println!("{koma_id}"),
        IpcPayload::WebUrl { url, .. } => println!("{url}"),
        IpcPayload::WebEval { value, .. } => println!("{value}"),
        IpcPayload::WebSnapshot(data) => println!("{}", data.snapshot.unwrap_or_default()),
        IpcPayload::WebScriptTarget(_) => return Err("Unexpected Web Koma script target".into()),
        IpcPayload::WebRead(data) => println!("{}", data.markdown.unwrap_or_default()),
        IpcPayload::Text { text, .. } => println!("{text}"),
        IpcPayload::TerminalScreenshot { path, .. } => println!("{path}"),
        IpcPayload::TerminalScreenshotPng { .. } => {
            return Err("Unexpected inline terminal screenshot".into())
        }
        IpcPayload::DrawerList { items } => {
            for item in items {
                let (kind, detail) = match item.content {
                    DrawerItemContent::Terminal { cwd } => ("terminal", cwd),
                    DrawerItemContent::Web { url } => ("web", Some(url)),
                };
                let extra = detail.map(|s| format!(" -> {s}")).unwrap_or_default();
                println!("[{kind}: {} ({}){extra}]", item.label, item.id);
            }
        }
        IpcPayload::NotificationList { notifications } => {
            for n in notifications {
                let mark = if n.unread { "*" } else { " " };
                println!("{mark} {} [{}] {}: {}", n.id, n.koma_id, n.title, n.body);
            }
        }
        IpcPayload::StatusList { statuses } => {
            for s in statuses {
                print_status_summary(&s);
            }
        }
        IpcPayload::PresetSaved { .. }
        | IpcPayload::PresetApplied { .. }
        | IpcPayload::NotificationSent { .. }
        | IpcPayload::BenchSpawnWebs { .. } => println!("ok"),
    }
    Ok(())
}

const STATUS_WAIT_POLL_INTERVAL: Duration = Duration::from_millis(200);

fn wait_for_status(
    koma_id: &str,
    states: &[String],
    timeout: Option<NonZeroU64>,
    poll_interval: Duration,
    mut send: impl FnMut(IpcCommand) -> Result<IpcPayload, String>,
) -> Result<StatusSummary, String> {
    let deadline = timeout.map(|secs| Instant::now() + Duration::from_secs(secs.get()));
    loop {
        let payload = send(IpcCommand::Status(StatusCommand::List(StatusListArgs {
            state: None,
            koma_id: Some(koma_id.to_string()),
            limit: None,
        })))?;
        let IpcPayload::StatusList { statuses } = payload else {
            return Err("Expected status list response from Koma".into());
        };

        if let Some(summary) = statuses.into_iter().find(|s| s.koma_id == koma_id) {
            if states.iter().any(|wanted| wanted == &summary.state) {
                return Ok(summary);
            }
        } else {
            let exists_payload = send(IpcCommand::Koma(KomaCommand::Exists {
                koma_id: koma_id.to_string(),
            }))?;
            let IpcPayload::KomaExists { exists, .. } = exists_payload else {
                return Err("Expected koma existence response from Koma".into());
            };
            if !exists {
                return Err(format!("Koma {koma_id} does not exist"));
            }
        }

        let wait_duration = match deadline {
            Some(limit) => {
                let now = Instant::now();
                if now >= limit {
                    return Err(format!(
                        "Timed out waiting for Koma {koma_id} status ({})",
                        states.join(", ")
                    ));
                }
                poll_interval.min(limit.saturating_duration_since(now))
            }
            None => poll_interval,
        };
        std::thread::sleep(wait_duration);
    }
}

fn print_status_summary(s: &StatusSummary) {
    let mut tag = s.state.clone();
    if let Some(kind) = &s.kind {
        tag.push(':');
        tag.push_str(kind);
    }
    if let Some(progress) = s.progress {
        tag.push_str(&format!(" {progress}%"));
    }
    let note = if !s.message.is_empty() {
        s.message.as_str()
    } else {
        s.title.as_str()
    };
    if note.is_empty() {
        println!(
            "[{tag}] {} ({} / {})",
            s.koma_id, s.sheet_label, s.koma_label
        );
    } else {
        println!(
            "[{tag}] {} ({} / {}) — {note}",
            s.koma_id, s.sheet_label, s.koma_label
        );
    }
}

fn print_koma(indent: &str, koma: KomaSummary) {
    let focus = if koma.is_focused { "*" } else { "" };
    let (kind, extra) = match koma.content {
        KomaSummaryContent::Terminal => ("terminal", String::new()),
        KomaSummaryContent::Web { url } => ("web", format!(" -> {url}")),
    };
    println!(
        "{indent}[{kind}: {}{} ({}){extra}]",
        koma.label, focus, koma.id
    );
}

fn main() -> ExitCode {
    let args = match Args::try_parse().and_then(Args::validate) {
        Ok(args) => args,
        Err(err) => {
            let status = if err.use_stderr() {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            };
            let _ = err.print();
            return status;
        }
    };
    if let Err(err) = run(args) {
        eprintln!("{err}");
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status_summary(koma_id: &str, state: &str) -> StatusSummary {
        StatusSummary {
            koma_id: koma_id.into(),
            sheet_id: "s1".into(),
            sheet_label: "Main".into(),
            koma_label: "Shell".into(),
            cwd: None,
            id: "job-1".into(),
            state: state.into(),
            kind: None,
            progress: None,
            app: "codex".into(),
            title: "Build".into(),
            message: String::new(),
        }
    }

    #[test]
    fn resolves_editor() {
        assert_eq!(resolve_editor(Some("nvim"), Some("vi")), "nvim");
        assert_eq!(resolve_editor(Some("  "), Some("hx")), "hx");
    }

    #[test]
    fn wait_for_status_polls_until_matching_state() {
        let mut step = 0;
        let states = vec!["done".into(), "blocked".into(), "error".into()];
        let result = wait_for_status("k1", &states, None, Duration::from_millis(1), |cmd| {
            step += 1;
            match (step, cmd) {
                (1, IpcCommand::Status(StatusCommand::List(_))) => Ok(IpcPayload::StatusList {
                    statuses: vec![status_summary("k1", "working")],
                }),
                (2, IpcCommand::Status(StatusCommand::List(_))) => {
                    Ok(IpcPayload::StatusList { statuses: vec![] })
                }
                (3, IpcCommand::Koma(KomaCommand::Exists { .. })) => Ok(IpcPayload::KomaExists {
                    koma_id: "k1".into(),
                    exists: true,
                }),
                (4, IpcCommand::Status(StatusCommand::List(_))) => Ok(IpcPayload::StatusList {
                    statuses: vec![status_summary("k1", "done")],
                }),
                other => panic!("unexpected call: {other:?}"),
            }
        })
        .unwrap();

        assert_eq!(result.state, "done");
        assert_eq!(step, 4);
    }

    #[test]
    fn wait_for_status_errors_when_koma_missing() {
        let states = vec!["done".into()];
        let err =
            wait_for_status(
                "missing",
                &states,
                None,
                Duration::from_millis(1),
                |cmd| match cmd {
                    IpcCommand::Status(StatusCommand::List(_)) => {
                        Ok(IpcPayload::StatusList { statuses: vec![] })
                    }
                    IpcCommand::Koma(KomaCommand::Exists { .. }) => Ok(IpcPayload::KomaExists {
                        koma_id: "missing".into(),
                        exists: false,
                    }),
                    other => panic!("unexpected call: {other:?}"),
                },
            )
            .unwrap_err();

        assert!(err.contains("missing"));
    }

    #[test]
    fn wait_for_status_times_out() {
        let states = vec!["done".into()];
        let err = wait_for_status(
            "k1",
            &states,
            Some(NonZeroU64::new(1).unwrap()),
            Duration::from_millis(200),
            |cmd| match cmd {
                IpcCommand::Status(StatusCommand::List(_)) => Ok(IpcPayload::StatusList {
                    statuses: vec![status_summary("k1", "working")],
                }),
                other => panic!("unexpected call: {other:?}"),
            },
        )
        .unwrap_err();

        assert!(err.contains("Timed out"));
    }
}
