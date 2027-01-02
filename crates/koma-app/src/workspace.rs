//! UI-independent Workspace application commands and IPC dispatch boundary.

use std::time::{SystemTime, UNIX_EPOCH};

use koma_core::input::KomaInput;
use koma_core::model::{
    InputMode, InsertKomaOptions, Koma, KomaContent, KomaId, KomaPlacement, NotificationState,
    ProfileState, ProgramStatusKind, ProgramStatusState, ProgramStatuses, SheetId, SheetState,
    TerminalLaunch, VimiumOverride, WorkspaceState,
};
use koma_ipc::protocol::{
    IpcPayload, KomaCommand, KomaFocusedData, KomaPlacement as IpcPlacement, KomaStatusSummary,
    KomaSummary, KomaSummaryContent, PresetSummary, SheetCloseArgs, SheetCommand, SheetListEntry,
    SheetSummary,
};

use crate::data::config::Config;
use crate::data::sheet_presets::available_sheet_presets;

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

fn summarize_koma(
    statuses: &ProgramStatuses,
    notifications: &NotificationState,
    sheet: &SheetState,
    koma: &Koma,
) -> KomaSummary {
    let content = match &koma.content {
        KomaContent::Terminal { .. } => KomaSummaryContent::Terminal {
            cwd: koma.cwd().map(str::to_owned),
        },
        KomaContent::Web { url, .. } => KomaSummaryContent::Web { url: url.clone() },
    };
    KomaSummary {
        id: koma.id.to_string(),
        label: koma.label.clone(),
        content,
        is_focused: sheet.focused_koma_id() == Some(&koma.id),
        status: statuses.effective(&koma.id).map(|record| {
            Box::new(KomaStatusSummary {
                state: status_state_str(record.state).to_owned(),
                kind: status_kind_str(record.kind).map(str::to_owned),
                progress: record.progress,
                title: record.title.clone(),
                message: record.message.clone(),
            })
        }),
        unread_count: notifications.unread_count(&koma.id),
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
pub struct CloseSheetConfirmation {
    pub sheet_id: SheetId,
    pub label: String,
    pub koma_count: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceOutcome {
    pub(crate) profile_changed: bool,
    pub(crate) closed_komas: Vec<KomaId>,
    pub confirm_close_sheet: Option<CloseSheetConfirmation>,
    pub toast: Option<String>,
    pub created_komas: Vec<Koma>,
}

impl WorkspaceOutcome {
    fn edited() -> Self {
        Self::from_change(true)
    }

    fn from_change(profile_changed: bool) -> Self {
        Self {
            profile_changed,
            ..Default::default()
        }
    }

    pub fn notice(message: String) -> Self {
        Self {
            toast: Some(message),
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
    StowFocusedToDrawer,
    PlaceDrawerItem(Option<KomaId>),
    DiscardDrawerItem(Option<KomaId>),
    RestoreDrawerItem,
    OpenPaletteInput {
        input: KomaInput,
        raw: String,
        profile_id: String,
        socket: String,
    },
    CreateKoma {
        input: KomaInput,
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
        target_koma_id: Option<KomaId>,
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
}

fn save_sheet_preset(
    profile: &mut ProfileState,
    name: &str,
) -> Result<(String, WorkspaceOutcome), String> {
    let preset = profile.save_current_sheet_as_preset(name)?;
    let outcome = WorkspaceOutcome {
        toast: Some(format!("Saved preset: {}", preset.name)),
        ..WorkspaceOutcome::edited()
    };
    Ok((preset.name, outcome))
}

fn expand_terminal_command(
    command: &str,
    profile_id: &str,
    sheet: &SheetId,
    id: &KomaId,
    socket: &str,
) -> String {
    // Leave shell ${...} expressions intact and never re-expand inserted values.
    let mut expanded = String::with_capacity(command.len());
    let mut start = 0;
    for (pos, _) in command.match_indices('{') {
        if command[..pos].ends_with('$') {
            continue;
        }
        for (key, value) in [
            ("{profile_id}", profile_id),
            ("{sheet_id}", sheet.as_str()),
            ("{koma_id}", id.as_str()),
            ("{socket}", socket),
        ] {
            if command[pos..].starts_with(key) {
                expanded.push_str(&command[start..pos]);
                expanded.push_str(value);
                start = pos + key.len();
                break;
            }
        }
    }
    expanded.push_str(&command[start..]);
    expanded
}

fn finish_created_koma(
    state: &mut ProfileState,
    mode: &mut InputMode,
    koma: Koma,
    focused_active: bool,
    recent: Option<&str>,
) -> WorkspaceOutcome {
    if focused_active {
        *mode = InputMode::ContentInput;
    }
    if let Some(input) = recent {
        state.record_recent(input, koma.label.as_str());
    }
    WorkspaceOutcome {
        created_komas: vec![koma],
        ..WorkspaceOutcome::edited()
    }
}

pub(crate) fn discard_drawer_item(
    state: &mut WorkspaceState,
    id: Option<&KomaId>,
) -> Result<(KomaId, WorkspaceOutcome), String> {
    let item = state.discard_drawer_item(id)?;
    Ok((
        item.id,
        WorkspaceOutcome {
            toast: Some(format!("Discarded {}", item.label)),
            ..WorkspaceOutcome::edited()
        },
    ))
}

pub(crate) fn restore_drawer_item(
    state: &mut WorkspaceState,
) -> Result<(KomaId, WorkspaceOutcome), String> {
    let item = state.restore_discarded_drawer_item()?;
    Ok((
        item.id,
        WorkspaceOutcome {
            toast: Some(format!("Restored {} to Drawer", item.label)),
            ..WorkspaceOutcome::edited()
        },
    ))
}

pub(crate) fn place_drawer_item(
    state: &mut WorkspaceState,
    mode: &mut InputMode,
    id: Option<&KomaId>,
) -> Result<Koma, String> {
    let koma = state.place_drawer_item(id)?;
    *mode = InputMode::ContentInput;
    Ok(koma)
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn sheet_index(state: &WorkspaceState, id: &SheetId) -> Result<usize, String> {
    state
        .sheets()
        .iter()
        .position(|sheet| &sheet.id == id)
        .ok_or_else(|| format!("Sheet not found: {id}"))
}

pub(crate) fn execute_workspace_command(
    profile: &mut ProfileState,
    mode: &mut InputMode,
    config: &Config,
    cmd: WorkspaceCommand,
) -> Result<WorkspaceOutcome, String> {
    let state = &mut profile.workspace;
    match cmd {
        WorkspaceCommand::UpdateTerminalCwd { koma_id, target } => {
            let path = std::path::Path::new(&target);
            let changed = path.is_absolute()
                && path.is_dir()
                && state.update_terminal_metadata(&koma_id, None, Some(target));
            Ok(WorkspaceOutcome::from_change(changed))
        }
        WorkspaceCommand::UpdateTerminalTitle { koma_id, label } => {
            Ok(WorkspaceOutcome::from_change(
                state.update_terminal_metadata(&koma_id, Some(label), None),
            ))
        }
        WorkspaceCommand::MoveToPosition {
            koma_id,
            target_sheet_id,
            target_index,
        } => {
            let sheet_idx = match target_sheet_id {
                Some(id) => sheet_index(state, &id)?,
                None => state.active_sheet_index(),
            };
            Ok(WorkspaceOutcome::from_change(state.move_koma_to_position(
                &koma_id,
                sheet_idx,
                target_index,
            )))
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
            if *mode == InputMode::Overview {
                *mode = InputMode::ContentInput;
            }
            Ok(WorkspaceOutcome::from_change(changed))
        }
        WorkspaceCommand::StowFocusedToDrawer => {
            let koma = state.stow_focused_koma_to_drawer()?;
            Ok(WorkspaceOutcome {
                toast: Some(format!("Stowed {} to Drawer", koma.label)),
                ..WorkspaceOutcome::edited()
            })
        }
        WorkspaceCommand::PlaceDrawerItem(id) => {
            let item = place_drawer_item(state, mode, id.as_ref())?;
            Ok(WorkspaceOutcome {
                created_komas: vec![item],
                ..WorkspaceOutcome::edited()
            })
        }
        WorkspaceCommand::DiscardDrawerItem(id) => {
            discard_drawer_item(state, id.as_ref()).map(|(_, outcome)| outcome)
        }
        WorkspaceCommand::RestoreDrawerItem => {
            restore_drawer_item(state).map(|(_, outcome)| outcome)
        }
        WorkspaceCommand::OpenPaletteInput {
            mut input,
            raw,
            profile_id,
            socket,
        } => {
            let (koma, focused_active) =
                state.insert_koma_after_with_width(None, config.default_width, |sheet, id| {
                    if let KomaInput::Terminal {
                        command: Some(command),
                        ..
                    } = &mut input
                    {
                        *command =
                            expand_terminal_command(command, &profile_id, sheet, id, &socket);
                    }
                    KomaContent::from_input(input)
                });
            Ok(finish_created_koma(
                profile,
                mode,
                koma,
                focused_active,
                Some(&raw),
            ))
        }
        WorkspaceCommand::CreateKoma {
            input,
            caller,
            options,
        } => {
            let (label, spec) = KomaContent::from_input(input);
            let mut opts = options.unwrap_or_default();
            if opts.width.is_none() {
                opts.width = Some(config.default_width);
            }
            let (koma, focused_active) =
                state.insert_koma_with_options(label, spec, caller.as_ref(), opts)?;
            Ok(finish_created_koma(
                profile,
                mode,
                koma,
                focused_active,
                None,
            ))
        }
        WorkspaceCommand::AddSheet => {
            state.add_sheet(false);
            Ok(WorkspaceOutcome::edited())
        }
        WorkspaceCommand::AddNamedSheet { label, focus } => {
            state.add_named_sheet(&label, focus)?;
            Ok(WorkspaceOutcome::edited())
        }
        WorkspaceCommand::ApplySheetPreset { name, home_dir } => {
            let (preset_name, komas) =
                available_sheet_presets(&profile.personal_presets, &config.sheet_presets)
                    .find(|p| p.name.eq_ignore_ascii_case(&name))
                    .map(|p| (p.name.to_owned(), p.komas.to_vec()))
                    .ok_or_else(|| format!("Unknown sheet preset: {name}"))?;
            state.apply_sheet_preset_with_width(
                &preset_name,
                &komas,
                home_dir.as_deref(),
                true,
                config.default_width,
            )?;
            let created_komas = state.current_sheet().komas().to_vec();
            *mode = InputMode::ContentInput;
            Ok(WorkspaceOutcome {
                created_komas,
                ..WorkspaceOutcome::edited()
            })
        }
        WorkspaceCommand::SaveSheetPreset { name } => {
            save_sheet_preset(profile, &name).map(|(_, outcome)| outcome)
        }
        WorkspaceCommand::MoveFocusedKoma { delta } => Ok(WorkspaceOutcome::from_change(
            state.move_focused_koma(delta),
        )),
        WorkspaceCommand::MoveFocusedKomaToSheet { delta } => Ok(WorkspaceOutcome::from_change(
            state.move_focused_koma_to_sheet(delta),
        )),
        WorkspaceCommand::MoveKoma { koma_id, placement } => {
            let moved = state.move_koma_without_focusing(&koma_id, &placement)?;
            Ok(WorkspaceOutcome::from_change(moved))
        }
        WorkspaceCommand::MoveCurrentSheet { delta } => Ok(WorkspaceOutcome::from_change(
            state.move_current_sheet(delta),
        )),
        WorkspaceCommand::FocusRelativeKoma { delta } => Ok(WorkspaceOutcome::from_change(
            state.focus_relative_koma(delta),
        )),
        WorkspaceCommand::FocusKoma { koma_id } => {
            if state.koma_by_id(&koma_id).is_none() {
                return Err(format!("Koma not found: {koma_id}"));
            }
            let focus_changed = state.focus_koma_by_id(&koma_id);
            *mode = InputMode::ContentInput;
            Ok(WorkspaceOutcome::from_change(focus_changed))
        }
        WorkspaceCommand::SwitchSheet { index } => {
            Ok(WorkspaceOutcome::from_change(state.switch_sheet(index)))
        }
        WorkspaceCommand::SwitchSheetRelative { delta, wrap } => Ok(WorkspaceOutcome::from_change(
            state.switch_sheet_relative(delta, wrap),
        )),
        WorkspaceCommand::CloseKoma {
            koma_id,
            prefer_left,
        } => {
            let removed = state
                .close_koma(&koma_id, prefer_left)
                .ok_or_else(|| format!("Koma not found: {koma_id}"))?;
            Ok(WorkspaceOutcome {
                closed_komas: vec![removed.id],
                ..WorkspaceOutcome::edited()
            })
        }
        WorkspaceCommand::CloseFocusedKoma { prefer_left } => {
            let Some(id) = state.focused_koma().map(|k| k.id.clone()) else {
                return Ok(WorkspaceOutcome::notice("No koma to close".into()));
            };
            execute_workspace_command(
                profile,
                mode,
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
                let sheet_id = sheet.id.clone();
                return execute_workspace_command(
                    profile,
                    mode,
                    config,
                    WorkspaceCommand::CloseSheetById {
                        sheet_id,
                        force: false,
                    },
                );
            }
            Ok(WorkspaceOutcome {
                confirm_close_sheet: Some(CloseSheetConfirmation {
                    sheet_id: sheet.id.clone(),
                    label: sheet.label.clone(),
                    koma_count: sheet.komas().len(),
                }),
                ..Default::default()
            })
        }
        WorkspaceCommand::CloseSheetById { sheet_id, force } => {
            let (removed, _) = state.remove_sheet_by_id(&sheet_id, force)?;
            Ok(WorkspaceOutcome {
                closed_komas: removed.komas().iter().map(|k| k.id.clone()).collect(),
                ..WorkspaceOutcome::edited()
            })
        }
        WorkspaceCommand::ReopenClosedKoma => {
            let Some(koma) = state.reopen_closed_koma(&config.terminal.session_prefixes) else {
                return Ok(WorkspaceOutcome::notice("No closed Koma to reopen".into()));
            };
            let label = koma.label.clone();
            Ok(WorkspaceOutcome {
                toast: Some(format!("Reopened {label}")),
                created_komas: vec![koma],
                ..WorkspaceOutcome::edited()
            })
        }
        WorkspaceCommand::DuplicateFocusedKoma {
            target_koma_id,
            live_url,
            extra_sessions,
            shell_notice,
        } => {
            let duplicated = match target_koma_id {
                Some(koma_id) => {
                    let Some(koma) = state.duplicate_koma(
                        &koma_id,
                        &config.terminal.session_prefixes,
                        &extra_sessions,
                        live_url,
                    ) else {
                        return Ok(WorkspaceOutcome::default());
                    };
                    koma
                }
                None => state.duplicate_focused_koma(
                    &config.terminal.session_prefixes,
                    &extra_sessions,
                    live_url,
                )?,
            };
            let toast = shell_notice.filter(|_| duplicated.command().is_none());
            Ok(WorkspaceOutcome {
                toast,
                created_komas: vec![duplicated],
                ..WorkspaceOutcome::edited()
            })
        }
        WorkspaceCommand::RenameKoma { koma_id, name } => {
            state.rename_koma(&koma_id, &name)?;
            Ok(WorkspaceOutcome::edited())
        }
        WorkspaceCommand::SetWebVimiumOverride { koma_id, value } => {
            let override_value = match value {
                None => VimiumOverride::Inherit,
                Some(true) => VimiumOverride::Enabled,
                Some(false) => VimiumOverride::Disabled,
            };
            Ok(WorkspaceOutcome::from_change(
                state.set_vimium_override(&koma_id, override_value),
            ))
        }
        WorkspaceCommand::RenameSheet { sheet_id, name } => {
            state.rename_sheet(&sheet_id, &name)?;
            Ok(WorkspaceOutcome::edited())
        }
        WorkspaceCommand::ResizeFocusedKoma { step, usable_width } => {
            Ok(WorkspaceOutcome::from_change(state.resize_focused_koma(
                step as f64 * config.width_step,
                usable_width,
                config.koma_gap,
            )))
        }
        WorkspaceCommand::SetKomaWidth { koma_id, width } => {
            state.set_koma_width(&koma_id, width)?;
            Ok(WorkspaceOutcome::edited())
        }
        WorkspaceCommand::SetSheetKomasWidth { sheet_id, width } => {
            let (_, count) = state.set_sheet_komas_width(&sheet_id, width)?;
            Ok(WorkspaceOutcome::from_change(count > 0))
        }
        WorkspaceCommand::CycleWidthPreset => Ok(WorkspaceOutcome::from_change(
            state.cycle_width_preset(&config.width_presets),
        )),
        WorkspaceCommand::ApplyWidthPreset { index } => {
            *mode = InputMode::ContentInput;
            Ok(if state.apply_width_preset(&config.width_presets, index) {
                WorkspaceOutcome::edited()
            } else {
                WorkspaceOutcome::notice(format!("No width preset #{}", index + 1))
            })
        }
        WorkspaceCommand::ToggleMaximizeFocusedKoma => Ok(WorkspaceOutcome::from_change(
            state.toggle_maximize_focused_koma(),
        )),
    }
}

pub(crate) fn dispatch_koma_command(
    profile: &mut ProfileState,
    mode: &mut InputMode,
    config: &Config,
    cmd: KomaCommand,
    caller: Option<&KomaId>,
    notifications: &NotificationState,
    statuses: &ProgramStatuses,
) -> Result<(IpcPayload, WorkspaceOutcome), String> {
    let state = &mut profile.workspace;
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
                .map(|koma| summarize_koma(statuses, notifications, sheet, koma))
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
                .map(|koma| summarize_koma(statuses, notifications, sheet, koma));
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
                profile,
                mode,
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
                profile,
                mode,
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
                WorkspaceOutcome::edited(),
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
            let outcome = WorkspaceOutcome::from_change(count > 0);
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
                profile,
                mode,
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

pub(crate) fn dispatch_sheet_command(
    profile: &mut ProfileState,
    mode: &mut InputMode,
    config: &Config,
    cmd: SheetCommand,
    home_dir: Option<&str>,
    notifications: &NotificationState,
    statuses: &ProgramStatuses,
) -> Result<(IpcPayload, WorkspaceOutcome), String> {
    let state = &mut profile.workspace;
    match cmd {
        SheetCommand::Close(SheetCloseArgs { sheet_id, force }) => {
            let command = WorkspaceCommand::CloseSheetById {
                sheet_id: sheet_id
                    .map(SheetId::from)
                    .unwrap_or_else(|| state.current_sheet().id.clone()),
                force,
            };
            let outcome = execute_workspace_command(profile, mode, config, command)?;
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
            Ok((IpcPayload::SheetId { sheet_id }, WorkspaceOutcome::edited()))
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
                profile,
                mode,
                config,
                WorkspaceCommand::SwitchSheet { index: idx },
            )?;
            Ok((IpcPayload::Ack, outcome))
        }
        SheetCommand::PresetList => {
            let presets = available_sheet_presets(&profile.personal_presets, &config.sheet_presets)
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
            let (name, outcome) = save_sheet_preset(profile, &name)?;
            Ok((IpcPayload::PresetSaved { name }, outcome))
        }
        SheetCommand::PresetApply { name } => {
            let outcome = execute_workspace_command(
                profile,
                mode,
                config,
                WorkspaceCommand::ApplySheetPreset {
                    name,
                    home_dir: home_dir.map(str::to_owned),
                },
            )?;
            Ok((
                IpcPayload::PresetApplied {
                    sheet_index: profile.workspace.active_sheet_index() + 1,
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
                        .map(|koma| summarize_koma(statuses, notifications, sheet, koma))
                        .collect(),
                })
                .collect();
            Ok((IpcPayload::Overview { sheets }, WorkspaceOutcome::default()))
        }
        SheetCommand::OverviewToggle => {
            mode.toggle_overview();
            Ok((IpcPayload::Ack, WorkspaceOutcome::default()))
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
                    let mut state = ProfileState::default();
                    let mut mode = InputMode::ContentInput;
                    state.workspace.add_sheet(populated);
                    let sheet_id = explicit.then(|| state.workspace.current_sheet().id.to_string());
                    let result = dispatch_sheet_command(
                        &mut state,
                        &mut mode,
                        &config,
                        SheetCommand::Close(SheetCloseArgs { sheet_id, force }),
                        None,
                        &NotificationState::default(),
                        &ProgramStatuses::default(),
                    );
                    let allowed = !populated || force;
                    assert_eq!(result.is_ok(), allowed);
                    assert_eq!(state.workspace.sheets().len(), if allowed { 1 } else { 2 });
                }
            }
        }
    }

    #[test]
    fn terminal_placeholders_preserve_shell_variables_and_do_not_expand_values_again() {
        let command = expand_terminal_command(
            "echo {socket} ${koma_id} {unknown} {koma_id}",
            "default",
            &SheetId::from("sheet-1"),
            &KomaId::from("koma-2"),
            "/tmp/{sheet_id}",
        );
        assert_eq!(command, "echo /tmp/{sheet_id} ${koma_id} {unknown} koma-2");
    }

    #[test]
    fn overview_summary_carries_cwd_status_and_unread_count() {
        use koma_core::model::{
            ProgramStatusKind, ProgramStatusRecord, ProgramStatusState, ProgramStatusUpdate,
        };

        let mut state = ProfileState::default();
        let mut mode = InputMode::ContentInput;
        let config = Config::default();
        let created = execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::OpenPaletteInput {
                input: KomaInput::Terminal {
                    cwd: Some("/tmp/proj".into()),
                    command: None,
                },
                raw: "/tmp/proj".into(),
                profile_id: "default".into(),
                socket: String::new(),
            },
        )
        .unwrap();
        let koma_id = created.created_komas.into_iter().next().unwrap().id;
        let mut statuses = ProgramStatuses::default();
        statuses.apply(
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
        let mut notifications = NotificationState::default();
        notifications.push(koma_id.clone(), "Done", "Finished", 1_700_000_000_000);

        let (payload, _) = dispatch_sheet_command(
            &mut state,
            &mut mode,
            &config,
            SheetCommand::Overview,
            None,
            &notifications,
            &statuses,
        )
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
    fn vimium_override_only_requests_save_on_change() {
        let mut state = ProfileState::default();
        let web = state
            .workspace
            .insert_koma_after_focused("Web".into(), KomaContent::web("https://example.com"));
        let mut mode = InputMode::ContentInput;
        let mut set = |koma_id| {
            execute_workspace_command(
                &mut state,
                &mut mode,
                &Config::default(),
                WorkspaceCommand::SetWebVimiumOverride {
                    koma_id,
                    value: Some(false),
                },
            )
            .unwrap()
            .profile_changed
        };
        assert!(set(web.id.clone()));
        assert!(!set(web.id));
        assert!(!set("missing".into()));
    }

    #[test]
    fn workspace_commands_cover_all_operations_without_ui() {
        let mut state = ProfileState::default();
        let mut mode = InputMode::ContentInput;
        let config = Config::default();

        // Add koma & sheet
        let created = execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::OpenPaletteInput {
                input: KomaInput::Terminal {
                    cwd: Some("/tmp/proj".into()),
                    command: None,
                },
                raw: "/tmp/proj".into(),
                profile_id: "default".into(),
                socket: String::new(),
            },
        )
        .unwrap();
        let first_id = created.created_komas.into_iter().next().unwrap().id;
        assert_eq!(state.workspace.current_sheet().komas().len(), 1);
        assert_eq!(
            state.workspace.current_sheet().komas()[0].label,
            "Shell (proj)"
        );

        let second = execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::CreateKoma {
                input: KomaInput::Web {
                    url: "https://example.com".into(),
                    label: "example.com".into(),
                },
                caller: None,
                options: None,
            },
        )
        .unwrap()
        .created_komas
        .into_iter()
        .next()
        .unwrap();
        assert_eq!(state.workspace.current_sheet().komas().len(), 2);

        // Select / reorder / rename
        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::FocusKoma {
                koma_id: first_id.clone(),
            },
        )
        .unwrap();
        assert_eq!(
            state.workspace.focused_koma().map(|k| &k.id),
            Some(&first_id)
        );

        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::MoveFocusedKoma { delta: 1 },
        )
        .unwrap();
        assert_eq!(state.workspace.current_sheet().komas()[1].id, first_id);

        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::RenameKoma {
                koma_id: first_id.clone(),
                name: "Dev Shell".into(),
            },
        )
        .unwrap();
        assert_eq!(
            state.workspace.koma_by_id(&first_id).unwrap().label,
            "Dev Shell"
        );

        // Width & maximize
        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::ResizeFocusedKoma {
                step: 1,
                usable_width: 1200.0,
            },
        )
        .unwrap();
        assert!(matches!(
            state.workspace.koma_by_id(&first_id).unwrap().sizing.display_width(),
            KomaWidth::Fixed(w) if w.pixels() > DEFAULT_KOMA_WIDTH
        ));

        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::ToggleMaximizeFocusedKoma,
        )
        .unwrap();
        assert!(matches!(
            state.workspace.koma_by_id(&first_id).unwrap().sizing,
            KomaSizing::Maximized { .. }
        ));
        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::ToggleMaximizeFocusedKoma,
        )
        .unwrap();
        assert!(matches!(
            state.workspace.koma_by_id(&first_id).unwrap().sizing,
            KomaSizing::Normal(_)
        ));

        // Duplicate
        let dup = execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::DuplicateFocusedKoma {
                target_koma_id: None,
                live_url: None,
                extra_sessions: Vec::new(),
                shell_notice: None,
            },
        )
        .unwrap()
        .created_komas
        .into_iter()
        .next()
        .unwrap();
        assert_ne!(dup.id, first_id);
        assert_eq!(state.workspace.current_sheet().komas().len(), 3);

        // Close & reopen
        let close_out = execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::CloseKoma {
                koma_id: second.id.clone(),
                prefer_left: false,
            },
        )
        .unwrap();
        assert_eq!(close_out.closed_komas, std::slice::from_ref(&second.id));
        assert_eq!(state.workspace.current_sheet().komas().len(), 2);

        let reopen_out = execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::ReopenClosedKoma,
        )
        .unwrap();
        assert_eq!(reopen_out.created_komas[0].id, second.id);
        assert_eq!(state.workspace.current_sheet().komas().len(), 3);

        // Sheet add / rename / move / switch / close
        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::AddNamedSheet {
                label: "Docs".into(),
                focus: true,
            },
        )
        .unwrap();
        assert_eq!(state.workspace.sheets().len(), 2);
        assert_eq!(state.workspace.current_sheet().label, "Docs");
        let docs_id = state.workspace.current_sheet().id.clone();

        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::RenameSheet {
                sheet_id: docs_id.clone(),
                name: "Reference".into(),
            },
        )
        .unwrap();
        assert_eq!(state.workspace.current_sheet().label, "Reference");

        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::MoveCurrentSheet { delta: -1 },
        )
        .unwrap();
        assert_eq!(state.workspace.sheets()[0].id, docs_id);

        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::CloseSheetById {
                sheet_id: docs_id,
                force: false,
            },
        )
        .unwrap();
        assert_eq!(state.workspace.sheets().len(), 1);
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
        let mut mode = InputMode::ContentInput;
        assert_eq!(state.profile_id.as_ref().unwrap().as_str(), "work");
        assert_eq!(state.workspace.sheets().len(), 2);
        assert_eq!(state.workspace.drawer().items().len(), 1);
        assert_eq!(state.recents.len(), 1);
        assert_eq!(state.personal_presets.len(), 1);
        assert_eq!(
            state.workspace.koma_by_id(&"koma-1".into()).unwrap().cwd(),
            Some("/tmp/repo")
        );
        assert_eq!(
            state.workspace.koma_by_id(&"koma-2".into()).unwrap().url(),
            Some("https://example.org/docs")
        );
        assert!(matches!(
            state
                .workspace
                .koma_by_id(&"koma-2".into())
                .unwrap()
                .content,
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
            &mut mode,
            &config,
            WorkspaceCommand::RenameKoma {
                koma_id: "koma-2".into(),
                name: "Updated Docs".into(),
            },
        )
        .unwrap();
        execute_workspace_command(
            &mut state,
            &mut mode,
            &config,
            WorkspaceCommand::CreateKoma {
                input: KomaInput::Terminal {
                    cwd: Some("/tmp/added".into()),
                    command: None,
                },
                caller: None,
                options: None,
            },
        )
        .unwrap();

        // Save to work_dir and reload
        persistence::save(&work_dir, &state).unwrap();
        let reloaded = persistence::load(&work_dir).unwrap().unwrap();
        assert_eq!(
            reloaded
                .workspace
                .koma_by_id(&"koma-2".into())
                .unwrap()
                .label,
            "Updated Docs"
        );
        assert_eq!(reloaded.workspace.sheets()[0].komas().len(), 3);
        assert_eq!(reloaded.workspace.drawer().items().len(), 1);
        assert_eq!(reloaded.personal_presets[0].name, "dev");

        // Verify source data remained completely unchanged
        assert_eq!(std::fs::read_to_string(&source_file).unwrap(), v012_json);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn config_default_width_applies_to_created_komas_unless_overridden() {
        use koma_core::model::{FixedWidth, WidthRatio};

        let mut profile = ProfileState::default();
        let mut mode = InputMode::ContentInput;
        let half = KomaWidth::Proportional(WidthRatio::new(0.5).unwrap());
        let mut config = Config {
            default_width: half,
            ..Config::default()
        };
        config
            .sheet_presets
            .push(crate::data::config::SheetPresetConfig {
                name: "Dev".into(),
                komas: vec![":terminal".into(), "https://example.com".into()],
            });

        let palette = execute_workspace_command(
            &mut profile,
            &mut mode,
            &config,
            WorkspaceCommand::OpenPaletteInput {
                input: KomaInput::Terminal {
                    cwd: None,
                    command: None,
                },
                raw: ":terminal".into(),
                profile_id: "default".into(),
                socket: "/tmp/koma.sock".into(),
            },
        )
        .unwrap();
        assert_eq!(palette.created_komas[0].sizing, KomaSizing::Normal(half));

        let created = execute_workspace_command(
            &mut profile,
            &mut mode,
            &config,
            WorkspaceCommand::CreateKoma {
                input: KomaInput::Terminal {
                    cwd: None,
                    command: None,
                },
                caller: None,
                options: None,
            },
        )
        .unwrap();
        assert_eq!(created.created_komas[0].sizing, KomaSizing::Normal(half));

        let explicit = KomaWidth::Fixed(FixedWidth::new(900.0).unwrap());
        let overridden = execute_workspace_command(
            &mut profile,
            &mut mode,
            &config,
            WorkspaceCommand::CreateKoma {
                input: KomaInput::Web {
                    url: "https://example.com".into(),
                    label: "example.com".into(),
                },
                caller: None,
                options: Some(InsertKomaOptions {
                    width: Some(explicit),
                    ..Default::default()
                }),
            },
        )
        .unwrap();
        assert_eq!(
            overridden.created_komas[0].sizing,
            KomaSizing::Normal(explicit)
        );

        let preset = execute_workspace_command(
            &mut profile,
            &mut mode,
            &config,
            WorkspaceCommand::ApplySheetPreset {
                name: "Dev".into(),
                home_dir: None,
            },
        )
        .unwrap();
        assert_eq!(preset.created_komas.len(), 2);
        assert!(preset
            .created_komas
            .iter()
            .all(|koma| koma.sizing == KomaSizing::Normal(half)));
    }
}
