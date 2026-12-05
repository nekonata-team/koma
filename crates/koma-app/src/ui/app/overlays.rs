//! Overlay rendering and prompt / palette / toast interactions for `App`.

use koma_app::domain::koma_header::{format_koma_header, format_koma_summary, home_dir};
use koma_app::domain::palette::{candidates, PaletteAction, PaletteItem, MAX_CANDIDATES};
use koma_app::domain::router::shortcut_help_entries;
use koma_core::input::{parse_open_koma_input_with_engine, resolve_web_url_with_engine};
use koma_core::model::{
    InputMode, Koma, KomaId, NotificationEntry, ProgramStatusKind, ProgramStatusState,
};
use makepad_widgets::*;

use crate::runtime::profiles::{self, Profile};
use crate::ui::overlay_list::{OverlayListItem, OverlayListWidgetRefExt};

use super::{App, PromptMode};

impl App {
    /// Says `msg` in the single result toast, replacing the previous one in place.
    pub(super) fn show_toast(&mut self, cx: &mut Cx, msg: impl Into<String>) {
        let text = msg.into();
        self.ui
            .toaster(cx, ids!(toaster))
            .show(cx, Toast::new(live_id!(result), &text));
    }

    fn notification_source_context(&self, koma_id: &KomaId) -> Option<String> {
        let (sheet_label, koma) = self
            .state
            .sheets()
            .iter()
            .find_map(|sheet| {
                sheet
                    .komas
                    .iter()
                    .find(|k| &k.id == koma_id)
                    .map(|k| (Some(sheet.label.as_str()), k))
            })
            .or_else(|| {
                self.state
                    .drawer
                    .iter()
                    .find(|k| &k.id == koma_id)
                    .map(|k| (Some("Drawer"), k))
            })?;
        let detail = koma.initial_url().or(koma.cwd()).unwrap_or("");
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
    pub(super) fn show_notification_toast(&mut self, cx: &mut Cx, entry: &NotificationEntry) {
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
        let toast = Toast::new(LiveId::from_str(&entry.id), &title)
            .body(body)
            .action("Open")
            .life(ToastLife::Long);
        self.ui.toaster(cx, ids!(toaster)).show(cx, toast);
    }

    /// Raises a toast for a background-created Koma whose `Open` action jumps to it.
    pub(super) fn show_created_koma_toast(&mut self, cx: &mut Cx, koma: &Koma) {
        let sheet_label = koma
            .sheet_id
            .as_ref()
            .and_then(|sid| self.state.sheets().iter().find(|s| &s.id == sid))
            .map(|s| s.label.as_str())
            .filter(|label| !label.is_empty());
        let title = match sheet_label {
            Some(label) => format!("Opened {} on {label}", koma.label),
            None => format!("Opened {}", koma.label),
        };
        let toast = Toast::new(LiveId::from_str(koma.id.as_str()), &title).action("Open");
        self.ui.toaster(cx, ids!(toaster)).show(cx, toast);
    }

    /// Focuses the Koma behind the notification or created-Koma toast `id`.
    pub(super) fn focus_toast_target(&mut self, cx: &mut Cx, id: LiveId) {
        if let Some(notification_id) = self
            .state
            .notifications
            .iter()
            .find(|n| LiveId::from_str(&n.id) == id)
            .map(|n| n.id.clone())
        {
            self.ui.toaster(cx, ids!(toaster)).dismiss(cx, id);
            match self.state.focus_notification_source(Some(&notification_id)) {
                Ok(_) => {
                    self.state.mode = InputMode::ContentInput;
                    self.sync_after_mutation(cx, true);
                }
                Err(err) => self.show_toast(cx, err),
            }
            self.render_notifications_overlay(cx);
            self.update_status(cx);
            return;
        }
        let target = self
            .state
            .sheets()
            .iter()
            .enumerate()
            .find_map(|(sheet_idx, sheet)| {
                sheet
                    .komas
                    .iter()
                    .find(|k| LiveId::from_str(k.id.as_str()) == id)
                    .map(|k| (sheet_idx, k.id.clone()))
            });
        if let Some((sheet_idx, koma_id)) = target {
            self.ui.toaster(cx, ids!(toaster)).dismiss(cx, id);
            let _ = self.state.switch_sheet(sheet_idx);
            self.state.focus_koma_by_id(&koma_id);
            self.state.mode = InputMode::ContentInput;
            self.sync_after_mutation(cx, true);
        }
    }

    pub(super) fn render_drawer_overlay(&self, cx: &mut Cx) {
        self.ui
            .view(cx, ids!(drawer_overlay))
            .set_visible(cx, self.state.drawer_open);
        if !self.state.drawer_open {
            return;
        }
        let items = self
            .state
            .drawer
            .iter()
            .map(|item| {
                let detail = item.initial_url().or(item.cwd()).unwrap_or("");
                let primary = if detail.is_empty() {
                    format!("[{}] {}", item.kind_str(), item.label)
                } else {
                    format!("[{}] {} — {}", item.kind_str(), item.label, detail)
                };
                OverlayListItem::simple(primary, item.id.as_str().to_string())
            })
            .collect();
        self.ui.overlay_list(cx, ids!(drawer_list)).set_items(
            cx,
            items,
            self.state.drawer_selected,
        );
    }

    pub(super) fn render_notifications_overlay(&self, cx: &mut Cx) {
        self.ui
            .view(cx, ids!(notifications_overlay))
            .set_visible(cx, self.state.notifications_open);
        if !self.state.notifications_open {
            return;
        }
        let items = self
            .state
            .notifications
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
            .overlay_list(cx, ids!(notifications_list))
            .set_items(cx, items, self.state.notification_selected);
    }

    pub(super) fn render_status_overlay(&self, cx: &mut Cx) {
        self.ui
            .view(cx, ids!(status_overlay))
            .set_visible(cx, self.state.status_open);
        if !self.state.status_open {
            return;
        }
        let items = self
            .state
            .status_entries()
            .into_iter()
            .filter_map(|(koma_id, rec)| {
                let (sheet_label, koma) = self.state.sheets().iter().find_map(|sheet| {
                    sheet
                        .komas
                        .iter()
                        .find(|k| k.id == koma_id)
                        .map(|k| (sheet.label.as_str(), k))
                })?;
                let detail = koma.initial_url().or(koma.cwd()).unwrap_or("");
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
        self.ui.overlay_list(cx, ids!(status_list)).set_items(
            cx,
            items,
            self.state.status_selected,
        );
    }

    pub(super) fn render_shortcuts_overlay(&self, cx: &mut Cx) {
        self.ui
            .view(cx, ids!(shortcuts_overlay))
            .set_visible(cx, self.shortcuts_open);
        if !self.shortcuts_open {
            return;
        }
        let entries = shortcut_help_entries(&self.config.keybindings);
        self.ui
            .shortcut_help(cx, ids!(shortcuts_help))
            .set_entries(cx, entries);
    }

    pub(super) fn toggle_drawer(&mut self, cx: &mut Cx) {
        self.state.drawer_open = !self.state.drawer_open;
        if self.state.drawer_open {
            self.state.notifications_open = false;
            self.state.status_open = false;
            self.shortcuts_open = false;
        }
        self.render_drawer_overlay(cx);
        self.render_notifications_overlay(cx);
        self.render_status_overlay(cx);
        self.render_shortcuts_overlay(cx);
        self.apply_focus(cx);
        self.update_status(cx);
        self.ui.redraw(cx);
    }

    pub(super) fn toggle_notifications(&mut self, cx: &mut Cx) {
        self.state.notifications_open = !self.state.notifications_open;
        if self.state.notifications_open {
            self.state.drawer_open = false;
            self.state.status_open = false;
            self.shortcuts_open = false;
        }
        self.render_drawer_overlay(cx);
        self.render_notifications_overlay(cx);
        self.render_status_overlay(cx);
        self.render_shortcuts_overlay(cx);
        self.apply_focus(cx);
        self.update_status(cx);
        self.ui.redraw(cx);
    }

    pub(super) fn toggle_status(&mut self, cx: &mut Cx) {
        self.state.status_open = !self.state.status_open;
        if self.state.status_open {
            self.state.drawer_open = false;
            self.state.notifications_open = false;
            self.shortcuts_open = false;
            self.state.status_selected = 0;
        }
        self.render_drawer_overlay(cx);
        self.render_notifications_overlay(cx);
        self.render_status_overlay(cx);
        self.render_shortcuts_overlay(cx);
        self.apply_focus(cx);
        self.update_status(cx);
        self.ui.redraw(cx);
    }

    pub(super) fn toggle_shortcuts(&mut self, cx: &mut Cx) {
        self.shortcuts_open = !self.shortcuts_open;
        if self.shortcuts_open {
            self.state.drawer_open = false;
            self.state.notifications_open = false;
            self.state.status_open = false;
            self.width_mode_open = false;
            self.ui
                .text_input(cx, ids!(shortcuts_search))
                .set_text(cx, "");
            self.ui
                .shortcut_help(cx, ids!(shortcuts_help))
                .set_query(cx, "");
            self.ui
                .view(cx, ids!(shortcuts_scroll))
                .set_scroll_pos(cx, dvec2(0.0, 0.0));
            self.pending_focus_sync = true;
        }
        self.render_drawer_overlay(cx);
        self.render_notifications_overlay(cx);
        self.render_status_overlay(cx);
        self.render_shortcuts_overlay(cx);
        self.apply_focus(cx);
        if self.shortcuts_open {
            self.try_flush_pending_focus(cx);
        }
        self.update_status(cx);
        self.ui.redraw(cx);
    }

    pub(super) fn refresh_palette_candidates(&mut self, cx: &mut Cx, query: &str) {
        self.palette_items = match self.prompt_mode {
            Some(PromptMode::OpenKoma) => candidates(query, &self.state, &self.config),
            Some(PromptMode::SwitchProfile) => {
                let needle = query.trim().to_ascii_lowercase();
                match profiles::root().and_then(|root| Profile::list(&root)) {
                    Ok(ids) => ids
                        .into_iter()
                        .filter(|id| id.contains(&needle))
                        .take(MAX_CANDIDATES)
                        .map(|id| PaletteItem {
                            label: profiles::label(&id).to_owned(),
                            action: PaletteAction::SwitchProfile(id),
                        })
                        .collect(),
                    Err(err) => {
                        self.show_toast(cx, err);
                        Vec::new()
                    }
                }
            }
            _ => Vec::new(),
        };
        self.palette_selected = 0;
        self.render_palette_candidates(cx);
    }

    pub(super) fn render_palette_candidates(&self, cx: &mut Cx) {
        let list = self.ui.overlay_list(cx, ids!(palette_candidates));
        let has_items = !self.palette_items.is_empty();
        list.set_visible(cx, has_items);
        if !has_items {
            return;
        }
        let items = self
            .palette_items
            .iter()
            .map(|item| OverlayListItem::simple(item.label.clone(), String::new()))
            .collect();
        list.set_items(cx, items, self.palette_selected);
    }

    pub(super) fn open_prompt(&mut self, cx: &mut Cx, mode: PromptMode) {
        let (label_text, initial_text) = match &mode {
            PromptMode::OpenKoma => ("Palette:", String::new()),
            PromptMode::NewSheet => ("New Sheet:", String::new()),
            PromptMode::NewProfile => ("New Profile:", String::new()),
            PromptMode::SwitchProfile => ("Switch Profile:", String::new()),
            PromptMode::SaveSheetPreset => (
                "Save Sheet Preset:",
                self.state.current_sheet().label.clone(),
            ),
            PromptMode::EditKomaUrl(koma_id) => (
                "Edit URL:",
                self.latest_web_url(koma_id).unwrap_or_default(),
            ),
            PromptMode::RenameKoma(koma_id) => {
                let current = self
                    .state
                    .koma_by_id(koma_id)
                    .map(|b| b.label.clone())
                    .unwrap_or_default();
                ("Rename Koma:", current)
            }
            PromptMode::RenameSheet(sheet_id) => {
                let current = self
                    .state
                    .sheets()
                    .iter()
                    .find(|d| &d.id == sheet_id)
                    .map(|d| d.label.clone())
                    .unwrap_or_default();
                ("Rename Sheet:", current)
            }
        };

        self.width_mode_open = false;
        self.shortcuts_open = false;
        self.state.drawer_open = false;
        self.state.notifications_open = false;
        self.render_drawer_overlay(cx);
        self.render_notifications_overlay(cx);
        self.render_shortcuts_overlay(cx);
        let empty_text = match mode {
            PromptMode::NewSheet => "Name (optional)",
            _ => "URL, search, :terminal [path], or command",
        };
        self.prompt_mode = Some(mode);
        self.apply_focus(cx);

        self.ui
            .label(cx, ids!(prompt_label))
            .set_text(cx, label_text);
        self.ui
            .view(cx, ids!(palette_overlay))
            .set_visible(cx, true);

        let input = self.ui.text_input(cx, ids!(prompt_input));
        input.set_empty_text(cx, empty_text.into());
        input.set_text(cx, &initial_text);
        self.refresh_palette_candidates(cx, &initial_text);
        self.pending_focus_sync = true;
        self.try_flush_pending_focus(cx);
        self.ui.redraw(cx);
        self.update_status(cx);
    }

    pub(super) fn try_flush_pending_focus(&mut self, cx: &mut Cx) {
        if self.prompt_mode.is_some() {
            let area = self.ui.widget(cx, ids!(prompt_input)).area();
            if !area.is_empty() && area.is_valid(cx) {
                let input = self.ui.text_input(cx, ids!(prompt_input));
                input.take_key_focus(cx);
                if !input.text().is_empty() {
                    if let Some(mut inner) = input.borrow_mut() {
                        inner.select_all(cx);
                    }
                }
                self.pending_focus_sync = false;
            }
        } else if self.shortcuts_open {
            let area = self.ui.widget(cx, ids!(shortcuts_search)).area();
            if !area.is_empty() && area.is_valid(cx) {
                self.ui
                    .text_input(cx, ids!(shortcuts_search))
                    .take_key_focus(cx);
                self.pending_focus_sync = false;
            }
        } else if self.state.mode == InputMode::ContentInput {
            let focused_id = self.state.focused_koma().map(|b| b.id.clone());
            let ready = self
                .with_strip_mut(cx, |strip, cx| strip.focus_koma(cx, focused_id.as_ref()))
                .unwrap_or(true);
            if ready {
                self.pending_focus_sync = false;
            }
        } else {
            self.pending_focus_sync = false;
        }
    }

    pub(super) fn open_edit_focused_url_prompt(&mut self, cx: &mut Cx) {
        let target_id = self
            .state
            .focused_koma()
            .filter(|b| b.is_web())
            .or_else(|| self.state.current_sheet().komas.iter().find(|b| b.is_web()))
            .map(|b| b.id.clone());

        if let Some(koma_id) = target_id {
            self.open_prompt(cx, PromptMode::EditKomaUrl(koma_id));
        } else {
            self.open_prompt(cx, PromptMode::OpenKoma);
        }
    }

    pub(super) fn close_prompt(&mut self, cx: &mut Cx) {
        if self.prompt_mode.is_none() {
            return;
        }
        self.prompt_mode = None;
        self.palette_items.clear();
        self.ui
            .view(cx, ids!(palette_overlay))
            .set_visible(cx, false);
        self.state.mode = InputMode::ContentInput;
        self.apply_focus(cx);
        self.ui.redraw(cx);
        self.update_status(cx);
    }

    pub(super) fn submit_prompt(&mut self, cx: &mut Cx, raw: &str) {
        let Some(mode) = self.prompt_mode.take() else {
            return;
        };
        let selected = self
            .palette_items
            .get(self.palette_selected)
            .map(|item| item.action.clone());
        self.palette_items.clear();
        self.ui
            .view(cx, ids!(palette_overlay))
            .set_visible(cx, false);
        let home_dir = super::home_dir_string();

        match mode {
            PromptMode::OpenKoma => {
                let input = match selected.as_ref() {
                    Some(PaletteAction::FocusKoma(koma_id)) => {
                        self.state.focus_koma_by_id(koma_id);
                        self.state.mode = InputMode::ContentInput;
                        self.sync_after_mutation(cx, true);
                        return;
                    }
                    Some(PaletteAction::OpenInput(input)) => input.as_str(),
                    Some(PaletteAction::Prefill(prefix)) => {
                        self.prompt_mode = Some(PromptMode::OpenKoma);
                        self.ui
                            .view(cx, ids!(palette_overlay))
                            .set_visible(cx, true);
                        let input_ref = self.ui.text_input(cx, ids!(prompt_input));
                        input_ref.set_text(cx, prefix);
                        input_ref.set_key_focus(cx);
                        self.render_palette_candidates(cx);
                        return;
                    }
                    Some(PaletteAction::ApplyPreset(name)) => {
                        if let Err(err) = self.apply_sheet_preset_by_name(cx, name) {
                            self.show_toast(cx, err);
                        }
                        return;
                    }
                    Some(PaletteAction::Run(decision)) => {
                        self.state.mode = InputMode::ContentInput;
                        self.apply_focus(cx);
                        self.update_status(cx);
                        self.execute_route(cx, *decision);
                        return;
                    }
                    Some(PaletteAction::Open | PaletteAction::SwitchProfile(_)) | None => raw,
                };
                let expanded = match self.config.expand_alias(input) {
                    Ok(Some(v)) => v,
                    Ok(None) => input.to_string(),
                    Err(err) => {
                        self.show_toast(cx, err);
                        return;
                    }
                };
                match parse_open_koma_input_with_engine(
                    &expanded,
                    home_dir.as_deref(),
                    self.config.search_engine,
                ) {
                    Ok(koma) => {
                        self.create_koma(cx, koma, Some(input));
                        return;
                    }
                    Err(err) => self.show_toast(cx, err),
                }
            }
            PromptMode::NewProfile | PromptMode::SwitchProfile => {
                let id = match selected.as_ref() {
                    Some(PaletteAction::SwitchProfile(id)) => id,
                    _ => raw,
                };
                self.open_profile(
                    cx,
                    id.to_owned(),
                    matches!(mode, PromptMode::NewProfile),
                    |result| {
                        if let Err(err) = result {
                            Cx::post_action(super::lifecycle::ProfileOpenError(err));
                        }
                    },
                );
            }
            PromptMode::SaveSheetPreset => match self.state.save_current_sheet_as_preset(raw) {
                Ok(preset) => {
                    self.state.mode = InputMode::ContentInput;
                    self.save_state(cx);
                    self.show_toast(cx, format!("Saved preset: {}", preset.name));
                    self.apply_focus(cx);
                    self.update_status(cx);
                    return;
                }
                Err(err) => self.show_toast(cx, err),
            },
            PromptMode::EditKomaUrl(koma_id) => match resolve_web_url_with_engine(
                raw,
                home_dir.as_deref(),
                self.config.search_engine,
            ) {
                Ok((url, label)) => {
                    self.state
                        .update_koma_url(&koma_id, url.clone(), Some(label));
                    self.web_runtime().borrow_mut().navigate(cx, &koma_id, &url);
                    self.state.focus_koma_by_id(&koma_id);
                    self.state.mode = InputMode::ContentInput;
                    self.sync_after_mutation(cx, true);
                    return;
                }
                Err(err) => self.show_toast(cx, err),
            },
            PromptMode::RenameKoma(koma_id) => match self.state.rename_koma(&koma_id, raw) {
                Ok(_) => {
                    self.state.mode = InputMode::ContentInput;
                    self.sync_after_mutation(cx, false);
                    return;
                }
                Err(err) => self.show_toast(cx, err),
            },
            PromptMode::NewSheet => {
                self.state.mode = InputMode::ContentInput;
                if raw.trim().is_empty() {
                    self.add_sheet(cx);
                    return;
                }
                match self.state.add_named_sheet(raw, true) {
                    Ok(_) => {
                        self.sync_after_mutation(cx, true);
                        return;
                    }
                    Err(err) => self.show_toast(cx, err),
                }
            }
            PromptMode::RenameSheet(sheet_id) => match self.state.rename_sheet(&sheet_id, raw) {
                Ok(_) => {
                    self.state.mode = InputMode::ContentInput;
                    self.sync_after_mutation(cx, false);
                    return;
                }
                Err(err) => self.show_toast(cx, err),
            },
        }

        self.state.mode = InputMode::ContentInput;
        self.apply_focus(cx);
        self.ui.redraw(cx);
        self.update_status(cx);
    }
}
