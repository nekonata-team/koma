//! Makepad event loop, widget action dispatch, and web runtime polling for `App`.

use std::path::Path;

use koma_app::input::{route_key_with_bindings, KeyStroke, OverlayKind, RouteDecision};
use koma_core::model::{InputMode, InsertKomaOptions, KomaId, KomaInsertFocus};
use koma_terminal::KomaTermAction;
use makepad_widgets::makepad_platform::file_dialogs::{FileDialog, FileDialogAction};
use makepad_widgets::*;

use super::feature::web::latest_web_url_with;
use super::feature::web::widget::{self as web_koma, KomaMenuCommand, WebKomaAction};
use super::ui::overlay_list::{self, OverlayListWidgetRefExt};
use super::ui::sheet_strip::{self, SheetStripAction};
use crate::app::feature::web::views::KomaApiEvent;
use crate::runtime::platform;

use super::feature::web::dialogs::WebModalRequest;
use super::feature::{screenshot, status::convert_program_status_event};
use super::lifecycle::WorkspaceRuntime;
use super::overlays::ToastMessage;
use super::{App, Overlay, PromptMode};

fn sync_handled_key_down(
    handled_keys: &mut Vec<KeyCode>,
    key_code: KeyCode,
    is_repeat: bool,
    forwarded: bool,
) -> bool {
    // Only suppress repeats of a previously handled shortcut; macOS Cmd+key may omit KeyUp.
    let already_handled = is_repeat && handled_keys.contains(&key_code);
    if already_handled || !forwarded {
        if !handled_keys.contains(&key_code) {
            handled_keys.push(key_code);
        }
        return true;
    }
    if !is_repeat {
        handled_keys.retain(|code| *code != key_code);
    }
    false
}

impl App {
    fn resolve_web_modal(&mut self, cx: &mut Cx, accepted: bool) {
        let Some(web_runtime) = self.web_runtime.as_ref() else {
            return;
        };
        let still_active = self.web_dialogs.resolve_active_modal(
            cx,
            &self.ui,
            web_runtime,
            self.workspace_runtime
                .as_ref()
                .and_then(WorkspaceRuntime::state_dir),
            accepted,
        );
        if !still_active {
            self.apply_focus(cx);
        }
    }

    fn handle_dialog_actions(&mut self, cx: &mut Cx, actions: &Actions) {
        let close_dialog = self.ui.dialog(cx, ids!(close_sheet_dialog));
        if close_dialog.confirmed(actions) {
            if let Err(err) = self.close_current_sheet(cx) {
                self.show_toast(cx, err);
            }
        } else if close_dialog.cancelled(actions) || close_dialog.dismissed(actions) {
            self.apply_focus(cx);
        }

        let web_modal = self.ui.dialog(cx, ids!(web_modal_dialog));
        if web_modal.confirmed(actions) {
            self.resolve_web_modal(cx, true);
        } else if web_modal.cancelled(actions) || web_modal.dismissed(actions) {
            self.resolve_web_modal(cx, false);
        } else if self.web_dialogs.has_active_modal()
            && (self
                .ui
                .text_input(cx, ids!(web_modal_password))
                .returned(actions)
                .is_some()
                || (self.web_dialogs.active_modal_is_js_dialog()
                    && self
                        .ui
                        .text_input(cx, ids!(web_modal_input))
                        .returned(actions)
                        .is_some()))
        {
            web_modal.close(cx);
            self.resolve_web_modal(cx, true);
        }
    }

    fn handle_prompt_actions(&mut self, cx: &mut Cx, actions: &Actions) {
        let prompt_input = self.ui.text_input(cx, ids!(prompt_bar.overlay_input));
        if let Some(text) = prompt_input.changed(actions) {
            self.refresh_palette_candidates(cx, &text);
        }
        if let Some(row) = self
            .ui
            .overlay_list(cx, ids!(palette_candidates))
            .clicked(actions)
        {
            if let Some(Overlay::Palette(palette)) = &mut self.overlay {
                if row < palette.items.len() {
                    palette.selected = row;
                    let text = prompt_input.text();
                    self.submit_prompt(cx, &text);
                    return;
                }
            }
        }
        if let Some((text, _)) = prompt_input.returned(actions) {
            self.submit_prompt(cx, &text);
        } else if prompt_input.escaped(actions) {
            self.close_prompt(cx);
        }

        if self.overlay == Some(Overlay::Shortcuts) {
            let search = self.ui.text_input(cx, ids!(shortcuts_card.overlay_input));
            if let Some(text) = search.changed(actions) {
                self.ui
                    .shortcut_help(cx, ids!(shortcuts_help))
                    .set_query(cx, &text);
                self.ui
                    .view(cx, ids!(shortcuts_scroll))
                    .set_scroll_pos(cx, dvec2(0.0, 0.0));
            } else if search.escaped(actions) {
                self.toggle_list_overlay(cx, Overlay::Shortcuts);
            }
        }
    }

    fn handle_terminal_action(
        &mut self,
        cx: &mut Cx,
        widget_uid: WidgetUid,
        action: KomaTermAction,
    ) -> bool {
        match action {
            KomaTermAction::Bell => {
                let source_id = self
                    .with_strip(cx, |strip, _| strip.koma_id_for_widget_uid(widget_uid))
                    .flatten()
                    .or_else(|| self.state.focused_koma().map(|b| b.id.clone()))
                    .unwrap_or_else(|| "terminal".into());
                let entry =
                    self.state
                        .push_notification(source_id, "Terminal Bell", "Attention requested");
                self.render_notifications_overlay(cx);
                self.update_status(cx);
                self.show_notification_toast(cx, &entry);
                false
            }
            KomaTermAction::Notification { title, body } => {
                let source_id = self
                    .with_strip(cx, |strip, _| strip.koma_id_for_widget_uid(widget_uid))
                    .flatten()
                    .or_else(|| self.state.focused_koma().map(|b| b.id.clone()))
                    .unwrap_or_else(|| "terminal".into());
                let entry = self.state.push_notification(source_id, title, body);
                self.render_notifications_overlay(cx);
                self.update_status(cx);
                self.show_notification_toast(cx, &entry);
                false
            }
            KomaTermAction::ProgramStatus(ev) => {
                if let Some(id) = self
                    .with_strip(cx, |strip, _| strip.koma_id_for_widget_uid(widget_uid))
                    .flatten()
                {
                    let update = convert_program_status_event(ev);
                    if self.state.apply_program_status(&id, update) {
                        self.sync_strip(cx, false);
                        self.render_status_overlay(cx);
                    }
                }
                false
            }
            KomaTermAction::PromptStarted => {
                if let Some(id) = self
                    .with_strip(cx, |strip, _| strip.koma_id_for_widget_uid(widget_uid))
                    .flatten()
                {
                    if self.state.clear_active_program_statuses(&id) {
                        self.sync_strip(cx, false);
                        self.render_status_overlay(cx);
                    }
                }
                false
            }
            KomaTermAction::ClipboardWrite(text) => {
                cx.copy_to_clipboard(&text);
                false
            }
            KomaTermAction::OpenLink(url) => {
                if let Err(err) = platform::open_external_app_url(&url) {
                    self.show_toast(cx, err);
                }
                false
            }
            action @ (KomaTermAction::TitleChanged(_) | KomaTermAction::PwdChanged(_)) => {
                let (label, cwd) = match action {
                    KomaTermAction::TitleChanged(title) => (Some(title), None),
                    KomaTermAction::PwdChanged(cwd) => {
                        let path = Path::new(&cwd);
                        if !path.is_absolute() || !path.is_dir() {
                            return false;
                        }
                        (None, Some(cwd))
                    }
                    _ => unreachable!(),
                };
                if let Some(id) = self
                    .with_strip(cx, |strip, _| strip.koma_id_for_widget_uid(widget_uid))
                    .flatten()
                {
                    return self.state.update_terminal_metadata(&id, label, cwd);
                }
                false
            }
            KomaTermAction::Exited => {
                let exited_id = self
                    .with_strip(cx, |strip, _| strip.koma_id_for_widget_uid(widget_uid))
                    .flatten();
                if let Some(id) = exited_id {
                    let _ = self.close_koma_by_id(cx, &id, false);
                }
                false
            }
            _ => false,
        }
    }

    fn handle_sheet_strip_action(&mut self, cx: &mut Cx, action: SheetStripAction) {
        match action {
            SheetStripAction::FocusKoma {
                koma_id,
                enter_content_input,
            } => {
                let focus_changed = self.state.focus_koma_by_id(&koma_id);
                let mode_changed =
                    enter_content_input && self.state.mode != InputMode::ContentInput;
                if mode_changed {
                    self.state.mode = InputMode::ContentInput;
                }
                if focus_changed {
                    self.sync_after_mutation(cx, false);
                } else if mode_changed {
                    self.sync_workspace_ui(cx, false);
                }
            }
            SheetStripAction::EnterOverviewTarget { sheet_idx, koma_id } => {
                let sheet_changed = self.state.switch_sheet(sheet_idx);
                let focus_changed = koma_id.is_some_and(|id| self.state.focus_koma_by_id(&id));
                if sheet_changed || focus_changed {
                    self.save_state(cx);
                }
                self.set_mode(cx, InputMode::ContentInput, true);
            }
            SheetStripAction::ExitOverview => {
                self.set_mode(cx, InputMode::ContentInput, true);
            }
            SheetStripAction::MoveKoma {
                koma_id,
                target_sheet,
                target_index,
            } => {
                if self
                    .state
                    .move_koma_to_position(&koma_id, target_sheet, target_index)
                {
                    self.sync_after_mutation(cx, true);
                }
            }
            SheetStripAction::ResizeKoma { koma_id, width } => {
                if self.state.set_koma_width(&koma_id, width).is_ok() {
                    self.sync_after_mutation(cx, false);
                }
            }
            SheetStripAction::OverviewSettled => {
                if self.state.mode == InputMode::ContentInput && !self.palette_is_open() {
                    self.pending_focus_sync = true;
                    self.try_flush_pending_focus(cx);
                }
            }
            SheetStripAction::None => {}
        }
    }

    fn handle_key_down(&mut self, cx: &mut Cx, event: &Event, ke: &KeyEvent) -> bool {
        self.suppress_text_input = false;
        if self.palette_is_open()
            && self
                .ui
                .text_input(cx, ids!(prompt_bar.overlay_input))
                .is_composing()
        {
            let _ = cx.capture_actions(|cx| {
                self.ui.handle_event(cx, event, &mut Scope::empty());
            });
            return true;
        }
        if self.overlay == Some(Overlay::Shortcuts)
            && self
                .ui
                .text_input(cx, ids!(shortcuts_card.overlay_input))
                .is_composing()
        {
            let _ = cx.capture_actions(|cx| {
                self.ui.handle_event(cx, event, &mut Scope::empty());
            });
            return true;
        }
        if self.overlay == Some(Overlay::Shortcuts)
            && !ke.modifiers.control
            && !ke.modifiers.alt
            && !ke.modifiers.logo
            && matches!(ke.key_code, KeyCode::ArrowDown | KeyCode::ArrowUp)
        {
            const SHORTCUTS_SCROLL_STEP: f64 = 48.0;
            let delta = if ke.key_code == KeyCode::ArrowDown {
                SHORTCUTS_SCROLL_STEP
            } else {
                -SHORTCUTS_SCROLL_STEP
            };
            let scroll = self.ui.view(cx, ids!(shortcuts_scroll));
            if let Some(extent) = scroll.scroll_extent() {
                let max_y = (extent.total.y - extent.visible.y).max(0.0);
                let next_y = (extent.pos.y + delta).clamp(0.0, max_y);
                scroll.set_scroll_pos(cx, dvec2(extent.pos.x, next_y));
            }
            return true;
        }
        if let Some(Overlay::Palette(palette)) = &mut self.overlay {
            if matches!(
                palette.mode,
                PromptMode::OpenKoma | PromptMode::SwitchProfile
            ) && !ke.modifiers.control
                && !ke.modifiers.alt
                && !ke.modifiers.logo
                && !palette.items.is_empty()
            {
                let len = palette.items.len();
                match ke.key_code {
                    KeyCode::ArrowDown => {
                        palette.selected = (palette.selected + 1) % len;
                        self.render_palette_candidates(cx);
                        self.ui.redraw(cx);
                        return true;
                    }
                    KeyCode::ArrowUp => {
                        palette.selected = (palette.selected + len - 1) % len;
                        self.render_palette_candidates(cx);
                        self.ui.redraw(cx);
                        return true;
                    }
                    _ => {}
                }
            }
        }
        let decision = route_key_with_bindings(
            self.state.mode,
            self.current_overlay(),
            KeyStroke::from(ke),
            &self.config.keybindings,
        );
        if sync_handled_key_down(
            &mut self.handled_keys,
            ke.key_code,
            ke.is_repeat,
            matches!(decision, RouteDecision::Forward),
        ) {
            self.suppress_text_input = !ke.modifiers.control
                && !ke.modifiers.alt
                && !ke.modifiers.logo
                && !matches!(
                    ke.key_code,
                    KeyCode::Escape | KeyCode::ReturnKey | KeyCode::Tab
                );
            self.execute_route(cx, decision);
            return true;
        }
        false
    }

    fn pump_web_runtime(&mut self, cx: &mut Cx, event: &Event) {
        let (rt_changed, events) = {
            let mut rt = self.web_runtime().borrow_mut();
            (rt.pump_event(cx, event), rt.drain_events())
        };
        for popup in events.popups {
            let label = koma_core::input::derive_url_label(&popup.url);
            let opts = InsertKomaOptions {
                focus: if popup.background {
                    KomaInsertFocus::Preserve
                } else {
                    KomaInsertFocus::Auto
                },
                ..Default::default()
            };
            let _ = self.create_koma_with_options(
                cx,
                koma_core::input::KomaInput::Web {
                    url: popup.url,
                    label,
                },
                None,
                None,
                opts,
            );
        }
        for popup in events.popup_views {
            let _ = self.create_web_koma_with_view(cx, popup);
        }
        for external_url in events.external_urls {
            if let Err(err) = platform::open_external_app_url(&external_url) {
                self.show_toast(cx, err);
            }
        }
        for (view_id, req) in events.file_dialogs {
            let Some(web_runtime) = self.web_runtime.as_ref() else {
                continue;
            };
            self.web_dialogs
                .open_file_dialog(cx, web_runtime, view_id, req);
        }
        for (view_id, req) in events.download_requests {
            self.web_dialogs.open_download_dialog(cx, view_id, req);
        }
        for upd in events.download_updates {
            let toast_id = LiveId::from_str(&format!("download-{}", upd.download_id));
            let toast = if upd.state == 0 {
                let title = if upd.percent < 0 {
                    format!("Downloading {}...", upd.file_name)
                } else {
                    format!(
                        "Downloading {} ({}%)",
                        upd.file_name,
                        upd.percent.clamp(0, 100)
                    )
                };
                Toast::new(toast_id, &title).life(ToastLife::Indefinite)
            } else {
                let msg = match upd.state {
                    1 => format!("Saved {}", upd.file_name),
                    2 => format!("Download canceled: {}", upd.file_name),
                    _ => format!("Download failed: {}", upd.file_name),
                };
                Toast::new(toast_id, &msg)
            };
            self.ui.toaster(cx, ids!(toaster)).show(cx, toast);
        }
        for (view_id, req) in events.js_dialogs {
            self.web_dialogs.enqueue_modal(
                cx,
                &self.ui,
                WebModalRequest::JsDialog { view_id, req },
            );
        }
        for (view_id, req) in events.auth_requests {
            self.web_dialogs
                .enqueue_modal(cx, &self.ui, WebModalRequest::Auth { view_id, req });
        }
        for (view_id, req) in events.permission_requests {
            if let Some(granted) = self
                .web_dialogs
                .check_site_permission(&req.origin, req.permissions)
            {
                self.web_runtime().borrow_mut().resolve_permission_request(
                    cx,
                    view_id,
                    req.request_id,
                    granted,
                );
            } else {
                self.web_dialogs.enqueue_modal(
                    cx,
                    &self.ui,
                    WebModalRequest::Permission { view_id, req },
                );
            }
        }
        for koma_id in events.closed_komas {
            let _ = self.close_koma_by_id(cx, &koma_id, false);
        }
        for (koma_id, err) in events.view_errors {
            eprintln!("Web Koma {koma_id} error: {err}");
            self.show_toast(cx, format!("Web Koma error: {err}"));
        }
        let mut url_state_changed = false;
        for (koma_id, url) in events.url_changes {
            let label = koma_core::input::derive_url_label(&url);
            if self.state.update_koma_url(&koma_id, url, Some(label)) {
                url_state_changed = true;
            }
        }
        if url_state_changed {
            self.save_state(cx);
            self.sync_strip(cx, false);
            self.update_status(cx);
        }
        let mut newest = None;
        for notification in events.web_notifications {
            if self.state.koma_by_id(&notification.koma_id).is_some() {
                newest = Some(self.state.push_notification(
                    notification.koma_id,
                    notification.title,
                    notification.body,
                ));
            }
        }
        if let Some(newest) = newest {
            self.render_notifications_overlay(cx);
            self.update_status(cx);
            self.ui.redraw(cx);
            if self.window_focused
                && self
                    .last_web_toast
                    .is_none_or(|previous| previous.elapsed() >= std::time::Duration::from_secs(4))
            {
                self.last_web_toast = Some(std::time::Instant::now());
                self.show_notification_toast(cx, &newest);
            }
        }
        for ev in events.koma_api {
            match ev {
                KomaApiEvent::FocusKoma { target_koma_id, .. } => {
                    if self.state.focus_koma_by_id(&target_koma_id) {
                        self.state.mode = InputMode::ContentInput;
                        self.sync_after_mutation(cx, true);
                    }
                }
                KomaApiEvent::ShowToast { message, .. } => {
                    self.show_toast(cx, message);
                }
            }
        }
        for ev in events.web_nav {
            match ev.action.as_str() {
                "openKoma" | "commandOpenKoma" => {
                    if let Some(url) = ev.url {
                        let label = koma_core::input::derive_url_label(&url);
                        let opts = InsertKomaOptions {
                            focus: if ev.focused == Some(true) {
                                KomaInsertFocus::Focus
                            } else {
                                KomaInsertFocus::Preserve
                            },
                            ..Default::default()
                        };
                        let _ = self.create_koma_with_options(
                            cx,
                            koma_core::input::KomaInput::Web { url, label },
                            None,
                            Some(&ev.koma_id),
                            opts,
                        );
                    }
                }
                "keepInDrawer" => {
                    if let Some(url) = ev.url {
                        let label = koma_core::input::derive_url_label(&url);
                        self.state
                            .keep_koma_in_drawer(label, koma_core::model::KomaContent::web(url));
                        self.sync_after_mutation(cx, false);
                    }
                }
                "removeKoma" => {
                    let _ = self.close_koma_by_id(cx, &ev.koma_id, false);
                }
                "restoreKoma" => self.execute_route(cx, RouteDecision::ReopenClosedKoma),
                "duplicateKoma" => self.execute_route(cx, RouteDecision::DuplicateFocusedKoma),
                "focusFirstKoma" => {
                    if let Some(id) = self
                        .state
                        .current_sheet()
                        .komas()
                        .first()
                        .map(|k| k.id.clone())
                    {
                        if self.state.focus_koma_by_id(&id) {
                            self.sync_after_mutation(cx, true);
                        }
                    }
                }
                "focusLastKoma" => {
                    if let Some(id) = self
                        .state
                        .current_sheet()
                        .komas()
                        .last()
                        .map(|k| k.id.clone())
                    {
                        if self.state.focus_koma_by_id(&id) {
                            self.sync_after_mutation(cx, true);
                        }
                    }
                }
                "focusNextKoma" => self.execute_route(cx, RouteDecision::FocusRelativeKoma(1)),
                "focusPreviousKoma" => self.execute_route(cx, RouteDecision::FocusRelativeKoma(-1)),
                "showOverview" => self.execute_route(cx, RouteDecision::ToggleOverview),
                "openPalette" => self.execute_route(cx, RouteDecision::OpenKomaPrompt),
                "openURL" => {
                    self.open_prompt_with_text(
                        cx,
                        PromptMode::EditKomaUrl(ev.koma_id),
                        Some(String::new()),
                    );
                }
                "editCurrentPage" => self.execute_route(cx, RouteDecision::EditFocusedUrl),
                "openCurrentPageInNewKoma" => {
                    let url = self.latest_web_url(&ev.koma_id).unwrap_or_default();
                    self.open_prompt_with_text(cx, PromptMode::OpenKoma, Some(url));
                }
                "pasteURL" | "pasteURLInNewKoma" => {
                    let home_dir = std::env::var("HOME").ok();
                    let resolved = platform::read_clipboard_text().and_then(|text| {
                        koma_core::input::resolve_web_url_with_engine(
                            &text,
                            home_dir.as_deref(),
                            self.config.search_engine,
                        )
                    });
                    match resolved {
                        Ok((url, label)) if ev.action == "pasteURL" => {
                            self.state
                                .update_koma_url(&ev.koma_id, url.clone(), Some(label));
                            self.web_runtime()
                                .borrow_mut()
                                .navigate(cx, &ev.koma_id, &url);
                            self.sync_after_mutation(cx, false);
                        }
                        Ok((url, label)) => {
                            let _ =
                                self.create_web_koma_after(cx, url, Some(label), Some(&ev.koma_id));
                        }
                        Err(err) => self.show_toast(cx, err),
                    }
                }
                "copyURL" => {
                    if let Some(url) = ev.url {
                        cx.copy_to_clipboard(&url);
                        self.show_toast(cx, "URL copied");
                    }
                }
                "copyMarkdownLink" => {
                    if let Some(url) = ev.url {
                        let md = crate::app::feature::web::format_markdown_link(
                            ev.title.as_deref(),
                            &url,
                        );
                        cx.copy_to_clipboard(&md);
                        self.show_toast(cx, "Markdown link copied");
                    }
                }
                "copyKomaID" => {
                    cx.copy_to_clipboard(ev.koma_id.as_str());
                    self.show_toast(cx, "Koma ID copied");
                }
                "copySheetID" => {
                    let id = self
                        .state
                        .sheets()
                        .iter()
                        .find(|s| s.komas().iter().any(|k| k.id == ev.koma_id))
                        .unwrap_or_else(|| self.state.current_sheet())
                        .id
                        .clone();
                    cx.copy_to_clipboard(id.as_str());
                    self.show_toast(cx, "Sheet ID copied");
                }
                _ => {}
            }
        }
        if rt_changed {
            self.ui.widget(cx, ids!(sheet_strip)).redraw(cx);
        }
    }
}

impl App {
    fn run_koma_menu_command(&mut self, cx: &mut Cx, koma_id: &KomaId, command: KomaMenuCommand) {
        match command {
            KomaMenuCommand::Close => {
                let _ = self.close_koma_by_id(cx, koma_id, false);
            }
            KomaMenuCommand::Duplicate => {
                if self.state.focus_koma_by_id(koma_id) {
                    self.sync_strip(cx, false);
                }
                self.execute_route(cx, RouteDecision::DuplicateFocusedKoma);
            }
            KomaMenuCommand::CopyUrl => {
                let url = self
                    .state
                    .sheets()
                    .iter()
                    .flat_map(|s| s.komas())
                    .find(|k| k.id == *koma_id)
                    .and_then(|k| latest_web_url_with(&self.web_runtime().borrow(), k));
                if let Some(url) = url {
                    cx.copy_to_clipboard(&url);
                    self.show_toast(cx, "URL copied");
                }
            }
        }
    }
}

impl MatchEvent for App {
    fn handle_startup(&mut self, cx: &mut Cx) {
        self.init_runtime(cx);
    }

    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions) {
        for id in toast_actions(actions).filter_map(|a| match a {
            ToastAction::ActionPressed(id) => Some(*id),
            _ => None,
        }) {
            self.focus_toast_target(cx, id);
        }

        self.handle_dialog_actions(cx, actions);
        self.handle_prompt_actions(cx, actions);

        if self
            .ui
            .button(
                cx,
                ids!(
                    main_window
                        .caption_bar
                        .caption_label
                        .overview_actions
                        .overview_button
                ),
            )
            .clicked(actions)
        {
            self.execute_route(cx, RouteDecision::ToggleOverview);
        }

        if let Some(row) = self
            .ui
            .overlay_list(cx, ids!(drawer_card.overlay_list))
            .clicked(actions)
        {
            if let Some(id) = self
                .state
                .drawer()
                .items()
                .get(row)
                .map(|item| item.id.clone())
            {
                if let Err(err) = self.place_drawer_item(cx, Some(&id)) {
                    self.show_toast(cx, err);
                }
            }
        }

        if let Some(row) = self
            .ui
            .overlay_list(cx, ids!(notifications_card.overlay_list))
            .clicked(actions)
        {
            if let Some(id) = self
                .state
                .notifications()
                .entries()
                .get(row)
                .map(|n| n.id.clone())
            {
                self.focus_notification_source(cx, Some(&id));
            }
        }

        if let Some(row) = self
            .ui
            .overlay_list(cx, ids!(status_card.overlay_list))
            .clicked(actions)
        {
            self.focus_status_source(cx, Some(row));
        }

        if let Some(sheet_live_id) = self.ui.line_menu(cx, ids!(sheet_line_menu)).jumped(actions) {
            self.clear_sheet_menu();
            let switched = self
                .state
                .sheets()
                .iter()
                .position(|sheet| LiveId::from_str(sheet.id.as_str()) == sheet_live_id)
                .is_some_and(|idx| self.state.switch_sheet(idx));
            if switched {
                self.sync_after_mutation(cx, true);
            } else {
                self.apply_focus(cx);
                self.update_status(cx);
            }
        }

        let mut terminal_metadata_changed = false;
        for action in actions {
            if let Some(ready) = action.downcast_ref::<screenshot::ScreenshotReadyForSave>() {
                self.pending_screenshot_save = Some(ready.png.clone());
                cx.open_save_file_dialog(
                    FileDialog::new()
                        .set_id(live_id!(koma_screenshot_save))
                        .set_filename(ready.filename.clone())
                        .add_filter("PNG Image".into(), vec!["png".into()]),
                );
                continue;
            }
            if let Some(toast) = action.downcast_ref::<ToastMessage>() {
                self.show_toast(cx, toast.0.clone());
                continue;
            }
            if let Some(file_action) = action.downcast_ref::<FileDialogAction>() {
                if self.handle_screenshot_file_dialog(cx, file_action) {
                    continue;
                }
                let Some(web_runtime) = self.web_runtime.as_ref() else {
                    continue;
                };
                self.web_dialogs
                    .handle_file_dialog_action(cx, web_runtime, file_action);
                continue;
            }
            let Some(widget_action) = action.as_widget_action() else {
                continue;
            };
            terminal_metadata_changed |= self.handle_terminal_action(
                cx,
                widget_action.widget_uid,
                widget_action.cast::<KomaTermAction>(),
            );
            self.handle_sheet_strip_action(cx, widget_action.cast::<SheetStripAction>());
            match widget_action.cast::<WebKomaAction>() {
                WebKomaAction::Focused(koma_id) => {
                    let mut changed = self.state.focus_koma_by_id(&koma_id);
                    if self.state.mode != InputMode::ContentInput {
                        self.state.mode = InputMode::ContentInput;
                        changed = true;
                    }
                    if changed {
                        self.sync_strip(cx, false);
                        self.update_status(cx);
                    }
                }
                WebKomaAction::Command(koma_id, command) => {
                    self.run_koma_menu_command(cx, &koma_id, command);
                }
                WebKomaAction::None => {}
            }
        }
        if terminal_metadata_changed {
            self.save_state(cx);
            self.sync_strip(cx, false);
            self.render_drawer_overlay(cx);
            self.update_status(cx);
        }
    }
}

impl AppMain for App {
    fn script_mod(vm: &mut ScriptVm) -> ScriptValue {
        crate::makepad_widgets::script_mod(vm);
        koma_terminal::init_png_decoder();
        koma_terminal::script_mod(vm);
        web_koma::script_mod(vm);
        sheet_strip::script_mod(vm);
        overlay_list::script_mod(vm);
        super::layout::script_mod(vm)
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        #[cfg(feature = "bench")]
        if crate::bench::handle(event) {
            return;
        }
        if let Event::Shutdown = event {
            self.shutdown_runtime(cx, event);
            return;
        }
        self.match_event(cx, event);
        self.init_runtime(cx);

        self.drain_ipc(cx);

        #[cfg(target_os = "macos")]
        if let Event::AppOpen(open) = event {
            self.open_external_urls(cx, open);
        }

        match event {
            Event::WindowGotFocus(id) => {
                if self.ui.window(cx, ids!(main_window)).window_id() == Some(*id) {
                    self.window_focused = true;
                }
            }
            Event::WindowLostFocus(id) => {
                self.handled_keys.clear();
                if self.ui.window(cx, ids!(main_window)).window_id() == Some(*id) {
                    self.window_focused = false;
                    self.close_sheet_menu(cx);
                }
            }
            Event::KeyUp(key) => {
                self.suppress_text_input = false;
                if let Some(index) = self
                    .handled_keys
                    .iter()
                    .position(|code| *code == key.key_code)
                {
                    self.handled_keys.swap_remove(index);
                    return;
                }
            }
            _ => {}
        }

        let dialog_open = self.ui.dialog(cx, ids!(close_sheet_dialog)).is_open()
            || self.ui.dialog(cx, ids!(web_modal_dialog)).is_open();
        if matches!(event, Event::Pinch(_))
            && (dialog_open || self.current_overlay() != OverlayKind::None)
        {
            self.with_strip_mut(cx, |strip, cx| strip.end_content_pinch(cx));
            return;
        }

        if !dialog_open {
            if let Event::KeyDown(ke) = event {
                if self.handle_key_down(cx, event, ke) {
                    return;
                }
            }

            if let Event::TextInput(_) = event {
                if self.suppress_text_input {
                    self.suppress_text_input = false;
                    return;
                }
                let overlay = self.current_overlay();
                if !matches!(overlay, OverlayKind::Prompt | OverlayKind::Shortcuts)
                    && (overlay != OverlayKind::None || self.state.mode != InputMode::ContentInput)
                {
                    return;
                }
            }

            let overlay = self.current_overlay();
            if !matches!(overlay, OverlayKind::Prompt | OverlayKind::Shortcuts)
                && (overlay != OverlayKind::None || self.state.mode != InputMode::ContentInput)
                && matches!(event, Event::KeyUp(_))
            {
                return;
            }
        }

        self.pump_web_runtime(cx, event);

        #[cfg(feature = "bench")]
        let terminal_draw_bench = matches!(event, Event::Draw(_))
            .then(|| crate::bench::measure(crate::bench::Metric::TerminalDraw))
            .flatten();
        #[cfg(feature = "bench")]
        if terminal_draw_bench.is_some() {
            koma_terminal::bench::begin_draw();
        }

        // Let Makepad dispatch widget actions so Window can handle its caption buttons.
        self.ui.handle_event(cx, event, &mut Scope::empty());

        #[cfg(feature = "bench")]
        if let Some(started) = terminal_draw_bench {
            let drawn_terminals = koma_terminal::bench::finish_draw();
            if drawn_terminals > 0 {
                crate::bench::record(started.elapsed(), drawn_terminals);
            }
        }

        if matches!(self.overlay, Some(Overlay::SheetMenu { .. })) {
            let menu_area = self.ui.line_menu(cx, ids!(sheet_line_menu)).area();
            match event {
                Event::MouseDown(me) if me.handled.get() == menu_area => {
                    self.close_sheet_menu(cx);
                }
                Event::KeyFocus(kf) if kf.prev == menu_area && kf.focus != menu_area => {
                    self.clear_sheet_menu();
                    self.update_status(cx);
                }
                _ => {}
            }
        }

        if self.pending_focus_sync {
            self.try_flush_pending_focus(cx);
        }

        self.sync_focus_from_ui(cx);
        self.sync_caption_bar_overview(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handled_key_suppresses_repeats_but_not_fresh_press_after_missed_key_up() {
        let mut handled = Vec::new();
        assert!(sync_handled_key_down(
            &mut handled,
            KeyCode::KeyL,
            false,
            false
        ));
        assert!(sync_handled_key_down(
            &mut handled,
            KeyCode::KeyL,
            true,
            true
        ));
        assert!(!sync_handled_key_down(
            &mut handled,
            KeyCode::KeyL,
            false,
            true
        ));
        assert!(handled.is_empty());
    }
}
