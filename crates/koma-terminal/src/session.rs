//! PTY + `libghostty-vt` session lifecycle and OSC 99 notification scanning.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use libghostty_vt::color::Palette;
use libghostty_vt::effect::{
    ClipboardLocation, ClipboardWriteError, ConformanceLevel, DeviceAttributeFeature,
    DeviceAttributes, DeviceType, PrimaryDeviceAttributes,
    ProgramStatusKind as VtProgramStatusKind, ProgramStatusState as VtProgramStatusState,
    SecondaryDeviceAttributes, SemanticPromptKind, TertiaryDeviceAttributes,
};
use libghostty_vt::mode::Mode;
use libghostty_vt::render::{CellIterator, ImageIterator, RowIterator};
use libghostty_vt::report::{SizeReport, SizeReportSize};
use libghostty_vt::{key, mouse, RenderState, Terminal};
use makepad_app_terminal::pty::{Pty, PtyWriter};
use makepad_widgets::makepad_platform::thread::SignalToUI;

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

pub(crate) struct GhosttySession {
    pub(crate) terminal: Terminal<'static, 'static>,
    pub(crate) render_state: RenderState<'static>,
    pub(crate) row_iter: RowIterator<'static>,
    pub(crate) cell_iter: CellIterator<'static>,
    pub(crate) image_iter: ImageIterator<'static>,
    pub(crate) key_encoder: key::Encoder<'static>,
    pub(crate) mouse_encoder: mouse::Encoder<'static>,
    osc99: Osc99Scanner,
    pub(crate) pty: Pty,
    writer: PtyWriter,
    rx: Receiver<Vec<u8>>,
    pending_actions: Rc<RefCell<Vec<KomaTermAction>>>,
    reported_size: Rc<Cell<SizeReportSize>>,
    focused: Option<bool>,
    pub(crate) cols: u16,
    pub(crate) rows: u16,
    pub(crate) cell_px_w: u32,
    pub(crate) cell_px_h: u32,
    pub(crate) exited: bool,
}

impl GhosttySession {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn(
        cols: u16,
        rows: u16,
        cell_px_w: u32,
        cell_px_h: u32,
        cwd: Option<&Path>,
        shell: Option<&str>,
        command: Option<&str>,
        extra_env: &[(String, String)],
        colors: &TerminalColors,
    ) -> Result<Self, String> {
        init_png_decoder();
        let cols = cols.max(2);
        let rows = rows.max(2);

        let mut env_owned: Vec<(String, String)> = vec![
            // xterm-ghostty is only safe once its terminfo entry is available on every target.
            ("TERM".into(), "xterm-256color".into()),
            ("COLORTERM".into(), "truecolor".into()),
            ("TERM_PROGRAM".into(), "koma".into()),
        ];
        for (k, v) in extra_env {
            env_owned.push((k.clone(), v.clone()));
        }
        let env_refs: Vec<(&str, &str)> = env_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();

        let mut pty = Pty::spawn(cols, rows, shell, command, &env_refs, cwd)
            .map_err(|e| format!("Pty::spawn failed: {e}"))?;
        let writer = pty.writer_clone();
        let reply_writer = pty.writer_clone();
        let mut reader = pty.take_reader();

        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(BACKLOG_CHUNKS);
        std::thread::Builder::new()
            .name("koma-pty-read".into())
            .spawn(move || {
                while let Some(bytes) = reader.read() {
                    if tx.send(bytes).is_err() {
                        return;
                    }
                    SignalToUI::set_ui_signal();
                }
                drop(tx);
                SignalToUI::set_ui_signal();
            })
            .ok();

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
                let _ = reply_writer.send(data.to_vec());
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
                    VtProgramStatusKind::None => TermProgramStatusKind::None,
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
            pty,
            writer,
            rx,
            pending_actions,
            reported_size,
            focused: None,
            cols,
            rows,
            cell_px_w,
            cell_px_h,
            exited: false,
        })
    }

    pub(crate) fn drain(&mut self) -> bool {
        let deadline = Instant::now() + DRAIN_BUDGET;
        #[cfg(feature = "bench")]
        let mut sample = crate::bench::collecting().then(|| (Instant::now(), 0));
        let mut changed = false;
        let mut backlog = false;
        loop {
            match self.rx.try_recv() {
                Ok(bytes) => {
                    #[cfg(feature = "bench")]
                    if let Some((_, total)) = sample.as_mut() {
                        *total += bytes.len();
                    }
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
            SignalToUI::set_ui_signal();
        }
        #[cfg(feature = "bench")]
        if let Some((start, bytes)) = sample {
            crate::bench::record(start.elapsed(), bytes);
        }
        changed
    }

    pub(crate) fn has_pending_actions(&self) -> bool {
        !self.pending_actions.borrow().is_empty()
    }

    pub(crate) fn take_actions(&self) -> Vec<KomaTermAction> {
        std::mem::take(&mut *self.pending_actions.borrow_mut())
    }

    pub(crate) fn resize(&mut self, cols: u16, rows: u16, cell_px_w: u32, cell_px_h: u32) {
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

    pub(crate) fn report_focus(&mut self, focused: bool) {
        // A window transition can also generate a widget focus event.
        if self.focused.replace(focused) != Some(focused)
            && self.terminal.mode(Mode::FOCUS_EVENT).unwrap_or(false)
        {
            self.write(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> bool {
        !self.exited && !bytes.is_empty() && self.writer.send(bytes.to_vec()).is_ok()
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

pub(crate) fn apply_colors_to_terminal(terminal: &mut Terminal<'_, '_>, colors: &TerminalColors) {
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
}
