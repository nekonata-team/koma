//! Keybinding definitions, config parsing, effective chord resolution, and shortcut help.

use std::collections::HashMap;

mod defaults;

use defaults::{
    default_global_bindings, default_koma_bindings, default_overview_bindings,
    default_width_bindings, DefaultBinding,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum KeyCode {
    #[default]
    Unknown,
    Key0,
    Key1,
    Key2,
    Key3,
    Key4,
    Key5,
    Key6,
    Key7,
    Key8,
    Key9,
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Escape,
    ReturnKey,
    Tab,
    Space,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    Comma,
    Minus,
    Equals,
    NumpadAdd,
    NumpadSubtract,
    Semicolon,
    Slash,
    LBracket,
    RBracket,
}

impl KeyCode {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "0" => Self::Key0,
            "1" => Self::Key1,
            "2" => Self::Key2,
            "3" => Self::Key3,
            "4" => Self::Key4,
            "5" => Self::Key5,
            "6" => Self::Key6,
            "7" => Self::Key7,
            "8" => Self::Key8,
            "9" => Self::Key9,
            "a" => Self::KeyA,
            "b" => Self::KeyB,
            "c" => Self::KeyC,
            "d" => Self::KeyD,
            "e" => Self::KeyE,
            "f" => Self::KeyF,
            "g" => Self::KeyG,
            "h" => Self::KeyH,
            "i" => Self::KeyI,
            "j" => Self::KeyJ,
            "k" => Self::KeyK,
            "l" => Self::KeyL,
            "m" => Self::KeyM,
            "n" => Self::KeyN,
            "o" => Self::KeyO,
            "p" => Self::KeyP,
            "q" => Self::KeyQ,
            "r" => Self::KeyR,
            "s" => Self::KeyS,
            "t" => Self::KeyT,
            "u" => Self::KeyU,
            "v" => Self::KeyV,
            "w" => Self::KeyW,
            "x" => Self::KeyX,
            "y" => Self::KeyY,
            "z" => Self::KeyZ,
            "comma" | "," => Self::Comma,
            "space" => Self::Space,
            "tab" => Self::Tab,
            "esc" | "escape" => Self::Escape,
            "enter" | "return" => Self::ReturnKey,
            "minus" | "-" => Self::Minus,
            "equal" | "equals" | "=" => Self::Equals,
            "plus" => Self::NumpadAdd,
            "semicolon" | ";" => Self::Semicolon,
            "slash" | "/" | "?" => Self::Slash,
            "[" | "bracket_left" => Self::LBracket,
            "]" | "bracket_right" => Self::RBracket,
            "left" => Self::ArrowLeft,
            "right" => Self::ArrowRight,
            "up" => Self::ArrowUp,
            "down" => Self::ArrowDown,
            "home" => Self::Home,
            "end" => Self::End,
            _ => return None,
        })
    }

    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::Unknown => return None,
            Self::Key0 => "0",
            Self::Key1 => "1",
            Self::Key2 => "2",
            Self::Key3 => "3",
            Self::Key4 => "4",
            Self::Key5 => "5",
            Self::Key6 => "6",
            Self::Key7 => "7",
            Self::Key8 => "8",
            Self::Key9 => "9",
            Self::KeyA => "a",
            Self::KeyB => "b",
            Self::KeyC => "c",
            Self::KeyD => "d",
            Self::KeyE => "e",
            Self::KeyF => "f",
            Self::KeyG => "g",
            Self::KeyH => "h",
            Self::KeyI => "i",
            Self::KeyJ => "j",
            Self::KeyK => "k",
            Self::KeyL => "l",
            Self::KeyM => "m",
            Self::KeyN => "n",
            Self::KeyO => "o",
            Self::KeyP => "p",
            Self::KeyQ => "q",
            Self::KeyR => "r",
            Self::KeyS => "s",
            Self::KeyT => "t",
            Self::KeyU => "u",
            Self::KeyV => "v",
            Self::KeyW => "w",
            Self::KeyX => "x",
            Self::KeyY => "y",
            Self::KeyZ => "z",
            Self::Escape => "esc",
            Self::ReturnKey => "enter",
            Self::Tab => "tab",
            Self::Space => "space",
            Self::ArrowLeft => "left",
            Self::ArrowRight => "right",
            Self::ArrowUp => "up",
            Self::ArrowDown => "down",
            Self::Home => "home",
            Self::End => "end",
            Self::Comma => "comma",
            Self::Minus | Self::NumpadSubtract => "minus",
            Self::Equals => "equals",
            Self::NumpadAdd => "plus",
            Self::Semicolon => "semicolon",
            Self::Slash => "slash",
            Self::LBracket => "lbracket",
            Self::RBracket => "rbracket",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyStroke {
    pub ctrl: bool,
    pub alt: bool,
    pub logo: bool,
    pub shift: bool,
    pub key: KeyCode,
}

const DIGIT_KEYS: [KeyCode; 9] = [
    KeyCode::Key1,
    KeyCode::Key2,
    KeyCode::Key3,
    KeyCode::Key4,
    KeyCode::Key5,
    KeyCode::Key6,
    KeyCode::Key7,
    KeyCode::Key8,
    KeyCode::Key9,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteDecision {
    ToggleMode,
    EnterContentInput,
    ToggleOverview,
    ExitOverview,
    FocusRelativeKoma(isize),
    MoveFocusedKoma(isize),
    MoveFocusedKomaToSheet(isize),
    ResizeFocusedKoma(isize),
    ContentZoom(i8),
    CycleWidthPreset,
    ApplyWidthPreset(usize),
    EnterWidthMode,
    ToggleMaximizeFocusedKoma,
    CenterFocusedKoma,
    OverviewZoom(isize),
    OverviewZoomReset,
    SwitchSheet(usize),
    SwitchSheetRelative(isize, bool),
    MoveCurrentSheet(isize),
    AddSheet,
    OpenNewSheetPrompt,
    CloseCurrentSheet,
    OpenKomaPrompt,
    OpenSaveSheetPresetPrompt,
    OpenPrivateWorkspace,
    NewProfile,
    SwitchProfile,
    ShowDefaultBrowser,
    SetDefaultBrowser,
    InstallKomaSkill,
    OpenDevTools,
    EditFocusedUrl,
    RenameFocusedKoma,
    RenameCurrentSheet,
    CreateTerminal,
    DuplicateFocusedKoma,
    CloseFocusedKoma,
    CloseFocusedKomaFocusLeft,
    ReopenClosedKoma,
    ReloadFocusedWeb,
    ToggleVimium,
    ReloadConfig,
    ScreenshotFocusedKoma,
    CopyFocusedKomaScreenshot,
    CopyFocusedKomaId,
    CopyCurrentSheetId,
    HistoryBackFocusedWeb,
    HistoryForwardFocusedWeb,
    ToggleDrawer,
    StowFocusedToDrawer,
    DrawerRestore,
    ToggleNotifications,
    ToggleStatus,
    ToggleShortcuts,
    ToggleSheetMenu,
}

/// Target of a keybinding: either a built-in action or a `:...` Palette input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeybindingAction {
    Route(RouteDecision),
    PaletteInput(String),
}

/// User-configured keybinding overrides (`None` unbinds a default shortcut).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keybindings {
    pub global: HashMap<KeyStroke, Option<KeybindingAction>>,
    pub koma: HashMap<KeyStroke, Option<KeybindingAction>>,
    pub overview: HashMap<KeyStroke, Option<KeybindingAction>>,
}

pub const PRIMARY_IS_LOGO: bool = cfg!(target_os = "macos");

pub fn parse_key_stroke(spec: &str) -> Result<KeyStroke, String> {
    parse_key_stroke_with_primary(spec, PRIMARY_IS_LOGO)
}

pub fn parse_key_stroke_with_primary(
    spec: &str,
    primary_is_logo: bool,
) -> Result<KeyStroke, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Keybinding cannot be empty".into());
    }
    let parts: Vec<&str> = trimmed.split('+').collect();
    if parts.iter().any(|p| p.trim().is_empty()) {
        return Err(format!("Invalid keybinding syntax: {spec}"));
    }

    let mut stroke = KeyStroke::default();
    for modifier in &parts[..parts.len() - 1] {
        match modifier.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => stroke.ctrl = true,
            "alt" | "opt" | "option" => stroke.alt = true,
            "super" | "cmd" | "logo" | "win" => stroke.logo = true,
            "shift" => stroke.shift = true,
            "mod" | "primary" => {
                if primary_is_logo {
                    stroke.logo = true;
                } else {
                    stroke.ctrl = true;
                }
            }
            other => return Err(format!("Unknown modifier '{other}' in '{spec}'")),
        }
    }

    let raw_key = parts[parts.len() - 1].trim();
    if (raw_key.len() == 1 && raw_key.as_bytes()[0].is_ascii_uppercase()) || raw_key == "?" {
        stroke.shift = true;
    }
    let name = raw_key.to_ascii_lowercase();
    stroke.key =
        KeyCode::from_name(&name).ok_or_else(|| format!("Unknown key '{raw_key}' in '{spec}'"))?;
    Ok(stroke)
}

pub fn parse_action(name: &str) -> Result<Option<KeybindingAction>, String> {
    let trimmed = name.trim();
    if let Some(rest) = trimmed.strip_prefix(':') {
        if rest.trim().is_empty() {
            return Err("Keybinding command cannot be empty".into());
        }
        return Ok(Some(KeybindingAction::PaletteInput(trimmed.to_string())));
    }
    let decision = match trimmed {
        "none" => return Ok(None),
        "toggle_mode" => RouteDecision::ToggleMode,
        "enter_content_input" => RouteDecision::EnterContentInput,
        "toggle_overview" => RouteDecision::ToggleOverview,
        "exit_overview" => RouteDecision::ExitOverview,
        "focus_prev_koma" => RouteDecision::FocusRelativeKoma(-1),
        "focus_next_koma" => RouteDecision::FocusRelativeKoma(1),
        "move_prev_koma" => RouteDecision::MoveFocusedKoma(-1),
        "move_next_koma" => RouteDecision::MoveFocusedKoma(1),
        "prev_sheet" => RouteDecision::SwitchSheetRelative(-1, false),
        "next_sheet" => RouteDecision::SwitchSheetRelative(1, false),
        "prev_sheet_wrap" => RouteDecision::SwitchSheetRelative(-1, true),
        "next_sheet_wrap" => RouteDecision::SwitchSheetRelative(1, true),
        "move_prev_sheet" => RouteDecision::MoveFocusedKomaToSheet(-1),
        "move_next_sheet" => RouteDecision::MoveFocusedKomaToSheet(1),
        "move_sheet_up" => RouteDecision::MoveCurrentSheet(-1),
        "move_sheet_down" => RouteDecision::MoveCurrentSheet(1),
        "sheet_1" => RouteDecision::SwitchSheet(0),
        "sheet_2" => RouteDecision::SwitchSheet(1),
        "sheet_3" => RouteDecision::SwitchSheet(2),
        "sheet_4" => RouteDecision::SwitchSheet(3),
        "sheet_5" => RouteDecision::SwitchSheet(4),
        "sheet_6" => RouteDecision::SwitchSheet(5),
        "sheet_7" => RouteDecision::SwitchSheet(6),
        "sheet_8" => RouteDecision::SwitchSheet(7),
        "sheet_9" => RouteDecision::SwitchSheet(8),
        "narrow_koma" => RouteDecision::ResizeFocusedKoma(-1),
        "widen_koma" => RouteDecision::ResizeFocusedKoma(1),
        "cycle_width" => RouteDecision::CycleWidthPreset,
        "enter_width_mode" => RouteDecision::EnterWidthMode,
        "toggle_maximize" => RouteDecision::ToggleMaximizeFocusedKoma,
        "center_koma" => RouteDecision::CenterFocusedKoma,
        "overview_zoom_in" => RouteDecision::OverviewZoom(1),
        "overview_zoom_out" => RouteDecision::OverviewZoom(-1),
        "overview_zoom_reset" => RouteDecision::OverviewZoomReset,
        "new_sheet" => RouteDecision::AddSheet,
        "close_sheet" => RouteDecision::CloseCurrentSheet,
        "open_palette" => RouteDecision::OpenKomaPrompt,
        "save_sheet_preset" => RouteDecision::OpenSaveSheetPresetPrompt,
        "new_private_workspace" => RouteDecision::OpenPrivateWorkspace,
        "open_devtools" => RouteDecision::OpenDevTools,
        "edit_url" => RouteDecision::EditFocusedUrl,
        "rename_koma" => RouteDecision::RenameFocusedKoma,
        "rename_sheet" => RouteDecision::RenameCurrentSheet,
        "new_terminal" => RouteDecision::CreateTerminal,
        "duplicate_koma" => RouteDecision::DuplicateFocusedKoma,
        "close_koma" => RouteDecision::CloseFocusedKoma,
        "close_koma_focus_left" => RouteDecision::CloseFocusedKomaFocusLeft,
        "reopen_koma" => RouteDecision::ReopenClosedKoma,
        "reload_web" => RouteDecision::ReloadFocusedWeb,
        "toggle_vimium" => RouteDecision::ToggleVimium,
        "reload_config" => RouteDecision::ReloadConfig,
        "screenshot_koma" => RouteDecision::ScreenshotFocusedKoma,
        "copy_koma_screenshot" => RouteDecision::CopyFocusedKomaScreenshot,
        "copy_koma_id" => RouteDecision::CopyFocusedKomaId,
        "copy_sheet_id" => RouteDecision::CopyCurrentSheetId,
        "web_back" => RouteDecision::HistoryBackFocusedWeb,
        "web_forward" => RouteDecision::HistoryForwardFocusedWeb,
        "toggle_drawer" => RouteDecision::ToggleDrawer,
        "stow_drawer" => RouteDecision::StowFocusedToDrawer,
        "restore_drawer" => RouteDecision::DrawerRestore,
        "toggle_notifications" => RouteDecision::ToggleNotifications,
        "toggle_status" => RouteDecision::ToggleStatus,
        "toggle_shortcuts" => RouteDecision::ToggleShortcuts,
        "toggle_sheet_menu" => RouteDecision::ToggleSheetMenu,
        other => return Err(format!("Unknown keybinding action '{other}'")),
    };
    Ok(Some(KeybindingAction::Route(decision)))
}

pub const ACTION_LABELS: &[(RouteDecision, &str)] = &[
    (RouteDecision::ToggleMode, "Toggle Koma Mode"),
    (RouteDecision::EnterContentInput, "Enter Content Input"),
    (RouteDecision::ToggleOverview, "Toggle Overview"),
    (RouteDecision::ExitOverview, "Exit Overview"),
    (RouteDecision::FocusRelativeKoma(-1), "Focus previous Koma"),
    (RouteDecision::FocusRelativeKoma(1), "Focus next Koma"),
    (RouteDecision::MoveFocusedKoma(-1), "Move Koma left"),
    (RouteDecision::MoveFocusedKoma(1), "Move Koma right"),
    (
        RouteDecision::MoveFocusedKomaToSheet(-1),
        "Move Koma to previous Sheet",
    ),
    (
        RouteDecision::MoveFocusedKomaToSheet(1),
        "Move Koma to next Sheet",
    ),
    (
        RouteDecision::SwitchSheetRelative(-1, false),
        "Previous Sheet",
    ),
    (RouteDecision::SwitchSheetRelative(1, false), "Next Sheet"),
    (
        RouteDecision::SwitchSheetRelative(-1, true),
        "Previous Sheet (wrap)",
    ),
    (
        RouteDecision::SwitchSheetRelative(1, true),
        "Next Sheet (wrap)",
    ),
    (RouteDecision::MoveCurrentSheet(-1), "Move Sheet up"),
    (RouteDecision::MoveCurrentSheet(1), "Move Sheet down"),
    (RouteDecision::SwitchSheet(0), "Switch to Sheet 1"),
    (RouteDecision::SwitchSheet(1), "Switch to Sheet 2"),
    (RouteDecision::SwitchSheet(2), "Switch to Sheet 3"),
    (RouteDecision::SwitchSheet(3), "Switch to Sheet 4"),
    (RouteDecision::SwitchSheet(4), "Switch to Sheet 5"),
    (RouteDecision::SwitchSheet(5), "Switch to Sheet 6"),
    (RouteDecision::SwitchSheet(6), "Switch to Sheet 7"),
    (RouteDecision::SwitchSheet(7), "Switch to Sheet 8"),
    (RouteDecision::SwitchSheet(8), "Switch to Sheet 9"),
    (RouteDecision::ResizeFocusedKoma(-1), "Narrow Koma"),
    (RouteDecision::ResizeFocusedKoma(1), "Widen Koma"),
    (RouteDecision::ContentZoom(1), "Zoom in"),
    (RouteDecision::ContentZoom(-1), "Zoom out"),
    (RouteDecision::ContentZoom(0), "Reset zoom"),
    (RouteDecision::CycleWidthPreset, "Cycle width preset"),
    (RouteDecision::EnterWidthMode, "Width Mode"),
    (
        RouteDecision::ToggleMaximizeFocusedKoma,
        "Toggle maximize Koma",
    ),
    (RouteDecision::CenterFocusedKoma, "Center Koma"),
    (RouteDecision::OverviewZoom(1), "Overview zoom in"),
    (RouteDecision::OverviewZoom(-1), "Overview zoom out"),
    (RouteDecision::OverviewZoomReset, "Overview zoom reset"),
    (RouteDecision::AddSheet, "New Sheet"),
    (RouteDecision::OpenNewSheetPrompt, "New Sheet (named)"),
    (RouteDecision::CloseCurrentSheet, "Close Sheet"),
    (RouteDecision::OpenKomaPrompt, "Open Palette"),
    (
        RouteDecision::OpenSaveSheetPresetPrompt,
        "Save Sheet Preset",
    ),
    (RouteDecision::OpenPrivateWorkspace, "New Private Workspace"),
    (RouteDecision::OpenDevTools, "Open DevTools"),
    (RouteDecision::EditFocusedUrl, "Edit URL"),
    (RouteDecision::RenameFocusedKoma, "Rename Koma"),
    (RouteDecision::RenameCurrentSheet, "Rename Sheet"),
    (RouteDecision::CreateTerminal, "New Terminal Koma"),
    (RouteDecision::DuplicateFocusedKoma, "Duplicate Koma"),
    (RouteDecision::CloseFocusedKoma, "Close Koma"),
    (
        RouteDecision::CloseFocusedKomaFocusLeft,
        "Close Koma (focus left)",
    ),
    (RouteDecision::ReopenClosedKoma, "Reopen closed Koma"),
    (RouteDecision::ReloadFocusedWeb, "Reload Web Koma"),
    (RouteDecision::ToggleVimium, "Toggle Vimium"),
    (RouteDecision::ReloadConfig, "Reload config"),
    (RouteDecision::ScreenshotFocusedKoma, "Screenshot Koma"),
    (
        RouteDecision::CopyFocusedKomaScreenshot,
        "Copy Koma screenshot",
    ),
    (RouteDecision::CopyFocusedKomaId, "Copy Koma ID"),
    (RouteDecision::CopyCurrentSheetId, "Copy Sheet ID"),
    (RouteDecision::HistoryBackFocusedWeb, "Web back"),
    (RouteDecision::HistoryForwardFocusedWeb, "Web forward"),
    (RouteDecision::ToggleDrawer, "Toggle Drawer"),
    (RouteDecision::StowFocusedToDrawer, "Stow Koma to Drawer"),
    (RouteDecision::DrawerRestore, "Restore from Drawer"),
    (RouteDecision::ToggleNotifications, "Toggle Notifications"),
    (RouteDecision::ToggleStatus, "Toggle Status"),
    (RouteDecision::ToggleShortcuts, "Show shortcuts"),
    (RouteDecision::ToggleSheetMenu, "Toggle Sheet menu"),
];

pub fn action_label(decision: RouteDecision) -> Option<&'static str> {
    ACTION_LABELS
        .iter()
        .find(|(candidate, _)| *candidate == decision)
        .map(|(_, label)| *label)
}

fn format_key_stroke(stroke: KeyStroke) -> String {
    if !stroke.ctrl && !stroke.alt && !stroke.logo && stroke.shift && stroke.key == KeyCode::Slash {
        return "?".to_string();
    }
    let mut parts: Vec<&'static str> = Vec::new();
    if stroke.ctrl {
        parts.push("ctrl");
    }
    if stroke.alt {
        parts.push("alt");
    }
    if stroke.shift {
        parts.push("shift");
    }
    if stroke.logo {
        parts.push("cmd");
    }
    let Some(key) = stroke.key.name() else {
        return String::new();
    };
    parts.push(key);
    parts.join("+").to_ascii_lowercase()
}

fn keybinding_action_label(action: &KeybindingAction) -> Option<String> {
    match action {
        KeybindingAction::Route(decision) => action_label(*decision).map(str::to_owned),
        KeybindingAction::PaletteInput(input) => Some(input.clone()),
    }
}

fn append_scope_entries(
    out: &mut Vec<String>,
    heading: &str,
    defaults: &[DefaultBinding],
    overrides: &HashMap<KeyStroke, Option<KeybindingAction>>,
) {
    out.push(format!("# {heading}"));
    for binding in defaults.iter().filter(|b| b.shown) {
        let label = match overrides.get(&binding.stroke) {
            Some(Some(custom)) => keybinding_action_label(custom),
            Some(None) => continue,
            None => action_label(binding.action).map(str::to_owned),
        };
        if let Some(label) = label {
            let chord = format_key_stroke(binding.stroke);
            if !chord.is_empty() {
                out.push(format!("{label} = {chord}"));
            }
        }
    }
    let mut extras: Vec<(String, String)> = overrides
        .iter()
        .filter(|(stroke, _)| !defaults.iter().any(|d| d.shown && &d.stroke == *stroke))
        .filter_map(|(stroke, action)| {
            let label = keybinding_action_label(action.as_ref()?)?;
            let chord = format_key_stroke(*stroke);
            (!chord.is_empty()).then_some((chord, label))
        })
        .collect();
    extras.sort();
    for (chord, label) in extras {
        out.push(format!("{label} = {chord}"));
    }
}

fn effective_scope_chords(
    defaults: Vec<DefaultBinding>,
    overrides: &HashMap<KeyStroke, Option<KeybindingAction>>,
) -> Vec<(String, KeybindingAction)> {
    // Sort priority: 0 = user override, 1 = default shown, 2 = default alias.
    let mut active: HashMap<KeyStroke, (u8, KeybindingAction)> = defaults
        .into_iter()
        .map(|binding| {
            let priority = if binding.shown { 1 } else { 2 };
            (
                binding.stroke,
                (priority, KeybindingAction::Route(binding.action)),
            )
        })
        .collect();
    for (&stroke, action) in overrides {
        if let Some(action) = action {
            active.insert(stroke, (0, action.clone()));
        } else {
            active.remove(&stroke);
        }
    }
    let mut chords: Vec<_> = active
        .into_iter()
        .map(|(stroke, (priority, action))| (priority, format_key_stroke(stroke), action))
        .collect();
    chords.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    chords
        .into_iter()
        .map(|(_, chord, action)| (chord, action))
        .collect()
}

/// Effective Workspace-wide bindings for native menus and `before-input-event`.
/// A configured chord replaces the default at that chord; `none` removes it.
pub fn effective_global_chords(bindings: &Keybindings) -> Vec<(String, KeybindingAction)> {
    effective_global_chords_with_primary(bindings, PRIMARY_IS_LOGO)
}

fn effective_global_chords_with_primary(
    bindings: &Keybindings,
    primary_is_logo: bool,
) -> Vec<(String, KeybindingAction)> {
    effective_scope_chords(default_global_bindings(primary_is_logo), &bindings.global)
}

pub fn effective_koma_chords(bindings: &Keybindings) -> Vec<(String, KeybindingAction)> {
    effective_scope_chords(default_koma_bindings(), &bindings.koma)
}

pub fn effective_overview_chords(bindings: &Keybindings) -> Vec<(String, KeybindingAction)> {
    effective_scope_chords(default_overview_bindings(), &bindings.overview)
}

pub fn effective_width_chords() -> Vec<(String, KeybindingAction)> {
    effective_scope_chords(default_width_bindings(), &HashMap::new())
}

/// Builds `ShortcutHelp` lines (`# Heading` / `Label = chord`) reflecting `bindings`.
pub fn shortcut_help_entries(bindings: &Keybindings) -> Vec<String> {
    shortcut_help_entries_with_primary(bindings, PRIMARY_IS_LOGO)
}

pub fn shortcut_help_entries_with_primary(
    bindings: &Keybindings,
    primary_is_logo: bool,
) -> Vec<String> {
    let mut entries = Vec::new();
    append_scope_entries(
        &mut entries,
        "Global",
        &default_global_bindings(primary_is_logo),
        &bindings.global,
    );
    append_scope_entries(
        &mut entries,
        "Koma Mode",
        &default_koma_bindings(),
        &bindings.koma,
    );
    append_scope_entries(
        &mut entries,
        "Overview",
        &default_overview_bindings(),
        &bindings.overview,
    );
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord_map(chords: Vec<(String, KeybindingAction)>) -> HashMap<String, RouteDecision> {
        chords
            .into_iter()
            .filter_map(|(chord, action)| match action {
                KeybindingAction::Route(decision) => Some((chord, decision)),
                KeybindingAction::PaletteInput(_) => None,
            })
            .collect()
    }

    #[test]
    fn effective_global_chords_mirror_primary_modifier_per_platform() {
        let mac = chord_map(effective_global_chords_with_primary(
            &Keybindings::default(),
            true,
        ));
        let linux = chord_map(effective_global_chords_with_primary(
            &Keybindings::default(),
            false,
        ));

        assert_eq!(mac.get("ctrl+comma"), Some(&RouteDecision::ToggleMode));
        assert_eq!(mac.get("cmd+t"), Some(&RouteDecision::OpenKomaPrompt));
        assert_eq!(mac.get("ctrl+t"), None);
        assert_eq!(
            mac.get("alt+cmd+left"),
            Some(&RouteDecision::FocusRelativeKoma(-1))
        );
        assert_eq!(
            mac.get("alt+shift+cmd+down"),
            Some(&RouteDecision::MoveFocusedKomaToSheet(1))
        );
        assert_eq!(mac.get("alt+cmd+2"), Some(&RouteDecision::SwitchSheet(1)));
        assert_eq!(
            mac.get("shift+cmd+s"),
            Some(&RouteDecision::ToggleSheetMenu)
        );
        assert_eq!(mac.get("alt+cmd+i"), Some(&RouteDecision::OpenDevTools));
        assert_eq!(mac.get("cmd+equals"), Some(&RouteDecision::ContentZoom(1)));
        assert_eq!(mac.get("cmd+plus"), Some(&RouteDecision::ContentZoom(1)));
        assert_eq!(mac.get("cmd+minus"), Some(&RouteDecision::ContentZoom(-1)));
        assert_eq!(mac.get("cmd+0"), Some(&RouteDecision::ContentZoom(0)));

        assert_eq!(linux.get("ctrl+t"), Some(&RouteDecision::OpenKomaPrompt));
        assert_eq!(
            linux.get("ctrl+alt+right"),
            Some(&RouteDecision::FocusRelativeKoma(1))
        );
        assert_eq!(
            linux.get("ctrl+alt+up"),
            Some(&RouteDecision::SwitchSheetRelative(-1, false))
        );
    }

    #[test]
    fn effective_koma_overview_and_width_chords_cover_defaults_and_jis_plus() {
        let koma = chord_map(effective_koma_chords(&Keybindings::default()));
        assert_eq!(koma.get("w"), Some(&RouteDecision::EnterWidthMode));
        assert_eq!(
            koma.get("f"),
            Some(&RouteDecision::ToggleMaximizeFocusedKoma)
        );
        assert_eq!(koma.get("c"), Some(&RouteDecision::CenterFocusedKoma));
        assert_eq!(koma.get("r"), Some(&RouteDecision::RenameFocusedKoma));
        assert_eq!(
            koma.get("shift+r"),
            Some(&RouteDecision::RenameCurrentSheet)
        );
        assert_eq!(koma.get("tab"), Some(&RouteDecision::ToggleDrawer));
        assert_eq!(koma.get("a"), Some(&RouteDecision::StowFocusedToDrawer));
        assert_eq!(koma.get("m"), Some(&RouteDecision::ToggleNotifications));
        assert_eq!(koma.get("g"), Some(&RouteDecision::ToggleStatus));
        assert_eq!(koma.get("s"), Some(&RouteDecision::ScreenshotFocusedKoma));
        assert_eq!(
            koma.get("ctrl+s"),
            Some(&RouteDecision::CopyFocusedKomaScreenshot)
        );
        assert_eq!(koma.get("y"), Some(&RouteDecision::CopyFocusedKomaId));
        assert_eq!(
            koma.get("shift+y"),
            Some(&RouteDecision::CopyCurrentSheetId)
        );
        assert_eq!(koma.get("shift+i"), Some(&RouteDecision::OpenDevTools));
        assert_eq!(koma.get("i"), Some(&RouteDecision::EnterContentInput));
        assert_eq!(koma.get("?"), Some(&RouteDecision::ToggleShortcuts));
        assert_eq!(koma.get("0"), None);

        let overview = chord_map(effective_overview_chords(&Keybindings::default()));
        assert_eq!(
            overview.get("j"),
            Some(&RouteDecision::SwitchSheetRelative(1, false))
        );
        assert_eq!(
            overview.get("shift+k"),
            Some(&RouteDecision::MoveFocusedKomaToSheet(-1))
        );
        assert_eq!(overview.get("0"), Some(&RouteDecision::OverviewZoomReset));
        assert_eq!(overview.get("esc"), Some(&RouteDecision::ExitOverview));

        let width = chord_map(effective_width_chords());
        assert_eq!(width.get("1"), Some(&RouteDecision::ApplyWidthPreset(0)));
        assert_eq!(width.get("9"), Some(&RouteDecision::ApplyWidthPreset(8)));
        assert_eq!(width.get("w"), Some(&RouteDecision::CycleWidthPreset));
        assert_eq!(width.get("r"), Some(&RouteDecision::CycleWidthPreset));
        assert_eq!(
            width.get("f"),
            Some(&RouteDecision::ToggleMaximizeFocusedKoma)
        );
        assert_eq!(width.get("c"), Some(&RouteDecision::CenterFocusedKoma));
        assert_eq!(
            width.get("minus"),
            Some(&RouteDecision::ResizeFocusedKoma(-1))
        );
        assert_eq!(width.get("esc"), Some(&RouteDecision::EnterContentInput));
        assert_eq!(width.get("enter"), Some(&RouteDecision::EnterContentInput));
        assert_eq!(width.get("i"), Some(&RouteDecision::EnterContentInput));

        // US and JIS '+' aliases are emitted consistently across Koma, Overview, and Width modes.
        for chord in [
            "equals",
            "shift+equals",
            "plus",
            "shift+semicolon",
            "shift+minus",
        ] {
            assert_eq!(koma.get(chord), Some(&RouteDecision::ResizeFocusedKoma(1)));
            assert_eq!(overview.get(chord), Some(&RouteDecision::OverviewZoom(1)));
            assert_eq!(width.get(chord), Some(&RouteDecision::ResizeFocusedKoma(1)));
        }
    }

    #[test]
    fn parses_cross_platform_key_strokes_and_applies_overrides_and_unbinds() {
        assert_eq!(
            parse_key_stroke_with_primary("mod+shift+t", true).unwrap(),
            KeyStroke {
                logo: true,
                shift: true,
                key: KeyCode::KeyT,
                ..Default::default()
            }
        );
        assert_eq!(
            parse_key_stroke_with_primary("mod+shift+t", false).unwrap(),
            KeyStroke {
                ctrl: true,
                shift: true,
                key: KeyCode::KeyT,
                ..Default::default()
            }
        );
        assert_eq!(
            parse_key_stroke("opt+left").unwrap(),
            parse_key_stroke("Alt+Left").unwrap()
        );
        assert_eq!(
            parse_key_stroke("X").unwrap(),
            KeyStroke {
                shift: true,
                key: KeyCode::KeyX,
                ..Default::default()
            }
        );
        assert_eq!(
            parse_key_stroke("?").unwrap(),
            KeyStroke {
                shift: true,
                key: KeyCode::Slash,
                ..Default::default()
            }
        );
        assert!(parse_key_stroke("").is_err());
        assert!(parse_key_stroke("ctrl++").is_err());
        assert!(parse_key_stroke("hyper+a").is_err());

        assert_eq!(
            parse_action("copy_koma_id"),
            Ok(Some(KeybindingAction::Route(
                RouteDecision::CopyFocusedKomaId
            )))
        );
        assert_eq!(
            parse_action("copy_sheet_id"),
            Ok(Some(KeybindingAction::Route(
                RouteDecision::CopyCurrentSheetId
            )))
        );
        assert_eq!(
            parse_action("toggle_sheet_menu"),
            Ok(Some(KeybindingAction::Route(
                RouteDecision::ToggleSheetMenu
            )))
        );
        assert_eq!(
            parse_action(":zmx-new"),
            Ok(Some(KeybindingAction::PaletteInput(":zmx-new".into())))
        );
        assert_eq!(
            parse_action(" :terminal ~ zmx attach work "),
            Ok(Some(KeybindingAction::PaletteInput(
                ":terminal ~ zmx attach work".into()
            )))
        );
        assert!(parse_action(":").is_err());
        assert!(parse_action(":   ").is_err());
        assert_eq!(parse_action("none"), Ok(None));

        let mut bindings = Keybindings::default();
        let alt_left = parse_key_stroke("alt+left").unwrap();
        let cmd_w = parse_key_stroke_with_primary("mod+w", true).unwrap();
        let cmd_shift_t = parse_key_stroke_with_primary("mod+shift+t", true).unwrap();
        let key_y = parse_key_stroke("y").unwrap();
        let key_x = parse_key_stroke("x").unwrap();
        bindings.global.insert(
            alt_left,
            Some(KeybindingAction::Route(RouteDecision::FocusRelativeKoma(
                -1,
            ))),
        );
        bindings.global.insert(cmd_w, None);
        bindings.global.insert(
            cmd_shift_t,
            Some(KeybindingAction::PaletteInput(":zmx-new".into())),
        );
        bindings.koma.insert(
            key_y,
            Some(KeybindingAction::Route(RouteDecision::DuplicateFocusedKoma)),
        );
        bindings.koma.insert(key_x, None);

        let global = chord_map(effective_global_chords_with_primary(&bindings, true));
        assert_eq!(
            global.get("alt+left"),
            Some(&RouteDecision::FocusRelativeKoma(-1))
        );
        assert_eq!(global.get("cmd+w"), None);
        assert_eq!(global.get("shift+cmd+t"), None);

        let global_vec = effective_global_chords_with_primary(&bindings, true);
        let focus_prev_chords: Vec<_> = global_vec
            .iter()
            .filter(|(_, action)| {
                *action == KeybindingAction::Route(RouteDecision::FocusRelativeKoma(-1))
            })
            .map(|(chord, _)| chord.as_str())
            .collect();
        assert_eq!(focus_prev_chords, ["alt+left", "alt+cmd+left"]);
        assert!(global_vec.iter().any(|(chord, action)| {
            chord == "shift+cmd+t" && *action == KeybindingAction::PaletteInput(":zmx-new".into())
        }));

        let koma = chord_map(effective_koma_chords(&bindings));
        assert_eq!(koma.get("y"), Some(&RouteDecision::DuplicateFocusedKoma));
        assert_eq!(koma.get("x"), None);
    }

    #[test]
    fn shortcut_help_reflects_platform_and_overrides() {
        let mut bindings = Keybindings::default();
        bindings.global.insert(
            parse_key_stroke_with_primary("mod+shift+t", true).unwrap(),
            Some(KeybindingAction::PaletteInput(":zmx-new".into())),
        );
        bindings.koma.insert(parse_key_stroke("?").unwrap(), None);
        bindings.koma.insert(
            parse_key_stroke("y").unwrap(),
            Some(KeybindingAction::Route(RouteDecision::ToggleShortcuts)),
        );
        let mac = shortcut_help_entries_with_primary(&bindings, true);
        assert!(mac.iter().any(|l| l == "# Global"));
        assert!(mac.iter().any(|l| l == "Open Palette = cmd+t"));
        assert!(mac.iter().any(|l| l == ":zmx-new = shift+cmd+t"));
        assert!(!mac.iter().any(|l| l == "New Terminal Koma = shift+cmd+t"));
        assert!(mac.iter().any(|l| l == "# Koma Mode"));
        assert!(!mac.iter().any(|l| l == "Show shortcuts = ?"));
        assert!(mac.iter().any(|l| l == "Show shortcuts = y"));

        let linux = shortcut_help_entries_with_primary(&Keybindings::default(), false);
        assert!(linux.iter().any(|l| l == "Open Palette = ctrl+t"));
        assert!(linux.iter().any(|l| l == "Show shortcuts = ?"));
    }
}
