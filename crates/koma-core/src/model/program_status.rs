//! Live OSC 7501 program status records tracked per Koma.

use super::{Koma, KomaId, SheetState};
use std::collections::HashMap;

const MAX_RECORDS_PER_KOMA: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramStatusState {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
}

impl ProgramStatusState {
    fn priority(self) -> u8 {
        match self {
            Self::Blocked => 4,
            Self::Error => 3,
            Self::Working => 2,
            Self::Done => 1,
            Self::Idle => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgramStatusKind {
    #[default]
    None,
    Permission,
    Question,
    Auth,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramStatusRecord {
    pub id: String,
    pub state: ProgramStatusState,
    pub kind: ProgramStatusKind,
    pub progress: Option<u8>,
    pub app: String,
    pub title: String,
    pub message: String,
    pub updated_at_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramStatusUpdate {
    Report(ProgramStatusRecord),
    ClearActive,
    ClearCompleted,
    ClearAll,
    ClearTree { id: String },
}

#[derive(Debug, Default)]
pub struct ProgramStatuses {
    records: HashMap<KomaId, Vec<ProgramStatusRecord>>,
}

impl ProgramStatuses {
    pub fn apply(&mut self, koma_id: &KomaId, update: ProgramStatusUpdate) {
        match update {
            ProgramStatusUpdate::ClearActive => self.clear_active(koma_id),
            ProgramStatusUpdate::ClearCompleted => self.clear_completed(koma_id),
            ProgramStatusUpdate::ClearAll => self.remove(koma_id),
            ProgramStatusUpdate::ClearTree { id } => {
                let Some(records) = self.records.get_mut(koma_id) else {
                    return;
                };
                records.retain(|r| !is_self_or_descendant(&r.id, &id));
                if records.is_empty() {
                    self.records.remove(koma_id);
                }
            }
            ProgramStatusUpdate::Report(record) => {
                let records = self.records.entry(koma_id.clone()).or_default();
                if let Some(pos) = records.iter().position(|r| r.id == record.id) {
                    records.remove(pos);
                } else if records.len() >= MAX_RECORDS_PER_KOMA {
                    records.remove(0);
                }
                records.push(record);
            }
        }
    }

    /// Removes active (`Working` / `Blocked` / `Idle`) records when a shell prompt starts,
    /// keeping `Done` and `Error` until the user focuses the Koma.
    fn clear_active(&mut self, koma_id: &KomaId) {
        let Some(records) = self.records.get_mut(koma_id) else {
            return;
        };
        records.retain(|r| {
            matches!(
                r.state,
                ProgramStatusState::Done | ProgramStatusState::Error
            )
        });
        if records.is_empty() {
            self.records.remove(koma_id);
        }
    }

    /// Removes `Done` and `Error` records once the user views the Koma.
    fn clear_completed(&mut self, koma_id: &KomaId) {
        let Some(records) = self.records.get_mut(koma_id) else {
            return;
        };
        records.retain(|r| {
            !matches!(
                r.state,
                ProgramStatusState::Done | ProgramStatusState::Error
            )
        });
        if records.is_empty() {
            self.records.remove(koma_id);
        }
    }

    pub fn remove(&mut self, koma_id: &KomaId) {
        self.records.remove(koma_id);
    }

    /// Returns the highest-priority status record for `koma_id`
    /// (`Blocked > Error > Working > Done > Idle`, breaking ties by recency).
    pub fn effective(&self, koma_id: &KomaId) -> Option<&ProgramStatusRecord> {
        let records = self.records.get(koma_id)?;
        records
            .iter()
            .enumerate()
            .max_by_key(|(idx, r)| (r.state.priority(), *idx))
            .map(|(_, r)| r)
    }

    /// Lists all Sheet Komas that currently have a program status,
    /// ordered by priority (`Blocked > Error > Working > Done > Idle`), then Sheet/Koma order.
    pub fn entries<'a>(
        &'a self,
        sheets: &'a [SheetState],
    ) -> Vec<(&'a SheetState, &'a Koma, &'a ProgramStatusRecord)> {
        let mut entries = Vec::new();
        for sheet in sheets {
            for koma in sheet.komas() {
                if let Some(record) = self.effective(&koma.id) {
                    entries.push((sheet, koma, record));
                }
            }
        }
        entries.sort_by_key(|(_, _, record)| std::cmp::Reverse(record.state.priority()));
        entries
    }
}

fn is_self_or_descendant(candidate: &str, prefix: &str) -> bool {
    candidate
        .strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{KomaContent, WorkspaceState};

    fn rec(id: &str, state: ProgramStatusState) -> ProgramStatusRecord {
        ProgramStatusRecord {
            id: id.to_string(),
            state,
            kind: ProgramStatusKind::None,
            progress: None,
            app: String::new(),
            title: String::new(),
            message: String::new(),
            updated_at_ms: 0,
        }
    }

    #[test]
    fn program_status_tracks_priority_hierarchy_and_clears() {
        let mut state = WorkspaceState::new();
        let mut statuses = ProgramStatuses::default();
        let koma = state
            .insert_koma_after_focused("Terminal".to_string(), KomaContent::terminal(None, None));

        statuses.apply(
            &koma.id,
            ProgramStatusUpdate::Report(rec("", ProgramStatusState::Working)),
        );
        statuses.apply(
            &koma.id,
            ProgramStatusUpdate::Report(rec("build", ProgramStatusState::Working)),
        );
        statuses.apply(
            &koma.id,
            ProgramStatusUpdate::Report(rec("build/test", ProgramStatusState::Blocked)),
        );
        statuses.apply(
            &koma.id,
            ProgramStatusUpdate::Report(rec("buildx", ProgramStatusState::Done)),
        );

        assert_eq!(
            statuses.effective(&koma.id).map(|r| r.state),
            Some(ProgramStatusState::Blocked)
        );

        // Clearing "build" removes "build" and "build/test", but not "buildx".
        statuses.apply(
            &koma.id,
            ProgramStatusUpdate::ClearTree {
                id: "build".to_string(),
            },
        );
        assert_eq!(
            statuses.effective(&koma.id).map(|r| r.state),
            Some(ProgramStatusState::Working)
        );
        assert_eq!(statuses.records[&koma.id].len(), 2);

        // Prompt start clears active states but keeps Done/Error.
        statuses.apply(&koma.id, ProgramStatusUpdate::ClearActive);
        assert_eq!(
            statuses.effective(&koma.id).map(|r| r.state),
            Some(ProgramStatusState::Done)
        );

        // Focusing clears Done/Error.
        statuses.apply(&koma.id, ProgramStatusUpdate::ClearCompleted);
        assert_eq!(statuses.effective(&koma.id), None);
    }

    #[test]
    fn clear_all_only_affects_the_source_koma() {
        let mut state = WorkspaceState::new();
        let mut statuses = ProgramStatuses::default();
        let first =
            state.insert_koma_after_focused("First".into(), KomaContent::terminal(None, None));
        let second =
            state.insert_koma_after_focused("Second".into(), KomaContent::terminal(None, None));
        for id in [&first.id, &second.id] {
            for status in ["", "build/test"] {
                statuses.apply(
                    id,
                    ProgramStatusUpdate::Report(rec(status, ProgramStatusState::Working)),
                );
            }
        }
        for _ in 0..2 {
            statuses.apply(&first.id, ProgramStatusUpdate::ClearAll);
            assert!(statuses.effective(&first.id).is_none());
            assert_eq!(statuses.records[&second.id].len(), 2);
        }
    }

    #[test]
    fn status_entries_order_by_priority_across_sheets() {
        let mut state = WorkspaceState::new();
        let mut statuses = ProgramStatuses::default();
        let k_idle =
            state.insert_koma_after_focused("idle".to_string(), KomaContent::terminal(None, None));
        state.add_sheet(true);
        let k_blocked = state
            .insert_koma_after_focused("blocked".to_string(), KomaContent::terminal(None, None));
        let k_working = state
            .insert_koma_after_focused("working".to_string(), KomaContent::terminal(None, None));
        state.switch_sheet(0);

        statuses.apply(
            &k_idle.id,
            ProgramStatusUpdate::Report(rec("", ProgramStatusState::Idle)),
        );
        statuses.apply(
            &k_working.id,
            ProgramStatusUpdate::Report(rec("", ProgramStatusState::Working)),
        );
        statuses.apply(
            &k_blocked.id,
            ProgramStatusUpdate::Report(rec("", ProgramStatusState::Blocked)),
        );

        let ids: Vec<KomaId> = statuses
            .entries(state.sheets())
            .into_iter()
            .map(|(_, koma, _)| koma.id.clone())
            .collect();
        assert_eq!(
            ids,
            vec![
                k_blocked.id.clone(),
                k_working.id.clone(),
                k_idle.id.clone()
            ]
        );
    }
}
