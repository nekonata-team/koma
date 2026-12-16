//! Overlay rendering and prompt / palette / toast interactions for `App`.

use super::feature::palette::{candidates, PaletteAction, PaletteItem, MAX_CANDIDATES};
use super::feature::terminal::run_palette_command;
use koma_app::input::shortcut_help_entries;
use koma_core::input::{
    parse_open_koma_input_with_engine, parse_run_command, resolve_web_url_with_engine,
};
use koma_core::model::{InputMode, Koma, ProfileId};
use makepad_widgets::*;

use super::feature::profile;

use super::{App, Overlay, PromptMode};

#[derive(Debug)]
pub(in crate::app) struct ToastMessage(pub(in crate::app) String);

pub(in crate::app) fn post_toast(msg: String) {
    Cx::post_action(ToastMessage(msg));
}

impl App {
    /// Says `msg` in the single result toast, replacing the previous one in place.
    pub(super) fn show_toast(&mut self, cx: &mut Cx, msg: impl Into<String>) {
        let text = msg.into();
        self.ui
            .toaster(cx, ids!(toaster))
            .show(cx, Toast::new(live_id!(result), &text));
    }

    /// Raises a toast for a background-created Koma whose `Open` action jumps to it.
    pub(super) fn show_created_koma_toast(&mut self, cx: &mut Cx, koma: &Koma) {
        let sheet_label = self
            .state
            .sheet_containing_koma(&koma.id)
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
            .notifications()
            .entries()
            .iter()
            .find(|n| LiveId::from_str(n.id.as_str()) == id)
            .map(|n| n.id.clone())
        {
            self.ui.toaster(cx, ids!(toaster)).dismiss(cx, id);
            self.focus_notification_source(cx, Some(&notification_id));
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
                    .komas()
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

    pub(super) fn render_shortcuts_overlay(&self, cx: &mut Cx) {
        let open = self.overlay == Some(Overlay::Shortcuts);
        self.ui
            .view(cx, ids!(shortcuts_overlay))
            .set_visible(cx, open);
        if !open {
            return;
        }
        let entries = shortcut_help_entries(&self.config.keybindings);
        self.ui
            .shortcut_help(cx, ids!(shortcuts_help))
            .set_entries(cx, entries);
    }

    pub(super) fn clear_overlay_if(&mut self, overlay: &Overlay) -> bool {
        self.overlay.take_if(|current| current == overlay).is_some()
    }

    pub(super) fn toggle_list_overlay(&mut self, cx: &mut Cx, overlay: Overlay) {
        self.close_prompt(cx);
        self.overlay = (self.overlay.as_ref() != Some(&overlay)).then_some(overlay);
        match self.overlay {
            Some(Overlay::Status) => self.state.status_selected = 0,
            Some(Overlay::Shortcuts) => {
                self.ui
                    .text_input(cx, ids!(shortcuts_card.overlay_input))
                    .set_text(cx, "");
                self.ui
                    .shortcut_help(cx, ids!(shortcuts_help))
                    .set_query(cx, "");
                self.ui
                    .view(cx, ids!(shortcuts_scroll))
                    .set_scroll_pos(cx, dvec2(0.0, 0.0));
                self.pending_focus_sync = true;
            }
            _ => {}
        }
        self.render_drawer_overlay(cx);
        self.render_notifications_overlay(cx);
        self.render_status_overlay(cx);
        self.render_shortcuts_overlay(cx);
        self.apply_focus(cx);
        if self.overlay == Some(Overlay::Shortcuts) {
            self.try_flush_pending_focus(cx);
        }
        self.update_status(cx);
        self.ui.redraw(cx);
    }

    pub(super) fn refresh_palette_candidates(&mut self, cx: &mut Cx, query: &str) {
        let items = match &self.overlay {
            Some(Overlay::Palette(palette)) if palette.mode == PromptMode::OpenKoma => {
                candidates(query, &self.state, &self.config)
            }
            Some(Overlay::Palette(palette)) if palette.mode == PromptMode::SwitchProfile => {
                let needle = query.trim().to_ascii_lowercase();
                match profile::list() {
                    Ok(ids) => ids
                        .into_iter()
                        .filter(|id| id.as_str().contains(&needle))
                        .take(MAX_CANDIDATES)
                        .map(|id| PaletteItem {
                            label: id.label().to_owned(),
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
        if let Some(Overlay::Palette(palette)) = &mut self.overlay {
            palette.items = items;
            palette.selected = 0;
        }
        self.render_palette_candidates(cx);
    }

    pub(super) fn open_prompt(&mut self, cx: &mut Cx, mode: PromptMode) {
        self.open_prompt_with_text(cx, mode, None);
    }

    pub(super) fn open_prompt_with_text(
        &mut self,
        cx: &mut Cx,
        mode: PromptMode,
        initial_override: Option<String>,
    ) {
        let (label_text, default_text) = match &mode {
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
        let initial_text = initial_override.unwrap_or(default_text);

        let empty_text = match mode {
            PromptMode::NewSheet => "Name (optional)",
            _ => "URL, search, :terminal [path], :run [cmd], or command",
        };
        self.overlay = Some(Overlay::Palette(super::PaletteOverlay::new(mode)));
        self.render_drawer_overlay(cx);
        self.render_notifications_overlay(cx);
        self.render_status_overlay(cx);
        self.render_shortcuts_overlay(cx);
        self.apply_focus(cx);

        self.ui
            .label(cx, ids!(prompt_bar.overlay_title))
            .set_text(cx, label_text);
        self.ui
            .view(cx, ids!(palette_overlay))
            .set_visible(cx, true);

        let input = self.ui.text_input(cx, ids!(prompt_bar.overlay_input));
        input.set_empty_text(cx, empty_text.into());
        input.set_text(cx, &initial_text);
        self.refresh_palette_candidates(cx, &initial_text);
        self.pending_focus_sync = true;
        self.try_flush_pending_focus(cx);
        self.ui.redraw(cx);
        self.update_status(cx);
    }

    pub(super) fn try_flush_pending_focus(&mut self, cx: &mut Cx) {
        if self.palette_is_open() {
            let area = self.ui.widget(cx, ids!(prompt_bar.overlay_input)).area();
            if !area.is_empty() && area.is_valid(cx) {
                let input = self.ui.text_input(cx, ids!(prompt_bar.overlay_input));
                input.take_key_focus(cx);
                if !input.text().is_empty() {
                    if let Some(mut inner) = input.borrow_mut() {
                        inner.select_all(cx);
                    }
                }
                self.pending_focus_sync = false;
            }
        } else if self.overlay == Some(Overlay::Shortcuts) {
            let area = self
                .ui
                .widget(cx, ids!(shortcuts_card.overlay_input))
                .area();
            if !area.is_empty() && area.is_valid(cx) {
                self.ui
                    .text_input(cx, ids!(shortcuts_card.overlay_input))
                    .take_key_focus(cx);
                self.pending_focus_sync = false;
            }
        } else if self.overlay.is_none() && self.state.mode == InputMode::ContentInput {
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
            .or_else(|| {
                self.state
                    .current_sheet()
                    .komas()
                    .iter()
                    .find(|b| b.is_web())
            })
            .map(|b| b.id.clone());

        if let Some(koma_id) = target_id {
            self.open_prompt(cx, PromptMode::EditKomaUrl(koma_id));
        } else {
            self.open_prompt(cx, PromptMode::OpenKoma);
        }
    }

    pub(super) fn close_prompt(&mut self, cx: &mut Cx) {
        if !self.palette_is_open() {
            return;
        }
        self.clear_active_overlay(cx);
        self.set_mode(cx, InputMode::ContentInput, false);
        self.ui.redraw(cx);
    }

    // The caller synchronizes the workspace after changing its focus.
    pub(super) fn clear_active_overlay(&mut self, cx: &mut Cx) {
        match self.overlay.take() {
            Some(Overlay::Palette(_)) => {
                self.ui
                    .view(cx, ids!(palette_overlay))
                    .set_visible(cx, false);
            }
            Some(Overlay::Shortcuts) => self.render_shortcuts_overlay(cx),
            Some(
                Overlay::Drawer
                | Overlay::Notifications
                | Overlay::Status
                | Overlay::Width
                | Overlay::SheetMenu { .. },
            )
            | None => {}
        }
        self.pending_focus_sync = false;
    }

    pub(super) fn submit_prompt(&mut self, cx: &mut Cx, raw: &str) {
        let Some(Overlay::Palette(palette)) = self
            .overlay
            .take_if(|overlay| matches!(overlay, Overlay::Palette(_)))
        else {
            return;
        };
        let selected = palette
            .items
            .get(palette.selected)
            .map(|item| item.action.clone());
        self.ui
            .view(cx, ids!(palette_overlay))
            .set_visible(cx, false);
        let home_dir = super::home_dir_string();

        match palette.mode {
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
                        self.overlay = Some(Overlay::Palette(super::PaletteOverlay::new(
                            PromptMode::OpenKoma,
                        )));
                        self.ui
                            .view(cx, ids!(palette_overlay))
                            .set_visible(cx, true);
                        let input_ref = self.ui.text_input(cx, ids!(prompt_bar.overlay_input));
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
                        self.set_mode(cx, InputMode::ContentInput, false);
                        self.execute_route(cx, *decision);
                        return;
                    }
                    Some(PaletteAction::Open | PaletteAction::SwitchProfile(_)) | None => raw,
                };
                match self.config.expand_alias(input) {
                    Ok(expanded) => {
                        let expanded = expanded.as_deref().unwrap_or(input);
                        match parse_run_command(expanded) {
                            Ok(Some(cmd)) => self.spawn_run_command(cmd),
                            Ok(None) => match parse_open_koma_input_with_engine(
                                expanded,
                                home_dir.as_deref(),
                                self.config.search_engine,
                            ) {
                                Ok(koma) => {
                                    self.create_koma(cx, koma, Some(input));
                                    return;
                                }
                                Err(err) => self.show_toast(cx, err),
                            },
                            Err(err) => self.show_toast(cx, err),
                        }
                    }
                    Err(err) => self.show_toast(cx, err),
                }
            }
            mode @ (PromptMode::NewProfile | PromptMode::SwitchProfile) => {
                let id = match selected {
                    Some(PaletteAction::SwitchProfile(id)) => Ok(id),
                    _ => ProfileId::parse(raw),
                };
                self.open_profile(cx, id, matches!(mode, PromptMode::NewProfile), |result| {
                    if let Err(err) = result {
                        post_toast(err);
                    }
                });
            }
            PromptMode::SaveSheetPreset => match self.state.save_current_sheet_as_preset(raw) {
                Ok(preset) => {
                    self.save_state(cx);
                    self.show_toast(cx, format!("Saved preset: {}", preset.name));
                    self.set_mode(cx, InputMode::ContentInput, false);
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

        self.set_mode(cx, InputMode::ContentInput, false);
        self.ui.redraw(cx);
    }

    fn spawn_run_command(&self, cmd: &str) {
        let mut envs = vec![
            ("KOMA_SOCKET".into(), self.sock_path.clone()),
            (
                "KOMA_SHEET_ID".into(),
                self.state.current_sheet().id.to_string(),
            ),
            ("PATH".into(), self.path_env.clone()),
        ];
        if let Some(profile_id) = self.state.profile_id() {
            envs.push(("KOMA_PROFILE".into(), profile_id.as_str().to_string()));
        }
        if let Some(koma) = self.state.focused_koma() {
            envs.push(("KOMA_KOMA_ID".into(), koma.id.to_string()));
        }
        let shell = self.config.terminal.shell.clone();
        let cmd = cmd.to_string();
        std::thread::spawn(move || {
            let msg = run_palette_command(&cmd, shell.as_deref(), &envs);
            post_toast(msg);
        });
    }
}
