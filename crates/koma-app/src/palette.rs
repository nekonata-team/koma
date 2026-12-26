//! Candidate list for the floating Command / Open Palette (pure logic).

use crate::data::config::Config;
use crate::data::sheet_presets::available_sheet_presets;
use crate::input::RouteDecision;
use crate::profile::DesktopPaletteActionKind;
use koma_core::input::parse_run_command;
use koma_core::model::{KomaId, ProfileId, WorkspaceState};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const MAX_CANDIDATES: usize = 10;

#[derive(Clone, Debug, PartialEq)]
pub enum PaletteAction {
    /// Resolve the typed text as URL / search / `:terminal [path] [command]`.
    Open,
    OpenInput(String),
    Prefill(String),
    ApplyPreset(String),
    FocusKoma(KomaId),
    SwitchProfile(ProfileId),
    Run(RouteDecision),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaletteItem {
    pub label: String,
    pub action: PaletteAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopPaletteCandidate {
    pub label: String,
    pub action_kind: DesktopPaletteActionKind,
    pub payload: String,
}

const COMMANDS: &[(&str, RouteDecision)] = &[
    ("Toggle overview", RouteDecision::ToggleOverview),
    ("New terminal", RouteDecision::CreateTerminal),
    ("Duplicate koma", RouteDecision::DuplicateFocusedKoma),
    ("New sheet", RouteDecision::OpenNewSheetPrompt),
    ("Close sheet", RouteDecision::CloseCurrentSheet),
    ("Move sheet up", RouteDecision::MoveCurrentSheet(-1)),
    ("Move sheet down", RouteDecision::MoveCurrentSheet(1)),
    (
        "Save sheet as preset",
        RouteDecision::OpenSaveSheetPresetPrompt,
    ),
    ("New private workspace", RouteDecision::OpenPrivateWorkspace),
    ("New Profile", RouteDecision::NewProfile),
    ("Switch Profile", RouteDecision::SwitchProfile),
    #[cfg(target_os = "macos")]
    ("Show default browser", RouteDecision::ShowDefaultBrowser),
    #[cfg(target_os = "macos")]
    ("Set as default browser", RouteDecision::SetDefaultBrowser),
    ("Install Koma skill", RouteDecision::InstallKomaSkill),
    ("Open DevTools", RouteDecision::OpenDevTools),
    ("Open notifications", RouteDecision::ToggleNotifications),
    ("Open status", RouteDecision::ToggleStatus),
    ("Show shortcuts", RouteDecision::ToggleShortcuts),
    ("Open drawer", RouteDecision::ToggleDrawer),
    ("Open sheet menu", RouteDecision::ToggleSheetMenu),
    ("Close koma", RouteDecision::CloseFocusedKoma),
    ("Reopen closed Koma", RouteDecision::ReopenClosedKoma),
    ("Cycle width preset", RouteDecision::CycleWidthPreset),
    ("Toggle maximize", RouteDecision::ToggleMaximizeFocusedKoma),
    ("Center koma", RouteDecision::CenterFocusedKoma),
    ("Edit URL", RouteDecision::EditFocusedUrl),
    ("Rename koma", RouteDecision::RenameFocusedKoma),
    ("Rename sheet", RouteDecision::RenameCurrentSheet),
    ("Reload config", RouteDecision::ReloadConfig),
    ("Screenshot koma", RouteDecision::ScreenshotFocusedKoma),
    (
        "Copy koma screenshot",
        RouteDecision::CopyFocusedKomaScreenshot,
    ),
    ("Copy koma ID", RouteDecision::CopyFocusedKomaId),
    ("Copy sheet ID", RouteDecision::CopyCurrentSheetId),
    ("Reload web", RouteDecision::ReloadFocusedWeb),
    ("Toggle Vimium", RouteDecision::ToggleVimium),
    ("Web back", RouteDecision::HistoryBackFocusedWeb),
    ("Web forward", RouteDecision::HistoryForwardFocusedWeb),
];

/// Typed text first (when present), then Aliases / Recents / Sheet Presets / Komas / Commands.
/// A leading `>` restricts candidates to commands.
pub fn candidates(query: &str, state: &WorkspaceState, config: &Config) -> Vec<PaletteItem> {
    let query = query.trim();
    if let Some(cmd_query) = query.strip_prefix('>') {
        let needle = cmd_query.trim().to_lowercase();
        let mut items: Vec<PaletteItem> = COMMANDS
            .iter()
            .filter(|(name, _)| needle.is_empty() || name.to_lowercase().contains(&needle))
            .map(|(name, route)| PaletteItem {
                label: format!("> {name}"),
                action: PaletteAction::Run(*route),
            })
            .collect();
        items.truncate(MAX_CANDIDATES);
        return items;
    }

    let needle = query.to_lowercase();
    let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
    let mut items = Vec::new();
    if !query.is_empty() {
        let label = match parse_run_command(query) {
            Ok(Some(cmd)) => format!("Run: {cmd}"),
            _ => format!("Open: {query}"),
        };
        items.push(PaletteItem {
            label,
            action: PaletteAction::Open,
        });
    }
    for (key, value) in &config.aliases {
        if value.contains("{}") {
            let label = format!("[Alias] :{key} <arg> — {value}");
            if matches(&label) {
                items.push(PaletteItem {
                    label,
                    action: PaletteAction::Prefill(format!(":{key} ")),
                });
            }
        } else {
            let label = format!("[Alias] :{key} — {value}");
            if matches(&label) {
                items.push(PaletteItem {
                    label,
                    action: PaletteAction::OpenInput(value.clone()),
                });
            }
        }
    }
    let recents = if query.is_empty() {
        &state.recents[..state.recents.len().min(5)]
    } else {
        &state.recents[..]
    };
    for rec in recents {
        let label = format!("[Recent] {} — {}", rec.label, rec.input);
        if matches(&label) {
            items.push(PaletteItem {
                label,
                action: PaletteAction::OpenInput(rec.input.clone()),
            });
        }
    }
    for p in available_sheet_presets(&state.personal_presets, &config.sheet_presets) {
        let label = format!("[Preset] {} ({} komas)", p.name, p.komas.len());
        if matches(&label) {
            items.push(PaletteItem {
                label,
                action: PaletteAction::ApplyPreset(p.name.to_owned()),
            });
        }
    }
    for sheet in state.sheets() {
        for koma in sheet.komas() {
            let label = format!("{} / {} [{}]", sheet.label, koma.label, koma.kind_str());
            if matches(&label) {
                items.push(PaletteItem {
                    label,
                    action: PaletteAction::FocusKoma(koma.id.clone()),
                });
            }
        }
    }
    items.extend(
        COMMANDS
            .iter()
            .filter(|(name, _)| matches(name))
            .map(|(name, route)| PaletteItem {
                label: format!("> {name}"),
                action: PaletteAction::Run(*route),
            }),
    );
    items.truncate(MAX_CANDIDATES);
    items
}

pub fn route_decision_id(route: RouteDecision) -> &'static str {
    match route {
        RouteDecision::ToggleOverview => "toggle-overview",
        RouteDecision::CreateTerminal => "create-terminal",
        RouteDecision::DuplicateFocusedKoma => "duplicate-focused-koma",
        RouteDecision::OpenNewSheetPrompt => "open-new-sheet-prompt",
        RouteDecision::CloseCurrentSheet => "close-current-sheet",
        RouteDecision::MoveCurrentSheet(-1) => "move-sheet-up",
        RouteDecision::MoveCurrentSheet(_) => "move-sheet-down",
        RouteDecision::OpenSaveSheetPresetPrompt => "open-save-sheet-preset-prompt",
        RouteDecision::OpenPrivateWorkspace => "open-private-workspace",
        RouteDecision::NewProfile => "new-profile",
        RouteDecision::SwitchProfile => "switch-profile",
        RouteDecision::ShowDefaultBrowser => "show-default-browser",
        RouteDecision::SetDefaultBrowser => "set-default-browser",
        RouteDecision::InstallKomaSkill => "install-koma-skill",
        RouteDecision::OpenDevTools => "open-devtools",
        RouteDecision::ToggleNotifications => "toggle-notifications",
        RouteDecision::ToggleStatus => "toggle-status",
        RouteDecision::ToggleShortcuts => "toggle-shortcuts",
        RouteDecision::ToggleDrawer => "toggle-drawer",
        RouteDecision::ToggleSheetMenu => "toggle-sheet-menu",
        RouteDecision::CloseFocusedKoma => "close-focused-koma",
        RouteDecision::ReopenClosedKoma => "reopen-closed-koma",
        RouteDecision::CycleWidthPreset => "cycle-width-preset",
        RouteDecision::ToggleMaximizeFocusedKoma => "toggle-maximize-focused-koma",
        RouteDecision::CenterFocusedKoma => "center-focused-koma",
        RouteDecision::EditFocusedUrl => "edit-focused-url",
        RouteDecision::RenameFocusedKoma => "rename-focused-koma",
        RouteDecision::RenameCurrentSheet => "rename-current-sheet",
        RouteDecision::ReloadConfig => "reload-config",
        RouteDecision::ScreenshotFocusedKoma => "screenshot-focused-koma",
        RouteDecision::CopyFocusedKomaScreenshot => "copy-focused-koma-screenshot",
        RouteDecision::CopyFocusedKomaId => "copy-focused-koma-id",
        RouteDecision::CopyCurrentSheetId => "copy-current-sheet-id",
        RouteDecision::ReloadFocusedWeb => "reload-focused-web",
        RouteDecision::ToggleVimium => "toggle-vimium",
        RouteDecision::HistoryBackFocusedWeb => "history-back-focused-web",
        RouteDecision::HistoryForwardFocusedWeb => "history-forward-focused-web",
        RouteDecision::ToggleMode => "toggle-mode",
        _ => "unsupported",
    }
}

pub fn desktop_candidates(
    query: &str,
    state: &WorkspaceState,
    config: &Config,
) -> Vec<DesktopPaletteCandidate> {
    let trimmed = query.trim().to_owned();
    candidates(query, state, config)
        .into_iter()
        .map(|item| match item.action {
            PaletteAction::Open => DesktopPaletteCandidate {
                label: item.label,
                action_kind: DesktopPaletteActionKind::Open,
                payload: trimmed.clone(),
            },
            PaletteAction::OpenInput(input) => DesktopPaletteCandidate {
                label: item.label,
                action_kind: DesktopPaletteActionKind::OpenInput,
                payload: input,
            },
            PaletteAction::Prefill(text) => DesktopPaletteCandidate {
                label: item.label,
                action_kind: DesktopPaletteActionKind::Prefill,
                payload: text,
            },
            PaletteAction::ApplyPreset(name) => DesktopPaletteCandidate {
                label: item.label,
                action_kind: DesktopPaletteActionKind::ApplyPreset,
                payload: name,
            },
            PaletteAction::FocusKoma(koma_id) => DesktopPaletteCandidate {
                label: item.label,
                action_kind: DesktopPaletteActionKind::FocusKoma,
                payload: koma_id.into_string(),
            },
            PaletteAction::SwitchProfile(profile_id) => DesktopPaletteCandidate {
                label: item.label,
                action_kind: DesktopPaletteActionKind::SwitchProfile,
                payload: profile_id.to_string(),
            },
            PaletteAction::Run(route) => DesktopPaletteCandidate {
                label: item.label,
                action_kind: DesktopPaletteActionKind::Run,
                payload: route_decision_id(route).to_owned(),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::config::SheetPresetConfig;
    use koma_core::model::KomaContent;
    use std::collections::BTreeMap;

    #[test]
    fn empty_query_lists_items_without_open_item() {
        let items = candidates("", &WorkspaceState::new(), &Config::default());
        assert_eq!(items.len(), MAX_CANDIDATES);
        assert!(items.iter().all(|i| i.action != PaletteAction::Open));
    }

    #[test]
    fn typed_text_comes_first_then_matching_commands_and_komas() {
        let mut state = WorkspaceState::new();
        let term =
            state.insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None));
        let web =
            state.insert_koma_after_focused("Web".into(), KomaContent::web("https://example.com"));
        let items = candidates("term", &state, &Config::default());
        assert_eq!(items[0].action, PaletteAction::Open);
        assert!(items
            .iter()
            .any(|i| i.action == PaletteAction::Run(RouteDecision::CreateTerminal)));
        assert!(items
            .iter()
            .any(|i| i.action == PaletteAction::FocusKoma(term.id.clone())));
        assert!(!items
            .iter()
            .any(|i| i.action == PaletteAction::FocusKoma(web.id.clone())));
    }

    #[test]
    fn leading_gt_restricts_to_commands_only() {
        let mut state = WorkspaceState::new();
        state.record_recent("https://private.example", "Private");
        let items = candidates("> priv", &state, &Config::default());
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].action,
            PaletteAction::Run(RouteDecision::OpenPrivateWorkspace)
        );
    }

    #[test]
    fn default_browser_commands_are_only_offered_on_macos() {
        let items = candidates(
            "> default browser",
            &WorkspaceState::new(),
            &Config::default(),
        );
        assert_eq!(items.len(), if cfg!(target_os = "macos") { 2 } else { 0 });
    }

    #[test]
    fn lists_only_available_presets_in_precedence_order() {
        let mut state = WorkspaceState::new();
        state.insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None));
        state.insert_koma_after_focused("Web".into(), KomaContent::web("https://example.com"));
        state.save_current_sheet_as_preset("Personal").unwrap();
        let config = Config::parse(
            r#"
[[sheet_presets]]
name = "personal"
komas = [":terminal /tmp"]

[[sheet_presets]]
name = "Work"
komas = [":terminal"]

[[sheet_presets]]
name = "work"
komas = [":terminal", ":terminal /tmp"]
"#,
        )
        .unwrap();

        let presets: Vec<_> = candidates("", &state, &config)
            .into_iter()
            .filter_map(|item| match item.action {
                PaletteAction::ApplyPreset(_) => Some(item.label),
                _ => None,
            })
            .collect();
        assert_eq!(
            presets,
            ["[Preset] Personal (2 komas)", "[Preset] Work (1 komas)"]
        );
    }

    #[test]
    fn includes_aliases_recents_and_presets() {
        let mut state = WorkspaceState::new();
        state.record_recent("https://docs.rs", "Docs");
        let mut aliases = BTreeMap::new();
        aliases.insert("gh".into(), "https://github.com".into());
        aliases.insert("zmx".into(), ":terminal ~ zmx attach {}".into());
        let cfg = Config {
            aliases,
            sheet_presets: vec![SheetPresetConfig {
                name: "Review".into(),
                komas: vec![":terminal".into(), "https://github.com".into()],
            }],
            ..Config::default()
        };
        let items = candidates("", &state, &cfg);
        assert!(items
            .iter()
            .any(|i| i.action == PaletteAction::OpenInput("https://github.com".into())));
        assert!(items
            .iter()
            .any(|i| i.action == PaletteAction::Prefill(":zmx ".into())));
        assert!(items
            .iter()
            .any(|i| i.action == PaletteAction::OpenInput("https://docs.rs".into())));
        assert!(items.iter().any(|i| matches!(
            &i.action,
            PaletteAction::ApplyPreset(name) if name == "Review"
        )));
    }

    #[test]
    fn open_overlay_commands_match_notifications_and_drawer() {
        let notif = candidates("> open notif", &WorkspaceState::new(), &Config::default());
        assert_eq!(notif.len(), 1);
        assert_eq!(notif[0].label, "> Open notifications");
        assert_eq!(
            notif[0].action,
            PaletteAction::Run(RouteDecision::ToggleNotifications)
        );

        let drawer = candidates("> open drawer", &WorkspaceState::new(), &Config::default());
        assert_eq!(drawer.len(), 1);
        assert_eq!(drawer[0].label, "> Open drawer");
        assert_eq!(
            drawer[0].action,
            PaletteAction::Run(RouteDecision::ToggleDrawer)
        );

        let sheet_menu = candidates("> open sheet", &WorkspaceState::new(), &Config::default());
        assert_eq!(sheet_menu.len(), 1);
        assert_eq!(sheet_menu[0].label, "> Open sheet menu");
        assert_eq!(
            sheet_menu[0].action,
            PaletteAction::Run(RouteDecision::ToggleSheetMenu)
        );

        let move_sheet = candidates("> move sheet", &WorkspaceState::new(), &Config::default());
        assert_eq!(move_sheet.len(), 2);
        assert_eq!(
            move_sheet[0].action,
            PaletteAction::Run(RouteDecision::MoveCurrentSheet(-1))
        );
        assert_eq!(
            move_sheet[1].action,
            PaletteAction::Run(RouteDecision::MoveCurrentSheet(1))
        );
    }

    #[test]
    fn install_koma_skill_command_is_offered_in_palette() {
        let items = candidates(
            "> install koma skill",
            &WorkspaceState::new(),
            &Config::default(),
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "> Install Koma skill");
        assert_eq!(
            items[0].action,
            PaletteAction::Run(RouteDecision::InstallKomaSkill)
        );
    }

    #[test]
    fn run_query_shows_run_label() {
        let items = candidates(":run echo hi", &WorkspaceState::new(), &Config::default());
        assert_eq!(items[0].label, "Run: echo hi");
        assert_eq!(items[0].action, PaletteAction::Open);
    }

    #[test]
    fn desktop_candidates_maps_actions_to_wire_kinds() {
        let mut state = WorkspaceState::new();
        let term =
            state.insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None));
        let items = desktop_candidates("term", &state, &Config::default());
        assert_eq!(items[0].action_kind, DesktopPaletteActionKind::Open);
        assert_eq!(items[0].payload, "term");
        assert!(items
            .iter()
            .any(|i| i.action_kind == DesktopPaletteActionKind::FocusKoma
                && i.payload == term.id.as_str()));
        assert!(items
            .iter()
            .any(|i| i.action_kind == DesktopPaletteActionKind::Run
                && i.payload == "create-terminal"));
    }
}
