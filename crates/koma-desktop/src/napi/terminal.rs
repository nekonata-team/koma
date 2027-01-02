#![expect(
    clippy::needless_pass_by_value,
    reason = "napi-derive JS string/struct bindings require owned values"
)]

use crate::terminal_lifecycle;
use crate::terminal_types::KeyModifiers;
use napi::{Env, Error, JsUnknown, Result};
use napi_derive::napi;

#[napi(ts_args_type = "options: TerminalSpawnOptions")]
pub fn terminal_spawn(env: Env, options: JsUnknown) -> Result<()> {
    terminal_lifecycle::spawn_terminal(env.from_js_value(options)?).map_err(Error::from_reason)
}

#[napi(ts_args_type = "komaId: string, bounds: SurfaceBounds, overlay: OverlayState")]
pub fn terminal_update_overlay(
    env: Env,
    koma_id: String,
    bounds: JsUnknown,
    overlay: JsUnknown,
) -> Result<()> {
    terminal_lifecycle::update_overlay(
        &koma_id,
        env.from_js_value(bounds)?,
        env.from_js_value(overlay)?,
    )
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

#[napi(
    ts_args_type = "komaId: string, code: string, mods: KeyModifiers, action: 'press' | 'repeat' | 'release'"
)]
pub fn terminal_send_key(
    env: Env,
    koma_id: String,
    code: String,
    mods: JsUnknown,
    action: String,
) -> Result<bool> {
    terminal_lifecycle::send_key(
        &koma_id,
        &code,
        env.from_js_value::<KeyModifiers, _>(mods)?.into(),
        &action,
    )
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

#[napi(ts_args_type = "komaId: string, input: TerminalMouseInput")]
pub fn terminal_send_mouse(env: Env, koma_id: String, input: JsUnknown) -> Result<bool> {
    terminal_lifecycle::send_mouse(&koma_id, env.from_js_value(input)?).map_err(Error::from_reason)
}

#[napi(ts_return_type = "TerminalPollResult")]
pub fn terminal_poll(env: Env, koma_id: String, include_frame: Option<bool>) -> Result<JsUnknown> {
    let result = terminal_lifecycle::poll_terminal(&koma_id, include_frame.unwrap_or(false))
        .map_err(Error::from_reason)?;
    env.to_js_value(&result)
}

#[napi]
pub fn terminal_snapshot_text(
    koma_id: String,
    lines: Option<u32>,
    unwrap: Option<bool>,
) -> Result<String> {
    terminal_lifecycle::snapshot_text(&koma_id, lines.map(|n| n as usize), unwrap.unwrap_or(false))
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

#[napi(ts_return_type = "TerminalFrame")]
pub fn terminal_capture_frame(env: Env, koma_id: String) -> Result<JsUnknown> {
    let frame = terminal_lifecycle::capture_frame(&koma_id).map_err(Error::from_reason)?;
    env.to_js_value(&frame)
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
