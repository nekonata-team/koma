use super::{KeyCode, KeyStroke, RouteDecision, DIGIT_KEYS, PRIMARY_IS_LOGO};
use RouteDecision::*;

fn stroke_plain(key: KeyCode) -> KeyStroke {
    KeyStroke {
        key,
        ..Default::default()
    }
}

fn stroke_shift(key: KeyCode) -> KeyStroke {
    KeyStroke {
        shift: true,
        key,
        ..Default::default()
    }
}

fn stroke_primary(primary_is_logo: bool, alt: bool, shift: bool, key: KeyCode) -> KeyStroke {
    KeyStroke {
        ctrl: !primary_is_logo,
        logo: primary_is_logo,
        alt,
        shift,
        key,
    }
}

pub(super) struct DefaultBinding {
    pub(super) stroke: KeyStroke,
    pub(super) action: RouteDecision,
    pub(super) shown: bool,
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
        (false, KeyCode::Equals),
        (true, KeyCode::Equals),
        (false, KeyCode::NumpadAdd),
        (true, KeyCode::NumpadAdd),
        (true, KeyCode::Semicolon),
        (true, KeyCode::Minus),
    ] {
        out.push(alias(KeyStroke { shift, key, ..base }, action));
    }
}

fn push_plus_bindings(out: &mut Vec<DefaultBinding>, base: KeyStroke, action: RouteDecision) {
    out.push(shown(
        KeyStroke {
            key: KeyCode::Equals,
            ..base
        },
        action,
    ));
    for (shift, key) in [
        (true, KeyCode::Equals),
        (false, KeyCode::NumpadAdd),
        (true, KeyCode::NumpadAdd),
        (true, KeyCode::Semicolon),
        (true, KeyCode::Minus),
    ] {
        out.push(alias(KeyStroke { shift, key, ..base }, action));
    }
}

pub(super) fn default_global_bindings(primary_is_logo: bool) -> Vec<DefaultBinding> {
    let p = |alt, shift, key| stroke_primary(primary_is_logo, alt, shift, key);
    let mut out = vec![
        shown(
            KeyStroke {
                ctrl: true,
                key: KeyCode::Comma,
                ..Default::default()
            },
            ToggleMode,
        ),
        shown(
            KeyStroke {
                ctrl: true,
                key: KeyCode::Tab,
                ..Default::default()
            },
            SwitchSheetRelative(1, true),
        ),
        shown(
            KeyStroke {
                ctrl: true,
                shift: true,
                key: KeyCode::Tab,
                ..Default::default()
            },
            SwitchSheetRelative(-1, true),
        ),
        shown(p(false, false, KeyCode::KeyT), OpenKomaPrompt),
        shown(p(false, true, KeyCode::KeyT), CreateTerminal),
        shown(p(false, false, KeyCode::KeyL), EditFocusedUrl),
        shown(p(false, false, KeyCode::KeyW), CloseFocusedKoma),
        shown(p(false, true, KeyCode::KeyW), CloseCurrentSheet),
        shown(p(false, true, KeyCode::KeyO), ToggleOverview),
        shown(p(false, true, KeyCode::KeyS), ToggleSheetMenu),
        shown(p(false, false, KeyCode::KeyR), ReloadFocusedWeb),
        shown(p(false, false, KeyCode::LBracket), HistoryBackFocusedWeb),
        shown(p(false, false, KeyCode::RBracket), HistoryForwardFocusedWeb),
    ];
    push_plus_bindings(&mut out, p(false, false, KeyCode::Unknown), ContentZoom(1));
    out.extend([
        shown(p(false, false, KeyCode::Minus), ContentZoom(-1)),
        shown(p(false, false, KeyCode::Key0), ContentZoom(0)),
        shown(p(true, false, KeyCode::ArrowLeft), FocusRelativeKoma(-1)),
        shown(p(true, false, KeyCode::ArrowRight), FocusRelativeKoma(1)),
        shown(p(true, true, KeyCode::ArrowLeft), MoveFocusedKoma(-1)),
        shown(p(true, true, KeyCode::ArrowRight), MoveFocusedKoma(1)),
        shown(
            p(true, false, KeyCode::ArrowUp),
            SwitchSheetRelative(-1, false),
        ),
        shown(
            p(true, false, KeyCode::ArrowDown),
            SwitchSheetRelative(1, false),
        ),
        shown(p(true, true, KeyCode::ArrowUp), MoveFocusedKomaToSheet(-1)),
        shown(p(true, true, KeyCode::ArrowDown), MoveFocusedKomaToSheet(1)),
        shown(p(true, false, KeyCode::KeyI), OpenDevTools),
    ]);
    for (index, key) in DIGIT_KEYS.into_iter().enumerate() {
        out.push(alias(p(true, false, key), SwitchSheet(index)));
    }
    out
}

fn default_koma_or_sheet_nav() -> Vec<DefaultBinding> {
    let mut out = vec![
        shown(stroke_plain(KeyCode::KeyH), FocusRelativeKoma(-1)),
        alias(stroke_plain(KeyCode::ArrowLeft), FocusRelativeKoma(-1)),
        shown(stroke_plain(KeyCode::KeyL), FocusRelativeKoma(1)),
        alias(stroke_plain(KeyCode::ArrowRight), FocusRelativeKoma(1)),
        shown(stroke_shift(KeyCode::KeyH), MoveFocusedKoma(-1)),
        alias(stroke_shift(KeyCode::ArrowLeft), MoveFocusedKoma(-1)),
        shown(stroke_shift(KeyCode::KeyL), MoveFocusedKoma(1)),
        alias(stroke_shift(KeyCode::ArrowRight), MoveFocusedKoma(1)),
        shown(stroke_plain(KeyCode::KeyJ), SwitchSheetRelative(1, false)),
        alias(
            stroke_plain(KeyCode::ArrowDown),
            SwitchSheetRelative(1, false),
        ),
        shown(stroke_plain(KeyCode::KeyK), SwitchSheetRelative(-1, false)),
        alias(
            stroke_plain(KeyCode::ArrowUp),
            SwitchSheetRelative(-1, false),
        ),
        shown(stroke_shift(KeyCode::KeyJ), MoveFocusedKomaToSheet(1)),
        alias(stroke_shift(KeyCode::ArrowDown), MoveFocusedKomaToSheet(1)),
        shown(stroke_shift(KeyCode::KeyK), MoveFocusedKomaToSheet(-1)),
        alias(stroke_shift(KeyCode::ArrowUp), MoveFocusedKomaToSheet(-1)),
        shown(stroke_plain(KeyCode::KeyN), OpenKomaPrompt),
        alias(stroke_plain(KeyCode::Space), OpenKomaPrompt),
        shown(stroke_shift(KeyCode::KeyN), AddSheet),
        shown(stroke_plain(KeyCode::KeyD), DuplicateFocusedKoma),
        shown(stroke_plain(KeyCode::KeyX), CloseFocusedKoma),
        shown(stroke_shift(KeyCode::KeyX), CloseCurrentSheet),
    ];
    for (index, key) in DIGIT_KEYS.into_iter().enumerate() {
        out.push(alias(stroke_plain(key), SwitchSheet(index)));
    }
    out
}

pub(super) fn default_koma_bindings() -> Vec<DefaultBinding> {
    let mut out = default_koma_or_sheet_nav();
    out.extend([
        shown(stroke_plain(KeyCode::KeyU), ReopenClosedKoma),
        shown(stroke_plain(KeyCode::KeyV), ToggleVimium),
        shown(stroke_plain(KeyCode::KeyO), ToggleOverview),
        shown(stroke_plain(KeyCode::KeyE), EditFocusedUrl),
        shown(stroke_plain(KeyCode::KeyR), RenameFocusedKoma),
        shown(stroke_shift(KeyCode::KeyR), RenameCurrentSheet),
        shown(stroke_plain(KeyCode::KeyW), EnterWidthMode),
        shown(stroke_plain(KeyCode::KeyF), ToggleMaximizeFocusedKoma),
        shown(stroke_plain(KeyCode::KeyC), CenterFocusedKoma),
    ]);
    push_plus_bindings(&mut out, KeyStroke::default(), ResizeFocusedKoma(1));
    out.extend([
        shown(stroke_plain(KeyCode::Minus), ResizeFocusedKoma(-1)),
        shown(stroke_plain(KeyCode::LBracket), HistoryBackFocusedWeb),
        shown(stroke_plain(KeyCode::RBracket), HistoryForwardFocusedWeb),
        shown(stroke_plain(KeyCode::Tab), ToggleDrawer),
        shown(stroke_plain(KeyCode::KeyA), StowFocusedToDrawer),
        shown(stroke_plain(KeyCode::KeyM), ToggleNotifications),
        shown(stroke_plain(KeyCode::KeyG), ToggleStatus),
        shown(stroke_plain(KeyCode::KeyS), ScreenshotFocusedKoma),
        shown(
            KeyStroke {
                ctrl: true,
                key: KeyCode::KeyS,
                ..Default::default()
            },
            CopyFocusedKomaScreenshot,
        ),
        shown(stroke_plain(KeyCode::KeyY), CopyFocusedKomaId),
        shown(stroke_shift(KeyCode::KeyY), CopyCurrentSheetId),
        shown(stroke_shift(KeyCode::KeyI), OpenDevTools),
        shown(stroke_shift(KeyCode::Slash), ToggleShortcuts),
        shown(stroke_plain(KeyCode::Escape), EnterContentInput),
        alias(stroke_plain(KeyCode::KeyI), EnterContentInput),
        alias(stroke_plain(KeyCode::ReturnKey), EnterContentInput),
    ]);
    out
}

pub(super) fn default_overview_bindings() -> Vec<DefaultBinding> {
    let mut out = default_koma_or_sheet_nav();
    push_plus_bindings(&mut out, KeyStroke::default(), OverviewZoom(1));
    push_plus_aliases(
        &mut out,
        stroke_primary(PRIMARY_IS_LOGO, false, false, KeyCode::Unknown),
        OverviewZoom(1),
    );
    out.extend([
        shown(stroke_plain(KeyCode::Minus), OverviewZoom(-1)),
        alias(
            stroke_primary(PRIMARY_IS_LOGO, false, false, KeyCode::Minus),
            OverviewZoom(-1),
        ),
        shown(stroke_plain(KeyCode::Key0), OverviewZoomReset),
        alias(
            stroke_primary(PRIMARY_IS_LOGO, false, false, KeyCode::Key0),
            OverviewZoomReset,
        ),
        shown(stroke_plain(KeyCode::Escape), ExitOverview),
        alias(stroke_plain(KeyCode::KeyO), ExitOverview),
        alias(stroke_plain(KeyCode::ReturnKey), ExitOverview),
    ]);
    out
}

pub(super) fn default_width_bindings() -> Vec<DefaultBinding> {
    let mut out = Vec::new();
    for (index, key) in DIGIT_KEYS.into_iter().enumerate() {
        out.push(shown(stroke_plain(key), ApplyWidthPreset(index)));
    }
    push_plus_bindings(&mut out, KeyStroke::default(), ResizeFocusedKoma(1));
    out.extend([
        shown(stroke_plain(KeyCode::Minus), ResizeFocusedKoma(-1)),
        shown(stroke_plain(KeyCode::KeyW), CycleWidthPreset),
        alias(stroke_plain(KeyCode::KeyR), CycleWidthPreset),
        shown(stroke_plain(KeyCode::KeyF), ToggleMaximizeFocusedKoma),
        shown(stroke_plain(KeyCode::KeyC), CenterFocusedKoma),
        shown(stroke_plain(KeyCode::Escape), EnterContentInput),
        alias(stroke_plain(KeyCode::ReturnKey), EnterContentInput),
        alias(stroke_plain(KeyCode::KeyI), EnterContentInput),
    ]);
    out
}
