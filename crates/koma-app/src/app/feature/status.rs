use koma_core::model::{
    InputMode, ProgramStatusKind, ProgramStatusRecord, ProgramStatusState, ProgramStatusUpdate,
    WorkspaceState,
};
use koma_ipc::protocol::{IpcPayload, StatusCommand, StatusListArgs, StatusSummary};
use koma_terminal::{TermProgramStatusEvent, TermProgramStatusKind, TermProgramStatusState};
use makepad_widgets::*;

use crate::app::ui::koma_header::{format_koma_header, home_dir};
use crate::app::ui::overlay_list::{OverlayListItem, OverlayListWidgetRefExt};
use crate::app::{App, Overlay};

pub(in crate::app) fn convert_program_status_event(
    ev: TermProgramStatusEvent,
) -> ProgramStatusUpdate {
    let state = match ev.state {
        TermProgramStatusState::Clear if ev.id.is_empty() => return ProgramStatusUpdate::ClearAll,
        TermProgramStatusState::Clear => return ProgramStatusUpdate::ClearTree { id: ev.id },
        TermProgramStatusState::Idle => ProgramStatusState::Idle,
        TermProgramStatusState::Working => ProgramStatusState::Working,
        TermProgramStatusState::Blocked => ProgramStatusState::Blocked,
        TermProgramStatusState::Done => ProgramStatusState::Done,
        TermProgramStatusState::Error => ProgramStatusState::Error,
    };
    let kind = match ev.kind {
        TermProgramStatusKind::None => ProgramStatusKind::None,
        TermProgramStatusKind::Permission => ProgramStatusKind::Permission,
        TermProgramStatusKind::Question => ProgramStatusKind::Question,
        TermProgramStatusKind::Auth => ProgramStatusKind::Auth,
    };
    ProgramStatusUpdate::Report(ProgramStatusRecord {
        id: ev.id,
        state,
        kind,
        progress: ev.progress,
        app: ev.app,
        title: ev.title,
        message: ev.message,
    })
}

impl App {
    pub(in crate::app) fn focus_status_source(&mut self, cx: &mut Cx, index: Option<usize>) {
        match self.state.focus_status_source(index) {
            Ok(_) => {
                self.clear_overlay_if(&Overlay::Status);
                self.state.mode = InputMode::ContentInput;
                self.sync_after_mutation(cx, true);
            }
            Err(err) => self.show_toast(cx, err),
        }
    }

    pub(in crate::app) fn render_status_overlay(&self, cx: &mut Cx) {
        let open = self.overlay == Some(Overlay::Status);
        self.ui.view(cx, ids!(status_overlay)).set_visible(cx, open);
        if !open {
            return;
        }
        let items = self
            .state
            .status_entries()
            .into_iter()
            .filter_map(|(koma_id, rec)| {
                let (sheet_label, koma) = self.state.sheets().iter().find_map(|sheet| {
                    sheet
                        .komas()
                        .iter()
                        .find(|k| k.id == koma_id)
                        .map(|k| (sheet.label.as_str(), k))
                })?;
                let detail = koma.url().or(koma.cwd()).unwrap_or("");
                let (primary, short_cwd) = format_koma_header(
                    &koma.content,
                    &koma.label,
                    detail,
                    &self.config.terminal.session_prefixes,
                    home_dir(),
                );
                let note = if !rec.message.is_empty() {
                    rec.message.as_str()
                } else if !rec.title.is_empty() {
                    rec.title.as_str()
                } else {
                    match rec.kind {
                        ProgramStatusKind::Permission => "permission requested",
                        ProgramStatusKind::Question => "waiting for answer",
                        ProgramStatusKind::Auth => "authentication required",
                        ProgramStatusKind::None => "",
                    }
                };
                let secondary = match (short_cwd.is_empty(), note.is_empty()) {
                    (false, false) => format!("{short_cwd} · {note}"),
                    (false, true) => short_cwd,
                    (true, false) => note.to_string(),
                    (true, true) => String::new(),
                };
                let status = match rec.state {
                    ProgramStatusState::Blocked => StatusKind::Warning,
                    ProgramStatusState::Working => StatusKind::InProgress,
                    ProgramStatusState::Done => StatusKind::Success,
                    ProgramStatusState::Error => StatusKind::Error,
                    ProgramStatusState::Idle => StatusKind::Pending,
                };
                Some(OverlayListItem {
                    primary,
                    secondary: Some(secondary),
                    trailing: sheet_label.to_string(),
                    status: Some(status),
                })
            })
            .collect();
        self.ui
            .overlay_list(cx, ids!(status_card.overlay_list))
            .set_items(cx, items, self.state.status_selected);
    }

    pub(in crate::app) fn dispatch_status(&self, cmd: StatusCommand) -> Result<IpcPayload, String> {
        match cmd {
            StatusCommand::List(args) => {
                let statuses = list_statuses(&self.state, &args)?;
                Ok(IpcPayload::StatusList { statuses })
            }
        }
    }
}

fn status_state_str(state: ProgramStatusState) -> &'static str {
    match state {
        ProgramStatusState::Idle => "idle",
        ProgramStatusState::Working => "working",
        ProgramStatusState::Blocked => "blocked",
        ProgramStatusState::Done => "done",
        ProgramStatusState::Error => "error",
    }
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

fn status_kind_str(kind: ProgramStatusKind) -> Option<&'static str> {
    match kind {
        ProgramStatusKind::None => None,
        ProgramStatusKind::Permission => Some("permission"),
        ProgramStatusKind::Question => Some("question"),
        ProgramStatusKind::Auth => Some("auth"),
    }
}

fn list_statuses(
    state: &WorkspaceState,
    args: &StatusListArgs,
) -> Result<Vec<StatusSummary>, String> {
    let state_filter = args.state.as_deref().map(parse_status_state).transpose()?;
    let iter = state
        .status_entries()
        .into_iter()
        .filter(|(_, rec)| state_filter.is_none_or(|wanted| rec.state == wanted))
        .filter(|(koma_id, _)| {
            args.koma_id
                .as_deref()
                .is_none_or(|wanted| koma_id.as_str() == wanted)
        })
        .filter_map(|(koma_id, rec)| {
            let (sheet, koma) = state.sheets().iter().find_map(|sheet| {
                sheet
                    .komas()
                    .iter()
                    .find(|k| k.id == koma_id)
                    .map(|k| (sheet, k))
            })?;
            Some(StatusSummary {
                koma_id: koma.id.to_string(),
                sheet_id: sheet.id.to_string(),
                sheet_label: sheet.label.clone(),
                koma_label: koma.label.clone(),
                cwd: koma.cwd().map(str::to_string),
                id: rec.id.clone(),
                state: status_state_str(rec.state).to_string(),
                kind: status_kind_str(rec.kind).map(str::to_string),
                progress: rec.progress,
                app: rec.app.clone(),
                title: rec.title.clone(),
                message: rec.message.clone(),
            })
        });
    Ok(match args.limit {
        Some(n) => iter.take(n).collect(),
        None => iter.collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use koma_core::model::KomaContent;

    #[test]
    fn clear_event_without_an_id_clears_all_statuses() {
        let clear = |id: &str| {
            convert_program_status_event(TermProgramStatusEvent {
                state: TermProgramStatusState::Clear,
                kind: TermProgramStatusKind::None,
                progress: None,
                id: id.into(),
                app: String::new(),
                title: String::new(),
                message: String::new(),
            })
        };
        assert_eq!(clear(""), ProgramStatusUpdate::ClearAll);
        assert_eq!(
            clear("build"),
            ProgramStatusUpdate::ClearTree { id: "build".into() }
        );
    }

    #[test]
    fn list_statuses_filters_orders_and_limits() {
        let mut ws = WorkspaceState::new();
        let k_working = ws.insert_koma_after_focused(
            "cargo".to_string(),
            KomaContent::terminal(Some("/repo".to_string()), None),
        );
        let k_blocked = ws.insert_koma_after_focused(
            "claude".to_string(),
            KomaContent::terminal(Some("/app".to_string()), None),
        );
        ws.apply_program_status(
            &k_working.id,
            ProgramStatusUpdate::Report(ProgramStatusRecord {
                id: "build".into(),
                state: ProgramStatusState::Working,
                kind: ProgramStatusKind::None,
                progress: Some(40),
                app: "cargo".into(),
                title: "Building".into(),
                message: "koma-app".into(),
            }),
        );
        ws.apply_program_status(
            &k_blocked.id,
            ProgramStatusUpdate::Report(ProgramStatusRecord {
                id: String::new(),
                state: ProgramStatusState::Blocked,
                kind: ProgramStatusKind::Permission,
                progress: None,
                app: "claude".into(),
                title: "Permission".into(),
                message: "Allow bash?".into(),
            }),
        );

        let all = list_statuses(&ws, &StatusListArgs::default()).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].koma_id, k_blocked.id.as_str());
        assert_eq!(all[0].state, "blocked");
        assert_eq!(all[0].kind.as_deref(), Some("permission"));
        assert_eq!(all[0].cwd.as_deref(), Some("/app"));
        assert_eq!(all[1].koma_id, k_working.id.as_str());
        assert_eq!(all[1].progress, Some(40));

        let blocked_only = list_statuses(
            &ws,
            &StatusListArgs {
                state: Some("blocked".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(blocked_only.len(), 1);
        assert_eq!(blocked_only[0].koma_id, k_blocked.id.as_str());

        let limited = list_statuses(
            &ws,
            &StatusListArgs {
                limit: Some(1),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].koma_id, k_blocked.id.as_str());

        assert!(list_statuses(
            &ws,
            &StatusListArgs {
                state: Some("bogus".into()),
                ..Default::default()
            }
        )
        .is_err());
    }
}
