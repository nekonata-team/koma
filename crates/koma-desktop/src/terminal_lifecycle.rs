//! Main-thread terminal runtime for the Electron bridge.

use std::cell::RefCell;
use std::path::PathBuf;

use koma_core::model::KomaId;
use koma_terminal::{
    KeyAction, KeyCode, KeyModifiers, KomaTermAction, MouseInput, SessionGrid,
    TermProgramStatusEvent, TermProgramStatusKind, TermProgramStatusState,
};

use crate::platform::{OverlayState, SurfaceBounds};
use crate::terminal::{resolve_restore_command, TerminalRegistry, TerminalSpawnConfig};

thread_local! {
    static TERMINAL_RUNTIME: RefCell<TerminalRegistry> = RefCell::new(TerminalRegistry::default());
}

fn with_runtime<T>(
    f: impl FnOnce(&mut TerminalRegistry) -> Result<T, String>,
) -> Result<T, String> {
    TERMINAL_RUNTIME.with(|cell| {
        let mut registry = cell
            .try_borrow_mut()
            .map_err(|_| "Terminal runtime reentrancy error".to_owned())?;
        f(&mut registry)
    })
}

#[derive(Clone, Debug)]
pub struct TerminalSpawnRequest {
    pub koma_id: String,
    pub grid: SessionGrid,
    pub bounds: SurfaceBounds,
    pub cwd: Option<String>,
    pub shell: Option<String>,
    pub command: Option<String>,
    pub extra_env: Vec<(String, String)>,
    pub dark: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalProgramStatusOutcome {
    pub state: String,
    pub kind: String,
    pub progress: Option<u8>,
    pub id: String,
    pub app: String,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalPollOutcome {
    pub exited: bool,
    pub bell: bool,
    pub prompt_started: bool,
    pub title_changed: Option<String>,
    pub pwd_changed: Option<String>,
    pub clipboard_write: Option<String>,
    pub open_link: Option<String>,
    pub notifications: Vec<(String, String)>,
    pub program_statuses: Vec<TerminalProgramStatusOutcome>,
}

pub fn spawn_terminal(req: TerminalSpawnRequest) -> Result<(), String> {
    let koma_id = KomaId::from(req.koma_id);
    let home = std::env::home_dir();
    let cwd = req
        .cwd
        .map(PathBuf::from)
        .or_else(|| home.clone().filter(|dir| dir.is_dir()));
    let (settings, warnings) =
        koma_app::data::ghostty_config::load(home.as_deref(), req.dark.unwrap_or(true));
    for warning in warnings {
        eprintln!("[koma:terminal] {warning}");
    }
    with_runtime(|registry| {
        registry.spawn(
            koma_id,
            TerminalSpawnConfig {
                grid: req.grid,
                bounds: req.bounds,
                cwd: cwd.as_deref(),
                shell: req.shell.as_deref(),
                command: req.command.as_deref(),
                extra_env: &req.extra_env,
                settings: &settings,
                on_wake: None,
            },
        )
    })
}

pub fn update_overlay(
    koma_id: &str,
    bounds: SurfaceBounds,
    overlay: OverlayState,
) -> Result<(), String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.update_overlay(&id, bounds, overlay))
}

pub fn resize_terminal(
    koma_id: &str,
    cols: u16,
    rows: u16,
    cell_px_w: u32,
    cell_px_h: u32,
) -> Result<(), String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.resize(&id, cols, rows, cell_px_w, cell_px_h))
}

pub fn send_key(
    koma_id: &str,
    code: &str,
    mods: KeyModifiers,
    action: &str,
) -> Result<bool, String> {
    let action = match action {
        "press" => KeyAction::Press,
        "repeat" => KeyAction::Repeat,
        "release" => KeyAction::Release,
        _ => return Err(format!("Unknown key action: {action}")),
    };
    let Some(code) = KeyCode::from_name(code) else {
        return Ok(false);
    };
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.send_key(&id, code, mods, action))
}

pub fn write_input(koma_id: &str, bytes: &[u8]) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.write_input(&id, bytes))
}

pub fn begin_selection(koma_id: &str, col: u16, row: u16, taps: u32) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.begin_selection(&id, col, row, taps))
}

pub fn extend_selection(koma_id: &str, col: u16, row: u16) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.extend_selection(&id, col, row))
}

pub fn select_all(koma_id: &str) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.select_all(&id))
}

pub fn clear_selection(koma_id: &str) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.clear_selection(&id))
}

pub fn clear_screen(koma_id: &str) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.clear_screen(&id))
}

pub fn copy_selection(koma_id: &str) -> Result<Option<String>, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.copy_selection(&id))
}

pub fn paste(koma_id: &str, text: &str) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.paste(&id, text))
}

pub fn scroll_viewport(
    koma_id: &str,
    delta: isize,
    x: Option<f32>,
    y: Option<f32>,
) -> Result<(), String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.scroll_viewport(&id, delta, x, y))
}

pub fn scroll_to_bottom(koma_id: &str) -> Result<(), String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.scroll_to_bottom(&id))
}

pub fn link_at(koma_id: &str, col: u16, row: u16) -> Result<Option<String>, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.link_at(&id, col, row))
}

pub fn send_mouse(koma_id: &str, input: MouseInput) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.send_mouse(&id, input))
}

pub fn adjust_zoom(koma_id: &str, step: i8, default_zoom: f64) -> Result<f64, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.adjust_zoom(&id, step, default_zoom))
}

pub fn pinch_zoom(koma_id: &str, scale: f64) -> Result<f64, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.pinch_zoom(&id, scale))
}

pub fn poll_terminal(
    koma_id: &str,
) -> Result<
    (
        TerminalPollOutcome,
        Option<koma_terminal::RenderSnapshot>,
        f64,
    ),
    String,
> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| {
        let (actions, snap) = registry.drain_frame(&id)?;
        let zoom = registry.zoom_factor(&id).unwrap_or(1.0);
        let mut outcome = TerminalPollOutcome {
            exited: registry.is_exited(&id)?,
            ..Default::default()
        };
        for action in actions {
            match action {
                KomaTermAction::Bell => outcome.bell = true,
                KomaTermAction::Exited => outcome.exited = true,
                KomaTermAction::TitleChanged(title) => outcome.title_changed = Some(title),
                KomaTermAction::PwdChanged(cwd) => outcome.pwd_changed = Some(cwd),
                KomaTermAction::ClipboardWrite(text) => outcome.clipboard_write = Some(text),
                KomaTermAction::OpenLink(url) => outcome.open_link = Some(url),
                KomaTermAction::Notification { title, body } => {
                    outcome.notifications.push((title, body));
                }
                KomaTermAction::ProgramStatus(ev) => {
                    outcome.program_statuses.push(convert_status_event(ev));
                }
                KomaTermAction::PromptStarted => outcome.prompt_started = true,
                KomaTermAction::PromptSubmitted
                | KomaTermAction::FileDropped { .. }
                | KomaTermAction::None => {}
            }
        }
        Ok((outcome, snap, zoom))
    })
}

pub fn close_terminal(koma_id: &str) -> bool {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| Ok(registry.close(&id))).unwrap_or(false)
}

pub fn reload_settings(dark: bool) -> Result<(), String> {
    let (settings, warnings) =
        koma_app::data::ghostty_config::load(std::env::home_dir().as_deref(), dark);
    for warning in warnings {
        eprintln!("[koma:terminal] {warning}");
    }
    with_runtime(|registry| {
        registry.reload_settings(&settings);
        Ok(())
    })
}

pub fn snapshot_text(koma_id: &str, lines: Option<usize>) -> Result<String, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.snapshot_text(&id, lines))
}

pub fn run_command(koma_id: &str, command: &str) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.run_command(&id, command))
}

pub fn press_chord(koma_id: &str, chord: &str) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.press_chord(&id, chord))
}

pub fn signal_foreground(koma_id: &str, signal: &str) -> Result<bool, String> {
    let id = KomaId::from(koma_id.to_owned());
    with_runtime(|registry| registry.signal_foreground(&id, signal))
}

pub fn screenshot_png_base64(koma_id: &str) -> Result<String, String> {
    let id = KomaId::from(koma_id.to_owned());
    let (w, h, rgba) = with_runtime(|registry| registry.capture_rgba(&id))?;
    crate::png::encode_png_rgba_base64(w, h, &rgba)
}

pub fn resolve_terminal_restore_command(
    command: Option<&str>,
    session_prefixes: &[String],
) -> Option<String> {
    resolve_restore_command(command, session_prefixes)
}

fn convert_status_event(ev: TermProgramStatusEvent) -> TerminalProgramStatusOutcome {
    let state = match ev.state {
        TermProgramStatusState::Clear => "clear",
        TermProgramStatusState::Idle => "idle",
        TermProgramStatusState::Working => "working",
        TermProgramStatusState::Blocked => "blocked",
        TermProgramStatusState::Done => "done",
        TermProgramStatusState::Error => "error",
    }
    .to_owned();
    let kind = match ev.kind {
        TermProgramStatusKind::None => "none",
        TermProgramStatusKind::Permission => "permission",
        TermProgramStatusKind::Question => "question",
        TermProgramStatusKind::Auth => "auth",
    }
    .to_owned();
    TerminalProgramStatusOutcome {
        state,
        kind,
        progress: ev.progress,
        id: ev.id,
        app: ev.app,
        title: ev.title,
        message: ev.message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_unknown_key_codes_without_a_terminal_session() {
        for (code, action) in [("Lang2", "press"), ("Lang1", "release")] {
            assert_eq!(
                send_key("missing", code, KeyModifiers::default(), action),
                Ok(false)
            );
        }
    }

    #[test]
    fn rejects_invalid_key_actions_even_for_unknown_key_codes() {
        assert_eq!(
            send_key("missing", "Lang1", KeyModifiers::default(), "invalid"),
            Err("Unknown key action: invalid".to_owned())
        );
    }
}
