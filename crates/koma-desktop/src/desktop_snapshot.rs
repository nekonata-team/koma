//! Project session state and configuration into Desktop DTOs.

use std::collections::BTreeMap;
use std::path::Path;

use koma_core::model::{
    InputMode, KomaContent, KomaId, KomaSizing, KomaWidth, ProgramStatusKind, ProgramStatusState,
    VimiumOverride,
};

use super::desktop_types::*;
use crate::desktop_session::DesktopSession;
use koma_app::data::config::{self, Config};
use koma_app::koma_header::{format_koma_header, format_koma_summary, home_dir};

fn collect_shortcuts(
    chords: Vec<(String, koma_app::input::KeybindingAction)>,
) -> Vec<DesktopWorkspaceShortcut> {
    chords
        .into_iter()
        .filter_map(|(chord, action)| match action {
            koma_app::input::KeybindingAction::Route(decision) => Some(DesktopWorkspaceShortcut {
                chord,
                action: Some(DesktopAction::from_route_decision(decision)?),
                input: None,
            }),
            koma_app::input::KeybindingAction::PaletteInput(input) => {
                Some(DesktopWorkspaceShortcut {
                    chord,
                    action: None,
                    input: Some(input),
                })
            }
        })
        .collect()
}

fn collect_action_labels() -> BTreeMap<DesktopAction, String> {
    koma_app::input::ACTION_LABELS
        .iter()
        .filter_map(|&(decision, label)| {
            Some((
                DesktopAction::from_route_decision(decision)?,
                label.to_owned(),
            ))
        })
        .collect()
}

fn center_focused_dto(mode: config::CenterFocused) -> DesktopCenterFocused {
    match mode {
        config::CenterFocused::Never => DesktopCenterFocused::Never,
        config::CenterFocused::OnOverflow => DesktopCenterFocused::OnOverflow,
        config::CenterFocused::Always => DesktopCenterFocused::Always,
    }
}

fn search_engine_dto(engine: koma_core::input::SearchEngine) -> DesktopSearchEngine {
    match engine {
        koma_core::input::SearchEngine::DuckDuckGo => DesktopSearchEngine::Duckduckgo,
        koma_core::input::SearchEngine::Google => DesktopSearchEngine::Google,
        koma_core::input::SearchEngine::Brave => DesktopSearchEngine::Brave,
    }
}

fn theme_appearance_dto(appearance: config::ThemeAppearance) -> DesktopThemeAppearance {
    match appearance {
        config::ThemeAppearance::Dark => DesktopThemeAppearance::Dark,
        config::ThemeAppearance::Light => DesktopThemeAppearance::Light,
        config::ThemeAppearance::System => DesktopThemeAppearance::System,
    }
}

fn format_accent_hex(accent: [f32; 4]) -> String {
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        channel(accent[0]),
        channel(accent[1]),
        channel(accent[2]),
        channel(accent[3]),
    )
}

impl DesktopConfigSnapshot {
    pub fn from_config(cfg: &Config) -> Self {
        Self::from_config_with_host_dark(cfg, true)
    }

    pub fn from_config_with_host_dark(cfg: &Config, host_dark: bool) -> Self {
        let dark = cfg.theme.appearance.is_dark(host_dark);
        let (terminal, _) = koma_app::data::ghostty_config::load(home_dir().map(Path::new), dark);
        Self::from_config_and_terminal(cfg, &terminal)
    }

    pub(crate) fn from_config_and_terminal(
        cfg: &Config,
        terminal: &koma_app::data::ghostty_config::TerminalSettings,
    ) -> Self {
        let (cell_height_scale, cell_height_pixels) = match terminal.cell_height {
            Some(koma_app::data::ghostty_config::CellHeight::Pixels(px)) => (1.0, f64::from(px)),
            Some(koma_app::data::ghostty_config::CellHeight::Percent(percent)) => {
                ((1.0 + f64::from(percent) / 100.0).max(0.25), 0.0)
            }
            None => (1.0, 0.0),
        };
        Self {
            default_gap: cfg.koma_gap,
            default_radius: cfg.koma_radius,
            center_focused: center_focused_dto(cfg.center_focused),
            web_zoom: cfg.scale.web,
            web_search_engine: search_engine_dto(cfg.search_engine),
            theme_appearance: theme_appearance_dto(cfg.theme.appearance),
            theme_accent: cfg.theme.accent.map(format_accent_hex),
            vimium_enabled: cfg.vimium_enabled,
            vimium_ignored_hosts: cfg.vimium_ignored_hosts.clone(),
            vimium_hint_characters: cfg.vimium_hint_characters.clone(),
            cache_thumbnails: cfg.cache_thumbnails,
            workspace_shortcuts: collect_shortcuts(koma_app::input::effective_global_chords(
                &cfg.keybindings,
            )),
            koma_shortcuts: collect_shortcuts(koma_app::input::effective_koma_chords(
                &cfg.keybindings,
            )),
            overview_shortcuts: collect_shortcuts(koma_app::input::effective_overview_chords(
                &cfg.keybindings,
            )),
            width_shortcuts: collect_shortcuts(koma_app::input::effective_width_chords()),
            action_labels: collect_action_labels(),
            terminal_shell: cfg.terminal.shell.clone(),
            terminal_copy_on_select: terminal.copy_on_select,
            terminal_font_family: terminal.font_family.clone(),
            terminal_font_family_bold: terminal.font_family_bold.clone(),
            terminal_bold_weight: terminal.bold_weight.map(f64::from),
            terminal_font_size: terminal.font_size.unwrap_or(13.0) * cfg.scale.terminal,
            terminal_cell_height_scale: cell_height_scale,
            terminal_cell_height_pixels: cell_height_pixels,
            terminal_ligatures: terminal.ligatures,
            shortcut_help: koma_app::input::shortcut_help_entries(&cfg.keybindings),
        }
    }
}

impl DesktopSession {
    fn notification_source_context(&self, koma_id: &KomaId) -> Option<String> {
        let (sheet_label, koma) = self
            .app
            .workspace()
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
                self.app
                    .workspace()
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
            &self.app.config().terminal.session_prefixes,
            home_dir(),
        );
        (!summary.is_empty()).then_some(summary)
    }

    pub fn workspace_snapshot(&self) -> DesktopWorkspaceSnapshot {
        let home = home_dir();
        let mode = match self.app.mode() {
            InputMode::ContentInput => DesktopInputMode::ContentInput,
            InputMode::KomaMode => DesktopInputMode::KomaMode,
            InputMode::WidthMode => DesktopInputMode::WidthMode,
            InputMode::Overview => DesktopInputMode::Overview,
        };

        let sheets = self
            .app
            .workspace()
            .sheets()
            .iter()
            .map(|sheet| {
                let komas = sheet
                    .komas()
                    .iter()
                    .map(|koma| {
                        let (kind, detail, vimium_override, koma_api_enabled) = match &koma.content
                        {
                            KomaContent::Terminal { cwd, .. } => (
                                DesktopKomaKind::Terminal,
                                cwd.as_deref().unwrap_or("").to_owned(),
                                None,
                                false,
                            ),
                            KomaContent::Web {
                                url,
                                vimium_override,
                                koma_api_enabled,
                                ..
                            } => (
                                DesktopKomaKind::Web,
                                url.clone(),
                                match vimium_override {
                                    VimiumOverride::Inherit => None,
                                    VimiumOverride::Enabled => Some(true),
                                    VimiumOverride::Disabled => Some(false),
                                },
                                *koma_api_enabled,
                            ),
                        };
                        let (header_primary, header_secondary) = format_koma_header(
                            &koma.content,
                            &koma.label,
                            &detail,
                            &self.app.config().terminal.session_prefixes,
                            home,
                        );
                        let (width_kind, width_value) = match koma.sizing.display_width() {
                            KomaWidth::Fixed(w) => (DesktopWidthKind::Fixed, w.pixels()),
                            KomaWidth::Proportional(r) => {
                                (DesktopWidthKind::Proportional, r.value())
                            }
                        };
                        DesktopKomaSnapshot {
                            id: koma.id.clone(),
                            label: koma.label.clone(),
                            kind,
                            detail,
                            header_primary,
                            header_secondary,
                            width_kind,
                            width_value,
                            maximized: matches!(koma.sizing, KomaSizing::Maximized { .. }),
                            vimium_override,
                            koma_api_enabled,
                        }
                    })
                    .collect();
                DesktopSheetSnapshot {
                    id: sheet.id.clone(),
                    label: sheet.label.clone(),
                    focused_koma_id: sheet.focused_koma_id().cloned(),
                    komas,
                }
            })
            .collect();

        let drawer = self
            .app
            .workspace()
            .drawer()
            .items()
            .iter()
            .map(|item| DesktopDrawerItemSnapshot {
                id: item.id.clone(),
                label: item.label.clone(),
                kind: match item.content {
                    KomaContent::Terminal { .. } => DesktopKomaKind::Terminal,
                    KomaContent::Web { .. } => DesktopKomaKind::Web,
                },
                detail: item.url().or(item.cwd()).unwrap_or("").to_owned(),
            })
            .collect();

        let notifications = self
            .app
            .notifications()
            .entries()
            .iter()
            .map(|entry| DesktopNotificationSnapshot {
                id: entry.id.to_string(),
                koma_id: entry.koma_id.clone(),
                title: entry.title.clone(),
                body: entry.body.clone(),
                unread: entry.unread,
                created_at_ms: entry.created_at_ms as f64,
                source_exists: self.app.workspace().koma_by_id(&entry.koma_id).is_some(),
                source_context: self.notification_source_context(&entry.koma_id),
            })
            .collect();

        let statuses = self
            .app
            .statuses()
            .entries(self.app.workspace().sheets())
            .into_iter()
            .map(|(sheet, koma, rec)| {
                let state = match rec.state {
                    ProgramStatusState::Idle => DesktopProgramStatusState::Idle,
                    ProgramStatusState::Working => DesktopProgramStatusState::Working,
                    ProgramStatusState::Blocked => DesktopProgramStatusState::Blocked,
                    ProgramStatusState::Done => DesktopProgramStatusState::Done,
                    ProgramStatusState::Error => DesktopProgramStatusState::Error,
                };
                let kind = match rec.kind {
                    ProgramStatusKind::None => DesktopProgramStatusKind::None,
                    ProgramStatusKind::Permission => DesktopProgramStatusKind::Permission,
                    ProgramStatusKind::Question => DesktopProgramStatusKind::Question,
                    ProgramStatusKind::Auth => DesktopProgramStatusKind::Auth,
                };
                DesktopStatusSnapshot {
                    koma_id: koma.id.clone(),
                    sheet_id: sheet.id.clone(),
                    sheet_label: sheet.label.clone(),
                    koma_label: koma.label.clone(),
                    detail: koma.url().or(koma.cwd()).unwrap_or("").to_owned(),
                    id: rec.id.clone(),
                    state,
                    kind,
                    progress: rec.progress,
                    app: rec.app.clone(),
                    title: rec.title.clone(),
                    message: rec.message.clone(),
                    updated_at_ms: rec.updated_at_ms as f64,
                }
            })
            .collect();

        DesktopWorkspaceSnapshot {
            mode,
            active_sheet_index: self.app.workspace().active_sheet_index(),
            sheets,
            drawer,
            notifications,
            statuses,
            config: self.config.clone(),
        }
    }
}
