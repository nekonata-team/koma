//! PTY + `libghostty-vt` session lifecycle and OSC 99 notification scanning.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::input::{encode_key, encode_mouse, KeyAction, KeyCode, KeyModifiers, MouseInput};
use crate::links::link_at as detect_link_at;
use crate::pty::{Pty, WakeCallback};
use libghostty_vt::color::Palette;
use libghostty_vt::effect::{
    ClipboardLocation, ClipboardWriteError, ConformanceLevel, DeviceAttributeFeature,
    DeviceAttributes, DeviceType, PrimaryDeviceAttributes,
    ProgramStatusKind as VtProgramStatusKind, ProgramStatusState as VtProgramStatusState,
    SecondaryDeviceAttributes, SemanticPromptKind, TertiaryDeviceAttributes,
};
use libghostty_vt::fmt::{Format as FmtFormat, Formatter};
use libghostty_vt::grid_ref::TrackedGridRef;
use libghostty_vt::mode::Mode;
use libghostty_vt::point::{Coordinate, Point as GridPoint, Space};
use libghostty_vt::render::{CellIterator, ImageIterator, RowIterator};
use libghostty_vt::report::{SizeReport, SizeReportSize};
use libghostty_vt::terminal::ScrollViewport;
use libghostty_vt::{key, mouse, RenderState, Terminal};

use crate::{
    init_png_decoder, KomaTermAction, Rgb, TermProgramStatusEvent, TermProgramStatusKind,
    TermProgramStatusState, TerminalColors,
};

const DRAIN_BUDGET: Duration = Duration::from_millis(4);
const BACKLOG_CHUNKS: usize = 32;

/// Lightweight byte-wise scanner for Kitty desktop notifications (OSC 99),
/// which `libghostty-vt` does not yet route to `on_desktop_notification`.
#[derive(Default)]
pub(crate) struct Osc99Scanner {
    state: Osc99State,
    buf: Vec<u8>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Osc99State {
    #[default]
    Ground,
    Esc,
    Osc,
    Nine1,
    Nine2,
    Payload,
    PayloadEsc,
}

impl Osc99Scanner {
    pub(crate) fn feed(&mut self, bytes: &[u8], out: &mut Vec<KomaTermAction>) {
        if self.state == Osc99State::Ground && !bytes.contains(&0x1b) {
            return;
        }
        for &b in bytes {
            self.state = match self.state {
                Osc99State::Ground => {
                    if b == 0x1b {
                        Osc99State::Esc
                    } else {
                        Osc99State::Ground
                    }
                }
                Osc99State::Esc => match b {
                    b']' => Osc99State::Osc,
                    0x1b => Osc99State::Esc,
                    _ => Osc99State::Ground,
                },
                Osc99State::Osc => match b {
                    b'9' => Osc99State::Nine1,
                    0x1b => Osc99State::Esc,
                    _ => Osc99State::Ground,
                },
                Osc99State::Nine1 => match b {
                    b'9' => Osc99State::Nine2,
                    0x1b => Osc99State::Esc,
                    _ => Osc99State::Ground,
                },
                Osc99State::Nine2 => match b {
                    b';' => {
                        self.buf.clear();
                        Osc99State::Payload
                    }
                    0x1b => Osc99State::Esc,
                    _ => Osc99State::Ground,
                },
                Osc99State::Payload => match b {
                    0x07 => {
                        if let Some(action) = parse_osc99_payload(&self.buf) {
                            out.push(action);
                        }
                        self.buf.clear();
                        Osc99State::Ground
                    }
                    0x1b => Osc99State::PayloadEsc,
                    _ => {
                        if self.buf.len() < 4096 {
                            self.buf.push(b);
                        }
                        Osc99State::Payload
                    }
                },
                Osc99State::PayloadEsc => match b {
                    b'\\' => {
                        if let Some(action) = parse_osc99_payload(&self.buf) {
                            out.push(action);
                        }
                        self.buf.clear();
                        Osc99State::Ground
                    }
                    b']' => {
                        self.buf.clear();
                        Osc99State::Osc
                    }
                    _ => {
                        self.buf.clear();
                        Osc99State::Ground
                    }
                },
            };
        }
    }
}

fn parse_osc99_payload(raw: &[u8]) -> Option<KomaTermAction> {
    let text = std::str::from_utf8(raw).ok()?;
    let (meta, payload) = text.split_once(';')?;
    let mut is_body = false;
    let mut done = true;
    for kv in meta.split(':') {
        if let Some((k, v)) = kv.split_once('=') {
            match k {
                "p" => is_body = v == "body",
                "d" => done = v != "0",
                _ => {}
            }
        }
    }
    if !done || payload.is_empty() {
        return None;
    }
    if is_body {
        Some(KomaTermAction::Notification {
            title: String::new(),
            body: payload.to_string(),
        })
    } else {
        Some(KomaTermAction::Notification {
            title: payload.to_string(),
            body: String::new(),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrainResult {
    pub changed: bool,
    pub backlog: bool,
}

pub struct GhosttySession {
    pub terminal: Terminal<'static, 'static>,
    pub render_state: RenderState<'static>,
    pub row_iter: RowIterator<'static>,
    pub cell_iter: CellIterator<'static>,
    pub image_iter: ImageIterator<'static>,
    pub key_encoder: key::Encoder<'static>,
    pub mouse_encoder: mouse::Encoder<'static>,
    osc99: Osc99Scanner,
    // Disconnect a blocked sender before Pty::drop waits for the child.
    rx: Receiver<Vec<u8>>,
    pub pty: Rc<Pty>,
    on_wake: Option<WakeCallback>,
    pending_actions: Rc<RefCell<Vec<KomaTermAction>>>,
    reported_size: Rc<Cell<SizeReportSize>>,
    focused: Option<bool>,
    pub cols: u16,
    pub rows: u16,
    pub cell_px_w: u32,
    pub cell_px_h: u32,
    pub exited: bool,
    selection_anchor: Option<(TrackedGridRef, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionGrid {
    pub cols: u16,
    pub rows: u16,
    pub cell_px_w: u32,
    pub cell_px_h: u32,
}

impl GhosttySession {
    pub fn spawn(
        grid: SessionGrid,
        cwd: Option<&Path>,
        shell: Option<&str>,
        command: Option<&str>,
        extra_env: &[(String, String)],
        colors: &TerminalColors,
        on_wake: Option<WakeCallback>,
    ) -> Result<Self, String> {
        init_png_decoder();
        let SessionGrid {
            cols,
            rows,
            cell_px_w,
            cell_px_h,
        } = grid;
        let cols = cols.max(2);
        let rows = rows.max(2);

        // Locals drop in reverse order on initialization errors: disconnect rx first.
        let pty;
        let (tx, rx) = mpsc::sync_channel(BACKLOG_CHUNKS);
        pty = Pty::spawn(
            (cols, rows),
            shell,
            command,
            extra_env,
            cwd,
            tx,
            on_wake.clone(),
        )
        .map_err(|e| format!("Pty::spawn failed: {e}"))?;
        let reply_writer = Rc::clone(&pty);

        let mut terminal = Terminal::new(cols, rows).map_err(|e| format!("Terminal::new: {e}"))?;
        terminal
            .resize(cols, rows, cell_px_w.max(1), cell_px_h.max(1))
            .map_err(|e| format!("Terminal::resize: {e}"))?;
        terminal
            .set_kitty_image_storage_limit(Some(128 * 1024 * 1024))
            .map_err(|e| format!("set_kitty_image_storage_limit: {e}"))?;

        apply_colors_to_terminal(&mut terminal, colors);

        let pending_actions = Rc::new(RefCell::new(Vec::new()));
        terminal
            .on_pty_write(move |_, data| {
                let _ = reply_writer.write(data);
            })
            .map_err(|e| format!("on_pty_write: {e}"))?;

        {
            let actions = Rc::clone(&pending_actions);
            let _ = terminal.on_bell(move |_| {
                actions.borrow_mut().push(KomaTermAction::Bell);
            });
        }
        {
            let actions = Rc::clone(&pending_actions);
            let _ = terminal.on_title_changed(move |term| {
                if let Ok(title) = term.title() {
                    let s = String::from_utf8_lossy(title).into_owned();
                    actions.borrow_mut().push(KomaTermAction::TitleChanged(s));
                }
            });
        }
        {
            let actions = Rc::clone(&pending_actions);
            let _ = terminal.on_pwd_changed(move |term| {
                if let Ok(pwd) = term.pwd() {
                    let raw = String::from_utf8_lossy(pwd);
                    let decoded = decode_osc7_pwd(&raw);
                    if !decoded.is_empty() {
                        actions
                            .borrow_mut()
                            .push(KomaTermAction::PwdChanged(decoded));
                    }
                }
            });
        }
        {
            let actions = Rc::clone(&pending_actions);
            let _ = terminal.on_desktop_notification(move |_, notif| {
                let title = String::from_utf8_lossy(notif.title()).into_owned();
                let body = String::from_utf8_lossy(notif.body()).into_owned();
                actions
                    .borrow_mut()
                    .push(KomaTermAction::Notification { title, body });
            });
        }
        {
            let actions = Rc::clone(&pending_actions);
            let _ = terminal.on_program_status(move |_, report| {
                let Ok(state) = report.state() else {
                    return;
                };
                let state = match state {
                    VtProgramStatusState::Idle => TermProgramStatusState::Idle,
                    VtProgramStatusState::Working => TermProgramStatusState::Working,
                    VtProgramStatusState::Blocked => TermProgramStatusState::Blocked,
                    VtProgramStatusState::Done => TermProgramStatusState::Done,
                    VtProgramStatusState::Error => TermProgramStatusState::Error,
                    VtProgramStatusState::Clear => TermProgramStatusState::Clear,
                    _ => return,
                };
                let kind = match report.kind().unwrap_or(VtProgramStatusKind::None) {
                    VtProgramStatusKind::Permission => TermProgramStatusKind::Permission,
                    VtProgramStatusKind::Question => TermProgramStatusKind::Question,
                    VtProgramStatusKind::Auth => TermProgramStatusKind::Auth,
                    _ => TermProgramStatusKind::None,
                };
                actions
                    .borrow_mut()
                    .push(KomaTermAction::ProgramStatus(TermProgramStatusEvent {
                        state,
                        kind,
                        progress: report.progress(),
                        id: String::from_utf8_lossy(report.id()).into_owned(),
                        app: String::from_utf8_lossy(report.app()).into_owned(),
                        title: String::from_utf8_lossy(report.title()).into_owned(),
                        message: String::from_utf8_lossy(report.message()).into_owned(),
                    }));
            });
        }
        {
            let actions = Rc::clone(&pending_actions);
            let _ = terminal.on_semantic_prompt(move |_, event| {
                if matches!(event.kind(), Ok(SemanticPromptKind::PromptStart)) {
                    actions.borrow_mut().push(KomaTermAction::PromptStarted);
                }
            });
        }
        let reported_size = Rc::new(Cell::new(SizeReportSize {
            rows,
            columns: cols,
            cell_width: cell_px_w.max(1),
            cell_height: cell_px_h.max(1),
        }));
        register_size_report(&mut terminal, Rc::clone(&reported_size));
        register_device_attributes(&mut terminal);
        {
            let actions = Rc::clone(&pending_actions);
            let _ = terminal.on_clipboard_write(move |_, write| {
                let contents = write.contents().collect::<Vec<_>>();
                let text = match contents.iter().find(|content| {
                    content.mime == b"text/plain" || content.mime.starts_with(b"text/plain;")
                }) {
                    Some(content) => String::from_utf8(content.data.to_vec()).ok(),
                    None if contents.is_empty() => Some(String::new()),
                    None => None,
                };
                drop(contents);
                if write.location() == ClipboardLocation::Standard {
                    if let Some(text) = text {
                        actions
                            .borrow_mut()
                            .push(KomaTermAction::ClipboardWrite(text));
                        write.reply(Ok(())).finish();
                        return;
                    }
                }
                write.reply(Err(ClipboardWriteError::Unsupported)).finish();
            });
        }
        // A read callback also enables Kitty paste events. Leave it unset until
        // clipboard reads have a policy so user-initiated paste still sends text.

        Ok(Self {
            terminal,
            render_state: RenderState::new().map_err(|e| format!("RenderState::new: {e}"))?,
            row_iter: RowIterator::new().map_err(|e| format!("RowIterator::new: {e}"))?,
            cell_iter: CellIterator::new().map_err(|e| format!("CellIterator::new: {e}"))?,
            image_iter: ImageIterator::new().map_err(|e| format!("ImageIterator::new: {e}"))?,
            key_encoder: key::Encoder::new().map_err(|e| format!("key::Encoder::new: {e}"))?,
            mouse_encoder: mouse::Encoder::new()
                .map_err(|e| format!("mouse::Encoder::new: {e}"))?,
            osc99: Osc99Scanner::default(),
            rx,
            pty,
            on_wake,
            pending_actions,
            reported_size,
            focused: None,
            cols,
            rows,
            cell_px_w,
            cell_px_h,
            exited: false,
            selection_anchor: None,
        })
    }

    pub fn drain(&mut self) -> DrainResult {
        let deadline = Instant::now() + DRAIN_BUDGET;
        let mut changed = false;
        let mut backlog = false;
        loop {
            match self.rx.try_recv() {
                Ok(bytes) => {
                    {
                        let mut actions = self.pending_actions.borrow_mut();
                        self.osc99.feed(&bytes, &mut actions);
                    }
                    self.terminal.vt_write(&bytes);
                    changed = true;
                    if Instant::now() >= deadline {
                        backlog = true;
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if !self.exited && self.pty.child_exited() {
                        self.exited = true;
                        self.pending_actions
                            .borrow_mut()
                            .push(KomaTermAction::Exited);
                        changed = true;
                    }
                    break;
                }
            }
        }
        if backlog {
            if let Some(wake) = self.on_wake.as_ref() {
                wake();
            }
        }
        DrainResult { changed, backlog }
    }

    pub fn take_actions(&self) -> Vec<KomaTermAction> {
        std::mem::take(&mut *self.pending_actions.borrow_mut())
    }

    pub fn resize(&mut self, cols: u16, rows: u16, cell_px_w: u32, cell_px_h: u32) {
        let cols = cols.max(2);
        let rows = rows.max(2);
        let cell_px_w = cell_px_w.max(1);
        let cell_px_h = cell_px_h.max(1);
        if cols == self.cols
            && rows == self.rows
            && cell_px_w == self.cell_px_w
            && cell_px_h == self.cell_px_h
        {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.cell_px_w = cell_px_w;
        self.cell_px_h = cell_px_h;
        let size = SizeReportSize {
            rows,
            columns: cols,
            cell_width: cell_px_w,
            cell_height: cell_px_h,
        };
        self.reported_size.set(size);
        let _ = self.terminal.resize(cols, rows, cell_px_w, cell_px_h);
        let _ = self.pty.resize(cols, rows);
        if self.terminal.mode(Mode::IN_BAND_RESIZE).unwrap_or(false) {
            let mut buf = [0u8; 64];
            if let Ok(len) = SizeReport::Mode2048.encode(&size, &mut buf) {
                self.write(&buf[..len]);
            }
        }
    }

    pub fn report_focus(&mut self, focused: bool) {
        // A window transition can also generate a widget focus event.
        if self.focused.replace(focused) != Some(focused)
            && self.terminal.mode(Mode::FOCUS_EVENT).unwrap_or(false)
        {
            self.write(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
    }

    pub fn write(&mut self, bytes: &[u8]) -> bool {
        !self.exited && !bytes.is_empty() && self.pty.write(bytes).is_ok()
    }

    pub fn set_colors(&mut self, colors: &TerminalColors) {
        apply_colors_to_terminal(&mut self.terminal, colors);
    }

    pub fn paste(&mut self, text: &str) -> bool {
        if self.exited || text.is_empty() {
            return false;
        }
        let bracketed = self.terminal.mode(Mode::BRACKETED_PASTE).unwrap_or(false);
        let mut data = text.as_bytes().to_vec();
        let mut buf = vec![0u8; data.len().saturating_add(32)];
        if let Ok(len) = libghostty_vt::paste::encode(&mut data, bracketed, &mut buf) {
            return self.write(&buf[..len]);
        }
        false
    }

    pub fn send_key(
        &mut self,
        code: KeyCode,
        mods: KeyModifiers,
        action: KeyAction,
    ) -> Result<bool, String> {
        self.key_encoder.set_options_from_terminal(&self.terminal);
        #[cfg(target_os = "macos")]
        self.key_encoder
            .set_macos_option_as_alt(libghostty_vt::key::OptionAsAlt::True);
        let mut out = Vec::new();
        encode_key(&mut self.key_encoder, code, mods, action, &mut out)?;
        Ok(!out.is_empty() && self.write(&out))
    }

    pub fn send_mouse(&mut self, input: MouseInput) -> Result<bool, String> {
        if self.exited {
            return Ok(false);
        }
        self.mouse_encoder.set_options_from_terminal(&self.terminal);
        let mut out = Vec::new();
        if encode_mouse(&mut self.mouse_encoder, input, &mut out)? {
            return Ok(self.write(&out));
        }
        Ok(false)
    }

    pub fn scroll_viewport(&mut self, delta: isize) {
        self.scroll_viewport_at(delta, None, None);
    }

    pub fn scroll_viewport_at(&mut self, delta: isize, x: Option<f32>, y: Option<f32>) {
        if delta == 0 {
            return;
        }
        let down = delta > 0;
        let steps = delta.unsigned_abs().min(8);
        let mouse_reporting = [
            libghostty_vt::mode::Mode::X10_MOUSE,
            libghostty_vt::mode::Mode::NORMAL_MOUSE,
            libghostty_vt::mode::Mode::BUTTON_MOUSE,
            libghostty_vt::mode::Mode::ANY_MOUSE,
        ]
        .into_iter()
        .any(|mode| self.terminal.mode(mode).unwrap_or(false));

        if mouse_reporting {
            let button = if down {
                crate::input::MouseButton::Five
            } else {
                crate::input::MouseButton::Four
            };
            let cell_w = self.cell_px_w.max(1);
            let cell_h = self.cell_px_h.max(1);
            let width_px = u32::from(self.cols).saturating_mul(cell_w).max(1);
            let height_px = u32::from(self.rows).saturating_mul(cell_h).max(1);
            let pos_x = x.filter(|v| v.is_finite()).map_or(cell_w as f32, |v| {
                v.clamp(0.0, width_px.saturating_sub(1) as f32)
            });
            let pos_y = y.filter(|v| v.is_finite()).map_or(cell_h as f32, |v| {
                v.clamp(0.0, height_px.saturating_sub(1) as f32)
            });
            let input = MouseInput {
                x: pos_x,
                y: pos_y,
                width_px,
                height_px,
                cell_width_px: cell_w,
                cell_height_px: cell_h,
                action: crate::input::MouseAction::Press,
                button: Some(button),
                mods: KeyModifiers::default(),
                any_button_pressed: false,
            };
            let mut sent = false;
            for _ in 0..steps {
                if self.send_mouse(input).unwrap_or(false) {
                    sent = true;
                } else {
                    break;
                }
            }
            if sent {
                return;
            }
        }

        let alternate_scroll = !mouse_reporting
            && self
                .terminal
                .mode(libghostty_vt::mode::Mode::ALT_SCROLL)
                .unwrap_or(false)
            && (self
                .terminal
                .mode(libghostty_vt::mode::Mode::ALT_SCREEN)
                .unwrap_or(false)
                || self
                    .terminal
                    .mode(libghostty_vt::mode::Mode::ALT_SCREEN_SAVE)
                    .unwrap_or(false)
                || self
                    .terminal
                    .mode(libghostty_vt::mode::Mode::ALT_SCREEN_LEGACY)
                    .unwrap_or(false));
        if alternate_scroll {
            let key = if down {
                KeyCode::ArrowDown
            } else {
                KeyCode::ArrowUp
            };
            for _ in 0..steps {
                if !self
                    .send_key(key, KeyModifiers::default(), KeyAction::Press)
                    .unwrap_or(false)
                {
                    break;
                }
            }
            return;
        }

        let _ = self.terminal.scroll_viewport(ScrollViewport::Delta(delta));
    }

    pub fn scroll_to_bottom(&mut self) {
        let _ = self.terminal.scroll_viewport(ScrollViewport::Bottom);
    }

    pub fn is_exited(&self) -> bool {
        self.exited
    }

    pub fn kitty_report_all(&self) -> bool {
        self.terminal
            .kitty_keyboard_flags()
            .ok()
            .is_some_and(|flags| flags.contains(key::KittyKeyFlags::REPORT_ALL))
    }

    pub fn begin_selection(&mut self, col: u16, row: u16, taps: u32) -> bool {
        let point = GridPoint::Viewport(Coordinate {
            x: col.min(self.cols.saturating_sub(1)),
            y: u32::from(row.min(self.rows.saturating_sub(1))),
        });
        let Ok(cell) = self.terminal.grid_ref(point) else {
            return false;
        };
        let selection = match taps {
            0 | 1 => None,
            2 => self.terminal.select_word(cell).finish().ok().flatten(),
            _ => self.terminal.select_line(cell).finish().ok().flatten(),
        };
        if self.terminal.set_selection(selection).is_err() {
            return false;
        }
        self.selection_anchor = self
            .terminal
            .track_grid_ref(point)
            .ok()
            .map(|anchor| (anchor, taps));
        true
    }

    pub fn extend_selection(&mut self, col: u16, row: u16) -> bool {
        let Some((anchor, taps)) = self.selection_anchor.as_ref() else {
            return false;
        };
        let point = GridPoint::Viewport(Coordinate {
            x: col.min(self.cols.saturating_sub(1)),
            y: u32::from(row.min(self.rows.saturating_sub(1))),
        });
        let Ok(Some(anchor)) = anchor.snapshot(&self.terminal) else {
            return false;
        };
        let Ok(end) = self.terminal.grid_ref(point) else {
            return false;
        };
        let Ok(Some(a)) = self.terminal.point_from_grid_ref(anchor, Space::Screen) else {
            return false;
        };
        let Ok(Some(b)) = self.terminal.point_from_grid_ref(end, Space::Screen) else {
            return false;
        };
        let selection = match taps {
            0 | 1 if a == b => None,
            0 | 1 => Some(self.terminal.select(anchor, end, false)),
            2 if a == b => self.terminal.select_word(anchor).finish().ok().flatten(),
            2 => self
                .terminal
                .select_word_between(anchor, end)
                .finish()
                .ok()
                .flatten(),
            _ => {
                let (first, last) = if (a.y, a.x) <= (b.y, b.x) {
                    (anchor, end)
                } else {
                    (end, anchor)
                };
                let Ok(Some(first)) = self.terminal.select_line(first).finish() else {
                    return false;
                };
                let Ok(Some(last)) = self.terminal.select_line(last).finish() else {
                    return false;
                };
                Some(self.terminal.select(first.start(), last.end(), false))
            }
        };
        self.terminal.set_selection(selection).is_ok()
    }

    pub fn select_all(&mut self) -> bool {
        self.selection_anchor = None;
        let Ok(Some(selection)) = self.terminal.select_all() else {
            return false;
        };
        self.terminal.set_selection(Some(selection)).is_ok()
    }

    pub fn clear_selection(&mut self) -> bool {
        self.selection_anchor = None;
        let had = self.has_selection();
        let _ = self.terminal.set_selection(None);
        had
    }

    pub fn clear_screen(&mut self) {
        self.clear_selection();
        self.terminal.vt_write(b"\x1b[2J\x1b[3J\x1b[H");
    }

    pub fn has_selection(&self) -> bool {
        self.terminal.selection().ok().flatten().is_some()
    }

    pub fn selected_text(&self) -> Option<String> {
        let selection = self.terminal.selection().ok()??;
        let mut formatter = Formatter::new(&self.terminal).ok()?;
        formatter.set_format(FmtFormat::Plain).ok()?;
        formatter.set_trim(true).ok()?;
        formatter.set_unwrap(true).ok()?;
        formatter.set_selection(Some(selection)).ok()?;
        let bytes = formatter.format_alloc(None).ok()?;
        (!bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn link_at(&self, col: u16, row: u16) -> Option<String> {
        detect_link_at(
            &self.terminal,
            GridPoint::Viewport(Coordinate {
                x: col,
                y: u32::from(row),
            }),
        )
    }

    pub fn signal_foreground(&self, signal: &str) -> Result<(), String> {
        if self.exited {
            return Err("Terminal session has exited".to_owned());
        }
        self.pty
            .signal_foreground(signal)
            .map_err(|e| format!("Failed to signal terminal: {e}"))
    }

    pub fn ai_screen_rows(&self, limit: Option<usize>) -> Option<(Vec<String>, usize, usize)> {
        let mut fmt = Formatter::new(&self.terminal).ok()?;
        fmt.set_format(FmtFormat::Plain).ok()?;
        let bytes = fmt.format_alloc(None).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        let all: Vec<String> = text.lines().map(str::to_owned).collect();
        let total = all.len();
        let rows = match limit {
            Some(n) if n < total => all[total - n..].to_vec(),
            _ => all,
        };
        let cols = usize::from(self.cols);
        Some((rows, total, cols))
    }
}

fn register_size_report(terminal: &mut Terminal<'_, '_>, size: Rc<Cell<SizeReportSize>>) {
    let _ = terminal.on_size(move |_| Some(size.get()));
}

fn register_device_attributes(terminal: &mut Terminal<'_, '_>) {
    const FEATURES: [DeviceAttributeFeature; 2] = [
        DeviceAttributeFeature::ANSI_COLOR,
        DeviceAttributeFeature::CLIPBOARD,
    ];
    let _ = terminal.on_device_attributes(|_| {
        Some(DeviceAttributes {
            primary: PrimaryDeviceAttributes::new(ConformanceLevel::VT220, &FEATURES),
            secondary: SecondaryDeviceAttributes {
                device_type: DeviceType::VT220,
                firmware_version: 10,
                rom_cartridge: 0,
            },
            tertiary: TertiaryDeviceAttributes::default(),
        })
    });
}

pub fn apply_colors_to_terminal(terminal: &mut Terminal<'_, '_>, colors: &TerminalColors) {
    let default_fg = colors.foreground.unwrap_or(Rgb::new(0xa9, 0xb1, 0xd6));
    let default_bg = colors.background.unwrap_or(Rgb::new(0x1a, 0x1b, 0x26));
    let _ = terminal.set_default_fg_color(Some(default_fg.to_vt()));
    let _ = terminal.set_default_bg_color(Some(default_bg.to_vt()));
    if let Some(cursor) = colors.cursor {
        let _ = terminal.set_default_cursor_color(Some(cursor.to_vt()));
    }
    if !colors.palette.is_empty() {
        let mut palette = Palette::default();
        for &(idx, rgb) in &colors.palette {
            palette.0[idx as usize] = rgb.to_vt();
        }
        let _ = terminal.set_default_color_palette(Some(palette));
    }
}

fn decode_osc7_pwd(raw: &str) -> String {
    let path = if let Some(rest) = raw.strip_prefix("file://") {
        rest.find('/').map(|i| &rest[i..]).unwrap_or(rest)
    } else {
        raw
    };
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn closing_with_a_full_output_queue_does_not_block() {
        use std::time::Duration;

        // Keep the timeout off the thread that may block in child.wait().
        let (done, closed) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let (wake, output) = mpsc::channel();
            let session = GhosttySession::spawn(
                SessionGrid {
                    cols: 80,
                    rows: 24,
                    cell_px_w: 8,
                    cell_px_h: 16,
                },
                None,
                Some("/bin/sh"),
                Some("exec yes abcdefghijklmnopqrstuvwxyz"),
                &[],
                &TerminalColors::default(),
                Some(std::sync::Arc::new(move || {
                    let _ = wake.send(());
                })),
            )
            .unwrap();
            for _ in 0..BACKLOG_CHUNKS {
                output.recv().unwrap();
            }
            drop(session);
            done.send(()).unwrap();
        });
        closed.recv_timeout(Duration::from_secs(5)).unwrap();
        worker.join().unwrap();
    }

    #[test]
    fn osc99_scanner_handles_st_bel_and_split_chunks() {
        let mut scanner = Osc99Scanner::default();
        let mut actions = Vec::new();
        for chunk in [
            b"\x1b]9".as_slice(),
            b"9;i=1:d=1;OSC 99 ".as_slice(),
            b"Kitty test\x1b\\".as_slice(),
        ] {
            scanner.feed(chunk, &mut actions);
        }
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            KomaTermAction::Notification { title, body } => {
                assert_eq!(title, "OSC 99 Kitty test");
                assert!(body.is_empty());
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn device_attributes_advertises_osc52_clipboard() {
        let replies = Rc::new(RefCell::new(Vec::<u8>::new()));
        let mut terminal = Terminal::new(80, 24).unwrap();
        {
            let replies = Rc::clone(&replies);
            terminal
                .on_pty_write(move |_, data| replies.borrow_mut().extend_from_slice(data))
                .unwrap();
        }
        register_device_attributes(&mut terminal);
        terminal.vt_write(b"\x1b[c");
        assert_eq!(replies.borrow().as_slice(), b"\x1b[?62;22;52c");
    }

    #[test]
    fn size_report_answers_csi_14_and_16_t() {
        let replies = Rc::new(RefCell::new(Vec::<u8>::new()));
        let mut terminal = Terminal::new(80, 24).unwrap();
        {
            let replies = Rc::clone(&replies);
            terminal
                .on_pty_write(move |_, data| replies.borrow_mut().extend_from_slice(data))
                .unwrap();
        }
        let size = Rc::new(Cell::new(SizeReportSize {
            rows: 24,
            columns: 80,
            cell_width: 16,
            cell_height: 32,
        }));
        register_size_report(&mut terminal, Rc::clone(&size));

        terminal.vt_write(b"\x1b[16t");
        assert_eq!(replies.borrow().as_slice(), b"\x1b[6;32;16t");

        replies.borrow_mut().clear();
        size.set(SizeReportSize {
            rows: 30,
            columns: 100,
            cell_width: 18,
            cell_height: 36,
        });
        terminal.vt_write(b"\x1b[14t");
        assert_eq!(replies.borrow().as_slice(), b"\x1b[4;1080;1800t");
    }

    #[test]
    fn osc52_read_is_prohibited_and_emits_no_reply() {
        let replies = Rc::new(RefCell::new(Vec::<u8>::new()));
        let mut terminal = Terminal::new(80, 24).unwrap();
        {
            let replies = Rc::clone(&replies);
            terminal
                .on_pty_write(move |_, data| replies.borrow_mut().extend_from_slice(data))
                .unwrap();
        }
        // Explicitly leave on_clipboard_read unset (same as GhosttySession::spawn).
        terminal.vt_write(b"\x1b]52;c;?\x07");
        assert!(replies.borrow().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn session_emits_title_pwd_bell_notification_and_exited_without_ui() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let wakes = Arc::new(AtomicUsize::new(0));
        let wakes_cb = Arc::clone(&wakes);
        let mut session = GhosttySession::spawn(
            SessionGrid {
                cols: 80,
                rows: 24,
                cell_px_w: 10,
                cell_px_h: 20,
            },
            None,
            Some("/bin/sh"),
            Some("printf '\\a\\e]2;MyTitle\\a\\e]7;file://localhost/tmp/dir%%20a\\a\\e]99;i=1:d=1;Done\\a'"),
            &[],
            &TerminalColors::default(),
            Some(Arc::new(move || {
                wakes_cb.fetch_add(1, Ordering::Relaxed);
            })),
        )
        .unwrap();

        let mut actions = Vec::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            let _ = session.drain();
            actions.extend(session.take_actions());
            if actions.iter().any(|a| matches!(a, KomaTermAction::Exited)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        assert!(wakes.load(Ordering::Relaxed) > 0);
        assert!(actions.iter().any(|a| matches!(a, KomaTermAction::Bell)));
        assert!(actions
            .iter()
            .any(|a| matches!(a, KomaTermAction::TitleChanged(t) if t == "MyTitle")));
        assert!(actions
            .iter()
            .any(|a| matches!(a, KomaTermAction::PwdChanged(p) if p == "/tmp/dir a")));
        assert!(actions
            .iter()
            .any(|a| matches!(a, KomaTermAction::Notification { title, .. } if title == "Done")));
        assert!(actions.iter().any(|a| matches!(a, KomaTermAction::Exited)));
    }
}
