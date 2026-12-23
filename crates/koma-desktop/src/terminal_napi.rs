#![expect(
    clippy::needless_pass_by_value,
    reason = "napi-derive JS string/struct bindings require owned values"
)]

use koma_terminal::{
    KeyAction, KeyCode, KeyModifiers, MouseAction, MouseButton, MouseInput, SessionGrid,
};
use napi::{Error, Result};
use napi_derive::napi;

use crate::platform::{OverlayState, SurfaceBounds};
use crate::terminal_frame::JsTerminalFrame;
use crate::terminal_lifecycle::{self, TerminalSpawnRequest};

#[napi(object)]
pub struct JsSurfaceBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub dpi_scale: f64,
}

impl From<JsSurfaceBounds> for SurfaceBounds {
    fn from(b: JsSurfaceBounds) -> Self {
        Self {
            x: b.x,
            y: b.y,
            width: b.width,
            height: b.height,
            dpi_scale: b.dpi_scale,
        }
    }
}

#[napi(object)]
pub struct JsOverlayState {
    pub visible: bool,
    pub focused: bool,
    pub z_order: i32,
}

impl From<JsOverlayState> for OverlayState {
    fn from(o: JsOverlayState) -> Self {
        Self {
            visible: o.visible,
            focused: o.focused,
            z_order: o.z_order,
        }
    }
}

#[napi(object)]
pub struct JsTerminalEnvVar {
    pub key: String,
    pub value: String,
}

#[napi(object)]
pub struct JsTerminalSpawnOptions {
    pub koma_id: String,
    pub cols: u16,
    pub rows: u16,
    pub cell_px_w: u32,
    pub cell_px_h: u32,
    pub bounds: JsSurfaceBounds,
    pub cwd: Option<String>,
    pub shell: Option<String>,
    pub command: Option<String>,
    pub extra_env: Option<Vec<JsTerminalEnvVar>>,
    pub dark: Option<bool>,
}

#[napi(object)]
pub struct JsKeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub logo: bool,
}

impl From<JsKeyModifiers> for KeyModifiers {
    fn from(m: JsKeyModifiers) -> Self {
        Self {
            shift: m.shift,
            control: m.control,
            alt: m.alt,
            logo: m.logo,
        }
    }
}

#[napi(object)]
pub struct JsMouseInput {
    pub x: f64,
    pub y: f64,
    pub width_px: u32,
    pub height_px: u32,
    pub cell_width_px: u32,
    pub cell_height_px: u32,
    #[napi(ts_type = "'press' | 'release' | 'motion'")]
    pub action: String,
    #[napi(ts_type = "'left' | 'middle' | 'right' | 'four' | 'five'")]
    pub button: Option<String>,
    pub mods: JsKeyModifiers,
    pub any_button_pressed: bool,
}

#[napi(object)]
pub struct JsTerminalNotification {
    pub title: String,
    pub body: String,
}

#[napi(object)]
pub struct JsTerminalProgramStatus {
    #[napi(ts_type = "'clear' | 'idle' | 'working' | 'blocked' | 'done' | 'error'")]
    pub state: String,
    #[napi(ts_type = "'none' | 'permission' | 'question' | 'auth'")]
    pub kind: String,
    pub progress: Option<u32>,
    pub id: String,
    pub app: String,
    pub title: String,
    pub message: String,
}

#[napi(object)]
pub struct JsTerminalPollResult {
    pub frame: Option<JsTerminalFrame>,
    pub exited: bool,
    pub bell: bool,
    pub prompt_started: bool,
    pub title_changed: Option<String>,
    pub pwd_changed: Option<String>,
    pub clipboard_write: Option<String>,
    pub open_link: Option<String>,
    pub notifications: Vec<JsTerminalNotification>,
    pub program_statuses: Vec<JsTerminalProgramStatus>,
}

fn parse_key_action(action: &str) -> Result<KeyAction> {
    match action {
        "press" => Ok(KeyAction::Press),
        "repeat" => Ok(KeyAction::Repeat),
        "release" => Ok(KeyAction::Release),
        _ => Err(Error::from_reason(format!("Unknown key action: {action}"))),
    }
}

fn parse_mouse_action(action: &str) -> Result<MouseAction> {
    match action {
        "press" => Ok(MouseAction::Press),
        "release" => Ok(MouseAction::Release),
        "motion" => Ok(MouseAction::Motion),
        _ => Err(Error::from_reason(format!(
            "Unknown mouse action: {action}"
        ))),
    }
}

fn parse_mouse_button(button: &str) -> Result<MouseButton> {
    match button {
        "left" => Ok(MouseButton::Left),
        "middle" => Ok(MouseButton::Middle),
        "right" => Ok(MouseButton::Right),
        "four" => Ok(MouseButton::Four),
        "five" => Ok(MouseButton::Five),
        _ => Err(Error::from_reason(format!(
            "Unknown mouse button: {button}"
        ))),
    }
}

#[napi]
pub fn terminal_spawn(options: JsTerminalSpawnOptions) -> Result<()> {
    let extra_env = options
        .extra_env
        .unwrap_or_default()
        .into_iter()
        .map(|entry| (entry.key, entry.value))
        .collect();
    terminal_lifecycle::spawn_terminal(TerminalSpawnRequest {
        koma_id: options.koma_id,
        grid: SessionGrid {
            cols: options.cols,
            rows: options.rows,
            cell_px_w: options.cell_px_w,
            cell_px_h: options.cell_px_h,
        },
        bounds: options.bounds.into(),
        cwd: options.cwd,
        shell: options.shell,
        command: options.command,
        extra_env,
        dark: options.dark,
    })
    .map_err(Error::from_reason)
}

#[napi]
pub fn terminal_update_overlay(
    koma_id: String,
    bounds: JsSurfaceBounds,
    overlay: JsOverlayState,
) -> Result<()> {
    terminal_lifecycle::update_overlay(&koma_id, bounds.into(), overlay.into())
        .map_err(Error::from_reason)
}

#[napi]
pub fn terminal_resize(
    koma_id: String,
    cols: u16,
    rows: u16,
    cell_px_w: u32,
    cell_px_h: u32,
) -> Result<()> {
    terminal_lifecycle::resize_terminal(&koma_id, cols, rows, cell_px_w, cell_px_h)
        .map_err(Error::from_reason)
}

#[napi]
pub fn terminal_send_key(
    koma_id: String,
    code: String,
    mods: JsKeyModifiers,
    #[napi(ts_arg_type = "'press' | 'repeat' | 'release'")] action: String,
) -> Result<bool> {
    let key_code = KeyCode::from_name(&code)
        .ok_or_else(|| Error::from_reason(format!("Unknown key code: {code}")))?;
    let key_action = parse_key_action(&action)?;
    terminal_lifecycle::send_key(&koma_id, key_code, mods.into(), key_action)
        .map_err(Error::from_reason)
}

#[napi]
pub fn terminal_write_input(koma_id: String, text: String) -> Result<bool> {
    terminal_lifecycle::write_input(&koma_id, text.as_bytes()).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_begin_selection(koma_id: String, col: u16, row: u16, taps: u32) -> Result<bool> {
    terminal_lifecycle::begin_selection(&koma_id, col, row, taps).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_extend_selection(koma_id: String, col: u16, row: u16) -> Result<bool> {
    terminal_lifecycle::extend_selection(&koma_id, col, row).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_select_all(koma_id: String) -> Result<bool> {
    terminal_lifecycle::select_all(&koma_id).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_clear_selection(koma_id: String) -> Result<bool> {
    terminal_lifecycle::clear_selection(&koma_id).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_clear_screen(koma_id: String) -> Result<bool> {
    terminal_lifecycle::clear_screen(&koma_id).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_copy_selection(koma_id: String) -> Result<Option<String>> {
    terminal_lifecycle::copy_selection(&koma_id).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_paste(koma_id: String, text: String) -> Result<bool> {
    terminal_lifecycle::paste(&koma_id, &text).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_scroll(koma_id: String, delta: i32, x: Option<f64>, y: Option<f64>) -> Result<()> {
    let x = x.map(|v| v as f32);
    let y = y.map(|v| v as f32);
    terminal_lifecycle::scroll_viewport(&koma_id, delta as isize, x, y).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_scroll_to_bottom(koma_id: String) -> Result<()> {
    terminal_lifecycle::scroll_to_bottom(&koma_id).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_link_at(koma_id: String, col: u16, row: u16) -> Result<Option<String>> {
    terminal_lifecycle::link_at(&koma_id, col, row).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_adjust_zoom(koma_id: String, step: i32, default_zoom: f64) -> Result<f64> {
    let step = i8::try_from(step.clamp(-128, 127)).unwrap_or(0);
    terminal_lifecycle::adjust_zoom(&koma_id, step, default_zoom).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_pinch_zoom(koma_id: String, scale: f64) -> Result<f64> {
    terminal_lifecycle::pinch_zoom(&koma_id, scale).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_send_mouse(koma_id: String, input: JsMouseInput) -> Result<bool> {
    let action = parse_mouse_action(&input.action)?;
    let button = input
        .button
        .as_deref()
        .map(parse_mouse_button)
        .transpose()?;
    terminal_lifecycle::send_mouse(
        &koma_id,
        MouseInput {
            x: input.x as f32,
            y: input.y as f32,
            width_px: input.width_px,
            height_px: input.height_px,
            cell_width_px: input.cell_width_px,
            cell_height_px: input.cell_height_px,
            action,
            button,
            mods: input.mods.into(),
            any_button_pressed: input.any_button_pressed,
        },
    )
    .map_err(Error::from_reason)
}

#[napi]
pub fn terminal_poll(koma_id: String, include_frame: Option<bool>) -> Result<JsTerminalPollResult> {
    let (out, frame, zoom) =
        terminal_lifecycle::poll_terminal(&koma_id).map_err(Error::from_reason)?;
    Ok(JsTerminalPollResult {
        frame: if include_frame == Some(true) {
            frame.map(|snap| JsTerminalFrame::from_snapshot(snap, zoom))
        } else {
            None
        },
        exited: out.exited,
        bell: out.bell,
        prompt_started: out.prompt_started,
        title_changed: out.title_changed,
        pwd_changed: out.pwd_changed,
        clipboard_write: out.clipboard_write,
        open_link: out.open_link,
        notifications: out
            .notifications
            .into_iter()
            .map(|(title, body)| JsTerminalNotification { title, body })
            .collect(),
        program_statuses: out
            .program_statuses
            .into_iter()
            .map(|s| JsTerminalProgramStatus {
                state: s.state,
                kind: s.kind,
                progress: s.progress.map(u32::from),
                id: s.id,
                app: s.app,
                title: s.title,
                message: s.message,
            })
            .collect(),
    })
}

#[napi]
pub fn terminal_snapshot_text(koma_id: String, lines: Option<u32>) -> Result<String> {
    terminal_lifecycle::snapshot_text(&koma_id, lines.map(|n| n as usize))
        .map_err(Error::from_reason)
}

#[napi]
pub fn terminal_run_command(koma_id: String, command: String) -> Result<bool> {
    terminal_lifecycle::run_command(&koma_id, &command).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_press_chord(koma_id: String, chord: String) -> Result<bool> {
    terminal_lifecycle::press_chord(&koma_id, &chord).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_signal_foreground(koma_id: String, signal: String) -> Result<bool> {
    terminal_lifecycle::signal_foreground(&koma_id, &signal).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_screenshot_png(koma_id: String) -> Result<String> {
    terminal_lifecycle::screenshot_png_base64(&koma_id).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_close(koma_id: String) -> bool {
    terminal_lifecycle::close_terminal(&koma_id)
}

#[napi]
pub fn terminal_reload_settings(dark: bool) -> Result<()> {
    terminal_lifecycle::reload_settings(dark).map_err(Error::from_reason)
}

#[napi]
pub fn terminal_resolve_restore_command(
    command: Option<String>,
    session_prefixes: Vec<String>,
) -> Option<String> {
    terminal_lifecycle::resolve_terminal_restore_command(command.as_deref(), &session_prefixes)
}
