//! Top-level Makepad application integrating Sheets, KeyboardRouter, SheetStrip, and IPC.

use std::cell::RefCell;
use std::rc::Rc;

use feature::palette::PaletteItem;
use koma_app::data::config::Config;
use koma_app::data::persistence;
use koma_app::input::OverlayKind;
use koma_core::model::{InputMode, KomaId, SheetId, WorkspaceState};
use makepad_widgets::*;

use crate::app::feature::web::views::WebViewRuntime;
use crate::runtime::ipc_server::IpcServer;
use lifecycle::WorkspaceRuntime;
use ui::sheet_strip::SheetStrip;

mod events;
#[cfg(target_os = "macos")]
mod external_urls;
mod feature;
mod ipc_dispatch;
mod layout;
mod lifecycle;
mod overlays;
mod routing;
mod ui;

use feature::web::dialogs::WebDialogManager;

#[derive(Clone, Debug, PartialEq, Eq)]
enum PromptMode {
    OpenKoma,
    NewSheet,
    SaveSheetPreset,
    EditKomaUrl(KomaId),
    RenameKoma(KomaId),
    RenameSheet(SheetId),
    NewProfile,
    SwitchProfile,
}

#[derive(PartialEq)]
struct PaletteOverlay {
    mode: PromptMode,
    items: Vec<PaletteItem>,
    selected: usize,
}

impl PaletteOverlay {
    fn new(mode: PromptMode) -> Self {
        Self {
            mode,
            items: Vec::new(),
            selected: 0,
        }
    }
}

#[derive(PartialEq)]
enum Overlay {
    Palette(PaletteOverlay),
    Drawer,
    Notifications,
    Status,
    Shortcuts,
    Width,
    SheetMenu { cursor: usize },
}

#[derive(Script, ScriptHook)]
pub struct App {
    #[live]
    ui: WidgetRef,
    #[rust(WorkspaceState::default())]
    state: WorkspaceState,
    #[rust]
    web_runtime: Option<Rc<RefCell<WebViewRuntime>>>,
    #[rust]
    ipc: Option<IpcServer>,
    #[rust]
    overlay: Option<Overlay>,
    #[rust]
    suppress_text_input: bool,
    #[rust]
    handled_keys: Vec<KeyCode>,
    #[rust]
    pending_focus_sync: bool,
    #[rust]
    sock_path: String,
    #[rust]
    path_env: String,
    #[rust]
    config: Config,
    #[rust]
    workspace_runtime: Option<WorkspaceRuntime>,
    #[rust]
    last_caption_overview_t: f64,
    #[rust]
    window_focused: bool,
    #[rust]
    last_web_toast: Option<std::time::Instant>,
    #[rust]
    web_dialogs: WebDialogManager,
    #[rust]
    pending_screenshot_save: Option<Vec<u8>>,
}

pub(super) fn home_dir_string() -> Option<String> {
    koma_ipc::workspaces::home_dir().map(|p| p.to_string_lossy().into_owned())
}

impl App {
    pub(super) fn with_strip<R>(
        &self,
        cx: &mut Cx,
        f: impl FnOnce(&SheetStrip, &mut Cx) -> R,
    ) -> Option<R> {
        self.ui
            .widget(cx, ids!(sheet_strip))
            .borrow::<SheetStrip>()
            .map(|strip| f(&strip, cx))
    }

    pub(super) fn with_strip_mut<R>(
        &self,
        cx: &mut Cx,
        f: impl FnOnce(&mut SheetStrip, &mut Cx) -> R,
    ) -> Option<R> {
        self.ui
            .widget(cx, ids!(sheet_strip))
            .borrow_mut::<SheetStrip>()
            .map(|mut strip| f(&mut strip, cx))
    }

    fn is_private_workspace(&self) -> bool {
        matches!(
            self.workspace_runtime,
            Some(WorkspaceRuntime::Private { .. })
        )
    }

    pub(super) fn save_state(&mut self, cx: &mut Cx) {
        let Some(dir) = self
            .workspace_runtime
            .as_ref()
            .and_then(WorkspaceRuntime::state_dir)
        else {
            return;
        };
        #[cfg(feature = "bench")]
        let started = crate::bench::measure(crate::bench::Metric::StateSave);
        let result = persistence::save(dir, &self.state);
        #[cfg(feature = "bench")]
        if let Some(started) = started {
            crate::bench::record(started.elapsed(), u64::from(result.is_ok()));
        }
        if let Err(err) = result {
            self.show_toast(cx, err);
        }
    }

    fn sync_strip(&mut self, cx: &mut Cx, reveal_focused: bool) {
        self.with_strip_mut(cx, |strip, cx| {
            strip.sync_sheet_view(
                cx,
                &self.state,
                &self.sock_path,
                &self.path_env,
                reveal_focused,
            );
        });
    }

    fn palette_is_open(&self) -> bool {
        matches!(self.overlay, Some(Overlay::Palette(_)))
    }

    fn current_overlay(&self) -> OverlayKind {
        match self.overlay {
            Some(Overlay::Palette(_)) => OverlayKind::Prompt,
            Some(Overlay::Drawer) => OverlayKind::Drawer,
            Some(Overlay::Notifications) => OverlayKind::Notifications,
            Some(Overlay::Status) => OverlayKind::Status,
            Some(Overlay::Shortcuts) => OverlayKind::Shortcuts,
            Some(Overlay::Width) => OverlayKind::Width,
            Some(Overlay::SheetMenu { .. }) => OverlayKind::SheetMenu,
            None => OverlayKind::None,
        }
    }

    pub(super) fn update_status(&self, cx: &mut Cx) {
        let sheet = self.state.current_sheet();
        let mode_label = match self.current_overlay() {
            OverlayKind::Prompt => "PALETTE",
            OverlayKind::Drawer => "DRAWER",
            OverlayKind::Notifications => "NOTIFICATIONS",
            OverlayKind::Status => "STATUS",
            OverlayKind::Shortcuts => "SHORTCUTS",
            OverlayKind::Width => "WIDTH",
            OverlayKind::SheetMenu => "SHEETS",
            OverlayKind::None => match self.state.mode {
                InputMode::KomaMode => "KOMA MODE",
                InputMode::Overview => "OVERVIEW",
                InputMode::ContentInput => "CONTENT INPUT",
            },
        };
        let unread = self.state.unread_notification_count();
        let badge = if unread > 0 {
            format!(" ({unread} unread)")
        } else {
            String::new()
        };
        let profile = if self.is_private_workspace() {
            "Private"
        } else {
            self.current_profile_id().map_or("Default", |id| id.label())
        };
        let title = format!("Koma [{profile} / {}] — {mode_label}{badge}", sheet.label);
        self.ui.window(cx, ids!(main_window)).set_title(cx, &title);
    }

    pub(super) fn apply_focus(&mut self, cx: &mut Cx) {
        if self.current_overlay() != OverlayKind::None || self.state.mode != InputMode::ContentInput
        {
            if self
                .with_strip_mut(cx, |strip, cx| strip.blur_all(cx))
                .is_none()
            {
                return;
            }
            if !matches!(
                self.overlay,
                Some(Overlay::Palette(_) | Overlay::SheetMenu { .. })
            ) {
                cx.set_key_focus(Area::Empty);
            }
            return;
        }
        let focused_id = self.state.focused_koma().map(|b| b.id.clone());
        let focused =
            self.with_strip_mut(cx, |strip, cx| strip.focus_koma(cx, focused_id.as_ref()));
        if focused == Some(false) {
            self.pending_focus_sync = true;
            cx.new_next_frame();
        }
    }

    pub(super) fn sync_after_mutation(&mut self, cx: &mut Cx, reveal_focused: bool) {
        self.save_state(cx);
        self.sync_workspace_ui(cx, reveal_focused);
    }

    fn sync_workspace_ui(&mut self, cx: &mut Cx, reveal_focused: bool) {
        if self.state.mode == InputMode::ContentInput && self.current_overlay() == OverlayKind::None
        {
            if let Some(focused_id) = self.state.focused_koma().map(|k| k.id.clone()) {
                self.state.clear_completed_program_statuses(&focused_id);
            }
        }
        self.sync_strip(cx, reveal_focused);
        self.sync_sheet_line_menu(cx);
        self.render_drawer_overlay(cx);
        self.render_notifications_overlay(cx);
        self.render_status_overlay(cx);
        self.apply_focus(cx);
        self.update_status(cx);
    }

    fn sync_focus_from_ui(&mut self, cx: &mut Cx) {
        if self.pending_focus_sync
            || self.palette_is_open()
            || matches!(self.overlay, Some(Overlay::SheetMenu { .. }))
            || self.state.mode != InputMode::ContentInput
        {
            return;
        }
        let next_id = self
            .with_strip(cx, |strip, cx| strip.focused_widget_koma_id(cx))
            .flatten();
        if let Some(id) = next_id {
            if self.state.focus_koma_by_id(&id) {
                self.save_state(cx);
                self.sync_strip(cx, false);
                self.update_status(cx);
            }
        }
    }
}
