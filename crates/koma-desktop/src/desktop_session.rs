//! Desktop-specific session resources and translation between Desktop and application commands.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::desktop_types::*;
use crate::palette::desktop_candidates;
use koma_app::koma_header::home_dir;
use koma_app::profile::{
    EventBatch, Session, SessionOptions, StartOutcome, TerminalIpcRequest, TerminalLaunch,
    WebIpcRequest,
};
use koma_app::workspace::{now_unix_ms, WorkspaceCommand, WorkspaceEffect, WorkspaceOutcome};
use koma_core::input::KomaInput;
use koma_core::model::{
    InputMode, InsertKomaOptions, KomaContent, KomaInsertFocus, NotificationId, ProgramStatusKind,
    ProgramStatusRecord, ProgramStatusState, ProgramStatusUpdate,
};

pub(crate) struct DesktopSession {
    pub(crate) app: Session,
    pub(crate) config: DesktopConfigSnapshot,
    pub(crate) user_data_dir: PathBuf,
    pub(crate) web_partition: String,
    temp_user_data: Option<tempfile::TempDir>,
    host_dark: bool,
}

impl DesktopSession {
    pub(crate) fn start(options: DesktopStartOptions) -> Result<StartOutcome<Self>, String> {
        let host_dark = options.host_dark.unwrap_or(true);
        let app = match Session::start(SessionOptions {
            app_path: options.app_path,
            profile: options.profile,
            private: options.private.unwrap_or(false),
            create_profile: options.create_profile.unwrap_or(false),
            state_dir: options.state_dir,
            config_path: options.config_path,
            socket_path: options.socket_path,
        })? {
            StartOutcome::DelegatedToExisting { profile_id, socket } => {
                return Ok(StartOutcome::DelegatedToExisting { profile_id, socket })
            }
            StartOutcome::Started(session) => session,
        };
        let info = app.info();
        let (user_data_dir, web_partition, temp_user_data) = if let Some(dir) = &info.state_dir {
            let path = PathBuf::from(dir).join("electron-user-data");
            std::fs::create_dir_all(&path)
                .map_err(|e| format!("Could not create userData {}: {e}", path.display()))?;
            (
                path,
                format!("persist:koma-profile-{}", info.session_id),
                None,
            )
        } else {
            static SEQ: AtomicU64 = AtomicU64::new(1);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let temp_root = std::env::var_os("KOMA_PRIVATE_TEMP_ROOT")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            let user_data_dir = tempfile::Builder::new()
                .prefix("koma-private-userdata-")
                .tempdir_in(temp_root)
                .map_err(|e| format!("Could not create temporary userData: {e}"))?;
            let partition = format!("koma-private-{}-{seq}", info.session_id);
            (
                user_data_dir.path().to_owned(),
                partition,
                Some(user_data_dir),
            )
        };
        let config = DesktopConfigSnapshot::from_config_with_host_dark(app.config(), host_dark);
        Ok(StartOutcome::Started(Self {
            app,
            config,
            host_dark,
            user_data_dir,
            web_partition,
            temp_user_data,
        }))
    }

    pub(crate) fn shutdown(&mut self) -> bool {
        let released = self.app.shutdown();
        drop(self.temp_user_data.take());
        released
    }

    fn refresh_config(&mut self) {
        self.config =
            DesktopConfigSnapshot::from_config_with_host_dark(self.app.config(), self.host_dark);
    }

    pub(crate) fn reload_config_with_host_dark(
        &mut self,
        dark: Option<bool>,
    ) -> Result<DesktopConfigSnapshot, String> {
        self.app.reload_config()?;
        if let Some(dark) = dark {
            self.host_dark = dark;
        }
        self.refresh_config();
        Ok(self.config.clone())
    }

    pub(crate) fn poll_events(&mut self) -> DesktopEventBatch {
        let batch = self.app.poll_events();
        if batch.config_reloaded {
            self.refresh_config();
        }
        batch.into()
    }

    pub fn profile_candidates(&self, query: &str) -> Result<Vec<DesktopPaletteCandidate>, String> {
        let needle = query.trim().to_ascii_lowercase();
        Ok(self
            .app
            .profiles()?
            .into_iter()
            .filter(|id| id.as_str().contains(&needle))
            .take(koma_app::palette::MAX_CANDIDATES)
            .map(|id| DesktopPaletteCandidate::SwitchProfile {
                label: id.label().to_owned(),
                payload: id.to_string(),
            })
            .collect())
    }

    pub fn palette_candidates(&self, query: &str) -> Vec<DesktopPaletteCandidate> {
        desktop_candidates(query, self.app.profile_state(), self.app.config())
    }

    fn apply(&mut self, cmd: DesktopCommand) -> Result<WorkspaceOutcome, String> {
        let command = match cmd {
            DesktopCommand::UpdateTerminalCwd { koma_id, target } => {
                WorkspaceCommand::UpdateTerminalCwd { koma_id, target }
            }
            DesktopCommand::UpdateTerminalTitle { koma_id, label } => {
                WorkspaceCommand::UpdateTerminalTitle { koma_id, label }
            }
            DesktopCommand::MoveKoma {
                koma_id,
                target_sheet_id,
                target_index,
            } => WorkspaceCommand::MoveToPosition {
                koma_id,
                target_sheet_id,
                target_index,
            },
            DesktopCommand::ExitOverview {
                sheet_id,
                index,
                koma_id,
            } => WorkspaceCommand::ExitOverview {
                sheet_id,
                index,
                koma_id,
            },
            DesktopCommand::PaletteOpen { target } => return self.app.open_palette_target(&target),
            DesktopCommand::ReloadConfig => {
                self.reload_config_with_host_dark(None)?;
                return Ok(WorkspaceOutcome {
                    toast: Some("Config reloaded".to_owned()),
                    ..Default::default()
                });
            }
            DesktopCommand::SetInputMode { mode } => {
                let next = match mode {
                    DesktopInputMode::ContentInput => InputMode::ContentInput,
                    DesktopInputMode::KomaMode => InputMode::KomaMode,
                    DesktopInputMode::WidthMode => InputMode::WidthMode,
                    DesktopInputMode::Overview => InputMode::Overview,
                };
                let changed = self.app.set_mode(next);
                let mut outcome = WorkspaceOutcome::default();
                if next == InputMode::WidthMode && changed {
                    outcome.toast = Some(
                        "Width Mode: 1-9 preset, +/- resize, f max, c center, Esc exit".to_owned(),
                    );
                }
                return Ok(outcome);
            }
            DesktopCommand::ToggleInputMode => {
                self.app.toggle_input_mode();
                return Ok(WorkspaceOutcome::default());
            }
            DesktopCommand::StowFocusedToDrawer => WorkspaceCommand::StowFocusedToDrawer,
            DesktopCommand::DuplicateFocusedKoma => return self.app.duplicate_focused(),
            DesktopCommand::PlaceDrawerItem { koma_id } => {
                WorkspaceCommand::PlaceDrawerItem(koma_id)
            }
            DesktopCommand::DiscardDrawerItem { koma_id } => {
                WorkspaceCommand::DiscardDrawerItem(koma_id)
            }
            DesktopCommand::RestoreDrawerItem => WorkspaceCommand::RestoreDrawerItem,
            DesktopCommand::PushNotification {
                koma_id,
                label,
                target,
            } => {
                self.app.push_notification(
                    koma_id.filter(|id| !id.as_str().is_empty()),
                    label.filter(|s| !s.is_empty()),
                    target.unwrap_or_default(),
                );
                return Ok(WorkspaceOutcome::default());
            }
            DesktopCommand::MarkNotificationRead {
                notification_id,
                unread,
            } => {
                self.app
                    .mark_notification_read(&notification_id.into(), unread.unwrap_or(false))?;
                return Ok(WorkspaceOutcome::default());
            }
            DesktopCommand::FocusNotificationSource { notification_id } => {
                return self
                    .app
                    .focus_notification_source(&NotificationId::from(notification_id));
            }
            DesktopCommand::ApplyProgramStatus {
                koma_id,
                status_id,
                status_state,
                status_kind,
                status_progress,
                status_app,
                status_title,
                status_message,
            } => {
                let update = match status_state {
                    DesktopProgramStatusStateInput::Clear => {
                        let id = status_id.unwrap_or_default();
                        if id.is_empty() {
                            ProgramStatusUpdate::ClearAll
                        } else {
                            ProgramStatusUpdate::ClearTree { id }
                        }
                    }
                    other => {
                        let parsed_state = match other {
                            DesktopProgramStatusStateInput::Idle => ProgramStatusState::Idle,
                            DesktopProgramStatusStateInput::Working => ProgramStatusState::Working,
                            DesktopProgramStatusStateInput::Blocked => ProgramStatusState::Blocked,
                            DesktopProgramStatusStateInput::Done => ProgramStatusState::Done,
                            DesktopProgramStatusStateInput::Error => ProgramStatusState::Error,
                            DesktopProgramStatusStateInput::Clear => unreachable!(),
                        };
                        let parsed_kind = match status_kind
                            .unwrap_or(DesktopProgramStatusKind::None)
                        {
                            DesktopProgramStatusKind::None => ProgramStatusKind::None,
                            DesktopProgramStatusKind::Permission => ProgramStatusKind::Permission,
                            DesktopProgramStatusKind::Question => ProgramStatusKind::Question,
                            DesktopProgramStatusKind::Auth => ProgramStatusKind::Auth,
                        };
                        ProgramStatusUpdate::Report(ProgramStatusRecord {
                            id: status_id.unwrap_or_default(),
                            state: parsed_state,
                            kind: parsed_kind,
                            progress: status_progress,
                            app: status_app.unwrap_or_default(),
                            title: status_title.unwrap_or_default(),
                            message: status_message.unwrap_or_default(),
                            updated_at_ms: now_unix_ms(),
                        })
                    }
                };
                self.app.apply_program_status(&koma_id, update);
                return Ok(WorkspaceOutcome::default());
            }
            DesktopCommand::ClearCompletedStatus { koma_id } => {
                self.app
                    .apply_program_status(&koma_id, ProgramStatusUpdate::ClearCompleted);
                return Ok(WorkspaceOutcome::default());
            }
            DesktopCommand::ClearActiveStatus { koma_id } => {
                self.app
                    .apply_program_status(&koma_id, ProgramStatusUpdate::ClearActive);
                return Ok(WorkspaceOutcome::default());
            }
            DesktopCommand::FocusStatusSource { koma_id } => {
                return self.app.focus_status_source(koma_id);
            }
            DesktopCommand::SwitchSheet { index } => WorkspaceCommand::SwitchSheet { index },
            DesktopCommand::SwitchSheetRelative { delta, wrap } => {
                WorkspaceCommand::SwitchSheetRelative {
                    delta,
                    wrap: wrap.unwrap_or(false),
                }
            }
            DesktopCommand::AddSheet => WorkspaceCommand::AddSheet,
            DesktopCommand::AddNamedSheet { label, focus } => WorkspaceCommand::AddNamedSheet {
                label,
                focus: focus.unwrap_or(true),
            },
            DesktopCommand::MoveFocusedKoma { delta } => {
                WorkspaceCommand::MoveFocusedKoma { delta }
            }
            DesktopCommand::MoveFocusedKomaToSheet { delta } => {
                WorkspaceCommand::MoveFocusedKomaToSheet { delta }
            }
            DesktopCommand::MoveCurrentSheet { delta } => {
                WorkspaceCommand::MoveCurrentSheet { delta }
            }
            DesktopCommand::RenameSheet { sheet_id, name } => {
                WorkspaceCommand::RenameSheet { sheet_id, name }
            }
            DesktopCommand::RequestCloseCurrentSheet => WorkspaceCommand::RequestCloseCurrentSheet,
            DesktopCommand::CloseSheet { sheet_id, force } => WorkspaceCommand::CloseSheetById {
                sheet_id,
                force: force.unwrap_or(false),
            },
            DesktopCommand::SaveSheetPreset { name } => WorkspaceCommand::SaveSheetPreset { name },
            DesktopCommand::ApplySheetPreset { name } => WorkspaceCommand::ApplySheetPreset {
                name,
                home_dir: home_dir().map(ToOwned::to_owned),
            },
            DesktopCommand::FocusKoma { koma_id } => WorkspaceCommand::FocusKoma { koma_id },
            DesktopCommand::FocusRelativeKoma { delta } => {
                WorkspaceCommand::FocusRelativeKoma { delta }
            }
            DesktopCommand::SetKomaWidth { koma_id, width } => {
                WorkspaceCommand::SetKomaWidth { koma_id, width }
            }
            DesktopCommand::ResizeFocusedKoma { step, usable_width } => {
                WorkspaceCommand::ResizeFocusedKoma { step, usable_width }
            }
            DesktopCommand::ToggleMaximizeFocusedKoma => {
                WorkspaceCommand::ToggleMaximizeFocusedKoma
            }
            DesktopCommand::ApplyWidthPreset { index } => {
                WorkspaceCommand::ApplyWidthPreset { index }
            }
            DesktopCommand::CycleWidthPreset => WorkspaceCommand::CycleWidthPreset,
            DesktopCommand::CreateKoma {
                kind,
                target,
                label,
                koma_id,
                focus,
            } => {
                let input = match kind.unwrap_or(DesktopKomaKind::Terminal) {
                    DesktopKomaKind::Web => {
                        let url = target.unwrap_or_else(|| "about:blank".to_owned());
                        KomaInput::Web {
                            label: label.unwrap_or_else(|| url.clone()),
                            url,
                        }
                    }
                    DesktopKomaKind::Terminal => KomaInput::Terminal {
                        cwd: target,
                        command: None,
                    },
                };
                WorkspaceCommand::CreateKoma {
                    input,
                    recent: None,
                    caller: koma_id,
                    options: focus.map(|focus| InsertKomaOptions {
                        focus: if focus {
                            KomaInsertFocus::Focus
                        } else {
                            KomaInsertFocus::Preserve
                        },
                        placement: None,
                        width: None,
                    }),
                }
            }
            DesktopCommand::CloseKoma {
                koma_id,
                prefer_left,
            } => WorkspaceCommand::CloseKoma {
                koma_id,
                prefer_left: prefer_left.unwrap_or(false),
            },
            DesktopCommand::RenameKoma { koma_id, name } => {
                WorkspaceCommand::RenameKoma { koma_id, name }
            }
            DesktopCommand::SetWebVimiumOverride {
                koma_id,
                vimium_override,
            } => WorkspaceCommand::SetWebVimiumOverride {
                koma_id,
                value: vimium_override,
            },
            DesktopCommand::CloseFocusedKoma { prefer_left } => {
                WorkspaceCommand::CloseFocusedKoma {
                    prefer_left: prefer_left.unwrap_or(false),
                }
            }
            DesktopCommand::ReopenClosedKoma => WorkspaceCommand::ReopenClosedKoma,
            DesktopCommand::ToggleOverview => {
                self.app.toggle_overview();
                return Ok(WorkspaceOutcome::default());
            }
        };
        self.app.execute(command)
    }

    pub fn execute_workspace_command(
        &mut self,
        cmd: DesktopCommand,
    ) -> Result<DesktopCommandResult, String> {
        let is_place_drawer = matches!(cmd, DesktopCommand::PlaceDrawerItem { .. });
        let outcome = self.apply(cmd)?;
        let toast = outcome.toast;
        let mut confirm_close_sheet = None;
        let mut launched_komas = Vec::new();
        launched_komas.extend(outcome.created_koma);
        launched_komas.extend(outcome.created_komas);
        for effect in outcome.effects {
            if let WorkspaceEffect::ConfirmCloseSheet {
                sheet_id,
                label,
                koma_count,
            } = effect
            {
                confirm_close_sheet = Some(DesktopConfirmCloseSheet {
                    sheet_id,
                    label,
                    koma_count,
                });
            }
        }

        Ok(DesktopCommandResult {
            created_koma_id: launched_komas.first().map(|koma| koma.id.clone()),
            snapshot: self.workspace_snapshot(),
            toast,
            confirm_close_sheet,
            terminal_launches: launched_komas
                .into_iter()
                .filter_map(|koma| match koma.content {
                    // A discarded terminal has lost its PTY. Never replay a one-shot command on undo.
                    _ if is_place_drawer => self.app.restored_terminal(&koma).map(Into::into),
                    KomaContent::Terminal { cwd, command } => Some(DesktopTerminalLaunch {
                        koma_id: koma.id,
                        cwd,
                        command,
                    }),
                    KomaContent::Web { .. } => None,
                })
                .collect(),
        })
    }
}

impl From<TerminalLaunch> for DesktopTerminalLaunch {
    fn from(value: TerminalLaunch) -> Self {
        Self {
            koma_id: value.koma_id,
            cwd: value.cwd,
            command: value.command,
        }
    }
}

impl From<TerminalIpcRequest> for DesktopTerminalIpcRequest {
    fn from(value: TerminalIpcRequest) -> Self {
        Self {
            request_id: value.request_id,
            op: value.op,
            koma_id: value.koma_id,
            cwd: value.cwd,
            text: value.text,
            lines: value.lines,
            path: value.path,
        }
    }
}

impl From<WebIpcRequest> for DesktopWebIpcRequest {
    fn from(value: WebIpcRequest) -> Self {
        Self {
            request_id: value.request_id,
            op: value.op,
            koma_id: value.koma_id,
            url: value.url,
            script: value.script,
            target: value.target,
            text: value.text,
            within: value.within,
            full: value.full,
            wait: value.wait,
            koma_api: value.koma_api,
        }
    }
}

impl From<EventBatch> for DesktopEventBatch {
    fn from(value: EventBatch) -> Self {
        Self {
            focus_window: value.focus_window,
            state_changed: value.state_changed,
            config_reloaded: value.config_reloaded,
            toast: value.toast,
            handled_requests: value.handled_requests,
            terminal_launches: value
                .terminal_launches
                .into_iter()
                .map(Into::into)
                .collect(),
            terminal_requests: value
                .terminal_requests
                .into_iter()
                .map(Into::into)
                .collect(),
            web_requests: value.web_requests.into_iter().map(Into::into).collect(),
        }
    }
}

#[cfg(test)]
mod tests;
