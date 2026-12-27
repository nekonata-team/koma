use super::{KomaId, NotificationEntry, NotificationId, WorkspaceState, MAX_NOTIFICATIONS};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationState {
    entries: Vec<NotificationEntry>,
    last_seq: usize,
}

impl NotificationState {
    pub fn entries(&self) -> &[NotificationEntry] {
        &self.entries
    }

    fn push(
        &mut self,
        koma_id: KomaId,
        title: String,
        body: String,
        created_at_ms: u64,
    ) -> NotificationEntry {
        self.last_seq += 1;
        let entry = NotificationEntry {
            id: NotificationId::from(format!("notif-{}", self.last_seq)),
            koma_id,
            title,
            body,
            unread: true,
            created_at_ms,
        };
        if self.entries.len() == MAX_NOTIFICATIONS {
            self.entries.pop();
        }
        self.entries.insert(0, entry.clone());
        entry
    }

    fn entry_mut(&mut self, id: &NotificationId) -> Result<&mut NotificationEntry, String> {
        self.entries
            .iter_mut()
            .find(|n| &n.id == id)
            .ok_or_else(|| format!("Notification not found: {id}"))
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
        created_at_ms: u64,
    ) -> NotificationEntry {
        self.notifications
            .push(koma_id, title.into(), body.into(), created_at_ms)
    }

    pub fn mark_notification_read(
        &mut self,
        id: &NotificationId,
        unread: bool,
    ) -> Result<(), String> {
        self.notifications.entry_mut(id)?.unread = unread;
        Ok(())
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
            None => &mut self.notifications.entries[0],
        };
        let koma_id = entry.koma_id.clone();
        entry.unread = false;
        if self.koma_by_id(&koma_id).is_none() {
            return Err(format!("Source koma no longer exists: {koma_id}"));
        }
        self.focus_koma_by_id(&koma_id);
        Ok(koma_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_limit_evicts_the_oldest_and_keeps_newest_first() {
        let mut state = WorkspaceState::new();
        assert!(state.focus_notification_source(None).is_err());
        let first = state.push_notification("system".into(), "First", "", 1_000);
        for i in 1..MAX_NOTIFICATIONS {
            state.push_notification("system".into(), "Other", "", 1_000 + i as u64);
        }
        let latest = state.push_notification("system".into(), "Latest", "", 99_999);
        let notifications = state.notifications();
        assert_eq!(notifications.entries().len(), MAX_NOTIFICATIONS);
        assert!(!notifications.entries().iter().any(|n| n.id == first.id));
        assert_eq!(notifications.entries()[0], latest);
        assert_eq!(notifications.entries()[0].created_at_ms, 99_999);
    }

    #[test]
    fn notifications_track_unread_and_focus_source_across_sheets() {
        let mut state = WorkspaceState::new();
        state.add_sheet(true);
        let target = state.focused_koma().unwrap().id.clone();
        state.switch_sheet(0);

        let n1 = state.push_notification(target.clone(), "Build", "Done", 2_000);
        assert!(state.notifications().entries()[0].unread);

        state.mark_notification_read(&n1.id, false).unwrap();
        assert!(!state.notifications().entries()[0].unread);
        state.mark_notification_read(&n1.id, true).unwrap();
        assert!(state.notifications().entries()[0].unread);

        let focused = state.focus_notification_source(Some(&n1.id)).unwrap();
        assert_eq!(focused, target);
        assert_eq!(state.active_sheet, 1);
        assert_eq!(state.focused_koma().unwrap().id, focused);
        assert!(!state.notifications().entries()[0].unread);

        state.mark_notification_read(&n1.id, true).unwrap();
        assert_eq!(state.focus_notification_source(None).unwrap(), target);
        assert!(!state.notifications().entries()[0].unread);
    }
}
