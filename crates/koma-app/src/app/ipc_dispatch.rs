//! IPC request dispatch for `App` (runs on the UI thread via `SignalToUI`).

use std::sync::mpsc::SyncSender;

use koma_core::model::{Koma, KomaContent, KomaId, SheetId, SheetState};
use koma_ipc::protocol::{
    IpcCommand, IpcPayload, IpcResponse, KomaPlacement, KomaSummary, KomaSummaryContent,
    TerminalCommand, TerminalScreenshotArgs, WorkspaceCommand,
};
use makepad_widgets::*;

use crate::runtime::ipc_server::PendingIpc;

use super::feature::screenshot::TerminalScreenshotOutput;
use super::feature::web::latest_web_url_with;
use super::feature::{profile, web::views::is_local_html_url};
use super::App;

pub(super) type IpcReply = SyncSender<IpcResponse>;

#[expect(
    clippy::needless_pass_by_value,
    reason = "takes ownership of one-shot reply channel"
)]
pub(super) fn send_result(reply: IpcReply, result: Result<IpcPayload, String>) {
    let _ = reply.send(match result {
        Ok(payload) => IpcResponse::Ok(payload),
        Err(err) => IpcResponse::err(err),
    });
}

pub(super) fn validate_koma_api_url(enabled: bool, url: &str) -> Result<(), String> {
    if enabled && !is_local_html_url(url) {
        return Err("--koma-api requires a local .html or .htm file".into());
    }
    Ok(())
}

impl App {
    pub(super) fn summarize_koma(&self, sheet: &SheetState, koma: &Koma) -> KomaSummary {
        let content = match &koma.content {
            KomaContent::Terminal { .. } => KomaSummaryContent::Terminal,
            KomaContent::Web { url, .. } => KomaSummaryContent::Web {
                url: latest_web_url_with(&self.web_runtime().borrow(), koma)
                    .unwrap_or_else(|| url.clone()),
            },
        };
        KomaSummary {
            id: koma.id.to_string(),
            label: koma.label.clone(),
            content,
            is_focused: sheet.focused_koma_id.as_ref() == Some(&koma.id),
        }
    }

    pub(super) fn drain_ipc(&mut self, cx: &mut Cx) {
        let mut pending = Vec::new();
        if let Some(ipc) = &self.ipc {
            while let Some(item) = ipc.try_recv() {
                pending.push(item);
            }
        }
        for item in pending {
            self.handle_ipc_request(cx, item);
        }
    }

    fn handle_ipc_request(&mut self, cx: &mut Cx, pending: PendingIpc) {
        let PendingIpc { req, reply } = pending;
        let caller = req.caller_koma_id.map(KomaId::from);
        let caller = caller.as_ref();
        match req.command {
            IpcCommand::Koma(cmd) => send_result(reply, self.dispatch_koma(cx, cmd, caller)),
            IpcCommand::Sheet(cmd) => send_result(reply, self.dispatch_sheet(cx, cmd)),
            IpcCommand::Web(cmd) => self.dispatch_web(cx, cmd, caller, reply),
            IpcCommand::Terminal(cmd) => self.dispatch_terminal(cx, cmd, caller, reply),
            IpcCommand::Drawer(cmd) => send_result(reply, self.dispatch_drawer(cx, cmd)),
            IpcCommand::Notification(cmd) => {
                send_result(reply, self.dispatch_notification(cx, cmd, caller));
            }
            IpcCommand::Status(cmd) => send_result(reply, self.dispatch_status(cmd)),
            IpcCommand::Workspace(cmd) => self.dispatch_workspace(cx, cmd, reply),
        }
    }

    fn dispatch_terminal(
        &mut self,
        cx: &mut Cx,
        cmd: TerminalCommand,
        caller: Option<&KomaId>,
        reply: IpcReply,
    ) {
        match cmd {
            TerminalCommand::Screenshot(TerminalScreenshotArgs { koma_id, path }) => {
                self.dispatch_terminal_screenshot(
                    cx,
                    koma_id,
                    TerminalScreenshotOutput::File(path),
                    caller,
                    reply,
                );
            }
            TerminalCommand::ScreenshotPng(target) => {
                self.dispatch_terminal_screenshot(
                    cx,
                    target.koma_id,
                    TerminalScreenshotOutput::Inline,
                    caller,
                    reply,
                );
            }
            cmd => send_result(reply, self.dispatch_terminal_sync(cx, cmd, caller)),
        }
    }

    fn dispatch_workspace(&mut self, cx: &mut Cx, cmd: WorkspaceCommand, reply: IpcReply) {
        match cmd {
            WorkspaceCommand::Health => {
                let _ = reply.send(IpcResponse::ok());
            }
            WorkspaceCommand::Inspect => {
                let _ = reply.send(IpcResponse::Ok(IpcPayload::WorkspaceEndpoint(
                    self.workspace_endpoint(),
                )));
            }
            WorkspaceCommand::ProfileList => {
                send_result(
                    reply,
                    profile::list().map(|ids| IpcPayload::ProfileList {
                        profiles: ids.into_iter().map(|id| id.to_string()).collect(),
                    }),
                );
            }
            WorkspaceCommand::ProfileOpen { id } => {
                self.open_profile(cx, profile::ProfileId::parse(&id), false, move |result| {
                    send_result(reply, result.map(IpcPayload::WorkspaceEndpoint));
                });
            }
            WorkspaceCommand::ProfileNew { id } => {
                self.open_profile(cx, profile::ProfileId::parse(&id), true, move |result| {
                    send_result(reply, result.map(IpcPayload::WorkspaceEndpoint));
                });
            }
            WorkspaceCommand::ProfileActivate { id } => {
                let result = if self
                    .current_profile_id()
                    .is_some_and(|current| current.as_str() == id)
                {
                    self.ui.window(cx, ids!(main_window)).show(cx);
                    Ok(IpcPayload::Ack)
                } else {
                    Err("IPC endpoint belongs to a different Profile".into())
                };
                send_result(reply, result);
            }
            WorkspaceCommand::Private => {
                self.spawn_private_workspace(cx, move |result| {
                    send_result(reply, result.map(IpcPayload::WorkspaceEndpoint));
                });
            }
            WorkspaceCommand::SettingsReload => {
                let result = self.reload_configs(cx).map(|()| {
                    self.show_toast(cx, "Reloaded config");
                    IpcPayload::Ack
                });
                send_result(reply, result);
            }
        }
    }

    pub(super) fn resolve_placement(
        &self,
        placement: &KomaPlacement,
    ) -> Result<(usize, usize), String> {
        let mut sheets = self.state.sheets().iter().enumerate();
        match placement {
            KomaPlacement::EndOf(id) => {
                let id = SheetId::from(id.as_str());
                sheets
                    .find(|(_, sheet)| sheet.id == id)
                    .map(|(index, sheet)| (index, sheet.komas.len()))
                    .ok_or_else(|| format!("Sheet not found: {id}"))
            }
            KomaPlacement::LeftOf(id) | KomaPlacement::RightOf(id) => {
                let id = KomaId::from(id.as_str());
                let offset = usize::from(matches!(placement, KomaPlacement::RightOf(_)));
                sheets
                    .find_map(|(index, sheet)| {
                        sheet
                            .komas
                            .iter()
                            .position(|koma| koma.id == id)
                            .map(|position| (index, position + offset))
                    })
                    .ok_or_else(|| format!("Koma not found: {id}"))
            }
        }
    }
}
