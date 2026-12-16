use koma_core::model::{InputMode, KomaId, NotificationEntry, NotificationId};
use koma_ipc::protocol::{
    IpcPayload, NotificationCommand, NotificationListArgs, NotificationSendArgs,
    NotificationSummary,
};
use makepad_widgets::*;

use crate::app::ui::koma_header::{format_koma_summary, home_dir};
use crate::app::ui::overlay_list::{OverlayListItem, OverlayListWidgetRefExt};
use crate::app::{App, Overlay};

impl App {
    fn notification_source_context(&self, koma_id: &KomaId) -> Option<String> {
        let (sheet_label, koma) = self
            .state
            .sheets()
            .iter()
            .find_map(|sheet| {
                sheet
                    .komas()
                    .iter()
                    .find(|k| &k.id == koma_id)
                    .map(|k| (Some(sheet.label.as_str()), k))
            })
            .or_else(|| {
                self.state
                    .drawer()
                    .items()
                    .iter()
                    .find(|k| &k.id == koma_id)
                    .map(|k| (Some("Drawer"), k))
            })?;
        let detail = koma.url().or(koma.cwd()).unwrap_or("");
        let summary = format_koma_summary(
            sheet_label,
            &koma.content,
            &koma.label,
            detail,
            &self.config.terminal.session_prefixes,
            home_dir(),
        );
        (!summary.is_empty()).then_some(summary)
    }

    /// Raises a toast for `entry` whose action jumps to the source Koma.
    pub(in crate::app) fn show_notification_toast(
        &mut self,
        cx: &mut Cx,
        entry: &NotificationEntry,
    ) {
        let (raw_title, body) = if entry.title.is_empty() {
            (entry.body.as_str(), "")
        } else {
            (entry.title.as_str(), entry.body.as_str())
        };
        let title = match self.notification_source_context(&entry.koma_id) {
            Some(ctx) if !raw_title.is_empty() => format!("{ctx} — {raw_title}"),
            Some(ctx) => ctx,
            None => raw_title.to_string(),
        };
        let toast = Toast::new(LiveId::from_str(entry.id.as_str()), &title)
            .body(body)
            .action("Open")
            .life(ToastLife::Long);
        self.ui.toaster(cx, ids!(toaster)).show(cx, toast);
    }

    pub(in crate::app) fn render_notifications_overlay(&self, cx: &mut Cx) {
        let open = self.overlay == Some(Overlay::Notifications);
        self.ui
            .view(cx, ids!(notifications_overlay))
            .set_visible(cx, open);
        if !open {
            return;
        }
        let items = self
            .state
            .notifications()
            .entries()
            .iter()
            .map(|entry| {
                let mark = if entry.unread { "● " } else { "" };
                let primary = match (entry.title.is_empty(), entry.body.is_empty()) {
                    (false, false) => format!("{mark}{} — {}", entry.title, entry.body),
                    (false, true) => format!("{mark}{}", entry.title),
                    (true, false) => format!("{mark}{}", entry.body),
                    (true, true) => format!("{mark}[{}]", entry.koma_id),
                };
                OverlayListItem::simple(
                    primary,
                    self.notification_source_context(&entry.koma_id)
                        .unwrap_or_else(|| entry.koma_id.as_str().to_string()),
                )
            })
            .collect();
        self.ui
            .overlay_list(cx, ids!(notifications_card.overlay_list))
            .set_items(cx, items, self.state.notifications().selected_index());
    }

    pub(in crate::app) fn focus_notification_source(
        &mut self,
        cx: &mut Cx,
        id: Option<&NotificationId>,
    ) {
        match self.state.focus_notification_source(id) {
            Ok(_) => {
                self.clear_overlay_if(&Overlay::Notifications);
                self.state.mode = InputMode::ContentInput;
                self.sync_after_mutation(cx, true);
            }
            Err(err) => self.show_toast(cx, err),
        }
    }

    pub(in crate::app) fn dispatch_notification(
        &mut self,
        cx: &mut Cx,
        cmd: NotificationCommand,
        caller: Option<&KomaId>,
    ) -> Result<IpcPayload, String> {
        match cmd {
            NotificationCommand::Send(NotificationSendArgs {
                koma_id,
                title,
                body,
            }) => {
                let source = koma_id
                    .map(KomaId::from)
                    .or_else(|| caller.cloned())
                    .or_else(|| self.state.focused_koma().map(|b| b.id.clone()))
                    .unwrap_or_else(|| "system".into());
                let title = title.unwrap_or_else(|| "Koma".into());
                let entry = self.state.push_notification(source, title, &body);
                self.render_notifications_overlay(cx);
                self.update_status(cx);
                self.show_notification_toast(cx, &entry);
                Ok(IpcPayload::NotificationSent {
                    koma_id: entry.koma_id.into_string(),
                    notification_id: entry.id.into_string(),
                })
            }
            NotificationCommand::List(NotificationListArgs {
                unread_only,
                koma_id,
                limit,
            }) => {
                let iter = self
                    .state
                    .notifications()
                    .entries()
                    .iter()
                    .filter(|n| !unread_only || n.unread)
                    .filter(|n| koma_id.as_deref().is_none_or(|id| n.koma_id.as_str() == id))
                    .map(|n| NotificationSummary {
                        id: n.id.to_string(),
                        koma_id: n.koma_id.to_string(),
                        title: n.title.clone(),
                        body: n.body.clone(),
                        unread: n.unread,
                    });
                let notifications = match limit {
                    Some(n) => iter.take(n).collect(),
                    None => iter.collect(),
                };
                Ok(IpcPayload::NotificationList { notifications })
            }
            NotificationCommand::Read { id } => {
                self.mark_notification_from_ipc(cx, &id.into(), false)
            }
            NotificationCommand::Unread { id } => {
                self.mark_notification_from_ipc(cx, &id.into(), true)
            }
        }
    }

    fn mark_notification_from_ipc(
        &mut self,
        cx: &mut Cx,
        id: &NotificationId,
        unread: bool,
    ) -> Result<IpcPayload, String> {
        self.state.mark_notification_read(id, unread)?;
        self.render_notifications_overlay(cx);
        self.update_status(cx);
        Ok(IpcPayload::Ack)
    }
}
