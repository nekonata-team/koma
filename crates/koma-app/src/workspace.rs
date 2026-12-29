//! UI-independent Workspace application commands and IPC dispatch boundary.

use std::time::{SystemTime, UNIX_EPOCH};

use koma_core::input::KomaInput;
use koma_core::model::{
    InputMode, InsertKomaOptions, Koma, KomaContent, KomaId, KomaPlacement, NotificationEntry,
    NotificationId, ProgramStatusKind, ProgramStatusState, ProgramStatusUpdate, SheetId,
    SheetState, TerminalLaunch, VimiumOverride, WorkspaceState,
};
use koma_ipc::protocol::{
    IpcPayload, KomaCommand, KomaFocusedData, KomaPlacement as IpcPlacement, KomaStatusSummary,
    KomaSummary, KomaSummaryContent, PresetSummary, SheetCloseArgs, SheetCommand, SheetListEntry,
    SheetSummary,
};

use crate::data::config::Config;
use crate::data::sheet_presets::available_sheet_presets;

pub fn derive_cwd_label(cwd: Option<&str>) -> String {
    let Some(path) = cwd.filter(|s| !s.trim().is_empty()) else {
        return "Shell".into();
    };
    let tail = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("/");
    format!("Shell ({tail})")
}

pub fn prepare_koma_input(input: KomaInput) -> (String, KomaContent) {
    match input {
        KomaInput::Terminal { cwd, command } => {
            let label = if cwd.is_some() {
                derive_cwd_label(cwd.as_deref())
            } else if let Some(cmd) = &command {
                cmd.split_whitespace()
                    .last()
                    .map(str::to_string)
                    .unwrap_or_else(|| "Shell".into())
            } else {
                derive_cwd_label(None)
            };
            (label, KomaContent::terminal(cwd, command))
        }
        KomaInput::Web { url, label } => (label, KomaContent::web(url)),
    }
}

pub fn core_placement(placement: IpcPlacement) -> KomaPlacement {
    match placement {
        IpcPlacement::EndOf(id) => KomaPlacement::EndOf(id.into()),
        IpcPlacement::LeftOf(id) => KomaPlacement::LeftOf(id.into()),
        IpcPlacement::RightOf(id) => KomaPlacement::RightOf(id.into()),
    }
}

pub(crate) fn status_state_str(state: ProgramStatusState) -> &'static str {
    match state {
        ProgramStatusState::Idle => "idle",
        ProgramStatusState::Working => "working",
        ProgramStatusState::Blocked => "blocked",
        ProgramStatusState::Done => "done",
        ProgramStatusState::Error => "error",
    }
}

pub(crate) fn status_kind_str(kind: ProgramStatusKind) -> Option<&'static str> {
    match kind {
        ProgramStatusKind::None => None,
        ProgramStatusKind::Permission => Some("permission"),
        ProgramStatusKind::Question => Some("question"),
        ProgramStatusKind::Auth => Some("auth"),
    }
}

pub fn summarize_koma(
    state: &WorkspaceState,
    sheet: &SheetState,
    koma: &Koma,
    live_url: Option<String>,
) -> KomaSummary {
    let content = match &koma.content {
        KomaContent::Terminal { .. } => KomaSummaryContent::Terminal {
            cwd: koma.cwd().map(str::to_owned),
        },
        KomaContent::Web { url, .. } => KomaSummaryContent::Web {
            url: live_url.unwrap_or_else(|| url.clone()),
        },
    };
    KomaSummary {
        id: koma.id.to_string(),
        label: koma.label.clone(),
        content,
        is_focused: sheet.focused_koma_id() == Some(&koma.id),
        status: state.effective_program_status(&koma.id).map(|record| {
            Box::new(KomaStatusSummary {
                state: status_state_str(record.state).to_owned(),
                kind: status_kind_str(record.kind).map(str::to_owned),
                progress: record.progress,
                title: record.title.clone(),
                message: record.message.clone(),
            })
        }),
        unread_count: state
            .notifications()
            .entries()
            .iter()
            .filter(|entry| entry.koma_id == koma.id && entry.unread)
            .count(),
    }
}

/// Determines whether duplicating the focused Koma requires querying external terminal sessions.
pub fn duplicate_session_query<'a>(
    state: &WorkspaceState,
    config: &'a Config,
) -> (Option<&'a str>, Option<&'static str>) {
    match TerminalLaunch::classify(
        state.focused_koma().and_then(Koma::command),
        &config.terminal.session_prefixes,
    ) {
        TerminalLaunch::Shell => (None, None),
        TerminalLaunch::Command => (
            None,
            Some("Opened plain shell (command did not match terminal.session_prefixes)"),
        ),
        TerminalLaunch::AttachSession { .. } => (
            config.terminal.session_list_command.as_deref(),
            Some("Opened plain shell (could not derive next session name)"),
        ),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceEffect {
    CloseKomaView {
        koma_id: KomaId,
        animate: bool,
    },
    RestoreWebSettings {
        koma: Koma,
    },
    ConfirmCloseSheet {
        sheet_id: SheetId,
        label: String,
        koma_count: usize,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceOutcome {
    pub state_dirty: bool,
    pub reveal_focused: bool,
    pub mode_changed: bool,
    pub effects: Vec<WorkspaceEffect>,
    pub toast: Option<String>,
    pub created_koma: Option<Koma>,
    pub created_komas: Vec<Koma>,
}

impl WorkspaceOutcome {
    fn mutated(reveal_focused: bool) -> Self {
        Self {
            state_dirty: true,
            reveal_focused,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceCommand {
    UpdateTerminalCwd {
        koma_id: KomaId,
        target: String,
    },
    UpdateTerminalTitle {
        koma_id: KomaId,
        label: String,
    },
    MoveToPosition {
        koma_id: KomaId,
        target_sheet_id: Option<SheetId>,
        target_index: usize,
    },
    ExitOverview {
        sheet_id: Option<SheetId>,
        index: Option<usize>,
        koma_id: Option<KomaId>,
    },
    SetInputMode(InputMode),
    ToggleInputMode,
    StowFocusedToDrawer,
    PlaceDrawerItem(Option<KomaId>),
    DiscardDrawerItem(Option<KomaId>),
    RestoreDrawerItem,
    PushNotification {
        source: Option<KomaId>,
        title: Option<String>,
        body: String,
    },
    MarkNotificationRead {
        id: NotificationId,
        unread: bool,
    },
    FocusNotificationSource(NotificationId),
    ApplyProgramStatus {
        koma_id: KomaId,
        update: ProgramStatusUpdate,
    },
    ClearCompletedStatus(KomaId),
    ClearActiveStatus(KomaId),
    FocusStatusSource(KomaId),
    CreateKoma {
        input: KomaInput,
        recent: Option<String>,
        caller: Option<KomaId>,
        options: Option<InsertKomaOptions>,
    },
    AddSheet,
    AddNamedSheet {
        label: String,
        focus: bool,
    },
    ApplySheetPreset {
        name: String,
        home_dir: Option<String>,
    },
    SaveSheetPreset {
        name: String,
    },
    MoveFocusedKoma {
        delta: isize,
    },
    MoveFocusedKomaToSheet {
        delta: isize,
    },
    MoveKoma {
        koma_id: KomaId,
        placement: KomaPlacement,
    },
    MoveCurrentSheet {
        delta: isize,
    },
    FocusRelativeKoma {
        delta: isize,
    },
    FocusKoma {
        koma_id: KomaId,
    },
    SwitchSheet {
        index: usize,
    },
    SwitchSheetRelative {
        delta: isize,
        wrap: bool,
    },
    CloseKoma {
        koma_id: KomaId,
        prefer_left: bool,
    },
    CloseFocusedKoma {
        prefer_left: bool,
    },
    RequestCloseCurrentSheet,
    CloseSheetById {
        sheet_id: SheetId,
        force: bool,
    },
    ReopenClosedKoma,
    DuplicateFocusedKoma {
        live_url: Option<String>,
        extra_sessions: Vec<String>,
        shell_notice: Option<String>,
    },
    RenameKoma {
        koma_id: KomaId,
        name: String,
    },
    SetWebVimiumOverride {
        koma_id: KomaId,
        value: Option<bool>,
    },
    RenameSheet {
        sheet_id: SheetId,
        name: String,
    },
    ResizeFocusedKoma {
        step: isize,
        usable_width: f64,
    },
    SetKomaWidth {
        koma_id: KomaId,
        width: f64,
    },
    SetSheetKomasWidth {
        sheet_id: SheetId,
        width: f64,
    },
    CycleWidthPreset,
    ApplyWidthPreset {
        index: usize,
    },
    ToggleMaximizeFocusedKoma,
    ToggleOverview,
}

fn finish_created_koma(
    state: &mut WorkspaceState,
    koma: Koma,
    focused_active: bool,
    recent: Option<&str>,
) -> WorkspaceOutcome {
    if focused_active {
        state.mode = InputMode::ContentInput;
    }
    if let Some(input) = recent {
        state.record_recent(input, koma.label.as_str());
    }
    WorkspaceOutcome {
        state_dirty: true,
        reveal_focused: focused_active,
        mode_changed: focused_active,
        created_koma: Some(koma),
        ..Default::default()
    }
}

fn close_sheet_effects(removed: &SheetState) -> Vec<WorkspaceEffect> {
    removed
        .komas()
        .iter()
        .map(|koma| WorkspaceEffect::CloseKomaView {
            koma_id: koma.id.clone(),
            animate: false,
        })
        .collect()
}

pub(crate) fn place_drawer_item(
    state: &mut WorkspaceState,
    id: Option<&KomaId>,
) -> Result<Koma, String> {
    let koma = state.place_drawer_item(id)?;
    state.mode = InputMode::ContentInput;
    Ok(koma)
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(crate) fn push_notification(
    state: &mut WorkspaceState,
    source: Option<KomaId>,
    title: Option<String>,
    body: String,
) -> NotificationEntry {
    let source = source
        .or_else(|| state.focused_koma().map(|k| k.id.clone()))
        .unwrap_or_else(|| "system".into());
    state.push_notification(
        source,
        title.unwrap_or_else(|| "Koma".into()),
        body,
        now_unix_ms(),
    )
}

fn sheet_index(state: &WorkspaceState, id: &SheetId) -> Result<usize, String> {
    state
        .sheets()
        .iter()
        .position(|sheet| &sheet.id == id)
        .ok_or_else(|| format!("Sheet not found: {id}"))
}

pub fn execute_workspace_command(
    state: &mut WorkspaceState,
    config: &Config,
    cmd: WorkspaceCommand,
) -> Result<WorkspaceOutcome, String> {
    match cmd {
        WorkspaceCommand::UpdateTerminalCwd { koma_id, target } => {
            let path = std::path::Path::new(&target);
            let state_dirty = path.is_absolute()
                && path.is_dir()
                && state.update_terminal_metadata(&koma_id, None, Some(target));
            Ok(WorkspaceOutcome {
                state_dirty,
                ..Default::default()
            })
        }
        WorkspaceCommand::UpdateTerminalTitle { koma_id, label } => Ok(WorkspaceOutcome {
            state_dirty: state.update_terminal_metadata(&koma_id, Some(label), None),
            ..Default::default()
        }),
        WorkspaceCommand::MoveToPosition {
            koma_id,
            target_sheet_id,
            target_index,
        } => {
            let sheet_idx = match target_sheet_id {
                Some(id) => sheet_index(state, &id)?,
                None => state.active_sheet_index(),
            };
            Ok(WorkspaceOutcome {
                state_dirty: state.move_koma_to_position(&koma_id, sheet_idx, target_index),
                ..Default::default()
            })
        }
        WorkspaceCommand::ExitOverview {
            sheet_id,
            index,
            koma_id,
        } => {
            let sheet = sheet_id
                .as_ref()
                .map(|id| sheet_index(state, id))
                .transpose()?
                .or(index);
            let mut changed = sheet.is_some_and(|idx| state.switch_sheet(idx));
            if let Some(id) = koma_id {
                changed |= state.focus_koma_by_id(&id);
            }
            let mode_changed = state.mode == InputMode::Overview;
            if mode_changed {
                state.mode = InputMode::ContentInput;
            }
            Ok(WorkspaceOutcome {
                state_dirty: changed,
                mode_changed,
                ..Default::default()
            })
        }
        WorkspaceCommand::SetInputMode(mode) => {
            let mode_changed = state.mode != mode;
            state.mode = mode;
            Ok(WorkspaceOutcome {
                mode_changed,
                ..Default::default()
            })
        }
        WorkspaceCommand::ToggleInputMode => {
            state.mode = if state.mode == InputMode::ContentInput {
                InputMode::KomaMode
            } else {
                InputMode::ContentInput
            };
            Ok(WorkspaceOutcome {
                mode_changed: true,
                ..Default::default()
            })
        }
        WorkspaceCommand::StowFocusedToDrawer => {
            let koma = state.stow_focused_koma_to_drawer()?;
            Ok(WorkspaceOutcome {
                toast: Some(format!("Stowed {} to Drawer", koma.label)),
                ..WorkspaceOutcome::mutated(true)
            })
        }
        WorkspaceCommand::PlaceDrawerItem(id) => {
            let item = place_drawer_item(state, id.as_ref())?;
            Ok(WorkspaceOutcome {
                created_koma: Some(item),
                ..WorkspaceOutcome::mutated(true)
            })
        }
        WorkspaceCommand::DiscardDrawerItem(id) => {
            let item = state.discard_drawer_item(id.as_ref())?;
            Ok(WorkspaceOutcome {
                toast: Some(format!("Discarded {}", item.label)),
                ..WorkspaceOutcome::mutated(false)
            })
        }
        WorkspaceCommand::RestoreDrawerItem => {
            let item = state.restore_discarded_drawer_item()?;
            Ok(WorkspaceOutcome {
                toast: Some(format!("Restored {} to Drawer", item.label)),
                ..WorkspaceOutcome::mutated(false)
            })
        }
        WorkspaceCommand::PushNotification {
            source,
            title,
            body,
        } => {
            push_notification(state, source, title, body);
            Ok(WorkspaceOutcome::mutated(false))
        }
        WorkspaceCommand::MarkNotificationRead { id, unread } => {
            state.mark_notification_read(&id, unread)?;
            Ok(WorkspaceOutcome::mutated(false))
        }
        WorkspaceCommand::FocusNotificationSource(id) => {
            state.focus_notification_source(&id)?;
            state.mode = InputMode::ContentInput;
            Ok(WorkspaceOutcome::mutated(true))
        }
        WorkspaceCommand::ApplyProgramStatus { koma_id, update } => {
            if state.koma_by_id(&koma_id).is_some() {
                state.apply_program_status(&koma_id, update);
            }
            Ok(WorkspaceOutcome::default())
        }
        WorkspaceCommand::ClearCompletedStatus(id) => {
            state.clear_completed_program_statuses(&id);
            Ok(WorkspaceOutcome::default())
        }
        WorkspaceCommand::ClearActiveStatus(id) => {
            state.clear_active_program_statuses(&id);
            Ok(WorkspaceOutcome::default())
        }
        WorkspaceCommand::FocusStatusSource(id) => {
            state.focus_status_source(&id)?;
            state.mode = InputMode::ContentInput;
            Ok(WorkspaceOutcome::mutated(true))
        }
        WorkspaceCommand::CreateKoma {
            input,
            recent,
            caller,
            options,
        } => {
            let (label, spec) = prepare_koma_input(input);
            let (koma, focused_active) = match options {
                Some(opts) => state.insert_koma_with_options(label, spec, caller.as_ref(), opts)?,
                None => state.insert_koma_after(label, spec, caller.as_ref()),
            };
            Ok(finish_created_koma(
                state,
                koma,
                focused_active,
                recent.as_deref(),
            ))
        }
        WorkspaceCommand::AddSheet => {
            state.add_sheet(false);
            Ok(WorkspaceOutcome::mutated(true))
        }
        WorkspaceCommand::AddNamedSheet { label, focus } => {
            state.add_named_sheet(&label, focus)?;
            Ok(WorkspaceOutcome::mutated(focus))
        }
        WorkspaceCommand::ApplySheetPreset { name, home_dir } => {
            let (preset_name, komas) =
                available_sheet_presets(&state.personal_presets, &config.sheet_presets)
                    .find(|p| p.name.eq_ignore_ascii_case(&name))
                    .map(|p| (p.name.to_owned(), p.komas.to_vec()))
                    .ok_or_else(|| format!("Unknown sheet preset: {name}"))?;
            let (sheet_idx, _) =
                state.apply_sheet_preset(&preset_name, &komas, home_dir.as_deref(), true)?;
            let created_komas = state
                .sheets()
                .get(sheet_idx)
                .map(|sheet| sheet.komas().to_vec())
                .unwrap_or_default();
            state.mode = InputMode::ContentInput;
            Ok(WorkspaceOutcome {
                state_dirty: true,
                reveal_focused: true,
                mode_changed: true,
                created_komas,
                ..Default::default()
            })
        }
        WorkspaceCommand::SaveSheetPreset { name } => {
            let preset = state.save_current_sheet_as_preset(&name)?;
            Ok(WorkspaceOutcome {
                state_dirty: true,
                toast: Some(format!("Saved preset: {}", preset.name)),
                ..Default::default()
            })
        }
        WorkspaceCommand::MoveFocusedKoma { delta } => Ok(if state.move_focused_koma(delta) {
            WorkspaceOutcome::mutated(true)
        } else {
            WorkspaceOutcome::default()
        }),
        WorkspaceCommand::MoveFocusedKomaToSheet { delta } => {
            Ok(if state.move_focused_koma_to_sheet(delta) {
                WorkspaceOutcome::mutated(true)
            } else {
                WorkspaceOutcome::default()
            })
        }
        WorkspaceCommand::MoveKoma { koma_id, placement } => {
            let moved = state.move_koma_without_focusing(&koma_id, &placement)?;
            Ok(if moved {
                WorkspaceOutcome::mutated(false)
            } else {
                WorkspaceOutcome::default()
            })
        }
        WorkspaceCommand::MoveCurrentSheet { delta } => Ok(if state.move_current_sheet(delta) {
            WorkspaceOutcome::mutated(false)
        } else {
            WorkspaceOutcome::default()
        }),
        WorkspaceCommand::FocusRelativeKoma { delta } => Ok(if state.focus_relative_koma(delta) {
            WorkspaceOutcome::mutated(true)
        } else {
            WorkspaceOutcome::default()
        }),
        WorkspaceCommand::FocusKoma { koma_id } => {
            if state.koma_by_id(&koma_id).is_none() {
                return Err(format!("Koma not found: {koma_id}"));
            }
            let focus_changed = state.focus_koma_by_id(&koma_id);
            state.mode = InputMode::ContentInput;
            Ok(WorkspaceOutcome {
                state_dirty: focus_changed,
                reveal_focused: true,
                mode_changed: true,
                ..Default::default()
            })
        }
        WorkspaceCommand::SwitchSheet { index } => Ok(if state.switch_sheet(index) {
            WorkspaceOutcome::mutated(true)
        } else {
            WorkspaceOutcome::default()
        }),
        WorkspaceCommand::SwitchSheetRelative { delta, wrap } => {
            Ok(if state.switch_sheet_relative(delta, wrap) {
                WorkspaceOutcome::mutated(true)
            } else {
                WorkspaceOutcome::default()
            })
        }
        WorkspaceCommand::CloseKoma {
            koma_id,
            prefer_left,
        } => {
            let removed = state
                .close_koma(&koma_id, prefer_left)
                .ok_or_else(|| format!("Koma not found: {koma_id}"))?;
            Ok(WorkspaceOutcome {
                state_dirty: true,
                reveal_focused: true,
                effects: vec![WorkspaceEffect::CloseKomaView {
                    koma_id: removed.id,
                    animate: true,
                }],
                ..Default::default()
            })
        }
        WorkspaceCommand::CloseFocusedKoma { prefer_left } => {
            let Some(id) = state.focused_koma().map(|k| k.id.clone()) else {
                return Ok(WorkspaceOutcome {
                    toast: Some("No koma to close".into()),
                    ..Default::default()
                });
            };
            execute_workspace_command(
                state,
                config,
                WorkspaceCommand::CloseKoma {
                    koma_id: id,
                    prefer_left,
                },
            )
        }
        WorkspaceCommand::RequestCloseCurrentSheet => {
            if state.sheets().len() <= 1 {
                return Err("Cannot close the last sheet".into());
            }
            let sheet = state.current_sheet();
            if sheet.komas().is_empty() {
                return execute_workspace_command(
                    state,
                    config,
                    WorkspaceCommand::CloseSheetById {
                        sheet_id: sheet.id.clone(),
                        force: false,
                    },
                );
            }
            Ok(WorkspaceOutcome {
                effects: vec![WorkspaceEffect::ConfirmCloseSheet {
                    sheet_id: sheet.id.clone(),
                    label: sheet.label.clone(),
                    koma_count: sheet.komas().len(),
                }],
                ..Default::default()
            })
        }
        WorkspaceCommand::CloseSheetById { sheet_id, force } => {
            let (removed, was_active) = state.remove_sheet_by_id(&sheet_id, force)?;
            Ok(WorkspaceOutcome {
                state_dirty: true,
                reveal_focused: was_active,
                effects: close_sheet_effects(&removed),
                ..Default::default()
            })
        }
        WorkspaceCommand::ReopenClosedKoma => {
            let Some(koma) = state.reopen_closed_koma(&config.terminal.session_prefixes) else {
                return Ok(WorkspaceOutcome {
                    toast: Some("No closed Koma to reopen".into()),
                    ..Default::default()
                });
            };
            let label = koma.label.clone();
            Ok(WorkspaceOutcome {
                state_dirty: true,
                reveal_focused: true,
                effects: vec![WorkspaceEffect::RestoreWebSettings { koma: koma.clone() }],
                toast: Some(format!("Reopened {label}")),
                created_koma: Some(koma),
                ..Default::default()
            })
        }
        WorkspaceCommand::DuplicateFocusedKoma {
            live_url,
            extra_sessions,
            shell_notice,
        } => {
            let duplicated = state.duplicate_focused_koma(
                &config.terminal.session_prefixes,
                &extra_sessions,
                live_url,
            )?;
            let toast = shell_notice.filter(|_| duplicated.command().is_none());
            Ok(WorkspaceOutcome {
                state_dirty: true,
                reveal_focused: true,
                toast,
                created_koma: Some(duplicated),
                ..Default::default()
            })
        }
        WorkspaceCommand::RenameKoma { koma_id, name } => {
            state.rename_koma(&koma_id, &name)?;
            Ok(WorkspaceOutcome::mutated(false))
        }
        WorkspaceCommand::SetWebVimiumOverride { koma_id, value } => {
            let override_value = match value {
                None => VimiumOverride::Inherit,
                Some(true) => VimiumOverride::Enabled,
                Some(false) => VimiumOverride::Disabled,
            };
            state.set_vimium_override(&koma_id, override_value);
            Ok(WorkspaceOutcome::mutated(false))
        }
        WorkspaceCommand::RenameSheet { sheet_id, name } => {
            state.rename_sheet(&sheet_id, &name)?;
            Ok(WorkspaceOutcome::mutated(false))
        }
        WorkspaceCommand::ResizeFocusedKoma { step, usable_width } => Ok(
            if state.resize_focused_koma(
                step as f64 * config.width_step,
                usable_width,
                config.koma_gap,
            ) {
                WorkspaceOutcome::mutated(true)
            } else {
                WorkspaceOutcome::default()
            },
        ),
        WorkspaceCommand::SetKomaWidth { koma_id, width } => {
            state.set_koma_width(&koma_id, width)?;
            Ok(WorkspaceOutcome::mutated(false))
        }
        WorkspaceCommand::SetSheetKomasWidth { sheet_id, width } => {
            let (_, count) = state.set_sheet_komas_width(&sheet_id, width)?;
            Ok(if count > 0 {
                WorkspaceOutcome::mutated(false)
            } else {
                WorkspaceOutcome::default()
            })
        }
        WorkspaceCommand::CycleWidthPreset => {
            Ok(if state.cycle_width_preset(&config.width_presets) {
                WorkspaceOutcome::mutated(true)
            } else {
                WorkspaceOutcome::default()
            })
        }
        WorkspaceCommand::ApplyWidthPreset { index } => {
            if state.apply_width_preset(&config.width_presets, index) {
                state.mode = InputMode::ContentInput;
                Ok(WorkspaceOutcome {
                    state_dirty: true,
                    reveal_focused: true,
                    mode_changed: true,
                    ..Default::default()
                })
            } else {
                state.mode = InputMode::ContentInput;
                Ok(WorkspaceOutcome {
                    mode_changed: true,
                    toast: Some(format!("No width preset #{}", index + 1)),
                    ..Default::default()
                })
            }
        }
        WorkspaceCommand::ToggleMaximizeFocusedKoma => {
            Ok(if state.toggle_maximize_focused_koma() {
                WorkspaceOutcome::mutated(true)
            } else {
                WorkspaceOutcome::default()
            })
        }
        WorkspaceCommand::ToggleOverview => {
            state.mode = if state.mode == InputMode::Overview {
                InputMode::ContentInput
            } else {
                InputMode::Overview
            };
            Ok(WorkspaceOutcome {
                reveal_focused: true,
                mode_changed: true,
                ..Default::default()
            })
        }
    }
}

pub fn dispatch_koma_command(
    state: &mut WorkspaceState,
    config: &Config,
    cmd: KomaCommand,
    caller: Option<&KomaId>,
    live_url_fn: impl Fn(&Koma) -> Option<String>,
) -> Result<(IpcPayload, WorkspaceOutcome), String> {
    match cmd {
        KomaCommand::List(args) => {
            let sheet = match args.sheet_id.as_deref().map(SheetId::from) {
                Some(id) => state.sheets().iter().find(|sheet| sheet.id == id),
                None => Some(
                    caller
                        .and_then(|id| state.sheet_containing_koma(id))
                        .unwrap_or_else(|| state.current_sheet()),
                ),
            }
            .ok_or_else(|| format!("Sheet not found: {}", args.sheet_id.unwrap_or_default()))?;
            let komas = sheet
                .komas()
                .iter()
                .map(|koma| summarize_koma(state, sheet, koma, live_url_fn(koma)))
                .collect();
            Ok((
                IpcPayload::KomaList {
                    sheet_id: sheet.id.to_string(),
                    komas,
                },
                WorkspaceOutcome::default(),
            ))
        }
        KomaCommand::Focused => {
            let sheet = state.current_sheet();
            let koma = sheet
                .focused_koma()
                .map(|koma| summarize_koma(state, sheet, koma, live_url_fn(koma)));
            Ok((
                IpcPayload::KomaFocused(KomaFocusedData {
                    sheet_id: sheet.id.to_string(),
                    koma,
                }),
                WorkspaceOutcome::default(),
            ))
        }
        KomaCommand::Exists { koma_id } => {
            let koma_id = KomaId::from(koma_id);
            let exists = state.koma_by_id(&koma_id).is_some();
            Ok((
                IpcPayload::KomaExists {
                    koma_id: koma_id.into_string(),
                    exists,
                },
                WorkspaceOutcome::default(),
            ))
        }
        KomaCommand::Focus { koma_id } => {
            let koma_id = KomaId::from(koma_id);
            let outcome = execute_workspace_command(
                state,
                config,
                WorkspaceCommand::FocusKoma {
                    koma_id: koma_id.clone(),
                },
            )?;
            Ok((
                IpcPayload::KomaId {
                    koma_id: koma_id.into_string(),
                },
                outcome,
            ))
        }
        KomaCommand::Move { koma_id, placement } => {
            let koma_id = KomaId::from(koma_id);
            let outcome = execute_workspace_command(
                state,
                config,
                WorkspaceCommand::MoveKoma {
                    koma_id: koma_id.clone(),
                    placement: core_placement(placement),
                },
            )?;
            Ok((
                IpcPayload::KomaId {
                    koma_id: koma_id.into_string(),
                },
                outcome,
            ))
        }
        KomaCommand::Resize { koma_id, width } => {
            let koma_id = KomaId::from(koma_id);
            let width = state.set_koma_width(&koma_id, width)?;
            Ok((
                IpcPayload::KomaResized {
                    koma_id: koma_id.into_string(),
                    width,
                },
                WorkspaceOutcome::mutated(false),
            ))
        }
        KomaCommand::ResizeAll(args) => {
            let sheet_id = match args.sheet_id.map(SheetId::from) {
                Some(id) => id,
                None => caller
                    .and_then(|id| state.sheet_containing_koma(id))
                    .unwrap_or_else(|| state.current_sheet())
                    .id
                    .clone(),
            };
            let (width, count) = state.set_sheet_komas_width(&sheet_id, args.width)?;
            let outcome = if count > 0 {
                WorkspaceOutcome::mutated(false)
            } else {
                WorkspaceOutcome::default()
            };
            Ok((
                IpcPayload::KomaResizedAll {
                    sheet_id: sheet_id.into_string(),
                    width,
                    count,
                },
                outcome,
            ))
        }
        KomaCommand::Close { koma_id } => {
            let koma_id = KomaId::from(koma_id);
            let outcome = execute_workspace_command(
                state,
                config,
                WorkspaceCommand::CloseKoma {
                    koma_id: koma_id.clone(),
                    prefer_left: false,
                },
            )?;
            Ok((
                IpcPayload::KomaId {
                    koma_id: koma_id.into_string(),
                },
                outcome,
            ))
        }
    }
}

pub fn dispatch_sheet_command(
    state: &mut WorkspaceState,
    config: &Config,
    cmd: SheetCommand,
    home_dir: Option<&str>,
    live_url_fn: impl Fn(&Koma) -> Option<String>,
) -> Result<(IpcPayload, WorkspaceOutcome), String> {
    match cmd {
        SheetCommand::Close(SheetCloseArgs { sheet_id, force }) => {
            let command = WorkspaceCommand::CloseSheetById {
                sheet_id: sheet_id
                    .map(SheetId::from)
                    .unwrap_or_else(|| state.current_sheet().id.clone()),
                force,
            };
            let outcome = execute_workspace_command(state, config, command)?;
            Ok((IpcPayload::Ack, outcome))
        }
        SheetCommand::List => {
            let sheets = state
                .sheets()
                .iter()
                .enumerate()
                .map(|(index, sheet)| SheetListEntry {
                    id: sheet.id.to_string(),
                    label: sheet.label.clone(),
                    is_active: index == state.active_sheet_index(),
                    koma_count: sheet.komas().len(),
                })
                .collect();
            Ok((
                IpcPayload::SheetList { sheets },
                WorkspaceOutcome::default(),
            ))
        }
        SheetCommand::New { label, focus } => {
            let sheet = state.add_named_sheet(&label, focus)?;
            let sheet_id = sheet.id.to_string();
            Ok((
                IpcPayload::SheetId { sheet_id },
                WorkspaceOutcome::mutated(focus),
            ))
        }
        SheetCommand::Focus { sheet_index } => {
            let idx = sheet_index
                .checked_sub(1)
                .filter(|&i| i < state.sheets().len())
                .ok_or_else(|| {
                    format!(
                        "Sheet index out of range (expected 1..={})",
                        state.sheets().len()
                    )
                })?;
            let outcome = execute_workspace_command(
                state,
                config,
                WorkspaceCommand::SwitchSheet { index: idx },
            )?;
            Ok((IpcPayload::Ack, outcome))
        }
        SheetCommand::PresetList => {
            let presets = available_sheet_presets(&state.personal_presets, &config.sheet_presets)
                .map(|p| PresetSummary {
                    name: p.name.to_owned(),
                    komas: p.komas.to_vec(),
                    personal: p.personal,
                })
                .collect();
            Ok((
                IpcPayload::PresetList { presets },
                WorkspaceOutcome::default(),
            ))
        }
        SheetCommand::PresetSave { name } => {
            let preset = state.save_current_sheet_as_preset(&name)?;
            let outcome = WorkspaceOutcome {
                state_dirty: true,
                toast: Some(format!("Saved preset: {}", preset.name)),
                ..Default::default()
            };
            Ok((IpcPayload::PresetSaved { name: preset.name }, outcome))
        }
        SheetCommand::PresetApply { name } => {
            let outcome = execute_workspace_command(
                state,
                config,
                WorkspaceCommand::ApplySheetPreset {
                    name,
                    home_dir: home_dir.map(str::to_owned),
                },
            )?;
            Ok((
                IpcPayload::PresetApplied {
                    sheet_index: state.active_sheet_index() + 1,
                },
                outcome,
            ))
        }
        SheetCommand::Overview => {
            let sheets = state
                .sheets()
                .iter()
                .enumerate()
                .map(|(i, sheet)| SheetSummary {
                    id: sheet.id.to_string(),
                    label: sheet.label.clone(),
                    is_active: i == state.active_sheet_index(),
                    komas: sheet
                        .komas()
                        .iter()
                        .map(|koma| summarize_koma(state, sheet, koma, live_url_fn(koma)))
                        .collect(),
                })
                .collect();
            Ok((IpcPayload::Overview { sheets }, WorkspaceOutcome::default()))
        }
        SheetCommand::OverviewToggle => {
            let outcome =
                execute_workspace_command(state, config, WorkspaceCommand::ToggleOverview)?;
            Ok((IpcPayload::Ack, outcome))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::persistence;
    use koma_core::model::{KomaSizing, KomaWidth, VimiumOverride, DEFAULT_KOMA_WIDTH};

    #[test]
    fn sheet_close_requires_force_for_open_komas_with_or_without_an_id() {
        let config = Config::default();
        for explicit in [false, true] {
            for populated in [false, true] {
                for force in [false, true] {
                    let mut state = WorkspaceState::new();
                    state.add_sheet(populated);
                    let sheet_id = explicit.then(|| state.current_sheet().id.to_string());
                    let result = dispatch_sheet_command(
                        &mut state,
                        &config,
                        SheetCommand::Close(SheetCloseArgs { sheet_id, force }),
                        None,
                        |_| None,
                    );
                    let allowed = !populated || force;
                    assert_eq!(result.is_ok(), allowed);
                    assert_eq!(state.sheets().len(), if allowed { 1 } else { 2 });
                }
            }
        }
    }

    #[test]
    fn overview_summary_carries_cwd_status_and_unread_count() {
        use koma_core::model::{
            ProgramStatusKind, ProgramStatusRecord, ProgramStatusState, ProgramStatusUpdate,
        };

        let mut state = WorkspaceState::new();
        let config = Config::default();
        let created = execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::CreateKoma {
                input: KomaInput::Terminal {
                    cwd: Some("/tmp/proj".into()),
                    command: None,
                },
                recent: Some("/tmp/proj".into()),
                caller: None,
                options: None,
            },
        )
        .unwrap();
        let koma_id = created.created_koma.unwrap().id;
        state.apply_program_status(
            &koma_id,
            ProgramStatusUpdate::Report(ProgramStatusRecord {
                id: "agent".into(),
                state: ProgramStatusState::Blocked,
                kind: ProgramStatusKind::Question,
                progress: None,
                app: "agent".into(),
                title: "Needs input".into(),
                message: "Which option?".into(),
                updated_at_ms: 1_700_000_000_000,
            }),
        );
        state.push_notification(koma_id.clone(), "Done", "Finished", 1_700_000_000_000);

        let (payload, _) =
            dispatch_sheet_command(&mut state, &config, SheetCommand::Overview, None, |_| None)
                .unwrap();
        let IpcPayload::Overview { sheets } = payload else {
            panic!("expected Overview payload");
        };
        let koma = &sheets[0].komas[0];
        let KomaSummaryContent::Terminal { cwd } = &koma.content else {
            panic!("expected Terminal content");
        };
        assert_eq!(cwd.as_deref(), Some("/tmp/proj"));
        let status = koma.status.as_ref().expect("status present");
        assert_eq!(status.state, "blocked");
        assert_eq!(status.kind.as_deref(), Some("question"));
        assert_eq!(koma.unread_count, 1);
    }

    #[test]
    fn workspace_commands_cover_all_operations_without_ui() {
        let mut state = WorkspaceState::new();
        let config = Config::default();

        // Add koma & sheet
        let created = execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::CreateKoma {
                input: KomaInput::Terminal {
                    cwd: Some("/tmp/proj".into()),
                    command: None,
                },
                recent: Some("/tmp/proj".into()),
                caller: None,
                options: None,
            },
        )
        .unwrap();
        let first_id = created.created_koma.unwrap().id;
        assert_eq!(state.current_sheet().komas().len(), 1);
        assert_eq!(state.current_sheet().komas()[0].label, "Shell (proj)");

        let second = execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::CreateKoma {
                input: KomaInput::Web {
                    url: "https://example.com".into(),
                    label: "example.com".into(),
                },
                recent: None,
                caller: None,
                options: None,
            },
        )
        .unwrap()
        .created_koma
        .unwrap();
        assert_eq!(state.current_sheet().komas().len(), 2);

        // Select / reorder / rename
        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::FocusKoma {
                koma_id: first_id.clone(),
            },
        )
        .unwrap();
        assert_eq!(state.focused_koma().map(|k| &k.id), Some(&first_id));

        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::MoveFocusedKoma { delta: 1 },
        )
        .unwrap();
        assert_eq!(state.current_sheet().komas()[1].id, first_id);

        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::RenameKoma {
                koma_id: first_id.clone(),
                name: "Dev Shell".into(),
            },
        )
        .unwrap();
        assert_eq!(state.koma_by_id(&first_id).unwrap().label, "Dev Shell");

        // Width & maximize
        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::ResizeFocusedKoma {
                step: 1,
                usable_width: 1200.0,
            },
        )
        .unwrap();
        assert!(matches!(
            state.koma_by_id(&first_id).unwrap().sizing.display_width(),
            KomaWidth::Fixed(w) if w.pixels() > DEFAULT_KOMA_WIDTH
        ));

        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::ToggleMaximizeFocusedKoma,
        )
        .unwrap();
        assert!(matches!(
            state.koma_by_id(&first_id).unwrap().sizing,
            KomaSizing::Maximized { .. }
        ));
        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::ToggleMaximizeFocusedKoma,
        )
        .unwrap();
        assert!(matches!(
            state.koma_by_id(&first_id).unwrap().sizing,
            KomaSizing::Normal(_)
        ));

        // Duplicate
        let dup = execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::DuplicateFocusedKoma {
                live_url: None,
                extra_sessions: Vec::new(),
                shell_notice: None,
            },
        )
        .unwrap()
        .created_koma
        .unwrap();
        assert_ne!(dup.id, first_id);
        assert_eq!(state.current_sheet().komas().len(), 3);

        // Close & reopen
        let close_out = execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::CloseKoma {
                koma_id: second.id.clone(),
                prefer_left: false,
            },
        )
        .unwrap();
        assert_eq!(
            close_out.effects,
            vec![WorkspaceEffect::CloseKomaView {
                koma_id: second.id,
                animate: true,
            }]
        );
        assert_eq!(state.current_sheet().komas().len(), 2);

        let reopen_out =
            execute_workspace_command(&mut state, &config, WorkspaceCommand::ReopenClosedKoma)
                .unwrap();
        assert!(matches!(
            reopen_out.effects.as_slice(),
            [WorkspaceEffect::RestoreWebSettings { .. }]
        ));
        assert_eq!(state.current_sheet().komas().len(), 3);

        // Sheet add / rename / move / switch / close
        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::AddNamedSheet {
                label: "Docs".into(),
                focus: true,
            },
        )
        .unwrap();
        assert_eq!(state.sheets().len(), 2);
        assert_eq!(state.current_sheet().label, "Docs");
        let docs_id = state.current_sheet().id.clone();

        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::RenameSheet {
                sheet_id: docs_id.clone(),
                name: "Reference".into(),
            },
        )
        .unwrap();
        assert_eq!(state.current_sheet().label, "Reference");

        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::MoveCurrentSheet { delta: -1 },
        )
        .unwrap();
        assert_eq!(state.sheets()[0].id, docs_id);

        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::CloseSheetById {
                sheet_id: docs_id,
                force: false,
            },
        )
        .unwrap();
        assert_eq!(state.sheets().len(), 1);
    }

    #[test]
    fn v012_state_copy_round_trip_mutates_without_altering_source() {
        let v012_json = r#"{
  "version": 2,
  "profile_id": "work",
  "active_sheet": 0,
  "next_koma_seq": 4,
  "next_sheet_seq": 3,
  "sheets": [
    {
      "id": "sheet-1",
      "label": "Main",
      "focused_koma_id": "koma-2",
      "komas": [
        {
          "id": "koma-1",
          "label": "Shell (repo)",
          "content": {
            "Terminal": {
              "cwd": "/tmp/repo",
              "command": "zsh"
            }
          },
          "width": 600.0,
          "ratio": null
        },
        {
          "id": "koma-2",
          "label": "Docs",
          "content": {
            "Web": {
              "url": "https://example.org/docs",
              "koma_api_enabled": true,
              "vimium_override": false
            }
          },
          "width": 600.0,
          "ratio": 0.5
        }
      ]
    },
    {
      "id": "sheet-2",
      "label": "Notes",
      "focused_koma_id": null,
      "komas": []
    }
  ],
  "drawer": [
    {
      "id": "koma-3",
      "label": "Stowed",
      "content": {
        "Web": {
          "url": "https://example.com",
          "koma_api_enabled": false,
          "vimium_override": true
        }
      },
      "width": 500.0,
      "ratio": null
    }
  ],
  "recents": [
    { "input": "/tmp/repo", "label": "Shell (repo)" }
  ],
  "personal_presets": [
    { "name": "dev", "komas": ["~/repo", "https://example.org/docs"] }
  ]
}"#;

        let base = std::env::temp_dir().join(format!("koma-a01-v012-{}", std::process::id()));
        let source_dir = base.join("source");
        let work_dir = base.join("work");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&source_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();

        let source_file = source_dir.join("state.json");
        std::fs::write(&source_file, v012_json).unwrap();
        std::fs::copy(&source_file, work_dir.join("state.json")).unwrap();

        // Load from copied directory
        let mut state = persistence::load(&work_dir).unwrap().unwrap();
        assert_eq!(state.profile_id().unwrap().as_str(), "work");
        assert_eq!(state.sheets().len(), 2);
        assert_eq!(state.drawer().items().len(), 1);
        assert_eq!(state.recents.len(), 1);
        assert_eq!(state.personal_presets.len(), 1);
        assert_eq!(
            state.koma_by_id(&"koma-1".into()).unwrap().cwd(),
            Some("/tmp/repo")
        );
        assert_eq!(
            state.koma_by_id(&"koma-2".into()).unwrap().url(),
            Some("https://example.org/docs")
        );
        assert!(matches!(
            state.koma_by_id(&"koma-2".into()).unwrap().content,
            KomaContent::Web {
                koma_api_enabled: true,
                vimium_override: VimiumOverride::Disabled,
                ..
            }
        ));

        // Mutate using UI-independent workspace commands
        let config = Config::default();
        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::RenameKoma {
                koma_id: "koma-2".into(),
                name: "Updated Docs".into(),
            },
        )
        .unwrap();
        execute_workspace_command(
            &mut state,
            &config,
            WorkspaceCommand::CreateKoma {
                input: KomaInput::Terminal {
                    cwd: Some("/tmp/added".into()),
                    command: None,
                },
                recent: None,
                caller: None,
                options: None,
            },
        )
        .unwrap();

        // Save to work_dir and reload
        persistence::save(&work_dir, &state).unwrap();
        let reloaded = persistence::load(&work_dir).unwrap().unwrap();
        assert_eq!(
            reloaded.koma_by_id(&"koma-2".into()).unwrap().label,
            "Updated Docs"
        );
        assert_eq!(reloaded.sheets()[0].komas().len(), 3);
        assert_eq!(reloaded.drawer().items().len(), 1);
        assert_eq!(reloaded.personal_presets[0].name, "dev");

        // Verify source data remained completely unchanged
        assert_eq!(std::fs::read_to_string(&source_file).unwrap(), v012_json);
        let _ = std::fs::remove_dir_all(&base);
    }
}
