use koma_app::data::config::Config;
use koma_app::input::RouteDecision;
use koma_app::palette::{candidates, PaletteAction};
use koma_core::model::ProfileState;

use crate::desktop_types::{DesktopAction, DesktopPaletteCandidate};

impl DesktopAction {
    pub fn from_route_decision(decision: RouteDecision) -> Option<Self> {
        use RouteDecision as R;
        const SWITCH_SHEETS: [DesktopAction; 9] = [
            DesktopAction::SwitchSheet1,
            DesktopAction::SwitchSheet2,
            DesktopAction::SwitchSheet3,
            DesktopAction::SwitchSheet4,
            DesktopAction::SwitchSheet5,
            DesktopAction::SwitchSheet6,
            DesktopAction::SwitchSheet7,
            DesktopAction::SwitchSheet8,
            DesktopAction::SwitchSheet9,
        ];
        const WIDTH_PRESETS: [DesktopAction; 9] = [
            DesktopAction::ApplyWidthPreset1,
            DesktopAction::ApplyWidthPreset2,
            DesktopAction::ApplyWidthPreset3,
            DesktopAction::ApplyWidthPreset4,
            DesktopAction::ApplyWidthPreset5,
            DesktopAction::ApplyWidthPreset6,
            DesktopAction::ApplyWidthPreset7,
            DesktopAction::ApplyWidthPreset8,
            DesktopAction::ApplyWidthPreset9,
        ];
        Some(match decision {
            R::FocusRelativeKoma(d) if d < 0 => Self::FocusPrevKoma,
            R::FocusRelativeKoma(d) if d > 0 => Self::FocusNextKoma,
            R::MoveFocusedKoma(d) if d < 0 => Self::MoveKomaLeft,
            R::MoveFocusedKoma(d) if d > 0 => Self::MoveKomaRight,
            R::SwitchSheetRelative(d, false) if d < 0 => Self::SwitchSheetPrev,
            R::SwitchSheetRelative(d, false) if d > 0 => Self::SwitchSheetNext,
            R::SwitchSheetRelative(d, true) if d < 0 => Self::SwitchSheetPrevWrap,
            R::SwitchSheetRelative(d, true) if d > 0 => Self::SwitchSheetNextWrap,
            R::MoveFocusedKomaToSheet(d) if d < 0 => Self::MoveKomaSheetPrev,
            R::MoveFocusedKomaToSheet(d) if d > 0 => Self::MoveKomaSheetNext,
            R::MoveCurrentSheet(d) if d < 0 => Self::MoveSheetUp,
            R::MoveCurrentSheet(d) if d > 0 => Self::MoveSheetDown,
            R::SwitchSheet(i) => *SWITCH_SHEETS.get(i)?,
            R::ApplyWidthPreset(i) => *WIDTH_PRESETS.get(i)?,
            R::OpenKomaPrompt => Self::Palette,
            R::AddSheet => Self::AddSheet,
            R::OpenNewSheetPrompt => Self::OpenNewSheetPrompt,
            R::OpenSaveSheetPresetPrompt => Self::OpenSaveSheetPresetPrompt,
            R::OpenPrivateWorkspace => Self::OpenPrivateWorkspace,
            R::NewProfile => Self::NewProfile,
            R::SwitchProfile => Self::SwitchProfile,
            R::ShowDefaultBrowser => Self::ShowDefaultBrowser,
            R::SetDefaultBrowser => Self::SetDefaultBrowser,
            R::InstallKomaSkill => Self::InstallKomaSkill,
            R::DuplicateFocusedKoma => Self::DuplicateFocusedKoma,
            R::CloseFocusedKoma => Self::CloseFocusedKoma,
            R::CloseFocusedKomaFocusLeft => Self::CloseFocusedKomaFocusLeft,
            R::CloseCurrentSheet => Self::RequestCloseCurrentSheet,
            R::ReopenClosedKoma => Self::ReopenClosedKoma,
            R::ToggleOverview => Self::ToggleOverview,
            R::ExitOverview => Self::ExitOverview,
            R::ToggleMaximizeFocusedKoma => Self::ToggleMaximizeFocusedKoma,
            R::ResizeFocusedKoma(d) if d > 0 => Self::ResizeKomaWider,
            R::ResizeFocusedKoma(d) if d < 0 => Self::ResizeKomaNarrower,
            R::ToggleDrawer => Self::Drawer,
            R::StowFocusedToDrawer => Self::StowFocusedToDrawer,
            R::ToggleNotifications => Self::Notifications,
            R::ToggleStatus => Self::Status,
            R::ToggleSheetMenu => Self::SheetOverlay,
            R::EnterContentInput => Self::EnterContentInput,
            R::ToggleMode => Self::ToggleInputMode,
            R::OverviewZoom(d) if d > 0 => Self::OverviewZoomIn,
            R::OverviewZoom(d) if d < 0 => Self::OverviewZoomOut,
            R::OverviewZoomReset => Self::OverviewZoomReset,
            R::EditFocusedUrl => Self::EditFocusedUrl,
            R::RenameFocusedKoma => Self::RenameFocusedKoma,
            R::RenameCurrentSheet => Self::RenameCurrentSheet,
            R::EnterWidthMode => Self::WidthMode,
            R::CenterFocusedKoma => Self::CenterFocusedKoma,
            R::ToggleVimium => Self::ToggleVimium,
            R::HistoryBackFocusedWeb => Self::HistoryBackFocusedWeb,
            R::HistoryForwardFocusedWeb => Self::HistoryForwardFocusedWeb,
            R::ReloadFocusedWeb => Self::ReloadFocusedWeb,
            R::ContentZoom(d) if d > 0 => Self::ContentZoomIn,
            R::ContentZoom(d) if d < 0 => Self::ContentZoomOut,
            R::ContentZoom(_) => Self::ContentZoomReset,
            R::OpenDevTools => Self::OpenDevtools,
            R::ScreenshotFocusedKoma => Self::ScreenshotFocusedKoma,
            R::CopyFocusedKomaScreenshot => Self::CopyFocusedKomaScreenshot,
            R::CopyFocusedKomaId => Self::CopyFocusedKomaId,
            R::CopyCurrentSheetId => Self::CopyCurrentSheetId,
            R::ToggleShortcuts => Self::Shortcuts,
            R::CycleWidthPreset => Self::CycleWidthPreset,
            R::CreateTerminal => Self::CreateTerminal,
            R::ReloadConfig => Self::ReloadConfig,
            _ => return None,
        })
    }
}

pub(crate) fn desktop_candidates(
    query: &str,
    state: &ProfileState,
    config: &Config,
) -> Vec<DesktopPaletteCandidate> {
    let trimmed = query.trim().to_owned();
    candidates(query, state, config)
        .into_iter()
        .filter_map(|item| {
            Some(match item.action {
                PaletteAction::Open => DesktopPaletteCandidate::Open {
                    label: item.label,
                    payload: trimmed.clone(),
                },
                PaletteAction::OpenInput(payload) => DesktopPaletteCandidate::OpenInput {
                    label: item.label,
                    payload,
                },
                PaletteAction::Prefill(payload) => DesktopPaletteCandidate::Prefill {
                    label: item.label,
                    payload,
                },
                PaletteAction::ApplyPreset(payload) => DesktopPaletteCandidate::ApplyPreset {
                    label: item.label,
                    payload,
                },
                PaletteAction::FocusKoma(koma_id) => DesktopPaletteCandidate::FocusKoma {
                    label: item.label,
                    payload: koma_id.into_string(),
                },
                PaletteAction::SwitchProfile(profile_id) => {
                    DesktopPaletteCandidate::SwitchProfile {
                        label: item.label,
                        payload: profile_id.to_string(),
                    }
                }
                PaletteAction::Run(route) => DesktopPaletteCandidate::Run {
                    label: item.label,
                    action: DesktopAction::from_route_decision(route)?,
                },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use koma_app::palette::COMMANDS;
    use koma_core::model::KomaContent;

    #[test]
    fn desktop_candidates_maps_actions_to_wire_kinds() {
        let mut state = ProfileState::default();
        let term = state
            .workspace
            .insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None));
        let items = desktop_candidates("term", &state, &Config::default());
        assert!(matches!(
            &items[0],
            DesktopPaletteCandidate::Open { payload, .. } if payload == "term"
        ));
        assert!(items.iter().any(|i| matches!(
            i,
            DesktopPaletteCandidate::FocusKoma { payload, .. } if payload == term.id.as_str()
        )));
        assert!(items.iter().any(|i| matches!(
            i,
            DesktopPaletteCandidate::Run {
                action: DesktopAction::CreateTerminal,
                ..
            }
        )));
    }

    #[test]
    fn every_palette_command_maps_to_a_desktop_action() {
        for &(name, route) in COMMANDS {
            assert!(
                DesktopAction::from_route_decision(route).is_some(),
                "palette command '{name}' ({route:?}) must map to a DesktopAction"
            );
        }
    }
}
