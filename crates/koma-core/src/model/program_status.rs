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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramStatusUpdate {
    Report(ProgramStatusRecord),
    Clear { id: String },
}

impl WorkspaceState {
    pub fn apply_program_status(&mut self, koma_id: &KomaId, update: ProgramStatusUpdate) -> bool {
        match update {
            ProgramStatusUpdate::Clear { id } => {
                let Some(records) = self.program_statuses.get_mut(koma_id) else {
                    return false;
                };
                let before = records.len();
                if id.is_empty() {
                    records.clear();
                } else {
                    records.retain(|r| !is_self_or_descendant(&r.id, &id));
                }
                let changed = records.len() != before;
                if records.is_empty() {
                    self.program_statuses.remove(koma_id);
                }
                changed
            }
            ProgramStatusUpdate::Report(record) => {
                let records = self.program_statuses.entry(koma_id.clone()).or_default();
                if let Some(pos) = records.iter().position(|r| r.id == record.id) {
                    if records[pos] == record && pos + 1 == records.len() {
                        return false;
                    }
                    records.remove(pos);
                } else if records.len() >= MAX_RECORDS_PER_KOMA {
                    records.remove(0);
                }
                records.push(record);
                true
            }
        }
    }

    /// Removes active (`Working` / `Blocked` / `Idle`) records when a shell prompt starts,
    /// keeping `Done` and `Error` until the user focuses the Koma.
    pub fn clear_active_program_statuses(&mut self, koma_id: &KomaId) -> bool {
        let Some(records) = self.program_statuses.get_mut(koma_id) else {
            return false;
        };
        let before = records.len();
        records.retain(|r| {
            matches!(
                r.state,
                ProgramStatusState::Done | ProgramStatusState::Error
            )
        });
        let changed = records.len() != before;
        if records.is_empty() {
            self.program_statuses.remove(koma_id);
        }
        changed
    }

    /// Removes `Done` and `Error` records once the user views the Koma.
    pub fn clear_completed_program_statuses(&mut self, koma_id: &KomaId) -> bool {
        let Some(records) = self.program_statuses.get_mut(koma_id) else {
            return false;
        };
        let before = records.len();
        records.retain(|r| {
            !matches!(
                r.state,
                ProgramStatusState::Done | ProgramStatusState::Error
            )
        });
        let changed = records.len() != before;
        if records.is_empty() {
            self.program_statuses.remove(koma_id);
        }
        changed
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
        }
    }

    #[test]
    fn program_status_tracks_priority_hierarchy_and_clears() {
        let mut state = WorkspaceState::new();
        let koma = state
            .insert_koma_after_focused("Terminal".to_string(), KomaContent::terminal(None, None));

        assert!(state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::Report(rec("", ProgramStatusState::Working)),
        ));
        assert!(state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::Report(rec("build", ProgramStatusState::Working)),
        ));
        assert!(state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::Report(rec("build/test", ProgramStatusState::Blocked)),
        ));
        assert!(state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::Report(rec("buildx", ProgramStatusState::Done)),
        ));

        assert_eq!(
            state.effective_program_status(&koma.id).map(|r| r.state),
            Some(ProgramStatusState::Blocked)
        );

        // Clearing "build" removes "build" and "build/test", but not "buildx".
        assert!(state.apply_program_status(
            &koma.id,
            ProgramStatusUpdate::Clear {
                id: "build".to_string(),
            },
        ));
        assert_eq!(
            state.effective_program_status(&koma.id).map(|r| r.state),
            Some(ProgramStatusState::Working)
        );
        assert_eq!(state.program_statuses(&koma.id).len(), 2);

        // Prompt start clears active states but keeps Done/Error.
        assert!(state.clear_active_program_statuses(&koma.id));
        assert_eq!(
            state.effective_program_status(&koma.id).map(|r| r.state),
            Some(ProgramStatusState::Done)
        );

        // Focusing clears Done/Error.
        assert!(state.clear_completed_program_statuses(&koma.id));
        assert_eq!(state.effective_program_status(&koma.id), None);
    }
}
