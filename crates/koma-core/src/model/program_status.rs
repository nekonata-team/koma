//! Live OSC 7501 program status records tracked per Koma.

use super::{KomaId, WorkspaceState};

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
    ClearAll,
    ClearTree { id: String },
}

impl WorkspaceState {
    pub fn apply_program_status(&mut self, koma_id: &KomaId, update: ProgramStatusUpdate) {
        match update {
            ProgramStatusUpdate::ClearAll => self.remove_program_statuses(koma_id),
            ProgramStatusUpdate::ClearTree { id } => {
                let Some(records) = self.program_statuses.get_mut(koma_id) else {
                    return;
                };
                records.retain(|r| !is_self_or_descendant(&r.id, &id));
                if records.is_empty() {
                    self.program_statuses.remove(koma_id);
                }
            }
            ProgramStatusUpdate::Report(record) => {
                let records = self.program_statuses.entry(koma_id.clone()).or_default();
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
    pub fn clear_active_program_statuses(&mut self, koma_id: &KomaId) {
        let Some(records) = self.program_statuses.get_mut(koma_id) else {
            return;
        };
        records.retain(|r| {
            matches!(
                r.state,
                ProgramStatusState::Done | ProgramStatusState::Error
            )
        });
        if records.is_empty() {
            self.program_statuses.remove(koma_id);
        }
    }

    /// Removes `Done` and `Error` records once the user views the Koma.
    pub fn clear_completed_program_statuses(&mut self, koma_id: &KomaId) {
        let Some(records) = self.program_statuses.get_mut(koma_id) else {
            return;
        };
        records.retain(|r| {
            !matches!(
                r.state,
                ProgramStatusState::Done | ProgramStatusState::Error
            )
        });
        if records.is_empty() {
            self.program_statuses.remove(koma_id);
        }
    }

    pub fn remove_program_statuses(&mut self, koma_id: &KomaId) {
        self.program_statuses.remove(koma_id);
    }

    pub fn program_statuses(&self, koma_id: &KomaId) -> &[ProgramStatusRecord] {
        self.program_statuses
            .get(koma_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Returns the highest-priority status record for `koma_id`
    /// (`Blocked > Error > Working > Done > Idle`, breaking ties by recency).
    pub fn effective_program_status(&self, koma_id: &KomaId) -> Option<&ProgramStatusRecord> {
        let records = self.program_statuses.get(koma_id)?;
        records
            .iter()
            .enumerate()
            .max_by_key(|(idx, r)| (r.state.priority(), *idx))
            .map(|(_, r)| r)
    }

    /// Lists all Sheet Komas that currently have a program status,
    /// ordered by priority (`Blocked > Error > Working > Done > Idle`), then Sheet/Koma order.
    pub fn status_entries(&self) -> Vec<(KomaId, &ProgramStatusRecord)> {
        let mut entries: Vec<(usize, KomaId, &ProgramStatusRecord)> = self
            .sheets()
            .iter()
            .flat_map(|sheet| sheet.komas.iter())
            .enumerate()
            .filter_map(|(order, koma)| {
                self.effective_program_status(&koma.id)
                    .map(|rec| (order, koma.id.clone(), rec))
            })
            .collect();
        entries.sort_by(|(ord_a, _, rec_a), (ord_b, _, rec_b)| {
            rec_b
                .state
                .priority()
                .cmp(&rec_a.state.priority())
                .then_with(|| ord_a.cmp(ord_b))
        });
        entries.into_iter().map(|(_, id, rec)| (id, rec)).collect()
    }

    pub fn focus_status_source(&mut self, index: Option<usize>) -> Result<KomaId, String> {
        let entries: Vec<KomaId> = self
            .status_entries()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        if entries.is_empty() {
            return Err("No active program status".into());
        }
        let idx = index.unwrap_or(0).min(entries.len() - 1);
        let koma_id = entries[idx].clone();
        self.focus_koma_by_id(&koma_id);
        Ok(koma_id)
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
    use crate::model::KomaContent;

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
        let koma = state
            .insert_koma_after_focused("Terminal".to_string(), KomaContent::terminal(None, None));

        state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::Report(rec("", ProgramStatusState::Working)),
        );
        state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::Report(rec("build", ProgramStatusState::Working)),
        );
        state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::Report(rec("build/test", ProgramStatusState::Blocked)),
        );
        state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::Report(rec("buildx", ProgramStatusState::Done)),
        );

        assert_eq!(
            state.effective_program_status(&koma.id).map(|r| r.state),
            Some(ProgramStatusState::Blocked)
        );

        // Clearing "build" removes "build" and "build/test", but not "buildx".
        state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::ClearTree {
                id: "build".to_string(),
            },
        );
        assert_eq!(
            state.effective_program_status(&koma.id).map(|r| r.state),
            Some(ProgramStatusState::Working)
        );
        assert_eq!(state.program_statuses(&koma.id).len(), 2);

        // Prompt start clears active states but keeps Done/Error.
        state.clear_active_program_statuses(&koma.id);
        assert_eq!(
            state.effective_program_status(&koma.id).map(|r| r.state),
            Some(ProgramStatusState::Done)
        );

        // Focusing clears Done/Error.
        state.clear_completed_program_statuses(&koma.id);
        assert_eq!(state.effective_program_status(&koma.id), None);
    }

    #[test]
    fn clear_all_only_affects_the_source_koma() {
        let mut state = WorkspaceState::new();
        let first =
            state.insert_koma_after_focused("First".into(), KomaContent::terminal(None, None));
        let second =
            state.insert_koma_after_focused("Second".into(), KomaContent::terminal(None, None));
        for id in [&first.id, &second.id] {
            for status in ["", "build/test"] {
                state.apply_program_status(
                    id,
                    ProgramStatusUpdate::Report(rec(status, ProgramStatusState::Working)),
                );
            }
        }
        for _ in 0..2 {
            state.apply_program_status(&first.id, ProgramStatusUpdate::ClearAll);
            assert!(state.program_statuses(&first.id).is_empty());
            assert_eq!(state.program_statuses(&second.id).len(), 2);
        }
    }

    #[test]
    fn status_entries_orders_by_priority_across_sheets_and_focuses() {
        let mut state = WorkspaceState::new();
        let k_idle =
            state.insert_koma_after_focused("idle".to_string(), KomaContent::terminal(None, None));
        state.add_sheet(true);
        let k_blocked = state
            .insert_koma_after_focused("blocked".to_string(), KomaContent::terminal(None, None));
        let k_working = state
            .insert_koma_after_focused("working".to_string(), KomaContent::terminal(None, None));
        state.switch_sheet(0);

        state.apply_program_status(
            &k_idle.id,
            ProgramStatusUpdate::Report(rec("", ProgramStatusState::Idle)),
        );
        state.apply_program_status(
            &k_working.id,
            ProgramStatusUpdate::Report(rec("", ProgramStatusState::Working)),
        );
        state.apply_program_status(
            &k_blocked.id,
            ProgramStatusUpdate::Report(rec("", ProgramStatusState::Blocked)),
        );

        let ids: Vec<KomaId> = state
            .status_entries()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(
            ids,
            vec![
                k_blocked.id.clone(),
                k_working.id.clone(),
                k_idle.id.clone()
            ]
        );

        let focused = state.focus_status_source(None).unwrap();
        assert_eq!(focused, k_blocked.id);
        assert_eq!(state.active_sheet_index(), 1);
    }
}
