use koma_app::data::sheet_presets::available_sheet_presets;
use koma_core::input::KomaInput;
use koma_core::model::{
    InputMode, InsertKomaOptions, Koma, KomaContent, KomaId, SheetId, SheetState,
};
use koma_ipc::protocol::{
    IpcPayload, KomaCommand, KomaFocusedData, KomaPlacement, PresetSummary, SheetCloseArgs,
    SheetCommand, SheetListEntry, SheetSummary,
};
use makepad_widgets::*;

use crate::app::{home_dir_string, App, Overlay};

pub(super) fn derive_cwd_label(cwd: Option<&str>) -> String {
    let Some(path) = cwd.filter(|s| !s.trim().is_empty()) else {
        return "Shell".into();
    };
    let tail = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("/");
    format!("Shell ({tail})")
}

impl App {
    pub(in crate::app) fn create_koma(
        &mut self,
        cx: &mut Cx,
        input: KomaInput,
        recent: Option<&str>,
    ) -> Koma {
        self.create_koma_after(cx, input, recent, None)
    }

    pub(in crate::app) fn create_koma_after(
        &mut self,
        cx: &mut Cx,
        input: KomaInput,
        recent: Option<&str>,
        caller: Option<&KomaId>,
    ) -> Koma {
        #[expect(
            clippy::expect_used,
            reason = "default InsertKomaOptions is always valid"
        )]
        self.create_koma_with_options(cx, input, recent, caller, InsertKomaOptions::default())
            .expect("default InsertKomaOptions is always valid")
    }

    pub(in crate::app) fn create_koma_with_options(
        &mut self,
        cx: &mut Cx,
        input: KomaInput,
        recent: Option<&str>,
        caller: Option<&KomaId>,
        opts: InsertKomaOptions,
    ) -> Result<Koma, String> {
        let (label, spec) = match input {
            KomaInput::Terminal { cwd, command } => {
                let label = if cwd.is_some() {
                    derive_cwd_label(cwd.as_deref())
                } else if let Some(cmd) = &command {
                    cmd.split_whitespace()
                        .last()
                        .map(str::to_string)
                        .unwrap_or_else(|| "Shell".into())
                } else {
                    derive_cwd_label(None)
                };
                (label, KomaContent::terminal(cwd, command))
            }
            KomaInput::Web { url, label } => (label, KomaContent::web(url)),
        };
        let (koma, focused_active) = self
            .state
            .insert_koma_with_options(label, spec, caller, opts)?;
        if focused_active {
            self.state.mode = InputMode::ContentInput;
        }
        if let Some(input) = recent {
            self.state.record_recent(input, koma.label.as_str());
        }
        self.sync_after_mutation(cx, focused_active);
        if !focused_active {
            self.show_created_koma_toast(cx, &koma);
        }
        Ok(koma)
    }

    pub(in crate::app) fn sync_caption_bar_overview(&mut self, cx: &mut Cx) {
        let Some(t) = self.with_strip(cx, |strip, _| strip.overview_t()) else {
            return;
        };
        if (t - self.last_caption_overview_t).abs() <= 1e-4 {
            return;
        }
        self.last_caption_overview_t = t;
        let t = t.clamp(0.0, 1.0) as f32;
        let mut caption = self.ui.view(cx, ids!(main_window.caption_bar));
        script_apply_eval!(cx, caption, {
            draw_bg +: {overview_t: #(t)}
        });
        caption.redraw(cx);
    }

    pub(in crate::app) fn toggle_sheet_menu(&mut self, cx: &mut Cx) {
        if matches!(self.overlay, Some(Overlay::SheetMenu { .. })) {
            self.close_sheet_menu(cx);
            return;
        }
        if self.overlay.is_some() || self.state.mode == InputMode::Overview {
            return;
        }
        let menu_area = self.ui.line_menu(cx, ids!(sheet_line_menu)).area();
        if menu_area.is_empty() {
            return;
        }
        self.overlay = Some(Overlay::SheetMenu {
            cursor: self.state.active_sheet_index(),
        });
        self.with_strip_mut(cx, |strip, cx| strip.blur_all(cx));
        cx.set_key_focus(menu_area);
        self.update_status(cx);
    }

    pub(in crate::app) fn clear_sheet_menu(&mut self) -> bool {
        self.overlay
            .take_if(|overlay| matches!(overlay, Overlay::SheetMenu { .. }))
            .is_some()
    }

    pub(in crate::app) fn close_sheet_menu(&mut self, cx: &mut Cx) {
        if !self.clear_sheet_menu() {
            return;
        }
        self.apply_focus(cx);
        self.update_status(cx);
    }

    pub(in crate::app) fn send_sheet_menu_key(&self, cx: &mut Cx, key_code: KeyCode) {
        let event = Event::KeyDown(KeyEvent {
            key_code,
            is_repeat: false,
            modifiers: KeyModifiers::default(),
            time: 0.0,
        });
        self.ui
            .line_menu(cx, ids!(sheet_line_menu))
            .handle_event(cx, &event, &mut Scope::empty());
    }

    pub(in crate::app) fn sync_sheet_line_menu(&self, cx: &mut Cx) {
        let visible = self.state.mode != InputMode::Overview;
        self.ui
            .view(cx, ids!(sheet_line_menu_overlay))
            .set_visible(cx, visible);
        let menu = self.ui.line_menu(cx, ids!(sheet_line_menu));
        let sections: Vec<LineSection> = self
            .state
            .sheets()
            .iter()
            .map(|sheet| {
                LineSection::new("", &sheet.label, 1).with_id(LiveId::from_str(sheet.id.as_str()))
            })
            .collect();
        if menu.sections() != sections {
            menu.set_sections(cx, sections);
        }
        let current_id = LiveId::from_str(self.state.current_sheet().id.as_str());
        if menu.current() != Some(current_id) {
            menu.set_current(cx, current_id);
        }
    }

    pub(in crate::app) fn switch_sheet(&mut self, cx: &mut Cx, idx: usize) {
        if !self.state.switch_sheet(idx) {
            return;
        }
        self.sync_after_mutation(cx, true);
    }

    pub(in crate::app) fn switch_sheet_relative(&mut self, cx: &mut Cx, delta: isize, wrap: bool) {
        if !self.state.switch_sheet_relative(delta, wrap) {
            return;
        }
        self.sync_after_mutation(cx, true);
    }

    pub(in crate::app) fn add_sheet(&mut self, cx: &mut Cx) {
        self.state.add_sheet(false);
        self.sync_after_mutation(cx, true);
    }

    pub(in crate::app) fn request_close_current_sheet(
        &mut self,
        cx: &mut Cx,
    ) -> Result<(), String> {
        if self.state.sheets().len() <= 1 {
            return Err("Cannot close the last sheet".into());
        }
        let sheet = self.state.current_sheet();
        if sheet.komas().is_empty() {
            return self.close_current_sheet(cx);
        }
        let count = sheet.komas().len();
        let noun = if count == 1 { "koma" } else { "komas" };
        let title = format!("Close \"{}\"?", sheet.label);
        let body = format!("This sheet has {count} open {noun}. Closing it will terminate them.");
        self.ui
            .label(cx, ids!(close_sheet_dialog_body))
            .set_text(cx, &body);
        self.ui
            .dialog(cx, ids!(close_sheet_dialog))
            .ask(cx, &title, "Close Sheet", "Cancel");
        Ok(())
    }

    pub(in crate::app) fn close_current_sheet(&mut self, cx: &mut Cx) -> Result<(), String> {
        let removed = self.state.remove_current_sheet()?;
        self.with_strip_mut(cx, |strip, cx| {
            for koma in removed.komas() {
                strip.remove_koma(cx, &koma.id);
            }
        });
        {
            let mut rt = self.web_runtime().borrow_mut();
            for koma in removed.komas() {
                rt.close_koma(cx, &koma.id);
            }
        }
        self.sync_after_mutation(cx, true);
        Ok(())
    }

    pub(super) fn close_sheet_by_id(
        &mut self,
        cx: &mut Cx,
        sheet_id: &SheetId,
        force: bool,
    ) -> Result<SheetState, String> {
        let (removed, was_active) = self.state.remove_sheet_by_id(sheet_id, force)?;
        self.with_strip_mut(cx, |strip, cx| {
            for koma in removed.komas() {
                strip.remove_koma(cx, &koma.id);
            }
        });
        {
            let mut rt = self.web_runtime().borrow_mut();
            for koma in removed.komas() {
                rt.close_koma(cx, &koma.id);
            }
        }
        self.sync_after_mutation(cx, was_active);
        Ok(removed)
    }

    pub(in crate::app) fn apply_sheet_preset_by_name(
        &mut self,
        cx: &mut Cx,
        name: &str,
    ) -> Result<usize, String> {
        let (name, komas) =
            available_sheet_presets(&self.state.personal_presets, &self.config.sheet_presets)
                .find(|p| p.name.eq_ignore_ascii_case(name))
                .map(|p| (p.name.to_owned(), p.komas.to_vec()))
                .ok_or_else(|| format!("Unknown sheet preset: {name}"))?;
        let home_dir = home_dir_string();
        let (idx, _) = self
            .state
            .apply_sheet_preset(&name, &komas, home_dir.as_deref(), true)?;
        self.state.mode = InputMode::ContentInput;
        self.sync_after_mutation(cx, true);
        Ok(idx)
    }

    pub(in crate::app) fn finish_remove_koma(&mut self, cx: &mut Cx, removed: &Koma) {
        self.with_strip_mut(cx, |strip, cx| {
            strip.close_koma(cx, &removed.id);
        });
        self.web_runtime().borrow_mut().close_koma(cx, &removed.id);
        self.sync_after_mutation(cx, true);
    }

    pub(in crate::app) fn close_focused_koma(&mut self, cx: &mut Cx, prefer_left: bool) {
        let Some(id) = self.state.focused_koma().map(|koma| koma.id.clone()) else {
            self.show_toast(cx, "No koma to close");
            return;
        };
        let _ = self.close_koma_by_id(cx, &id, prefer_left);
    }

    pub(in crate::app) fn close_koma_by_id(
        &mut self,
        cx: &mut Cx,
        id: &KomaId,
        prefer_left: bool,
    ) -> Result<(), String> {
        let removed = self
            .state
            .close_koma(id, prefer_left)
            .ok_or_else(|| format!("Koma not found: {id}"))?;
        self.finish_remove_koma(cx, &removed);
        Ok(())
    }

    pub(in crate::app) fn reopen_closed_koma(&mut self, cx: &mut Cx) {
        let Some(koma) = self
            .state
            .reopen_closed_koma(&self.config.terminal.session_prefixes)
        else {
            self.show_toast(cx, "No closed Koma to reopen");
            return;
        };
        if koma.koma_api_enabled() {
            self.enable_koma_api(cx, &koma.id);
        }
        if let Some(override_val) = koma.vimium_override() {
            if let Some(rt) = &self.web_runtime {
                rt.borrow_mut()
                    .set_vimium_override(cx, &koma.id, Some(override_val));
            }
        }
        self.sync_after_mutation(cx, true);
        self.show_toast(cx, format!("Reopened {}", koma.label));
    }

    pub(in crate::app) fn toggle_overview(&mut self, cx: &mut Cx) {
        let next = if self.state.mode == InputMode::Overview {
            InputMode::ContentInput
        } else {
            InputMode::Overview
        };
        self.set_mode(cx, next, true);
    }

    pub(in crate::app) fn dispatch_koma(
        &mut self,
        cx: &mut Cx,
        cmd: KomaCommand,
        caller: Option<&KomaId>,
    ) -> Result<IpcPayload, String> {
        match cmd {
            KomaCommand::List(args) => {
                let sheet = match args.sheet_id.as_deref().map(SheetId::from) {
                    Some(id) => self.state.sheets().iter().find(|sheet| sheet.id == id),
                    None => Some(
                        caller
                            .and_then(|id| self.state.sheet_containing_koma(id))
                            .unwrap_or_else(|| self.state.current_sheet()),
                    ),
                }
                .ok_or_else(|| format!("Sheet not found: {}", args.sheet_id.unwrap_or_default()))?;
                let komas = sheet
                    .komas()
                    .iter()
                    .map(|koma| self.summarize_koma(sheet, koma))
                    .collect();
                Ok(IpcPayload::KomaList {
                    sheet_id: sheet.id.to_string(),
                    komas,
                })
            }
            KomaCommand::Focused => {
                let sheet = self.state.current_sheet();
                let koma = sheet
                    .focused_koma()
                    .map(|koma| self.summarize_koma(sheet, koma));
                Ok(IpcPayload::KomaFocused(KomaFocusedData {
                    sheet_id: sheet.id.to_string(),
                    koma,
                }))
            }
            KomaCommand::Exists { koma_id } => {
                let koma_id = KomaId::from(koma_id);
                let exists = self.state.koma_by_id(&koma_id).is_some();
                Ok(IpcPayload::KomaExists {
                    koma_id: koma_id.into_string(),
                    exists,
                })
            }
            KomaCommand::Focus { koma_id } => {
                let koma_id = KomaId::from(koma_id);
                if self.state.koma_by_id(&koma_id).is_none() {
                    return Err(format!("Koma not found: {koma_id}"));
                }
                let focus_changed = self.state.focus_koma_by_id(&koma_id);
                self.clear_active_overlay(cx);
                if focus_changed {
                    self.save_state(cx);
                }
                self.set_mode(cx, koma_core::model::InputMode::ContentInput, true);
                Ok(IpcPayload::KomaId {
                    koma_id: koma_id.into_string(),
                })
            }
            KomaCommand::Move { koma_id, placement } => {
                let koma_id = KomaId::from(koma_id);
                self.move_koma_from_ipc(cx, &koma_id, &placement)?;
                Ok(IpcPayload::KomaId {
                    koma_id: koma_id.into_string(),
                })
            }
            KomaCommand::Resize { koma_id, width } => {
                let koma_id = KomaId::from(koma_id);
                let width = self.state.set_koma_width(&koma_id, width)?;
                self.sync_after_mutation(cx, false);
                Ok(IpcPayload::KomaResized {
                    koma_id: koma_id.into_string(),
                    width,
                })
            }
            KomaCommand::ResizeAll(args) => {
                let sheet_id = match args.sheet_id.map(SheetId::from) {
                    Some(id) => id,
                    None => caller
                        .and_then(|id| self.state.sheet_containing_koma(id))
                        .unwrap_or_else(|| self.state.current_sheet())
                        .id
                        .clone(),
                };
                let (width, count) = self.state.set_sheet_komas_width(&sheet_id, args.width)?;
                if count > 0 {
                    self.sync_after_mutation(cx, false);
                }
                Ok(IpcPayload::KomaResizedAll {
                    sheet_id: sheet_id.into_string(),
                    width,
                    count,
                })
            }
            KomaCommand::Close { koma_id } => {
                let koma_id = KomaId::from(koma_id);
                self.close_koma_by_id(cx, &koma_id, false)?;
                Ok(IpcPayload::KomaId {
                    koma_id: koma_id.into_string(),
                })
            }
        }
    }

    pub(in crate::app) fn dispatch_sheet(
        &mut self,
        cx: &mut Cx,
        cmd: SheetCommand,
    ) -> Result<IpcPayload, String> {
        match cmd {
            SheetCommand::Close(SheetCloseArgs { sheet_id, force }) => {
                if let Some(id) = sheet_id {
                    self.close_sheet_by_id(cx, &SheetId::from(id), force)?;
                } else {
                    self.close_current_sheet(cx)?;
                }
                Ok(IpcPayload::Ack)
            }
            SheetCommand::List => {
                let sheets = self
                    .state
                    .sheets()
                    .iter()
                    .enumerate()
                    .map(|(index, sheet)| SheetListEntry {
                        id: sheet.id.to_string(),
                        label: sheet.label.clone(),
                        is_active: index == self.state.active_sheet_index(),
                        koma_count: sheet.komas().len(),
                    })
                    .collect();
                Ok(IpcPayload::SheetList { sheets })
            }
            SheetCommand::New { label, focus } => {
                let sheet = self.state.add_named_sheet(&label, focus)?;
                let sheet_id = sheet.id.to_string();
                self.sync_after_mutation(cx, focus);
                Ok(IpcPayload::SheetId { sheet_id })
            }
            SheetCommand::Focus { sheet_index } => {
                let idx = sheet_index
                    .checked_sub(1)
                    .filter(|&i| i < self.state.sheets().len())
                    .ok_or_else(|| {
                        format!(
                            "Sheet index out of range (expected 1..={})",
                            self.state.sheets().len()
                        )
                    })?;
                self.switch_sheet(cx, idx);
                Ok(IpcPayload::Ack)
            }
            SheetCommand::PresetList => {
                let presets = available_sheet_presets(
                    &self.state.personal_presets,
                    &self.config.sheet_presets,
                )
                .map(|p| PresetSummary {
                    name: p.name.to_owned(),
                    komas: p.komas.to_vec(),
                    personal: p.personal,
                })
                .collect();
                Ok(IpcPayload::PresetList { presets })
            }
            SheetCommand::PresetSave { name } => {
                let preset = self.state.save_current_sheet_as_preset(&name)?;
                self.save_state(cx);
                self.show_toast(cx, format!("Saved preset: {}", preset.name));
                Ok(IpcPayload::PresetSaved { name: preset.name })
            }
            SheetCommand::PresetApply { name } => {
                let idx = self.apply_sheet_preset_by_name(cx, &name)?;
                Ok(IpcPayload::PresetApplied {
                    sheet_index: idx + 1,
                })
            }
            SheetCommand::Overview => {
                let sheets = self
                    .state
                    .sheets()
                    .iter()
                    .enumerate()
                    .map(|(i, sheet)| SheetSummary {
                        id: sheet.id.to_string(),
                        label: sheet.label.clone(),
                        is_active: i == self.state.active_sheet_index(),
                        komas: sheet
                            .komas()
                            .iter()
                            .map(|koma| self.summarize_koma(sheet, koma))
                            .collect(),
                    })
                    .collect();
                Ok(IpcPayload::Overview { sheets })
            }
            SheetCommand::OverviewToggle => {
                self.toggle_overview(cx);
                Ok(IpcPayload::Ack)
            }
        }
    }

    fn move_koma_from_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        placement: &KomaPlacement,
    ) -> Result<(), String> {
        if self.state.koma_by_id(koma_id).is_none() {
            return Err(format!("Koma not found: {koma_id}"));
        }
        let (sheet_index, koma_index) = self.resolve_placement(placement)?;
        if self
            .state
            .move_koma_without_focusing(koma_id, sheet_index, koma_index)
        {
            self.sync_after_mutation(cx, false);
        }
        Ok(())
    }
}
