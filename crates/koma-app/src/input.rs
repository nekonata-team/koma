//! Pure keyboard routing decisions for Content Input, Koma Mode, and Prompt input.

use std::collections::HashMap;

use koma_core::model::InputMode;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Key {
    Comma,
    Space,
    Tab,
    Escape,
    Return,
    Minus,
    Equals,
    Plus,
    Semicolon,
    Slash,
    BracketLeft,
    BracketRight,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Digit(u8),
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    #[default]
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    None,
    Prompt,
    Drawer,
    Notifications,
    Status,
    Shortcuts,
    Width,
    SheetMenu,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyStroke {
    pub ctrl: bool,
    pub alt: bool,
    pub logo: bool,
    pub shift: bool,
    pub key: Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteDecision {
    Forward,
    Consume,
    ToggleMode,
    EnterContentInput,
    ToggleOverview,
    ExitOverview,
    ClosePrompt,
    FocusRelativeKoma(isize),
    MoveFocusedKoma(isize),
    MoveFocusedKomaToSheet(isize),
    ResizeFocusedKoma(isize),
    ContentZoom(i8),
    CycleWidthPreset,
    ApplyWidthPreset(usize),
    EnterWidthMode,
    ExitWidthMode,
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
    #[cfg(target_os = "macos")]
    ShowDefaultBrowser,
    #[cfg(target_os = "macos")]
    SetDefaultBrowser,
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
    ToggleNotifications,
    ToggleStatus,
    ToggleShortcuts,
    ToggleSheetMenu,
    SheetMenuSelect(isize),
    SheetMenuMove(isize),
    DrawerSelect(isize),
    DrawerPlace,
    DrawerDiscard,
    DrawerRestore,
    NotificationSelect(isize),
    NotificationFocusSource,
    NotificationToggleRead,
    StatusSelect(isize),
    StatusFocusSource,
}

/// User-configured keybinding overrides (`None` unbinds a default shortcut).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keybindings {
    pub global: HashMap<KeyStroke, Option<RouteDecision>>,
    pub koma: HashMap<KeyStroke, Option<RouteDecision>>,
    pub overview: HashMap<KeyStroke, Option<RouteDecision>>,
}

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
    stroke.key = match raw_key.to_ascii_lowercase().as_str() {
        "comma" | "," => Key::Comma,
        "space" => Key::Space,
        "tab" => Key::Tab,
        "esc" | "escape" => Key::Escape,
        "enter" | "return" => Key::Return,
        "minus" | "-" => Key::Minus,
        "equal" | "equals" | "=" => Key::Equals,
        "plus" => Key::Plus,
        "semicolon" | ";" => Key::Semicolon,
        "slash" | "/" | "?" => Key::Slash,
        "bracket_left" | "[" => Key::BracketLeft,
        "bracket_right" | "]" => Key::BracketRight,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "home" => Key::Home,
        "end" => Key::End,
        "0" => Key::Digit(0),
        "1" => Key::Digit(1),
        "2" => Key::Digit(2),
        "3" => Key::Digit(3),
        "4" => Key::Digit(4),
        "5" => Key::Digit(5),
        "6" => Key::Digit(6),
        "7" => Key::Digit(7),
        "8" => Key::Digit(8),
        "9" => Key::Digit(9),
        "a" => Key::A,
        "b" => Key::B,
        "c" => Key::C,
        "d" => Key::D,
        "e" => Key::E,
        "f" => Key::F,
        "g" => Key::G,
        "h" => Key::H,
        "i" => Key::I,
        "j" => Key::J,
        "k" => Key::K,
        "l" => Key::L,
        "m" => Key::M,
        "n" => Key::N,
        "o" => Key::O,
        "p" => Key::P,
        "q" => Key::Q,
        "r" => Key::R,
        "s" => Key::S,
        "t" => Key::T,
        "u" => Key::U,
        "v" => Key::V,
        "w" => Key::W,
        "x" => Key::X,
        "y" => Key::Y,
        "z" => Key::Z,
        other => return Err(format!("Unknown key '{other}' in '{spec}'")),
    };
    Ok(stroke)
}

pub fn parse_action(name: &str) -> Result<Option<RouteDecision>, String> {
    let decision = match name.trim() {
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
    Ok(Some(decision))
}

/// Decides how a key press is handled without UI side effects.
pub fn route_key(mode: InputMode, prompt_open: bool, stroke: KeyStroke) -> RouteDecision {
    let overlay = if prompt_open {
        OverlayKind::Prompt
    } else {
        OverlayKind::None
    };
    route_key_with_overlay(mode, overlay, stroke)
}

pub fn route_key_with_overlay(
    mode: InputMode,
    overlay: OverlayKind,
    stroke: KeyStroke,
) -> RouteDecision {
    route_key_with_bindings(mode, overlay, stroke, &Keybindings::default())
}

pub fn route_key_with_bindings(
    mode: InputMode,
    overlay: OverlayKind,
    stroke: KeyStroke,
    bindings: &Keybindings,
) -> RouteDecision {
    match overlay {
        OverlayKind::Prompt => {
            return match stroke.key {
                Key::Escape => RouteDecision::ClosePrompt,
                _ => RouteDecision::Forward,
            };
        }
        OverlayKind::Drawer => return route_drawer_overlay(stroke),
        OverlayKind::Notifications => return route_notifications_overlay(stroke),
        OverlayKind::Status => return route_status_overlay(stroke),
        OverlayKind::Shortcuts => {
            return match stroke.key {
                Key::Escape => RouteDecision::ToggleShortcuts,
                _ => RouteDecision::Forward,
            };
        }
        OverlayKind::Width => return route_width_mode(stroke),
        OverlayKind::SheetMenu => return route_sheet_menu_overlay(stroke, bindings),
        OverlayKind::None => {}
    }

    match bindings.global.get(&stroke) {
        Some(Some(decision)) => return *decision,
        Some(None) => {}
        None => {
            if let Some(global) = route_global(stroke).filter(|action| {
                mode != InputMode::Overview
                    || !matches!(
                        action,
                        RouteDecision::ContentZoom(_) | RouteDecision::ToggleSheetMenu
                    )
            }) {
                return global;
            }
        }
    }

    match mode {
        InputMode::ContentInput => RouteDecision::Forward,
        InputMode::KomaMode => match bindings.koma.get(&stroke) {
            Some(Some(decision)) => *decision,
            Some(None) => RouteDecision::Consume,
            None => route_koma_mode(stroke),
        },
        InputMode::Overview => match bindings.overview.get(&stroke) {
            Some(Some(decision)) => *decision,
            Some(None) => RouteDecision::Consume,
            None => route_overview(stroke),
        },
    }
}

fn route_drawer_overlay(stroke: KeyStroke) -> RouteDecision {
    match stroke.key {
        Key::Escape | Key::Tab => RouteDecision::ToggleDrawer,
        Key::J | Key::Down => RouteDecision::DrawerSelect(1),
        Key::K | Key::Up => RouteDecision::DrawerSelect(-1),
        Key::Return => RouteDecision::DrawerPlace,
        Key::D | Key::X => RouteDecision::DrawerDiscard,
        Key::U => RouteDecision::DrawerRestore,
        _ => RouteDecision::Consume,
    }
}

fn route_notifications_overlay(stroke: KeyStroke) -> RouteDecision {
    match stroke.key {
        Key::Escape | Key::M => RouteDecision::ToggleNotifications,
        Key::J | Key::Down => RouteDecision::NotificationSelect(1),
        Key::K | Key::Up => RouteDecision::NotificationSelect(-1),
        Key::Return => RouteDecision::NotificationFocusSource,
        Key::R => RouteDecision::NotificationToggleRead,
        _ => RouteDecision::Consume,
    }
}

fn route_status_overlay(stroke: KeyStroke) -> RouteDecision {
    match stroke.key {
        Key::Escape | Key::G => RouteDecision::ToggleStatus,
        Key::J | Key::Down => RouteDecision::StatusSelect(1),
        Key::K | Key::Up => RouteDecision::StatusSelect(-1),
        Key::Return => RouteDecision::StatusFocusSource,
        _ => RouteDecision::Consume,
    }
}

fn route_width_mode(stroke: KeyStroke) -> RouteDecision {
    match stroke.key {
        Key::Digit(n @ 1..=9) => RouteDecision::ApplyWidthPreset((n - 1) as usize),
        Key::W | Key::R => RouteDecision::CycleWidthPreset,
        Key::Minus if stroke.shift => RouteDecision::ResizeFocusedKoma(1),
        Key::Semicolon if stroke.shift => RouteDecision::ResizeFocusedKoma(1),
        Key::Equals | Key::Plus => RouteDecision::ResizeFocusedKoma(1),
        Key::Minus => RouteDecision::ResizeFocusedKoma(-1),
        Key::F => RouteDecision::ToggleMaximizeFocusedKoma,
        Key::C => RouteDecision::CenterFocusedKoma,
        Key::Escape => RouteDecision::ExitWidthMode,
        Key::Return | Key::I => RouteDecision::EnterContentInput,
        _ => RouteDecision::Consume,
    }
}

fn route_sheet_menu_overlay(stroke: KeyStroke, bindings: &Keybindings) -> RouteDecision {
    if stroke.key == Key::Escape {
        return RouteDecision::ToggleSheetMenu;
    }
    let is_toggle = match bindings.global.get(&stroke) {
        Some(Some(RouteDecision::ToggleSheetMenu)) => true,
        Some(_) => false,
        None => route_global(stroke) == Some(RouteDecision::ToggleSheetMenu),
    };
    if is_toggle {
        return RouteDecision::ToggleSheetMenu;
    }
    if !stroke.ctrl && !stroke.alt && !stroke.logo {
        if stroke.shift {
            match stroke.key {
                Key::J | Key::Down => return RouteDecision::SheetMenuMove(1),
                Key::K | Key::Up => return RouteDecision::SheetMenuMove(-1),
                _ => {}
            }
        } else {
            match stroke.key {
                Key::J | Key::Down => return RouteDecision::SheetMenuSelect(1),
                Key::K | Key::Up => return RouteDecision::SheetMenuSelect(-1),
                Key::Home => return RouteDecision::SheetMenuSelect(isize::MIN),
                Key::End => return RouteDecision::SheetMenuSelect(isize::MAX),
                Key::Return | Key::Space => return RouteDecision::Forward,
                _ => {}
            }
        }
    }
    RouteDecision::Consume
}

fn lookup_binding(bindings: &[DefaultBinding], stroke: KeyStroke) -> Option<RouteDecision> {
    bindings
        .iter()
        .find(|b| b.stroke == stroke)
        .map(|b| b.action)
}

fn route_koma_mode(stroke: KeyStroke) -> RouteDecision {
    lookup_binding(&default_koma_bindings(), stroke).unwrap_or(RouteDecision::Consume)
}

fn route_overview(stroke: KeyStroke) -> RouteDecision {
    lookup_binding(&default_overview_bindings(), stroke).unwrap_or(RouteDecision::Consume)
}

pub const PRIMARY_IS_LOGO: bool = cfg!(target_os = "macos");

fn route_global(stroke: KeyStroke) -> Option<RouteDecision> {
    route_global_with_primary(stroke, PRIMARY_IS_LOGO)
}

fn route_global_with_primary(stroke: KeyStroke, primary_is_logo: bool) -> Option<RouteDecision> {
    lookup_binding(&default_global_bindings(primary_is_logo), stroke)
}

fn action_label(decision: RouteDecision) -> Option<&'static str> {
    Some(match decision {
        RouteDecision::ToggleMode => "Toggle Koma Mode",
        RouteDecision::EnterContentInput => "Enter Content Input",
        RouteDecision::ToggleOverview => "Toggle Overview",
        RouteDecision::ExitOverview => "Exit Overview",
        RouteDecision::FocusRelativeKoma(-1) => "Focus previous Koma",
        RouteDecision::FocusRelativeKoma(1) => "Focus next Koma",
        RouteDecision::MoveFocusedKoma(-1) => "Move Koma left",
        RouteDecision::MoveFocusedKoma(1) => "Move Koma right",
        RouteDecision::MoveFocusedKomaToSheet(-1) => "Move Koma to previous Sheet",
        RouteDecision::MoveFocusedKomaToSheet(1) => "Move Koma to next Sheet",
        RouteDecision::SwitchSheetRelative(-1, false) => "Previous Sheet",
        RouteDecision::SwitchSheetRelative(1, false) => "Next Sheet",
        RouteDecision::SwitchSheetRelative(-1, true) => "Previous Sheet (wrap)",
        RouteDecision::SwitchSheetRelative(1, true) => "Next Sheet (wrap)",
        RouteDecision::MoveCurrentSheet(-1) => "Move Sheet up",
        RouteDecision::MoveCurrentSheet(1) => "Move Sheet down",
        RouteDecision::SwitchSheet(0) => "Switch to Sheet 1",
        RouteDecision::SwitchSheet(1) => "Switch to Sheet 2",
        RouteDecision::SwitchSheet(2) => "Switch to Sheet 3",
        RouteDecision::SwitchSheet(3) => "Switch to Sheet 4",
        RouteDecision::SwitchSheet(4) => "Switch to Sheet 5",
        RouteDecision::SwitchSheet(5) => "Switch to Sheet 6",
        RouteDecision::SwitchSheet(6) => "Switch to Sheet 7",
        RouteDecision::SwitchSheet(7) => "Switch to Sheet 8",
        RouteDecision::SwitchSheet(8) => "Switch to Sheet 9",
        RouteDecision::ResizeFocusedKoma(-1) => "Narrow Koma",
        RouteDecision::ResizeFocusedKoma(1) => "Widen Koma",
        RouteDecision::ContentZoom(1) => "Zoom in",
        RouteDecision::ContentZoom(-1) => "Zoom out",
        RouteDecision::ContentZoom(0) => "Reset zoom",
        RouteDecision::CycleWidthPreset => "Cycle width preset",
        RouteDecision::EnterWidthMode => "Width Mode",
        RouteDecision::ToggleMaximizeFocusedKoma => "Toggle maximize Koma",
        RouteDecision::CenterFocusedKoma => "Center Koma",
        RouteDecision::OverviewZoom(1) => "Overview zoom in",
        RouteDecision::OverviewZoom(-1) => "Overview zoom out",
        RouteDecision::OverviewZoomReset => "Overview zoom reset",
        RouteDecision::AddSheet => "New Sheet",
        RouteDecision::OpenNewSheetPrompt => "New Sheet (named)",
        RouteDecision::CloseCurrentSheet => "Close Sheet",
        RouteDecision::OpenKomaPrompt => "Open Palette",
        RouteDecision::OpenSaveSheetPresetPrompt => "Save Sheet Preset",
        RouteDecision::OpenPrivateWorkspace => "New Private Workspace",
        RouteDecision::OpenDevTools => "Open DevTools",
        RouteDecision::EditFocusedUrl => "Edit URL",
        RouteDecision::RenameFocusedKoma => "Rename Koma",
        RouteDecision::RenameCurrentSheet => "Rename Sheet",
        RouteDecision::CreateTerminal => "New Terminal Koma",
        RouteDecision::DuplicateFocusedKoma => "Duplicate Koma",
        RouteDecision::CloseFocusedKoma => "Close Koma",
        RouteDecision::CloseFocusedKomaFocusLeft => "Close Koma (focus left)",
        RouteDecision::ReopenClosedKoma => "Reopen closed Koma",
        RouteDecision::ReloadFocusedWeb => "Reload Web Koma",
        RouteDecision::ToggleVimium => "Toggle Vimium",
        RouteDecision::ReloadConfig => "Reload config",
        RouteDecision::ScreenshotFocusedKoma => "Screenshot Koma",
        RouteDecision::CopyFocusedKomaScreenshot => "Copy Koma screenshot",
        RouteDecision::CopyFocusedKomaId => "Copy Koma ID",
        RouteDecision::CopyCurrentSheetId => "Copy Sheet ID",
        RouteDecision::HistoryBackFocusedWeb => "Web back",
        RouteDecision::HistoryForwardFocusedWeb => "Web forward",
        RouteDecision::ToggleDrawer => "Toggle Drawer",
        RouteDecision::StowFocusedToDrawer => "Stow Koma to Drawer",
        RouteDecision::DrawerRestore => "Restore from Drawer",
        RouteDecision::ToggleNotifications => "Toggle Notifications",
        RouteDecision::ToggleStatus => "Toggle Status",
        RouteDecision::ToggleShortcuts => "Show shortcuts",
        RouteDecision::ToggleSheetMenu => "Toggle Sheet menu",
        _ => return None,
    })
}

fn format_key_stroke(stroke: KeyStroke) -> String {
    if !stroke.ctrl && !stroke.alt && !stroke.logo && stroke.shift && stroke.key == Key::Slash {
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
    let key = match stroke.key {
        Key::Comma => "comma",
        Key::Space => "space",
        Key::Tab => "tab",
        Key::Escape => "esc",
        Key::Return => "enter",
        Key::Minus => "minus",
        Key::Equals => "equals",
        Key::Plus => "plus",
        Key::Semicolon => "semicolon",
        Key::Slash => "slash",
        Key::BracketLeft => "lbracket",
        Key::BracketRight => "rbracket",
        Key::Left => "left",
        Key::Right => "right",
        Key::Up => "up",
        Key::Down => "down",
        Key::Home => "home",
        Key::End => "end",
        Key::Digit(0) => "0",
        Key::Digit(1) => "1",
        Key::Digit(2) => "2",
        Key::Digit(3) => "3",
        Key::Digit(4) => "4",
        Key::Digit(5) => "5",
        Key::Digit(6) => "6",
        Key::Digit(7) => "7",
        Key::Digit(8) => "8",
        Key::Digit(9) => "9",
        Key::A => "a",
        Key::B => "b",
        Key::C => "c",
        Key::D => "d",
        Key::E => "e",
        Key::F => "f",
        Key::G => "g",
        Key::H => "h",
        Key::I => "i",
        Key::J => "j",
        Key::K => "k",
        Key::L => "l",
        Key::M => "m",
        Key::N => "n",
        Key::O => "o",
        Key::P => "p",
        Key::Q => "q",
        Key::R => "r",
        Key::S => "s",
        Key::T => "t",
        Key::U => "u",
        Key::V => "v",
        Key::W => "w",
        Key::X => "x",
        Key::Y => "y",
        Key::Z => "z",
        Key::Digit(_) | Key::Other => return String::new(),
    };
    parts.push(key);
    parts.join("+")
}

fn stroke_plain(key: Key) -> KeyStroke {
    KeyStroke {
        key,
        ..Default::default()
    }
}

fn stroke_shift(key: Key) -> KeyStroke {
    KeyStroke {
        shift: true,
        key,
        ..Default::default()
    }
}

fn stroke_primary(primary_is_logo: bool, alt: bool, shift: bool, key: Key) -> KeyStroke {
    KeyStroke {
        ctrl: !primary_is_logo,
        logo: primary_is_logo,
        alt,
        shift,
        key,
    }
}

struct DefaultBinding {
    stroke: KeyStroke,
    action: RouteDecision,
    shown: bool,
}

fn shown(stroke: KeyStroke, action: RouteDecision) -> DefaultBinding {
    DefaultBinding {
        stroke,
        action,
        shown: true,
    }
}

fn alias(stroke: KeyStroke, action: RouteDecision) -> DefaultBinding {
    DefaultBinding {
        stroke,
        action,
        shown: false,
    }
}

fn push_plus_aliases(out: &mut Vec<DefaultBinding>, base: KeyStroke, action: RouteDecision) {
    for (shift, key) in [
        (false, Key::Equals),
        (true, Key::Equals),
        (false, Key::Plus),
        (true, Key::Plus),
        (true, Key::Semicolon),
        (true, Key::Minus),
    ] {
        out.push(alias(KeyStroke { shift, key, ..base }, action));
    }
}

fn push_plus_bindings(out: &mut Vec<DefaultBinding>, base: KeyStroke, action: RouteDecision) {
    out.push(shown(
        KeyStroke {
            key: Key::Equals,
            ..base
        },
        action,
    ));
    for (shift, key) in [
        (true, Key::Equals),
        (false, Key::Plus),
        (true, Key::Plus),
        (true, Key::Semicolon),
        (true, Key::Minus),
    ] {
        out.push(alias(KeyStroke { shift, key, ..base }, action));
    }
}

fn default_global_bindings(primary_is_logo: bool) -> Vec<DefaultBinding> {
    let p = |alt, shift, key| stroke_primary(primary_is_logo, alt, shift, key);
    let mut out = vec![
        shown(
            KeyStroke {
                ctrl: true,
                key: Key::Comma,
                ..Default::default()
            },
            RouteDecision::ToggleMode,
        ),
        shown(
            KeyStroke {
                ctrl: true,
                key: Key::Tab,
                ..Default::default()
            },
            RouteDecision::SwitchSheetRelative(1, true),
        ),
        shown(
            KeyStroke {
                ctrl: true,
                shift: true,
                key: Key::Tab,
                ..Default::default()
            },
            RouteDecision::SwitchSheetRelative(-1, true),
        ),
        shown(p(false, false, Key::T), RouteDecision::OpenKomaPrompt),
        shown(p(false, true, Key::T), RouteDecision::CreateTerminal),
        shown(p(false, false, Key::L), RouteDecision::EditFocusedUrl),
        shown(p(false, false, Key::W), RouteDecision::CloseFocusedKoma),
        shown(p(false, true, Key::W), RouteDecision::CloseCurrentSheet),
        shown(p(false, true, Key::O), RouteDecision::ToggleOverview),
        shown(p(false, true, Key::S), RouteDecision::ToggleSheetMenu),
        shown(p(false, false, Key::R), RouteDecision::ReloadFocusedWeb),
        shown(
            p(false, false, Key::BracketLeft),
            RouteDecision::HistoryBackFocusedWeb,
        ),
        shown(
            p(false, false, Key::BracketRight),
            RouteDecision::HistoryForwardFocusedWeb,
        ),
    ];
    push_plus_bindings(
        &mut out,
        p(false, false, Key::Other),
        RouteDecision::ContentZoom(1),
    );
    out.extend([
        shown(p(false, false, Key::Minus), RouteDecision::ContentZoom(-1)),
        shown(
            p(false, false, Key::Digit(0)),
            RouteDecision::ContentZoom(0),
        ),
        shown(
            p(true, false, Key::Left),
            RouteDecision::FocusRelativeKoma(-1),
        ),
        shown(
            p(true, false, Key::Right),
            RouteDecision::FocusRelativeKoma(1),
        ),
        shown(p(true, true, Key::Left), RouteDecision::MoveFocusedKoma(-1)),
        shown(p(true, true, Key::Right), RouteDecision::MoveFocusedKoma(1)),
        shown(
            p(true, false, Key::Up),
            RouteDecision::SwitchSheetRelative(-1, false),
        ),
        shown(
            p(true, false, Key::Down),
            RouteDecision::SwitchSheetRelative(1, false),
        ),
        shown(
            p(true, true, Key::Up),
            RouteDecision::MoveFocusedKomaToSheet(-1),
        ),
        shown(
            p(true, true, Key::Down),
            RouteDecision::MoveFocusedKomaToSheet(1),
        ),
        shown(p(true, false, Key::I), RouteDecision::OpenDevTools),
    ]);
    for n in 1..=9u8 {
        out.push(alias(
            p(true, false, Key::Digit(n)),
            RouteDecision::SwitchSheet((n - 1) as usize),
        ));
    }
    out
}

fn default_koma_or_sheet_nav() -> Vec<DefaultBinding> {
    let mut out = vec![
        shown(stroke_plain(Key::H), RouteDecision::FocusRelativeKoma(-1)),
        alias(
            stroke_plain(Key::Left),
            RouteDecision::FocusRelativeKoma(-1),
        ),
        shown(stroke_plain(Key::L), RouteDecision::FocusRelativeKoma(1)),
        alias(
            stroke_plain(Key::Right),
            RouteDecision::FocusRelativeKoma(1),
        ),
        shown(stroke_shift(Key::H), RouteDecision::MoveFocusedKoma(-1)),
        alias(stroke_shift(Key::Left), RouteDecision::MoveFocusedKoma(-1)),
        shown(stroke_shift(Key::L), RouteDecision::MoveFocusedKoma(1)),
        alias(stroke_shift(Key::Right), RouteDecision::MoveFocusedKoma(1)),
        shown(
            stroke_plain(Key::J),
            RouteDecision::SwitchSheetRelative(1, false),
        ),
        alias(
            stroke_plain(Key::Down),
            RouteDecision::SwitchSheetRelative(1, false),
        ),
        shown(
            stroke_plain(Key::K),
            RouteDecision::SwitchSheetRelative(-1, false),
        ),
        alias(
            stroke_plain(Key::Up),
            RouteDecision::SwitchSheetRelative(-1, false),
        ),
        shown(
            stroke_shift(Key::J),
            RouteDecision::MoveFocusedKomaToSheet(1),
        ),
        alias(
            stroke_shift(Key::Down),
            RouteDecision::MoveFocusedKomaToSheet(1),
        ),
        shown(
            stroke_shift(Key::K),
            RouteDecision::MoveFocusedKomaToSheet(-1),
        ),
        alias(
            stroke_shift(Key::Up),
            RouteDecision::MoveFocusedKomaToSheet(-1),
        ),
        shown(stroke_plain(Key::N), RouteDecision::OpenKomaPrompt),
        alias(stroke_plain(Key::Space), RouteDecision::OpenKomaPrompt),
        shown(stroke_shift(Key::N), RouteDecision::AddSheet),
        shown(stroke_plain(Key::T), RouteDecision::CreateTerminal),
        shown(stroke_plain(Key::D), RouteDecision::DuplicateFocusedKoma),
        shown(stroke_plain(Key::X), RouteDecision::CloseFocusedKoma),
        shown(stroke_shift(Key::X), RouteDecision::CloseCurrentSheet),
    ];
    for n in 1..=9u8 {
        out.push(alias(
            stroke_plain(Key::Digit(n)),
            RouteDecision::SwitchSheet((n - 1) as usize),
        ));
    }
    out
}

fn default_koma_bindings() -> Vec<DefaultBinding> {
    let mut out = default_koma_or_sheet_nav();
    out.extend([
        shown(stroke_plain(Key::U), RouteDecision::ReopenClosedKoma),
        shown(stroke_plain(Key::V), RouteDecision::ToggleVimium),
        shown(stroke_plain(Key::O), RouteDecision::ToggleOverview),
        shown(stroke_plain(Key::E), RouteDecision::EditFocusedUrl),
        shown(stroke_plain(Key::R), RouteDecision::RenameFocusedKoma),
        shown(stroke_shift(Key::R), RouteDecision::RenameCurrentSheet),
        shown(stroke_plain(Key::W), RouteDecision::EnterWidthMode),
        shown(
            stroke_plain(Key::F),
            RouteDecision::ToggleMaximizeFocusedKoma,
        ),
        shown(stroke_plain(Key::C), RouteDecision::CenterFocusedKoma),
    ]);
    push_plus_bindings(
        &mut out,
        KeyStroke::default(),
        RouteDecision::ResizeFocusedKoma(1),
    );
    out.extend([
        shown(
            stroke_plain(Key::Minus),
            RouteDecision::ResizeFocusedKoma(-1),
        ),
        shown(
            stroke_plain(Key::BracketLeft),
            RouteDecision::HistoryBackFocusedWeb,
        ),
        shown(
            stroke_plain(Key::BracketRight),
            RouteDecision::HistoryForwardFocusedWeb,
        ),
        shown(stroke_plain(Key::Tab), RouteDecision::ToggleDrawer),
        shown(stroke_plain(Key::A), RouteDecision::StowFocusedToDrawer),
        shown(stroke_plain(Key::M), RouteDecision::ToggleNotifications),
        shown(stroke_plain(Key::G), RouteDecision::ToggleStatus),
        shown(stroke_plain(Key::S), RouteDecision::ScreenshotFocusedKoma),
        shown(
            KeyStroke {
                ctrl: true,
                key: Key::S,
                ..Default::default()
            },
            RouteDecision::CopyFocusedKomaScreenshot,
        ),
        shown(stroke_plain(Key::Y), RouteDecision::CopyFocusedKomaId),
        shown(stroke_shift(Key::Y), RouteDecision::CopyCurrentSheetId),
        shown(stroke_shift(Key::I), RouteDecision::OpenDevTools),
        shown(stroke_shift(Key::Slash), RouteDecision::ToggleShortcuts),
        shown(stroke_plain(Key::Escape), RouteDecision::EnterContentInput),
        alias(stroke_plain(Key::I), RouteDecision::EnterContentInput),
        alias(stroke_plain(Key::Return), RouteDecision::EnterContentInput),
    ]);
    out
}

fn default_overview_bindings() -> Vec<DefaultBinding> {
    let mut out = default_koma_or_sheet_nav();
    push_plus_bindings(
        &mut out,
        KeyStroke::default(),
        RouteDecision::OverviewZoom(1),
    );
    push_plus_aliases(
        &mut out,
        stroke_primary(PRIMARY_IS_LOGO, false, false, Key::Other),
        RouteDecision::OverviewZoom(1),
    );
    out.extend([
        shown(stroke_plain(Key::Minus), RouteDecision::OverviewZoom(-1)),
        alias(
            stroke_primary(PRIMARY_IS_LOGO, false, false, Key::Minus),
            RouteDecision::OverviewZoom(-1),
        ),
        shown(
            stroke_plain(Key::Digit(0)),
            RouteDecision::OverviewZoomReset,
        ),
        alias(
            stroke_primary(PRIMARY_IS_LOGO, false, false, Key::Digit(0)),
            RouteDecision::OverviewZoomReset,
        ),
        shown(stroke_plain(Key::Escape), RouteDecision::ExitOverview),
        alias(stroke_plain(Key::O), RouteDecision::ExitOverview),
        alias(stroke_plain(Key::Return), RouteDecision::ExitOverview),
    ]);
    out
}

fn append_scope_entries(
    out: &mut Vec<String>,
    heading: &str,
    defaults: &[DefaultBinding],
    overrides: &HashMap<KeyStroke, Option<RouteDecision>>,
) {
    out.push(format!("# {heading}"));
    for binding in defaults.iter().filter(|b| b.shown) {
        let action = match overrides.get(&binding.stroke) {
            Some(Some(custom)) => *custom,
            Some(None) => continue,
            None => binding.action,
        };
        if let Some(label) = action_label(action) {
            let chord = format_key_stroke(binding.stroke);
            if !chord.is_empty() {
                out.push(format!("{label} = {chord}"));
            }
        }
    }
    let mut extras: Vec<(String, &'static str)> = overrides
        .iter()
        .filter(|(stroke, _)| !defaults.iter().any(|d| d.shown && &d.stroke == *stroke))
        .filter_map(|(stroke, action)| {
            let label = action_label((*action)?)?;
            let chord = format_key_stroke(*stroke);
            (!chord.is_empty()).then_some((chord, label))
        })
        .collect();
    extras.sort();
    for (chord, label) in extras {
        out.push(format!("{label} = {chord}"));
    }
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

    fn key(k: Key) -> KeyStroke {
        KeyStroke {
            key: k,
            ..Default::default()
        }
    }

    fn primary(k: Key) -> KeyStroke {
        KeyStroke {
            logo: PRIMARY_IS_LOGO,
            ctrl: !PRIMARY_IS_LOGO,
            key: k,
            ..Default::default()
        }
    }

    #[test]
    fn prompt_captures_escape_and_forwards_typing_and_clipboard_shortcuts() {
        assert_eq!(
            route_key(InputMode::KomaMode, true, key(Key::Escape)),
            RouteDecision::ClosePrompt
        );
        assert_eq!(
            route_key(InputMode::ContentInput, true, key(Key::H)),
            RouteDecision::Forward
        );
        assert_eq!(
            route_key(InputMode::ContentInput, true, primary(Key::T)),
            RouteDecision::Forward
        );
    }

    #[test]
    fn primary_zoom_keys_control_content_except_in_overview() {
        for mode in [InputMode::ContentInput, InputMode::KomaMode] {
            for (key, step) in [
                (Key::Equals, 1),
                (Key::Plus, 1),
                (Key::Minus, -1),
                (Key::Digit(0), 0),
            ] {
                assert_eq!(
                    route_key(mode, false, primary(key)),
                    RouteDecision::ContentZoom(step)
                );
            }
        }
        assert_eq!(
            route_key(InputMode::Overview, false, primary(Key::Equals)),
            RouteDecision::OverviewZoom(1)
        );
        assert_eq!(
            route_key(InputMode::Overview, false, primary(Key::Digit(0))),
            RouteDecision::OverviewZoomReset
        );
    }

    #[test]
    fn unmodified_zero_zooms_only_in_overview() {
        let zero = key(Key::Digit(0));
        assert_eq!(
            route_key(InputMode::KomaMode, false, zero),
            RouteDecision::Consume
        );
        assert_eq!(
            route_key(InputMode::ContentInput, false, zero),
            RouteDecision::Forward
        );
        assert_eq!(
            route_key(InputMode::Overview, false, zero),
            RouteDecision::OverviewZoomReset
        );
    }

    #[test]
    fn global_shortcuts_bypass_content_input_mode() {
        assert_eq!(
            route_key(
                InputMode::ContentInput,
                false,
                KeyStroke {
                    ctrl: true,
                    key: Key::Comma,
                    ..Default::default()
                }
            ),
            RouteDecision::ToggleMode
        );
        assert_eq!(
            route_key(InputMode::ContentInput, false, primary(Key::T)),
            RouteDecision::OpenKomaPrompt
        );
        assert_eq!(
            route_key(
                InputMode::ContentInput,
                false,
                KeyStroke {
                    alt: true,
                    ..primary(Key::Left)
                }
            ),
            RouteDecision::FocusRelativeKoma(-1)
        );
        assert_eq!(
            route_key(
                InputMode::ContentInput,
                false,
                KeyStroke {
                    alt: true,
                    ..primary(Key::Digit(2))
                }
            ),
            RouteDecision::SwitchSheet(1)
        );
        for (key, expected) in [
            (Key::Left, RouteDecision::MoveFocusedKoma(-1)),
            (Key::Right, RouteDecision::MoveFocusedKoma(1)),
            (Key::Up, RouteDecision::MoveFocusedKomaToSheet(-1)),
            (Key::Down, RouteDecision::MoveFocusedKomaToSheet(1)),
        ] {
            assert_eq!(
                route_key(
                    InputMode::ContentInput,
                    false,
                    KeyStroke {
                        alt: true,
                        shift: true,
                        ..primary(key)
                    }
                ),
                expected
            );
        }
        assert_eq!(
            route_key(
                InputMode::ContentInput,
                false,
                KeyStroke {
                    ctrl: true,
                    shift: true,
                    key: Key::Tab,
                    ..Default::default()
                }
            ),
            RouteDecision::SwitchSheetRelative(-1, true)
        );
        assert_eq!(
            route_key(InputMode::ContentInput, false, primary(Key::W)),
            RouteDecision::CloseFocusedKoma
        );
        assert_eq!(
            route_key(
                InputMode::ContentInput,
                false,
                KeyStroke {
                    shift: true,
                    ..primary(Key::W)
                }
            ),
            RouteDecision::CloseCurrentSheet
        );
    }

    #[test]
    fn koma_mode_routes_koma_sheet_and_prompt_actions() {
        assert_eq!(
            route_key(InputMode::KomaMode, false, key(Key::T)),
            RouteDecision::CreateTerminal
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, key(Key::N)),
            RouteDecision::OpenKomaPrompt
        );
        assert_eq!(
            route_key(
                InputMode::KomaMode,
                false,
                KeyStroke {
                    shift: true,
                    key: Key::N,
                    ..Default::default()
                }
            ),
            RouteDecision::AddSheet
        );
        assert_eq!(
            route_key(
                InputMode::KomaMode,
                false,
                KeyStroke {
                    shift: true,
                    key: Key::H,
                    ..Default::default()
                }
            ),
            RouteDecision::MoveFocusedKoma(-1)
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, key(Key::Minus)),
            RouteDecision::ResizeFocusedKoma(-1)
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, key(Key::D)),
            RouteDecision::DuplicateFocusedKoma
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, key(Key::X)),
            RouteDecision::CloseFocusedKoma
        );
        assert_eq!(
            route_key(
                InputMode::KomaMode,
                false,
                KeyStroke {
                    key: Key::X,
                    shift: true,
                    ..Default::default()
                }
            ),
            RouteDecision::CloseCurrentSheet
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, key(Key::Other)),
            RouteDecision::Consume
        );
        assert_eq!(
            route_key(InputMode::ContentInput, false, key(Key::T)),
            RouteDecision::Forward
        );
    }

    #[test]
    fn koma_mode_width_center_and_reload_keys() {
        let shift_r = KeyStroke {
            shift: true,
            key: Key::R,
            ..Default::default()
        };
        for (stroke, expected) in [
            (key(Key::W), RouteDecision::EnterWidthMode),
            (key(Key::R), RouteDecision::RenameFocusedKoma),
            (shift_r, RouteDecision::RenameCurrentSheet),
            (key(Key::F), RouteDecision::ToggleMaximizeFocusedKoma),
            (key(Key::C), RouteDecision::CenterFocusedKoma),
            (key(Key::U), RouteDecision::ReopenClosedKoma),
        ] {
            assert_eq!(route_key(InputMode::KomaMode, false, stroke), expected);
        }
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::Width, key(Key::Digit(2))),
            RouteDecision::ApplyWidthPreset(1)
        );
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::Width, key(Key::W)),
            RouteDecision::CycleWidthPreset
        );
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::Width, key(Key::Escape)),
            RouteDecision::ExitWidthMode
        );
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::Width, key(Key::Return)),
            RouteDecision::EnterContentInput
        );
        assert_eq!(
            route_key(InputMode::ContentInput, false, key(Key::F)),
            RouteDecision::Forward
        );
    }

    #[test]
    fn overview_routes_toggle_navigation_cross_sheet_move_zoom_and_exit() {
        assert_eq!(
            route_key(InputMode::KomaMode, false, key(Key::O)),
            RouteDecision::ToggleOverview
        );
        assert_eq!(
            route_key(
                InputMode::ContentInput,
                false,
                KeyStroke {
                    shift: true,
                    ..primary(Key::O)
                }
            ),
            RouteDecision::ToggleOverview
        );
        assert_eq!(
            route_key(InputMode::Overview, false, key(Key::J)),
            RouteDecision::SwitchSheetRelative(1, false)
        );
        assert_eq!(
            route_key(
                InputMode::Overview,
                false,
                KeyStroke {
                    shift: true,
                    key: Key::K,
                    ..Default::default()
                }
            ),
            RouteDecision::MoveFocusedKomaToSheet(-1)
        );
        assert_eq!(
            route_key(InputMode::Overview, false, key(Key::Minus)),
            RouteDecision::OverviewZoom(-1)
        );
        assert_eq!(
            route_key(InputMode::Overview, false, key(Key::Equals)),
            RouteDecision::OverviewZoom(1)
        );
        assert_eq!(
            route_key(InputMode::Overview, false, key(Key::Digit(0))),
            RouteDecision::OverviewZoomReset
        );
        assert_eq!(
            route_key(InputMode::Overview, false, key(Key::Return)),
            RouteDecision::ExitOverview
        );
        assert_eq!(
            route_key(InputMode::Overview, false, key(Key::Escape)),
            RouteDecision::ExitOverview
        );
    }

    #[test]
    fn drawer_and_notification_overlays_route_selection_and_actions() {
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::None, key(Key::Tab)),
            RouteDecision::ToggleDrawer
        );
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::None, key(Key::A)),
            RouteDecision::StowFocusedToDrawer
        );
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::None, key(Key::M)),
            RouteDecision::ToggleNotifications
        );
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::Drawer, key(Key::Return)),
            RouteDecision::DrawerPlace
        );
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::Drawer, key(Key::U)),
            RouteDecision::DrawerRestore
        );
        assert_eq!(
            route_key_with_overlay(
                InputMode::KomaMode,
                OverlayKind::Notifications,
                key(Key::Return)
            ),
            RouteDecision::NotificationFocusSource
        );
    }

    #[test]
    fn jis_shift_minus_and_shift_semicolon_widen_and_zoom_in() {
        let shift_minus = KeyStroke {
            shift: true,
            key: Key::Minus,
            ..Default::default()
        };
        let shift_semi = KeyStroke {
            shift: true,
            key: Key::Semicolon,
            ..Default::default()
        };
        assert_eq!(
            route_key(InputMode::KomaMode, false, shift_minus),
            RouteDecision::ResizeFocusedKoma(1)
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, shift_semi),
            RouteDecision::ResizeFocusedKoma(1)
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, key(Key::Plus)),
            RouteDecision::ResizeFocusedKoma(1)
        );
        assert_eq!(
            route_key(InputMode::Overview, false, shift_minus),
            RouteDecision::OverviewZoom(1)
        );
        assert_eq!(
            route_key(InputMode::Overview, false, shift_semi),
            RouteDecision::OverviewZoom(1)
        );
    }

    #[test]
    fn non_macos_primary_ctrl_shortcuts_mirror_macos_cmd() {
        let ctrl_t = KeyStroke {
            ctrl: true,
            key: Key::T,
            ..Default::default()
        };
        let ctrl_alt_right = KeyStroke {
            ctrl: true,
            alt: true,
            key: Key::Right,
            ..Default::default()
        };
        assert_eq!(
            route_global_with_primary(ctrl_t, false),
            Some(RouteDecision::OpenKomaPrompt)
        );
        assert_eq!(
            route_global_with_primary(ctrl_alt_right, false),
            Some(RouteDecision::FocusRelativeKoma(1))
        );
        let ctrl_alt_up = KeyStroke {
            ctrl: true,
            alt: true,
            key: Key::Up,
            ..Default::default()
        };
        let cmd_opt_down = KeyStroke {
            logo: true,
            alt: true,
            key: Key::Down,
            ..Default::default()
        };
        assert_eq!(
            route_global_with_primary(ctrl_alt_up, false),
            Some(RouteDecision::SwitchSheetRelative(-1, false))
        );
        assert_eq!(
            route_global_with_primary(cmd_opt_down, true),
            Some(RouteDecision::SwitchSheetRelative(1, false))
        );
        assert_eq!(route_global_with_primary(ctrl_t, true), None);
    }

    #[test]
    fn devtools_shortcut_routes_without_breaking_content_input_return() {
        let cmd_opt_i = KeyStroke {
            logo: true,
            alt: true,
            key: Key::I,
            ..Default::default()
        };
        assert_eq!(
            route_global_with_primary(cmd_opt_i, true),
            Some(RouteDecision::OpenDevTools)
        );
        let shift_i = KeyStroke {
            shift: true,
            key: Key::I,
            ..Default::default()
        };
        assert_eq!(
            route_key(InputMode::KomaMode, false, shift_i),
            RouteDecision::OpenDevTools
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, key(Key::I)),
            RouteDecision::EnterContentInput
        );
    }

    #[test]
    fn parses_cross_platform_key_strokes_and_routes_overrides() {
        assert_eq!(
            parse_key_stroke_with_primary("mod+shift+t", true).unwrap(),
            KeyStroke {
                logo: true,
                shift: true,
                key: Key::T,
                ..Default::default()
            }
        );
        assert_eq!(
            parse_key_stroke_with_primary("mod+shift+t", false).unwrap(),
            KeyStroke {
                ctrl: true,
                shift: true,
                key: Key::T,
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
                key: Key::X,
                ..Default::default()
            }
        );
        assert!(parse_key_stroke("").is_err());
        assert!(parse_key_stroke("ctrl++").is_err());
        assert!(parse_key_stroke("hyper+a").is_err());

        let mut bindings = Keybindings::default();
        let alt_left = parse_key_stroke("alt+left").unwrap();
        let key_y = parse_key_stroke("y").unwrap();
        let key_x = parse_key_stroke("x").unwrap();
        let cmd_w = KeyStroke {
            logo: PRIMARY_IS_LOGO,
            ctrl: !PRIMARY_IS_LOGO,
            key: Key::W,
            ..Default::default()
        };
        bindings
            .global
            .insert(alt_left, Some(RouteDecision::FocusRelativeKoma(-1)));
        bindings.global.insert(cmd_w, None);
        bindings
            .koma
            .insert(key_y, Some(RouteDecision::DuplicateFocusedKoma));
        bindings.koma.insert(key_x, None);

        assert_eq!(
            route_key_with_bindings(
                InputMode::ContentInput,
                OverlayKind::None,
                alt_left,
                &bindings
            ),
            RouteDecision::FocusRelativeKoma(-1)
        );
        // Unbound global shortcut forwards in ContentInput instead of closing.
        assert_eq!(
            route_key_with_bindings(InputMode::ContentInput, OverlayKind::None, cmd_w, &bindings),
            RouteDecision::Forward
        );
        assert_eq!(
            route_key_with_bindings(InputMode::KomaMode, OverlayKind::None, key_y, &bindings),
            RouteDecision::DuplicateFocusedKoma
        );
        // Unbound Koma Mode shortcut is consumed rather than closing.
        assert_eq!(
            route_key_with_bindings(InputMode::KomaMode, OverlayKind::None, key_x, &bindings),
            RouteDecision::Consume
        );
    }

    #[test]
    fn koma_mode_routes_screenshot_and_copy_screenshot() {
        let key_s = key(Key::S);
        let ctrl_s = KeyStroke {
            ctrl: true,
            ..key(Key::S)
        };
        assert_eq!(
            route_key(InputMode::KomaMode, false, key_s),
            RouteDecision::ScreenshotFocusedKoma
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, ctrl_s),
            RouteDecision::CopyFocusedKomaScreenshot
        );
    }

    #[test]
    fn koma_mode_routes_copy_koma_and_sheet_id() {
        let key_y = key(Key::Y);
        let shift_y = KeyStroke {
            shift: true,
            ..key(Key::Y)
        };
        assert_eq!(
            route_key(InputMode::KomaMode, false, key_y),
            RouteDecision::CopyFocusedKomaId
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, shift_y),
            RouteDecision::CopyCurrentSheetId
        );
        assert_eq!(
            parse_action("copy_koma_id"),
            Ok(Some(RouteDecision::CopyFocusedKomaId))
        );
        assert_eq!(
            parse_action("copy_sheet_id"),
            Ok(Some(RouteDecision::CopyCurrentSheetId))
        );
    }

    #[test]
    fn sheet_menu_toggle_and_overlay_routing() {
        let primary_shift_s = KeyStroke {
            shift: true,
            ..primary(Key::S)
        };
        assert_eq!(
            parse_action("toggle_sheet_menu"),
            Ok(Some(RouteDecision::ToggleSheetMenu))
        );
        assert_eq!(
            parse_action("move_sheet_up"),
            Ok(Some(RouteDecision::MoveCurrentSheet(-1)))
        );
        assert_eq!(
            parse_action("move_sheet_down"),
            Ok(Some(RouteDecision::MoveCurrentSheet(1)))
        );
        assert_eq!(
            route_key(InputMode::ContentInput, false, primary(Key::S)),
            RouteDecision::Forward
        );
        assert_eq!(
            route_key(InputMode::ContentInput, false, primary_shift_s),
            RouteDecision::ToggleSheetMenu
        );
        assert_eq!(
            route_key(InputMode::KomaMode, false, primary_shift_s),
            RouteDecision::ToggleSheetMenu
        );
        assert_eq!(
            route_key(InputMode::Overview, false, primary_shift_s),
            RouteDecision::Consume
        );
        assert_eq!(
            route_key_with_overlay(
                InputMode::ContentInput,
                OverlayKind::SheetMenu,
                primary_shift_s
            ),
            RouteDecision::ToggleSheetMenu
        );
        assert_eq!(
            route_key_with_overlay(
                InputMode::ContentInput,
                OverlayKind::SheetMenu,
                key(Key::Escape)
            ),
            RouteDecision::ToggleSheetMenu
        );
        assert_eq!(
            route_key_with_overlay(
                InputMode::ContentInput,
                OverlayKind::SheetMenu,
                key(Key::Down)
            ),
            RouteDecision::SheetMenuSelect(1)
        );
        assert_eq!(
            route_key_with_overlay(
                InputMode::ContentInput,
                OverlayKind::SheetMenu,
                key(Key::Up)
            ),
            RouteDecision::SheetMenuSelect(-1)
        );
        assert_eq!(
            route_key_with_overlay(
                InputMode::ContentInput,
                OverlayKind::SheetMenu,
                key(Key::Home)
            ),
            RouteDecision::SheetMenuSelect(isize::MIN)
        );
        assert_eq!(
            route_key_with_overlay(
                InputMode::ContentInput,
                OverlayKind::SheetMenu,
                key(Key::End)
            ),
            RouteDecision::SheetMenuSelect(isize::MAX)
        );
        assert_eq!(
            route_key_with_overlay(
                InputMode::ContentInput,
                OverlayKind::SheetMenu,
                key(Key::Return)
            ),
            RouteDecision::Forward
        );
        assert_eq!(
            route_key_with_overlay(InputMode::ContentInput, OverlayKind::SheetMenu, key(Key::J)),
            RouteDecision::SheetMenuSelect(1)
        );
        assert_eq!(
            route_key_with_overlay(InputMode::ContentInput, OverlayKind::SheetMenu, key(Key::K)),
            RouteDecision::SheetMenuSelect(-1)
        );
        for (k, expected) in [
            (Key::J, RouteDecision::SheetMenuMove(1)),
            (Key::Down, RouteDecision::SheetMenuMove(1)),
            (Key::K, RouteDecision::SheetMenuMove(-1)),
            (Key::Up, RouteDecision::SheetMenuMove(-1)),
        ] {
            assert_eq!(
                route_key_with_overlay(
                    InputMode::ContentInput,
                    OverlayKind::SheetMenu,
                    KeyStroke {
                        shift: true,
                        ..key(k)
                    }
                ),
                expected
            );
        }
        assert_eq!(
            route_key_with_overlay(InputMode::ContentInput, OverlayKind::SheetMenu, key(Key::A)),
            RouteDecision::Consume
        );
    }

    #[test]
    fn shortcuts_overlay_routes_question_mark_and_reflects_overrides() {
        assert_eq!(
            route_key(
                InputMode::KomaMode,
                false,
                KeyStroke {
                    shift: true,
                    key: Key::Slash,
                    ..Default::default()
                }
            ),
            RouteDecision::ToggleShortcuts
        );
        assert_eq!(
            route_key_with_overlay(
                InputMode::KomaMode,
                OverlayKind::Shortcuts,
                key(Key::Escape)
            ),
            RouteDecision::ToggleShortcuts
        );
        assert_eq!(
            route_key_with_overlay(InputMode::KomaMode, OverlayKind::Shortcuts, key(Key::A)),
            RouteDecision::Forward
        );
        assert_eq!(
            parse_key_stroke("?").unwrap(),
            KeyStroke {
                shift: true,
                key: Key::Slash,
                ..Default::default()
            }
        );

        let mut bindings = Keybindings::default();
        bindings.koma.insert(parse_key_stroke("?").unwrap(), None);
        bindings.koma.insert(
            parse_key_stroke("y").unwrap(),
            Some(RouteDecision::ToggleShortcuts),
        );
        let mac = shortcut_help_entries_with_primary(&bindings, true);
        assert!(mac.iter().any(|l| l == "# Global"));
        assert!(mac.iter().any(|l| l == "Open Palette = cmd+t"));
        assert!(mac.iter().any(|l| l == "# Koma Mode"));
        assert!(!mac.iter().any(|l| l == "Show shortcuts = ?"));
        assert!(mac.iter().any(|l| l == "Show shortcuts = y"));

        let linux = shortcut_help_entries_with_primary(&Keybindings::default(), false);
        assert!(linux.iter().any(|l| l == "Open Palette = ctrl+t"));
        assert!(linux.iter().any(|l| l == "Show shortcuts = ?"));
    }
}
