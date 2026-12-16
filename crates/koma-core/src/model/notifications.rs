use super::{
    step_index, KomaId, NotificationEntry, NotificationId, WorkspaceState, MAX_NOTIFICATIONS,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationState {
    entries: Vec<NotificationEntry>,
    selected: usize,
    last_seq: usize,
}

impl NotificationState {
    pub fn entries(&self) -> &[NotificationEntry] {
        &self.entries
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    pub fn unread_count(&self) -> usize {
        self.entries.iter().filter(|n| n.unread).count()
    }

    fn push(&mut self, koma_id: KomaId, title: String, body: String) -> NotificationEntry {
        self.last_seq += 1;
        let entry = NotificationEntry {
            id: NotificationId::from(format!("notif-{}", self.last_seq)),
            koma_id,
            title,
            body,
            unread: true,
        };
        if self.entries.len() == MAX_NOTIFICATIONS {
            self.entries.remove(0);
        }
        self.entries.push(entry.clone());
        self.selected = self.entries.len() - 1;
        entry
    }

    fn entry_mut(&mut self, id: &NotificationId) -> Result<&mut NotificationEntry, String> {
        self.entries
            .iter_mut()
            .find(|n| &n.id == id)
            .ok_or_else(|| format!("Notification not found: {id}"))
    }

    fn selected_mut(&mut self) -> Option<&mut NotificationEntry> {
        self.entries.get_mut(self.selected)
    }
}

impl WorkspaceState {
    pub fn notifications(&self) -> &NotificationState {
        &self.notifications
    }

    pub fn push_notification(
        &mut self,
        koma_id: KomaId,
        title: impl Into<String>,
        body: impl Into<String>,
    ) -> NotificationEntry {
        self.notifications.push(koma_id, title.into(), body.into())
    }

    pub fn mark_notification_read(
        &mut self,
        id: &NotificationId,
        unread: bool,
    ) -> Result<(), String> {
        self.notifications.entry_mut(id)?.unread = unread;
        Ok(())
    }

    pub fn toggle_selected_notification_read(&mut self) -> bool {
        let Some(entry) = self.notifications.selected_mut() else {
            return false;
        };
        entry.unread = !entry.unread;
        true
    }

    pub fn focus_notification_source(
        &mut self,
        id: Option<&NotificationId>,
    ) -> Result<KomaId, String> {
        if self.notifications.entries.is_empty() {
            return Err("No notifications".into());
        }
        let entry = match id {
            Some(target) => self.notifications.entry_mut(target)?,
            None => &mut self.notifications.entries[self.notifications.selected],
        };
        let koma_id = entry.koma_id.clone();
        entry.unread = false;
        if self.koma_by_id(&koma_id).is_none() {
            return Err(format!("Source koma no longer exists: {koma_id}"));
        }
        self.focus_koma_by_id(&koma_id);
        Ok(koma_id)
    }

    pub fn select_notification_relative(&mut self, delta: isize) {
        let notifications = &mut self.notifications;
        notifications.selected =
            step_index(notifications.selected, notifications.entries.len(), delta);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_limit_evicts_the_oldest_and_selects_the_newest() {
        let mut state = WorkspaceState::new();
        assert!(!state.toggle_selected_notification_read());
        let first = state.push_notification("system".into(), "First", "");
        for _ in 1..MAX_NOTIFICATIONS {
            state.push_notification("system".into(), "Other", "");
        }
        state.select_notification_relative(-1);
        let latest = state.push_notification("system".into(), "Latest", "");
        let notifications = state.notifications();
        assert_eq!(notifications.entries().len(), MAX_NOTIFICATIONS);
        assert!(!notifications.entries().iter().any(|n| n.id == first.id));
        assert_eq!(
            notifications.entries()[notifications.selected_index()],
            latest
        );
        assert!(state.toggle_selected_notification_read());
        assert_eq!(state.notifications().unread_count(), MAX_NOTIFICATIONS - 1);
    }

    #[test]
    fn notifications_track_unread_and_focus_source_across_sheets() {
        let mut state = WorkspaceState::new();
        state.add_sheet(true);
        let target = state.focused_koma().unwrap().id.clone();
        state.switch_sheet(0);

        let n1 = state.push_notification(target.clone(), "Build", "Done");
        assert_eq!(state.notifications().unread_count(), 1);

        state.mark_notification_read(&n1.id, false).unwrap();
        assert_eq!(state.notifications().unread_count(), 0);
        state.mark_notification_read(&n1.id, true).unwrap();
        assert_eq!(state.notifications().unread_count(), 1);

        let focused = state.focus_notification_source(Some(&n1.id)).unwrap();
        assert_eq!(focused, target);
        assert_eq!(state.active_sheet, 1);
        assert_eq!(state.focused_koma().unwrap().id, focused);
        assert_eq!(state.notifications().unread_count(), 0);

        state.mark_notification_read(&n1.id, true).unwrap();
        assert_eq!(state.focus_notification_source(None).unwrap(), target);
        assert_eq!(state.notifications().unread_count(), 0);
    }
}
