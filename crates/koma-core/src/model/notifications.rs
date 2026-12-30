use super::{KomaId, NotificationEntry, NotificationId, MAX_NOTIFICATIONS};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationState {
    entries: Vec<NotificationEntry>,
    last_seq: usize,
}

impl NotificationState {
    pub fn entries(&self) -> &[NotificationEntry] {
        &self.entries
    }

    pub fn push(
        &mut self,
        koma_id: KomaId,
        title: impl Into<String>,
        body: impl Into<String>,
        created_at_ms: u64,
    ) -> NotificationEntry {
        self.last_seq += 1;
        let entry = NotificationEntry {
            id: NotificationId::from(format!("notif-{}", self.last_seq)),
            koma_id,
            title: title.into(),
            body: body.into(),
            unread: true,
            created_at_ms,
        };
        if self.entries.len() == MAX_NOTIFICATIONS {
            self.entries.pop();
        }
        self.entries.insert(0, entry.clone());
        entry
    }

    pub fn set_unread(&mut self, id: &NotificationId, unread: bool) -> Result<&KomaId, String> {
        let entry = self
            .entries
            .iter_mut()
            .find(|n| &n.id == id)
            .ok_or_else(|| format!("Notification not found: {id}"))?;
        entry.unread = unread;
        Ok(&entry.koma_id)
    }

    pub fn unread_count(&self, source: &KomaId) -> usize {
        self.entries
            .iter()
            .filter(|n| &n.koma_id == source && n.unread)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_limit_evicts_the_oldest_and_keeps_newest_first() {
        let mut notifications = NotificationState::default();
        let first = notifications.push("system".into(), "First", "", 1_000);
        for i in 1..MAX_NOTIFICATIONS {
            notifications.push("system".into(), "Other", "", 1_000 + i as u64);
        }
        let latest = notifications.push("system".into(), "Latest", "", 99_999);
        assert_eq!(notifications.entries().len(), MAX_NOTIFICATIONS);
        assert!(!notifications.entries().iter().any(|n| n.id == first.id));
        assert_eq!(notifications.entries()[0], latest);
        assert_eq!(notifications.entries()[0].created_at_ms, 99_999);
    }

    #[test]
    fn changing_unread_returns_the_source_without_reordering_notifications() {
        let mut notifications = NotificationState::default();
        let target = KomaId::from("koma-1");
        let first = notifications.push(target.clone(), "Build", "Done", 2_000);
        let newer = notifications.push("system".into(), "Other", "", 3_000);
        assert_eq!(notifications.unread_count(&target), 1);
        assert_eq!(notifications.set_unread(&first.id, false).unwrap(), &target);
        assert_eq!(notifications.unread_count(&target), 0);
        notifications.set_unread(&first.id, true).unwrap();
        assert_eq!(notifications.unread_count(&target), 1);
        assert_eq!(notifications.entries()[0], newer);
    }
}
