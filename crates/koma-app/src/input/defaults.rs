use super::{Key, KeyStroke, RouteDecision, PRIMARY_IS_LOGO};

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

pub(super) fn default_global_bindings(primary_is_logo: bool) -> Vec<DefaultBinding> {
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

pub(super) fn default_koma_bindings() -> Vec<DefaultBinding> {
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

pub(super) fn default_overview_bindings() -> Vec<DefaultBinding> {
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
