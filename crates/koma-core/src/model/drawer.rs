use super::{Koma, KomaContent, KomaId, KomaSizing, KomaWidth, WorkspaceState};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawerState {
    items: Vec<Koma>,
    discarded: Vec<Koma>,
    selected: usize,
}

impl DrawerState {
    pub(super) fn from_items(items: Vec<Koma>) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }

    pub fn items(&self) -> &[Koma] {
        &self.items
    }

    pub(super) fn items_mut(&mut self) -> &mut [Koma] {
        &mut self.items
    }

    /// Discarded items also reserve their IDs until they can no longer be restored.
    pub fn reserved_ids(&self) -> impl Iterator<Item = &KomaId> {
        self.items
            .iter()
            .chain(&self.discarded)
            .map(|item| &item.id)
    }

    fn push(&mut self, item: Koma) {
        self.items.push(item);
        self.selected = self.items.len() - 1;
    }

    fn take(&mut self, id: Option<&KomaId>) -> Result<Koma, String> {
        if self.items.is_empty() {
            return Err("Drawer is empty".into());
        }
        let index = match id {
            Some(target) => self
                .items
                .iter()
                .position(|item| &item.id == target)
                .ok_or_else(|| format!("Drawer item not found: {target}"))?,
            None => self.selected,
        };
        let item = self.items.remove(index);
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
        Ok(item)
    }
}

impl WorkspaceState {
    pub fn drawer(&self) -> &DrawerState {
        &self.drawer
    }

    pub fn stow_focused_koma_to_drawer(&mut self) -> Result<Koma, String> {
        let koma = self
            .remove_focused_koma()
            .ok_or_else(|| "No focused koma to stow".to_string())?;
        self.drawer.push(koma.clone());
        Ok(koma)
    }

    pub fn keep_koma_in_drawer(&mut self, label: String, spec: KomaContent) -> Koma {
        self.keep_koma_in_drawer_with_width(label, spec, KomaWidth::DEFAULT)
    }

    pub fn keep_koma_in_drawer_with_width(
        &mut self,
        label: String,
        spec: KomaContent,
        width: KomaWidth,
    ) -> Koma {
        let id = self.allocate_koma_id();
        let mut item = Koma::new(id, label, spec);
        item.sizing = KomaSizing::Normal(width);
        self.drawer.push(item.clone());
        item
    }

    pub fn place_drawer_item(&mut self, id: Option<&KomaId>) -> Result<Koma, String> {
        let koma = self.drawer.take(id)?;
        let sheet = self.current_sheet_mut();
        let insert_idx = sheet
            .focused_index()
            .map(|i| (i + 1).min(sheet.komas.len()))
            .unwrap_or(0);
        sheet.komas.insert(insert_idx, koma.clone());
        sheet.focused_koma_id = Some(koma.id.clone());
        Ok(koma)
    }

    pub fn discard_drawer_item(&mut self, id: Option<&KomaId>) -> Result<Koma, String> {
        let item = self.drawer.take(id)?;
        self.drawer.discarded.push(item.clone());
        Ok(item)
    }

    pub fn restore_discarded_drawer_item(&mut self) -> Result<Koma, String> {
        let item = self
            .drawer
            .discarded
            .pop()
            .ok_or_else(|| "No discarded drawer item to restore".to_string())?;
        self.drawer.push(item.clone());
        Ok(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restored_drawer_defaults_to_the_first_item_when_id_is_omitted() {
        let mut state = WorkspaceState::new();
        let first = state.keep_koma_in_drawer("First".into(), KomaContent::terminal(None, None));
        state.keep_koma_in_drawer("Second".into(), KomaContent::terminal(None, None));
        state.drawer = DrawerState::from_items(state.drawer.items);
        assert_eq!(state.place_drawer_item(None).unwrap().id, first.id);
    }

    #[test]
    fn drawer_lifecycle_stows_keeps_places_discards_and_restores() {
        let mut state = WorkspaceState::new();
        let term =
            state.insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None));
        state.insert_koma_after_focused("Web".into(), KomaContent::web("https://example.com"));
        state.focus_koma_by_id(&term.id);
        state.add_sheet(false);
        state.switch_sheet(0);

        let stowed = state.stow_focused_koma_to_drawer().unwrap();
        assert_eq!(stowed.id, term.id);
        assert!(state.sheet_containing_koma(&stowed.id).is_none());
        assert_eq!(state.drawer().items(), std::slice::from_ref(&stowed));
        assert_eq!(state.sheets[0].komas.len(), 1);

        let kept = state.keep_koma_in_drawer("Docs".into(), KomaContent::web("https://docs.rs"));

        let discarded = state.discard_drawer_item(None).unwrap();
        assert_eq!(discarded.id, kept.id);
        assert!(state.drawer().reserved_ids().any(|id| id == &kept.id));
        assert_eq!(state.drawer().items().len(), 1);

        let restored = state.restore_discarded_drawer_item().unwrap();
        assert_eq!(restored.id, kept.id);
        assert_eq!(state.drawer().items().len(), 2);

        state.switch_sheet(1);
        let placed = state.place_drawer_item(Some(&stowed.id)).unwrap();
        assert_eq!(placed.id, stowed.id);
        assert_eq!(
            state.sheet_containing_koma(&placed.id),
            Some(state.current_sheet())
        );
        assert_eq!(state.focused_koma().unwrap().id, stowed.id);
        assert_eq!(state.drawer().items().len(), 1);
    }
}
