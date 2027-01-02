//! Workspace layout restoration.

use std::collections::HashMap;

use super::{DrawerState, Koma, SheetId, SheetState, WorkspaceState};

impl WorkspaceState {
    /// Restore Sheets and Drawer while initializing transient state as for a new Workspace.
    pub fn restore_layout(
        sheets: Vec<SheetState>,
        active_sheet_index: usize,
        drawer: Vec<Koma>,
        next_koma_seq: usize,
        next_sheet_seq: usize,
    ) -> Result<Self, String> {
        if active_sheet_index >= sheets.len() {
            return Err("State has no valid active Sheet".into());
        }

        if next_koma_seq == 0 || next_sheet_seq == 0 {
            return Err("State ID sequences must be positive".into());
        }

        let mut sheet_positions = HashMap::new();
        for (index, sheet) in sheets.iter().enumerate() {
            let position = index + 1;
            if let Some(first) = sheet_positions.insert(&sheet.id, position) {
                return Err(format!(
                    "Duplicate Sheet ID {} at Sheet positions {first} and {position}",
                    sheet.id
                ));
            }
        }

        let location = |sheet: Option<&SheetId>, position| match sheet {
            Some(id) => format!("Sheet {id}, item {position}"),
            None => format!("Drawer, item {position}"),
        };
        let mut koma_locations = HashMap::new();
        let groups = sheets
            .iter()
            .map(|sheet| (Some(&sheet.id), sheet.komas.as_slice()))
            .chain(std::iter::once((None, drawer.as_slice())));
        for (sheet_id, komas) in groups {
            for (index, koma) in komas.iter().enumerate() {
                let position = index + 1;
                if let Some((first_sheet, first_position)) =
                    koma_locations.insert(&koma.id, (sheet_id, position))
                {
                    return Err(format!(
                        "Duplicate Koma ID {}: {} and {}",
                        koma.id,
                        location(first_sheet, first_position),
                        location(sheet_id, position)
                    ));
                }
            }
        }

        Ok(Self {
            sheets,
            active_sheet: active_sheet_index,
            drawer: DrawerState::from_items(drawer),
            next_koma_seq,
            next_sheet_seq,
            closed_komas: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::model::KomaContent;

    use super::*;

    #[test]
    fn restore_layout_requires_a_valid_active_sheet() {
        assert!(WorkspaceState::restore_layout(Vec::new(), 0, vec![], 1, 2).is_err());
        let state = WorkspaceState::new();
        assert!(WorkspaceState::restore_layout(state.sheets, 1, vec![], 1, 2).is_err());
    }

    #[test]
    fn restore_rejects_zero_id_sequences() {
        for (koma, sheet) in [(0, 2), (1, 0)] {
            assert!(WorkspaceState::restore_layout(
                WorkspaceState::new().sheets,
                0,
                vec![],
                koma,
                sheet
            )
            .is_err());
        }
    }

    #[test]
    fn restored_sheet_uses_existing_selection_or_selects_its_first_koma() {
        let mut state = WorkspaceState::new();
        let first =
            state.insert_koma_after_focused("First".into(), KomaContent::terminal(None, None));
        let second =
            state.insert_koma_after_focused("Second".into(), KomaContent::terminal(None, None));
        for (saved, expected) in [
            (None, &first.id),
            (Some("missing".into()), &first.id),
            (Some(second.id.clone()), &second.id),
        ] {
            let sheet = SheetState::from_layout(
                "sheet-1".into(),
                "Sheet 1".into(),
                state.current_sheet().komas().to_vec(),
                saved,
            );
            assert_eq!(sheet.focused_koma_id(), Some(expected));
            assert_eq!(sheet.focused_koma().map(|koma| &koma.id), Some(expected));
        }
        let empty = SheetState::from_layout(
            "sheet-2".into(),
            "Sheet 2".into(),
            Vec::new(),
            Some(first.id),
        );
        assert_eq!(empty.focused_koma_id(), None);
    }
}
