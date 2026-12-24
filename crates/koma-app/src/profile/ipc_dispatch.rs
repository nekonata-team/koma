//! Session IPC dispatch and runtime replies.

use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{
    derive_cwd_label, expand_tilde, status_kind_str, status_state_str, DesktopSession,
    DesktopTerminalLaunch, Profile,
};
use crate::koma_header::home_dir;
use crate::runtime::ipc_server::PendingIpc;
use crate::web_bridge::{
    build_koma_click_expr, build_koma_fill_expr, build_koma_press_expr, build_koma_read_expr,
    build_koma_scroll_expr, build_koma_snapshot_expr, build_koma_text_expr, parse_action_response,
    parse_read_response, parse_snapshot_response, parse_text_response, validate_koma_api_url,
};
use crate::workspace::{
    core_placement, dispatch_koma_command, dispatch_sheet_command, execute_workspace_command,
    WorkspaceCommand as AppWorkspaceCommand,
};
use koma_core::input::{parse_open_koma_input_with_engine, resolve_web_url_with_engine, KomaInput};
use koma_core::model::{
    InputMode, InsertKomaOptions, KomaContent, KomaId, KomaInsertFocus, NotificationId, ProfileId,
    ProgramStatusState, VimiumOverride,
};
use koma_ipc::protocol::{
    DrawerCommand, DrawerItemContent, DrawerItemSummary, DrawerKeepArgs, IpcCommand, IpcPayload,
    IpcResponse, KomaTarget, KomaTextArgs, NotificationCommand, NotificationListArgs,
    NotificationSendArgs, NotificationSummary, StatusCommand, StatusListArgs, StatusSummary,
    TerminalCommand, TerminalNewArgs, TerminalScreenshotArgs, TerminalTextArgs, WebClickArgs,
    WebCommand, WebEvalArgs, WebFillArgs, WebKomaData, WebNavigateArgs, WebNewArgs, WebReadArgs,
    WebReloadArgs, WebScriptTargetData, WebSnapshotArgs, WorkspaceCommand, WorkspaceEndpoint,
};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopTerminalIpcRequest {
    pub request_id: u64,
    pub op: String,
    pub koma_id: String,
    pub cwd: Option<String>,
    pub text: Option<String>,
    pub lines: Option<u32>,
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopWebIpcRequest {
    pub request_id: u64,
    pub op: String,
    pub koma_id: String,
    pub url: Option<String>,
    pub script: Option<String>,
    pub target: Option<String>,
    pub text: Option<String>,
    pub within: Option<String>,
    pub full: bool,
    pub wait: bool,
    pub koma_api: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopEventBatch {
    pub focus_window: bool,
    pub state_changed: bool,
    pub config_reloaded: bool,
    pub toast: Option<String>,
    pub handled_requests: usize,
    pub terminal_launches: Vec<DesktopTerminalLaunch>,
    pub terminal_requests: Vec<DesktopTerminalIpcRequest>,
    pub web_requests: Vec<DesktopWebIpcRequest>,
}

#[derive(Clone, Debug)]
enum RuntimeReplyKind {
    KomaId,
    WebKoma { fallback_url: Option<String> },
    WebUrl,
    WebEval,
    WebSnapshot,
    WebRead,
    WebText,
    WebAction,
    WebScriptTarget,
    TerminalText,
    TerminalScreenshot,
    TerminalScreenshotPng,
}

pub(super) struct PendingRuntimeReply {
    koma_id: KomaId,
    kind: RuntimeReplyKind,
    reply: mpsc::SyncSender<IpcResponse>,
}

impl DesktopSession {
    pub fn poll_events(&mut self) -> DesktopEventBatch {
        let mut batch = DesktopEventBatch::default();

        let mut pending_items = Vec::new();
        if let Some(ipc) = self.ipc.as_ref() {
            while let Some(pending) = ipc.try_recv() {
                pending_items.push(pending);
            }
        }

        for pending in pending_items {
            batch.handled_requests += 1;
            if self.released {
                let _ = pending
                    .reply
                    .send(IpcResponse::err("Desktop session is shutting down"));
                continue;
            }
            self.dispatch_pending_ipc(pending, &mut batch);
        }

        if batch.state_changed {
            self.save_state_logged();
        }
        if batch.toast.is_none() {
            if let Ok(mut queue) = self.pending_toasts.lock() {
                batch.toast = queue.pop_front();
            }
        }

        batch
    }

    pub fn resolve_ipc_request(
        &mut self,
        request_id: u64,
        ok: bool,
        value: Option<String>,
        secondary: Option<String>,
        error: Option<String>,
    ) -> bool {
        let Some(pending) = self.pending_replies.remove(&request_id) else {
            return false;
        };
        if self.released {
            let _ = pending
                .reply
                .send(IpcResponse::err("Desktop session is shutting down"));
            return true;
        }
        let resp = if !ok {
            IpcResponse::err(error.unwrap_or_else(|| "Desktop IPC request failed".to_owned()))
        } else {
            let koma_id = pending.koma_id;
            match pending.kind {
                RuntimeReplyKind::KomaId => IpcResponse::Ok(IpcPayload::KomaId {
                    koma_id: koma_id.into_string(),
                }),
                RuntimeReplyKind::WebKoma { fallback_url } => {
                    let url = value.filter(|u| !u.is_empty()).or(fallback_url);
                    if let Some(ref resolved_url) = url {
                        let title = secondary.filter(|t| !t.is_empty());
                        if self
                            .state
                            .update_koma_url(&koma_id, resolved_url.clone(), title)
                        {
                            self.save_state_logged();
                        }
                    }
                    IpcResponse::Ok(IpcPayload::WebKoma(WebKomaData {
                        koma_id: koma_id.into_string(),
                        url,
                    }))
                }
                RuntimeReplyKind::WebUrl => IpcResponse::Ok(IpcPayload::WebUrl {
                    koma_id: koma_id.into_string(),
                    url: value.unwrap_or_default(),
                    title: secondary.unwrap_or_default(),
                }),
                RuntimeReplyKind::WebEval => IpcResponse::Ok(IpcPayload::WebEval {
                    koma_id: koma_id.into_string(),
                    value: value.unwrap_or_else(|| "null".to_owned()),
                }),
                RuntimeReplyKind::WebSnapshot => {
                    parse_snapshot_response(koma_id, value.as_deref().unwrap_or(""))
                }
                RuntimeReplyKind::WebRead => {
                    parse_read_response(koma_id, value.as_deref().unwrap_or(""))
                }
                RuntimeReplyKind::WebText => {
                    parse_text_response(koma_id, value.as_deref().unwrap_or(""))
                }
                RuntimeReplyKind::WebAction => {
                    parse_action_response(koma_id, value.as_deref().unwrap_or(""))
                }
                RuntimeReplyKind::WebScriptTarget => {
                    let port: u16 = secondary
                        .as_deref()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                    let target_id = value.unwrap_or_default();
                    if port == 0 || target_id.is_empty() {
                        IpcResponse::err("Remote debugging target is unavailable")
                    } else {
                        IpcResponse::Ok(IpcPayload::WebScriptTarget(WebScriptTargetData {
                            koma_id: koma_id.into_string(),
                            port,
                            target_id,
                        }))
                    }
                }
                RuntimeReplyKind::TerminalText => IpcResponse::Ok(IpcPayload::Text {
                    koma_id: koma_id.into_string(),
                    text: value.unwrap_or_default(),
                }),
                RuntimeReplyKind::TerminalScreenshot => {
                    IpcResponse::Ok(IpcPayload::TerminalScreenshot {
                        koma_id: koma_id.into_string(),
                        path: value.unwrap_or_default(),
                    })
                }
                RuntimeReplyKind::TerminalScreenshotPng => {
                    IpcResponse::Ok(IpcPayload::TerminalScreenshotPng {
                        base64: value.unwrap_or_default(),
                    })
                }
            }
        };
        let _ = pending.reply.send(resp);
        true
    }

    fn alloc_request_id(&mut self) -> u64 {
        let id = self.next_request_id;
        self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
        id
    }

    fn matches_target_profile(&self, expected: &str) -> bool {
        self.info.profile_id.as_deref() == Some(expected) || self.info.session_id == expected
    }

    fn cancel_pending_for_missing_komas(&mut self) {
        let missing: Vec<u64> = self
            .pending_replies
            .iter()
            .filter(|(_, p)| self.state.koma_by_id(&p.koma_id).is_none())
            .map(|(id, _)| *id)
            .collect();
        for id in missing {
            if let Some(pending) = self.pending_replies.remove(&id) {
                let _ = pending.reply.send(IpcResponse::err(format!(
                    "Koma closed: {}",
                    pending.koma_id
                )));
            }
        }
    }

    fn dispatch_pending_ipc(&mut self, pending: PendingIpc, batch: &mut DesktopEventBatch) {
        let PendingIpc { req, reply } = pending;
        if let Some(expected_profile) = req.profile_id.as_deref() {
            if !self.matches_target_profile(expected_profile) {
                let _ = reply.send(IpcResponse::err(format!(
                    "IPC endpoint belongs to a different Profile (expected {expected_profile}, got {})",
                    self.info
                        .profile_id
                        .as_deref()
                        .unwrap_or(&self.info.session_id)
                )));
                return;
            }
        }

        let caller = req.caller_koma_id.map(KomaId::from);
        let caller = caller.as_ref();

        match req.command {
            IpcCommand::Koma(cmd) => {
                let result =
                    dispatch_koma_command(&mut self.state, &self.config, cmd, caller, |koma| {
                        koma.url().map(str::to_owned)
                    });
                match result {
                    Ok((payload, outcome)) => {
                        batch.state_changed |= outcome.state_dirty || outcome.mode_changed;
                        if outcome.state_dirty {
                            self.cancel_pending_for_missing_komas();
                        }
                        if outcome.toast.is_some() {
                            batch.toast = outcome.toast;
                        }
                        for koma in outcome.created_komas {
                            if let KomaContent::Terminal { cwd, command } = koma.content {
                                batch.terminal_launches.push(DesktopTerminalLaunch {
                                    koma_id: koma.id.to_string(),
                                    cwd,
                                    command,
                                });
                            }
                        }
                        let _ = reply.send(IpcResponse::Ok(payload));
                    }
                    Err(err) => {
                        let _ = reply.send(IpcResponse::err(err));
                    }
                }
            }
            IpcCommand::Sheet(cmd) => {
                let home = home_dir().map(str::to_owned);
                let result = dispatch_sheet_command(
                    &mut self.state,
                    &self.config,
                    cmd,
                    home.as_deref(),
                    |koma| koma.url().map(str::to_owned),
                );
                match result {
                    Ok((payload, outcome)) => {
                        batch.state_changed |= outcome.state_dirty || outcome.mode_changed;
                        if outcome.state_dirty {
                            self.cancel_pending_for_missing_komas();
                        }
                        if outcome.toast.is_some() {
                            batch.toast = outcome.toast;
                        }
                        for koma in outcome.created_komas {
                            if let KomaContent::Terminal { cwd, command } = koma.content {
                                batch.terminal_launches.push(DesktopTerminalLaunch {
                                    koma_id: koma.id.to_string(),
                                    cwd,
                                    command,
                                });
                            }
                        }
                        let _ = reply.send(IpcResponse::Ok(payload));
                    }
                    Err(err) => {
                        let _ = reply.send(IpcResponse::err(err));
                    }
                }
            }
            IpcCommand::Drawer(cmd) => {
                if let Err(err) = self.dispatch_ipc_drawer(cmd, &reply, batch) {
                    let _ = reply.send(IpcResponse::err(err));
                }
            }
            IpcCommand::Notification(cmd) => {
                let result = self.dispatch_ipc_notification(cmd, caller, batch);
                send_ipc_result(&reply, result);
            }
            IpcCommand::Status(cmd) => {
                let result = self.dispatch_ipc_status(cmd);
                send_ipc_result(&reply, result);
            }
            IpcCommand::Workspace(cmd) => {
                self.dispatch_ipc_workspace(cmd, reply, batch);
            }
            IpcCommand::Terminal(cmd) => {
                self.dispatch_ipc_terminal(cmd, caller, reply, batch);
            }
            IpcCommand::Web(cmd) => {
                self.dispatch_ipc_web(cmd, caller, reply, batch);
            }
        }
    }

    fn dispatch_ipc_drawer(
        &mut self,
        cmd: DrawerCommand,
        reply: &mpsc::SyncSender<IpcResponse>,
        batch: &mut DesktopEventBatch,
    ) -> Result<(), String> {
        let payload = match cmd {
            DrawerCommand::List => {
                let items = self
                    .state
                    .drawer()
                    .items()
                    .iter()
                    .map(|b| DrawerItemSummary {
                        id: b.id.to_string(),
                        label: b.label.clone(),
                        content: match &b.content {
                            KomaContent::Terminal { cwd, .. } => {
                                DrawerItemContent::Terminal { cwd: cwd.clone() }
                            }
                            KomaContent::Web { url, .. } => {
                                DrawerItemContent::Web { url: url.clone() }
                            }
                        },
                    })
                    .collect();
                IpcPayload::DrawerList { items }
            }
            DrawerCommand::Keep(DrawerKeepArgs {
                input,
                title,
                koma_api,
            }) => {
                let expanded = self.config.expand_alias(&input)?.unwrap_or(input);
                match parse_open_koma_input_with_engine(
                    &expanded,
                    home_dir(),
                    self.config.search_engine,
                )? {
                    KomaInput::Terminal { cwd, .. } => {
                        let label = title.unwrap_or_else(|| derive_cwd_label(cwd.as_deref()));
                        let item = self
                            .state
                            .keep_koma_in_drawer(label, KomaContent::terminal(cwd, None));
                        batch.state_changed = true;
                        IpcPayload::KomaId {
                            koma_id: item.id.into_string(),
                        }
                    }
                    KomaInput::Web { url, label } => {
                        validate_koma_api_url(koma_api, &url)?;
                        let item = self.state.keep_koma_in_drawer(
                            title.unwrap_or(label),
                            KomaContent::Web {
                                url: url.clone(),
                                koma_api_enabled: koma_api,
                                vimium_override: VimiumOverride::Inherit,
                            },
                        );
                        batch.state_changed = true;
                        IpcPayload::WebKoma(WebKomaData {
                            koma_id: item.id.into_string(),
                            url: Some(url),
                        })
                    }
                }
            }
            DrawerCommand::Place(KomaTarget { koma_id }) => {
                let koma = self
                    .state
                    .place_drawer_item(koma_id.map(KomaId::from).as_ref())?;
                self.state.mode = InputMode::ContentInput;
                batch.state_changed = true;
                if let Some(launch) = self.restored_terminal(&koma) {
                    let request_id = self.alloc_request_id();
                    self.pending_replies.insert(
                        request_id,
                        PendingRuntimeReply {
                            koma_id: koma.id,
                            kind: RuntimeReplyKind::KomaId,
                            reply: reply.clone(),
                        },
                    );
                    batch.terminal_requests.push(DesktopTerminalIpcRequest {
                        request_id,
                        op: "place".to_owned(),
                        koma_id: launch.koma_id,
                        cwd: launch.cwd,
                        text: launch.command,
                        lines: None,
                        path: None,
                    });
                    return Ok(());
                }
                IpcPayload::KomaId {
                    koma_id: koma.id.into_string(),
                }
            }
            DrawerCommand::Discard(KomaTarget { koma_id }) => {
                let item = self
                    .state
                    .discard_drawer_item(koma_id.map(KomaId::from).as_ref())?;
                batch.state_changed = true;
                batch.toast = Some(format!("Discarded {}", item.label));
                IpcPayload::KomaId {
                    koma_id: item.id.into_string(),
                }
            }
            DrawerCommand::Restore => {
                let item = self.state.restore_discarded_drawer_item()?;
                batch.state_changed = true;
                batch.toast = Some(format!("Restored {} to Drawer", item.label));
                IpcPayload::KomaId {
                    koma_id: item.id.into_string(),
                }
            }
        };
        let _ = reply.send(IpcResponse::Ok(payload));
        Ok(())
    }

    fn dispatch_ipc_notification(
        &mut self,
        cmd: NotificationCommand,
        caller: Option<&KomaId>,
        batch: &mut DesktopEventBatch,
    ) -> Result<IpcPayload, String> {
        match cmd {
            NotificationCommand::Send(NotificationSendArgs {
                koma_id,
                title,
                body,
            }) => {
                let source = koma_id
                    .map(KomaId::from)
                    .or_else(|| caller.cloned())
                    .or_else(|| self.state.focused_koma().map(|b| b.id.clone()))
                    .unwrap_or_else(|| "system".into());
                let title = title.unwrap_or_else(|| "Koma".into());
                let entry = self.state.push_notification(source, title, &body);
                batch.state_changed = true;
                batch.toast = Some(format!("{}: {}", entry.title, entry.body));
                Ok(IpcPayload::NotificationSent {
                    koma_id: entry.koma_id.into_string(),
                    notification_id: entry.id.into_string(),
                })
            }
            NotificationCommand::List(NotificationListArgs {
                unread_only,
                koma_id,
                limit,
            }) => {
                let iter = self
                    .state
                    .notifications()
                    .entries()
                    .iter()
                    .filter(|n| !unread_only || n.unread)
                    .filter(|n| koma_id.as_deref().is_none_or(|id| n.koma_id.as_str() == id))
                    .map(|n| NotificationSummary {
                        id: n.id.to_string(),
                        koma_id: n.koma_id.to_string(),
                        title: n.title.clone(),
                        body: n.body.clone(),
                        unread: n.unread,
                    });
                let notifications = match limit {
                    Some(n) => iter.take(n).collect(),
                    None => iter.collect(),
                };
                Ok(IpcPayload::NotificationList { notifications })
            }
            NotificationCommand::Read { id } => {
                self.state
                    .mark_notification_read(&NotificationId::from(id), false)?;
                batch.state_changed = true;
                Ok(IpcPayload::Ack)
            }
            NotificationCommand::Unread { id } => {
                self.state
                    .mark_notification_read(&NotificationId::from(id), true)?;
                batch.state_changed = true;
                Ok(IpcPayload::Ack)
            }
        }
    }

    fn dispatch_ipc_status(&self, cmd: StatusCommand) -> Result<IpcPayload, String> {
        match cmd {
            StatusCommand::List(StatusListArgs {
                state,
                koma_id,
                limit,
            }) => {
                let state_filter = state.as_deref().map(parse_status_state).transpose()?;
                let iter = self
                    .state
                    .status_entries()
                    .into_iter()
                    .filter(|(_, rec)| state_filter.is_none_or(|wanted| rec.state == wanted))
                    .filter(|(id, _)| {
                        koma_id
                            .as_deref()
                            .is_none_or(|wanted| id.as_str() == wanted)
                    })
                    .filter_map(|(id, rec)| {
                        let (sheet, koma) = self.state.sheets().iter().find_map(|sheet| {
                            sheet
                                .komas()
                                .iter()
                                .find(|k| k.id == id)
                                .map(|k| (sheet, k))
                        })?;
                        Some(StatusSummary {
                            koma_id: koma.id.to_string(),
                            sheet_id: sheet.id.to_string(),
                            sheet_label: sheet.label.clone(),
                            koma_label: koma.label.clone(),
                            cwd: koma.cwd().map(str::to_owned),
                            id: rec.id.clone(),
                            state: status_state_str(rec.state).to_owned(),
                            kind: status_kind_str(rec.kind).map(str::to_owned),
                            progress: rec.progress,
                            app: rec.app.clone(),
                            title: rec.title.clone(),
                            message: rec.message.clone(),
                        })
                    });
                let statuses = match limit {
                    Some(n) => iter.take(n).collect(),
                    None => iter.collect(),
                };
                Ok(IpcPayload::StatusList { statuses })
            }
        }
    }

    fn dispatch_ipc_workspace(
        &mut self,
        cmd: WorkspaceCommand,
        reply: mpsc::SyncSender<IpcResponse>,
        batch: &mut DesktopEventBatch,
    ) {
        match cmd {
            WorkspaceCommand::Health => {
                let _ = reply.send(IpcResponse::ok());
            }
            WorkspaceCommand::Inspect => {
                let _ = reply.send(IpcResponse::Ok(IpcPayload::WorkspaceEndpoint(
                    WorkspaceEndpoint {
                        id: self.info.session_id.clone(),
                        is_private: self.info.is_private,
                        socket: self.info.socket_path.clone(),
                    },
                )));
            }
            WorkspaceCommand::ProfileList => {
                let result = Profile::list(&self.state_root).map(|ids| IpcPayload::ProfileList {
                    profiles: ids.into_iter().map(|id| id.to_string()).collect(),
                });
                send_ipc_result(&reply, result);
            }
            WorkspaceCommand::ProfileActivate { id } => {
                if !self.info.is_private && self.info.profile_id.as_deref() == Some(id.as_str()) {
                    batch.focus_window = true;
                    let _ = reply.send(IpcResponse::ok());
                } else {
                    let _ = reply.send(IpcResponse::err(
                        "IPC endpoint belongs to a different Profile",
                    ));
                }
            }
            WorkspaceCommand::ProfileOpen { id } => match ProfileId::parse(&id) {
                Ok(profile_id) => self.open_profile(profile_id, false, move |result| {
                    send_ipc_result(&reply, result.map(IpcPayload::WorkspaceEndpoint));
                }),
                Err(err) => {
                    let _ = reply.send(IpcResponse::err(err));
                }
            },
            WorkspaceCommand::ProfileNew { id } => match ProfileId::parse(&id) {
                Ok(profile_id) => self.open_profile(profile_id, true, move |result| {
                    send_ipc_result(&reply, result.map(IpcPayload::WorkspaceEndpoint));
                }),
                Err(err) => {
                    let _ = reply.send(IpcResponse::err(err));
                }
            },
            WorkspaceCommand::Private => {
                self.open_private_workspace(move |result| {
                    send_ipc_result(&reply, result.map(IpcPayload::WorkspaceEndpoint));
                });
            }
            WorkspaceCommand::SettingsReload => match self.reload_config() {
                Ok(_) => {
                    batch.config_reloaded = true;
                    batch.toast = Some("Reloaded config".to_owned());
                    let _ = reply.send(IpcResponse::ok());
                }
                Err(err) => {
                    let _ = reply.send(IpcResponse::err(err));
                }
            },
        }
    }

    fn dispatch_ipc_terminal(
        &mut self,
        cmd: TerminalCommand,
        caller: Option<&KomaId>,
        reply: mpsc::SyncSender<IpcResponse>,
        batch: &mut DesktopEventBatch,
    ) {
        match cmd {
            TerminalCommand::New(TerminalNewArgs {
                cwd,
                run,
                placement,
                width,
                focus,
            }) => {
                if run.as_deref().is_some_and(|c| c.trim().is_empty()) {
                    let _ = reply.send(IpcResponse::err("Terminal command must not be empty"));
                    return;
                }
                let expanded_cwd = cwd
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|p| expand_tilde(p, home_dir()));
                let opts = InsertKomaOptions {
                    placement: placement.map(core_placement),
                    width,
                    focus: if focus {
                        KomaInsertFocus::Focus
                    } else {
                        KomaInsertFocus::Auto
                    },
                };
                let outcome = execute_workspace_command(
                    &mut self.state,
                    &self.config,
                    AppWorkspaceCommand::CreateKoma {
                        input: KomaInput::Terminal {
                            cwd: expanded_cwd.clone(),
                            command: None,
                        },
                        recent: None,
                        caller: caller.cloned(),
                        options: Some(opts),
                    },
                );
                match outcome {
                    Ok(out) => {
                        let Some(koma_id) = out.created_koma.map(|k| k.id) else {
                            let _ =
                                reply.send(IpcResponse::err("Created terminal Koma missing ID"));
                            return;
                        };
                        batch.state_changed = true;
                        let request_id = self.alloc_request_id();
                        self.pending_replies.insert(
                            request_id,
                            PendingRuntimeReply {
                                koma_id: koma_id.clone(),
                                kind: RuntimeReplyKind::KomaId,
                                reply,
                            },
                        );
                        batch.terminal_requests.push(DesktopTerminalIpcRequest {
                            request_id,
                            op: "new".to_owned(),
                            koma_id: koma_id.into_string(),
                            cwd: expanded_cwd,
                            text: run,
                            lines: None,
                            path: None,
                        });
                    }
                    Err(err) => {
                        let _ = reply.send(IpcResponse::err(err));
                    }
                }
            }
            TerminalCommand::Text(TerminalTextArgs { koma_id, lines }) => {
                let resolved = self
                    .state
                    .resolve_terminal(koma_id.map(KomaId::from).as_ref(), caller);
                match resolved {
                    Ok(koma) => {
                        let id = koma.id.clone();
                        let request_id = self.alloc_request_id();
                        self.pending_replies.insert(
                            request_id,
                            PendingRuntimeReply {
                                koma_id: id.clone(),
                                kind: RuntimeReplyKind::TerminalText,
                                reply,
                            },
                        );
                        batch.terminal_requests.push(DesktopTerminalIpcRequest {
                            request_id,
                            op: "text".to_owned(),
                            koma_id: id.into_string(),
                            cwd: None,
                            text: None,
                            lines: lines.and_then(|n| u32::try_from(n).ok()),
                            path: None,
                        });
                    }
                    Err(err) => {
                        let _ = reply.send(IpcResponse::err(err));
                    }
                }
            }
            TerminalCommand::Screenshot(TerminalScreenshotArgs { koma_id, path }) => {
                let resolved = self
                    .state
                    .resolve_terminal(koma_id.map(KomaId::from).as_ref(), caller);
                match resolved {
                    Ok(koma) => {
                        let id = koma.id.clone();
                        let dest = path.unwrap_or_else(|| {
                            let ms = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .map(|d| d.as_millis())
                                .unwrap_or(0);
                            std::env::temp_dir()
                                .join(format!("koma-{id}-{ms}.png"))
                                .to_string_lossy()
                                .into_owned()
                        });
                        let request_id = self.alloc_request_id();
                        self.pending_replies.insert(
                            request_id,
                            PendingRuntimeReply {
                                koma_id: id.clone(),
                                kind: RuntimeReplyKind::TerminalScreenshot,
                                reply,
                            },
                        );
                        batch.terminal_requests.push(DesktopTerminalIpcRequest {
                            request_id,
                            op: "screenshot".to_owned(),
                            koma_id: id.into_string(),
                            cwd: None,
                            text: None,
                            lines: None,
                            path: Some(dest),
                        });
                    }
                    Err(err) => {
                        let _ = reply.send(IpcResponse::err(err));
                    }
                }
            }
            TerminalCommand::ScreenshotPng(KomaTarget { koma_id }) => {
                let resolved = self
                    .state
                    .resolve_terminal(koma_id.map(KomaId::from).as_ref(), caller);
                match resolved {
                    Ok(koma) => {
                        let id = koma.id.clone();
                        let request_id = self.alloc_request_id();
                        self.pending_replies.insert(
                            request_id,
                            PendingRuntimeReply {
                                koma_id: id.clone(),
                                kind: RuntimeReplyKind::TerminalScreenshotPng,
                                reply,
                            },
                        );
                        batch.terminal_requests.push(DesktopTerminalIpcRequest {
                            request_id,
                            op: "screenshot-png".to_owned(),
                            koma_id: id.into_string(),
                            cwd: None,
                            text: None,
                            lines: None,
                            path: None,
                        });
                    }
                    Err(err) => {
                        let _ = reply.send(IpcResponse::err(err));
                    }
                }
            }
            TerminalCommand::Send(args) => {
                self.queue_terminal_text_op("send", args, caller, reply, batch);
            }
            TerminalCommand::Run(args) => {
                self.queue_terminal_text_op("run", args, caller, reply, batch);
            }
            TerminalCommand::Press(args) => {
                self.queue_terminal_text_op("press", args, caller, reply, batch);
            }
            TerminalCommand::Kill(args) => {
                self.queue_terminal_text_op("kill", args, caller, reply, batch);
            }
        }
    }

    fn queue_terminal_text_op(
        &mut self,
        op: &str,
        args: KomaTextArgs,
        caller: Option<&KomaId>,
        reply: mpsc::SyncSender<IpcResponse>,
        batch: &mut DesktopEventBatch,
    ) {
        let resolved = self
            .state
            .resolve_terminal(args.koma_id.map(KomaId::from).as_ref(), caller);
        match resolved {
            Ok(koma) => {
                let id = koma.id.clone();
                let request_id = self.alloc_request_id();
                self.pending_replies.insert(
                    request_id,
                    PendingRuntimeReply {
                        koma_id: id.clone(),
                        kind: RuntimeReplyKind::KomaId,
                        reply,
                    },
                );
                batch.terminal_requests.push(DesktopTerminalIpcRequest {
                    request_id,
                    op: op.to_owned(),
                    koma_id: id.into_string(),
                    cwd: None,
                    text: Some(args.text),
                    lines: None,
                    path: None,
                });
            }
            Err(err) => {
                let _ = reply.send(IpcResponse::err(err));
            }
        }
    }

    fn dispatch_ipc_web(
        &mut self,
        cmd: WebCommand,
        caller: Option<&KomaId>,
        reply: mpsc::SyncSender<IpcResponse>,
        batch: &mut DesktopEventBatch,
    ) {
        match cmd {
            WebCommand::New(WebNewArgs {
                url: raw_url,
                koma_api,
                placement,
                width,
                focus,
                wait,
            }) => {
                let created: Result<(KomaId, String), String> = (|| {
                    let (url, label) = resolve_web_url_with_engine(
                        &raw_url,
                        home_dir(),
                        self.config.search_engine,
                    )?;
                    validate_koma_api_url(koma_api, &url)?;
                    let opts = InsertKomaOptions {
                        placement: placement.map(core_placement),
                        width,
                        focus: if focus {
                            KomaInsertFocus::Focus
                        } else {
                            KomaInsertFocus::Auto
                        },
                    };
                    let outcome = execute_workspace_command(
                        &mut self.state,
                        &self.config,
                        AppWorkspaceCommand::CreateKoma {
                            input: KomaInput::Web {
                                url: url.clone(),
                                label,
                            },
                            recent: None,
                            caller: caller.cloned(),
                            options: Some(opts),
                        },
                    )?;
                    let koma_id = outcome
                        .created_koma
                        .map(|k| k.id)
                        .ok_or_else(|| "Created web Koma missing ID".to_owned())?;
                    if koma_api {
                        self.state.set_koma_api_enabled(&koma_id, true);
                    }
                    Ok((koma_id, url))
                })();
                match created {
                    Ok((koma_id, url)) => {
                        batch.state_changed = true;
                        let request_id = self.alloc_request_id();
                        self.pending_replies.insert(
                            request_id,
                            PendingRuntimeReply {
                                koma_id: koma_id.clone(),
                                kind: RuntimeReplyKind::WebKoma {
                                    fallback_url: Some(url.clone()),
                                },
                                reply,
                            },
                        );
                        batch.web_requests.push(DesktopWebIpcRequest {
                            request_id,
                            op: "new".to_owned(),
                            koma_id: koma_id.into_string(),
                            url: Some(url),
                            script: None,
                            target: None,
                            text: None,
                            within: None,
                            full: false,
                            wait,
                            koma_api: Some(koma_api),
                        });
                    }
                    Err(err) => {
                        let _ = reply.send(IpcResponse::err(err));
                    }
                }
            }
            WebCommand::Navigate(WebNavigateArgs {
                koma_id,
                url: raw_url,
                wait,
            }) => {
                let resolved: Result<(KomaId, String), String> = (|| {
                    let id = self.resolve_web_koma(koma_id, caller)?;
                    let (url, label) = resolve_web_url_with_engine(
                        &raw_url,
                        home_dir(),
                        self.config.search_engine,
                    )?;
                    self.state.update_koma_url(&id, url.clone(), Some(label));
                    Ok((id, url))
                })();
                match resolved {
                    Ok((id, url)) => {
                        batch.state_changed = true;
                        let request_id = self.alloc_request_id();
                        self.pending_replies.insert(
                            request_id,
                            PendingRuntimeReply {
                                koma_id: id.clone(),
                                kind: RuntimeReplyKind::WebKoma {
                                    fallback_url: Some(url.clone()),
                                },
                                reply,
                            },
                        );
                        batch.web_requests.push(DesktopWebIpcRequest {
                            request_id,
                            op: "navigate".to_owned(),
                            koma_id: id.into_string(),
                            url: Some(url),
                            script: None,
                            target: None,
                            text: None,
                            within: None,
                            full: false,
                            wait,
                            koma_api: None,
                        });
                    }
                    Err(err) => {
                        let _ = reply.send(IpcResponse::err(err));
                    }
                }
            }
            WebCommand::Back(KomaTarget { koma_id }) => {
                self.queue_web_op(
                    "back",
                    koma_id,
                    caller,
                    RuntimeReplyKind::KomaId,
                    reply,
                    batch,
                    |req| req,
                );
            }
            WebCommand::Forward(KomaTarget { koma_id }) => {
                self.queue_web_op(
                    "forward",
                    koma_id,
                    caller,
                    RuntimeReplyKind::KomaId,
                    reply,
                    batch,
                    |req| req,
                );
            }
            WebCommand::Url(KomaTarget { koma_id }) => {
                self.queue_web_op(
                    "url",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebUrl,
                    reply,
                    batch,
                    |req| req,
                );
            }
            WebCommand::Devtools => {
                self.queue_web_op(
                    "devtools",
                    None,
                    caller,
                    RuntimeReplyKind::WebKoma { fallback_url: None },
                    reply,
                    batch,
                    |req| req,
                );
            }
            WebCommand::Reload(WebReloadArgs {
                koma_id,
                koma_api,
                wait,
            }) => {
                let checked: Result<KomaId, String> = (|| {
                    let id = self.resolve_web_koma(koma_id, caller)?;
                    if let Some(enable) = koma_api {
                        let current_url = self
                            .state
                            .koma_by_id(&id)
                            .and_then(|k| k.url())
                            .unwrap_or("");
                        validate_koma_api_url(enable, current_url)?;
                        self.state.set_koma_api_enabled(&id, enable);
                        batch.state_changed = true;
                    }
                    Ok(id)
                })();
                match checked {
                    Ok(id) => {
                        let request_id = self.alloc_request_id();
                        self.pending_replies.insert(
                            request_id,
                            PendingRuntimeReply {
                                koma_id: id.clone(),
                                kind: RuntimeReplyKind::KomaId,
                                reply,
                            },
                        );
                        batch.web_requests.push(DesktopWebIpcRequest {
                            request_id,
                            op: "reload".to_owned(),
                            koma_id: id.into_string(),
                            url: None,
                            script: None,
                            target: None,
                            text: None,
                            within: None,
                            full: false,
                            wait,
                            koma_api,
                        });
                    }
                    Err(err) => {
                        let _ = reply.send(IpcResponse::err(err));
                    }
                }
            }
            WebCommand::Eval(WebEvalArgs { koma_id, script }) => {
                let expr = script.trim().trim_end_matches(';').to_owned();
                self.queue_web_op(
                    "eval",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebEval,
                    reply,
                    batch,
                    move |mut req| {
                        req.script = Some(expr);
                        req
                    },
                );
            }
            WebCommand::ScriptTarget(KomaTarget { koma_id }) => {
                self.queue_web_op(
                    "script-target",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebScriptTarget,
                    reply,
                    batch,
                    |req| req,
                );
            }
            WebCommand::Snapshot(WebSnapshotArgs {
                koma_id,
                within,
                full,
            }) => {
                let expr = build_koma_snapshot_expr(within.as_deref(), full);
                self.queue_web_op(
                    "snapshot",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebSnapshot,
                    reply,
                    batch,
                    move |mut req| {
                        req.script = Some(expr);
                        req.within = within;
                        req.full = full;
                        req
                    },
                );
            }
            WebCommand::Read(WebReadArgs { koma_id, within }) => {
                let expr = build_koma_read_expr(within.as_deref());
                self.queue_web_op(
                    "read",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebRead,
                    reply,
                    batch,
                    move |mut req| {
                        req.script = Some(expr);
                        req.within = within;
                        req
                    },
                );
            }
            WebCommand::Text(KomaTarget { koma_id }) => {
                let expr = build_koma_text_expr();
                self.queue_web_op(
                    "text",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebText,
                    reply,
                    batch,
                    move |mut req| {
                        req.script = Some(expr);
                        req
                    },
                );
            }
            WebCommand::Click(WebClickArgs { koma_id, selector }) => {
                let expr = build_koma_click_expr(&selector);
                self.queue_web_op(
                    "click",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebAction,
                    reply,
                    batch,
                    move |mut req| {
                        req.script = Some(expr);
                        req.target = Some(selector);
                        req
                    },
                );
            }
            WebCommand::Fill(WebFillArgs {
                koma_id,
                selector,
                text,
            }) => {
                let expr = build_koma_fill_expr(&selector, &text);
                self.queue_web_op(
                    "fill",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebAction,
                    reply,
                    batch,
                    move |mut req| {
                        req.script = Some(expr);
                        req.target = Some(selector);
                        req.text = Some(text);
                        req
                    },
                );
            }
            WebCommand::Type(KomaTextArgs { koma_id, text }) => {
                self.queue_web_op(
                    "type",
                    koma_id,
                    caller,
                    RuntimeReplyKind::KomaId,
                    reply,
                    batch,
                    move |mut req| {
                        req.text = Some(text);
                        req
                    },
                );
            }
            WebCommand::Press(KomaTextArgs { koma_id, text }) => {
                let expr = build_koma_press_expr(&text);
                self.queue_web_op(
                    "press",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebAction,
                    reply,
                    batch,
                    move |mut req| {
                        req.script = Some(expr);
                        req.target = Some(text);
                        req
                    },
                );
            }
            WebCommand::Scroll(KomaTextArgs { koma_id, text }) => {
                let expr = build_koma_scroll_expr(&text);
                self.queue_web_op(
                    "scroll",
                    koma_id,
                    caller,
                    RuntimeReplyKind::WebAction,
                    reply,
                    batch,
                    move |mut req| {
                        req.script = Some(expr);
                        req.target = Some(text);
                        req
                    },
                );
            }
            WebCommand::BenchSpawnWebs { count } => {
                let mut created = 0usize;
                let mut last_err = None;
                for i in 1..=count {
                    let url = if i % 2 == 1 {
                        "https://example.com"
                    } else {
                        "https://example.org"
                    };
                    match execute_workspace_command(
                        &mut self.state,
                        &self.config,
                        AppWorkspaceCommand::CreateKoma {
                            input: KomaInput::Web {
                                url: url.to_owned(),
                                label: format!("bench-web-{i}"),
                            },
                            recent: None,
                            caller: caller.cloned(),
                            options: None,
                        },
                    ) {
                        Ok(_) => created += 1,
                        Err(err) => {
                            last_err = Some(err);
                            break;
                        }
                    }
                }
                if created > 0 {
                    batch.state_changed = true;
                }
                if let Some(err) = last_err {
                    let _ = reply.send(IpcResponse::err(err));
                } else {
                    let _ = reply.send(IpcResponse::Ok(IpcPayload::BenchSpawnWebs {
                        total_views: created,
                    }));
                }
            }
        }
    }

    fn resolve_web_koma(
        &self,
        koma_id: Option<String>,
        caller: Option<&KomaId>,
    ) -> Result<KomaId, String> {
        self.state
            .resolve_web(koma_id.map(KomaId::from).as_ref(), caller)
            .map(|b| b.id.clone())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared helper for queuing web runtime IPC requests"
    )]
    fn queue_web_op(
        &mut self,
        op: &str,
        koma_id: Option<String>,
        caller: Option<&KomaId>,
        kind: RuntimeReplyKind,
        reply: mpsc::SyncSender<IpcResponse>,
        batch: &mut DesktopEventBatch,
        configure: impl FnOnce(DesktopWebIpcRequest) -> DesktopWebIpcRequest,
    ) {
        match self.resolve_web_koma(koma_id, caller) {
            Ok(id) => {
                let request_id = self.alloc_request_id();
                self.pending_replies.insert(
                    request_id,
                    PendingRuntimeReply {
                        koma_id: id.clone(),
                        kind,
                        reply,
                    },
                );
                let req = DesktopWebIpcRequest {
                    request_id,
                    op: op.to_owned(),
                    koma_id: id.into_string(),
                    url: None,
                    script: None,
                    target: None,
                    text: None,
                    within: None,
                    full: false,
                    wait: false,
                    koma_api: None,
                };
                batch.web_requests.push(configure(req));
            }
            Err(err) => {
                let _ = reply.send(IpcResponse::err(err));
            }
        }
    }

    pub(super) fn shutdown_ipc(&mut self) {
        if let Some(ipc) = self.ipc.take() {
            while let Some(pending) = ipc.try_recv() {
                let _ = pending
                    .reply
                    .send(IpcResponse::err("Desktop session is shutting down"));
            }
            drop(ipc);
        }
        for (_, pending) in self.pending_replies.drain() {
            let _ = pending
                .reply
                .send(IpcResponse::err("Desktop session is shutting down"));
        }
    }
}

fn send_ipc_result(reply: &mpsc::SyncSender<IpcResponse>, result: Result<IpcPayload, String>) {
    let _ = reply.send(match result {
        Ok(payload) => IpcResponse::Ok(payload),
        Err(err) => IpcResponse::err(err),
    });
}

fn parse_status_state(raw: &str) -> Result<ProgramStatusState, String> {
    match raw {
        "idle" => Ok(ProgramStatusState::Idle),
        "working" => Ok(ProgramStatusState::Working),
        "blocked" => Ok(ProgramStatusState::Blocked),
        "done" => Ok(ProgramStatusState::Done),
        "error" => Ok(ProgramStatusState::Error),
        _ => Err(format!("Unknown status state: {raw}")),
    }
}
