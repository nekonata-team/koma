//! Desktop PTY sessions and render frames, keyed strictly by `KomaId`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::ghostty_config::TerminalSettings;
use koma_core::model::{KomaId, TerminalLaunch};
use koma_terminal::{
    input::parse_key_chord, GhosttySession, KeyAction, KeyCode, KeyModifiers, KomaTermAction,
    MouseInput, RenderSnapshot, SessionGrid, WakeCallback,
};

use crate::platform::{OverlayState, SurfaceBounds};
use crate::terminal_types::TerminalFrame;

const MIN_ZOOM: f64 = 0.5;
const MAX_ZOOM: f64 = 2.0;

pub fn resolve_restore_command(
    command: Option<&str>,
    session_prefixes: &[String],
) -> Option<String> {
    match TerminalLaunch::classify(command, session_prefixes) {
        TerminalLaunch::AttachSession { .. } => command.map(str::to_owned),
        TerminalLaunch::Shell | TerminalLaunch::Command => None,
    }
}

struct ManagedTerminal {
    session: GhosttySession,
    known_images: HashSet<(u32, u64)>,
    bounds: SurfaceBounds,
    overlay: OverlayState,
    needs_full_present: bool,
    cell_w: f64,
    cell_h: f64,
    zoom_factor: f64,
    cwd: Option<String>,
    title: Option<String>,
}

#[derive(Clone)]
pub struct TerminalSpawnConfig<'a> {
    pub grid: SessionGrid,
    pub bounds: SurfaceBounds,
    pub cwd: Option<&'a Path>,
    pub shell: Option<&'a str>,
    pub command: Option<&'a str>,
    pub extra_env: &'a [(String, String)],
    pub settings: &'a TerminalSettings,
    pub on_wake: Option<WakeCallback>,
}

#[derive(Default)]
pub struct TerminalRegistry {
    sessions: HashMap<KomaId, ManagedTerminal>,
}

impl TerminalRegistry {
    pub fn contains(&self, koma_id: &KomaId) -> bool {
        self.sessions.contains_key(koma_id)
    }

    pub fn spawn(
        &mut self,
        koma_id: KomaId,
        config: TerminalSpawnConfig<'_>,
    ) -> Result<(), String> {
        let colors = config.settings.to_terminal_colors();
        let session = GhosttySession::spawn(
            config.grid,
            config.cwd,
            config.shell,
            config.command,
            config.extra_env,
            &colors,
            config.on_wake,
        )?;
        let dpi = config.bounds.dpi_scale.max(1.0);
        let cell_w = f64::from(config.grid.cell_px_w.max(1)) / dpi;
        let cell_h = f64::from(config.grid.cell_px_h.max(1)) / dpi;
        self.sessions.insert(
            koma_id,
            ManagedTerminal {
                session,
                known_images: HashSet::new(),
                bounds: config.bounds,
                overlay: OverlayState {
                    visible: true,
                    focused: false,
                    z_order: 0,
                },
                needs_full_present: true,
                cell_w,
                cell_h,
                zoom_factor: 1.0,
                cwd: config.cwd.map(|p| p.to_string_lossy().into_owned()),
                title: None,
            },
        );
        Ok(())
    }

    pub fn update_overlay(
        &mut self,
        koma_id: &KomaId,
        bounds: SurfaceBounds,
        overlay: OverlayState,
    ) -> Result<(), String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        let became_visible = !entry.overlay.visible && overlay.visible;
        let dpi_changed = (entry.bounds.dpi_scale - bounds.dpi_scale).abs() > 1e-4;
        if became_visible || dpi_changed || entry.overlay.focused != overlay.focused {
            entry.needs_full_present = true;
        }
        entry.bounds = bounds;
        entry.overlay = overlay;
        entry.session.report_focus(overlay.focused);
        Ok(())
    }

    pub fn resize(
        &mut self,
        koma_id: &KomaId,
        cols: u16,
        rows: u16,
        cell_px_w: u32,
        cell_px_h: u32,
    ) -> Result<(), String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        entry.session.resize(cols, rows, cell_px_w, cell_px_h)?;
        let dpi = entry.bounds.dpi_scale.max(1.0);
        entry.cell_w = f64::from(cell_px_w.max(1)) / dpi;
        entry.cell_h = f64::from(cell_px_h.max(1)) / dpi;
        entry.needs_full_present = true;
        Ok(())
    }

    pub fn drain_frame(
        &mut self,
        koma_id: &KomaId,
    ) -> Result<(Vec<KomaTermAction>, Option<RenderSnapshot>), String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        let drain = entry.session.drain()?;
        let actions = entry.session.take_actions()?;
        for action in &actions {
            match action {
                KomaTermAction::PwdChanged(cwd) => {
                    let path = Path::new(cwd);
                    if path.is_absolute() && path.is_dir() {
                        entry.cwd = Some(cwd.clone());
                    }
                }
                KomaTermAction::TitleChanged(title) => {
                    entry.title = Some(title.clone());
                }
                KomaTermAction::Exited => {
                    entry.needs_full_present = true;
                }
                _ => {}
            }
        }
        if !entry.overlay.visible || (!drain.changed && !entry.needs_full_present) {
            return Ok((actions, None));
        }

        let snap = entry.session.render_snapshot(
            entry.bounds.dpi_scale,
            entry.overlay.focused,
            &entry.known_images,
        )?;
        entry
            .known_images
            .retain(|k| snap.active_image_keys.contains(k));
        entry
            .known_images
            .extend(snap.active_image_keys.iter().copied());
        entry.needs_full_present = false;
        Ok((actions, Some(snap)))
    }

    pub fn send_key(
        &mut self,
        koma_id: &KomaId,
        code: KeyCode,
        mods: KeyModifiers,
        action: KeyAction,
    ) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        if entry.session.is_exited() {
            return Ok(false);
        }
        entry.session.clear_selection();
        entry.session.scroll_to_bottom();
        entry.needs_full_present = true;
        entry.session.send_key(code, mods, action)
    }

    pub fn write_input(&mut self, koma_id: &KomaId, bytes: &[u8]) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        if entry.session.is_exited() {
            return Ok(false);
        }
        entry.session.clear_selection();
        entry.session.scroll_to_bottom();
        entry.needs_full_present = true;
        Ok(entry.session.write(bytes))
    }

    pub fn begin_selection(
        &mut self,
        koma_id: &KomaId,
        col: u16,
        row: u16,
        taps: u32,
    ) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        let ok = entry.session.begin_selection(col, row, taps);
        if ok {
            entry.needs_full_present = true;
        }
        Ok(ok)
    }

    pub fn extend_selection(
        &mut self,
        koma_id: &KomaId,
        col: u16,
        row: u16,
    ) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        let ok = entry.session.extend_selection(col, row);
        if ok {
            entry.needs_full_present = true;
        }
        Ok(ok)
    }

    pub fn select_all(&mut self, koma_id: &KomaId) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        let selected = entry.session.select_all();
        entry.needs_full_present |= selected;
        Ok(selected)
    }

    pub fn clear_selection(&mut self, koma_id: &KomaId) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        let cleared = entry.session.clear_selection();
        if cleared {
            entry.needs_full_present = true;
        }
        Ok(cleared)
    }

    pub fn clear_screen(&mut self, koma_id: &KomaId) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        entry.session.clear_screen();
        entry.needs_full_present = true;
        Ok(true)
    }

    pub fn copy_selection(&self, koma_id: &KomaId) -> Result<Option<String>, String> {
        let entry = self
            .sessions
            .get(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        Ok(entry.session.selected_text())
    }

    pub fn paste(&mut self, koma_id: &KomaId, text: &str) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        if entry.session.is_exited() {
            return Ok(false);
        }
        entry.session.scroll_to_bottom();
        entry.needs_full_present = true;
        Ok(entry.session.paste(text))
    }

    pub fn scroll_viewport(
        &mut self,
        koma_id: &KomaId,
        delta: isize,
        x: Option<f32>,
        y: Option<f32>,
    ) -> Result<(), String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        entry.session.scroll_viewport_at(delta, x, y);
        entry.needs_full_present = true;
        Ok(())
    }

    pub fn scroll_to_bottom(&mut self, koma_id: &KomaId) -> Result<(), String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        entry.session.scroll_to_bottom();
        entry.needs_full_present = true;
        Ok(())
    }

    pub fn link_at(&self, koma_id: &KomaId, col: u16, row: u16) -> Result<Option<String>, String> {
        let entry = self
            .sessions
            .get(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        Ok(entry.session.link_at(col, row))
    }

    pub fn send_mouse(&mut self, koma_id: &KomaId, input: MouseInput) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        entry.session.send_mouse(input)
    }

    pub fn adjust_zoom(
        &mut self,
        koma_id: &KomaId,
        step: i8,
        default_zoom: f64,
    ) -> Result<f64, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        let next = if step == 0 {
            default_zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            (((entry.zoom_factor * 10.0).round() + f64::from(step)).clamp(5.0, 20.0)) / 10.0
        };
        entry.zoom_factor = next;
        entry.needs_full_present = true;
        Ok(next)
    }

    pub fn pinch_zoom(&mut self, koma_id: &KomaId, scale: f64) -> Result<f64, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        if !scale.is_finite() || scale <= 0.0 {
            return Err("Invalid pinch zoom scale".to_owned());
        }
        let next = (entry.zoom_factor * scale).clamp(MIN_ZOOM, MAX_ZOOM);
        entry.zoom_factor = next;
        entry.needs_full_present = true;
        Ok(next)
    }

    pub fn zoom_factor(&self, koma_id: &KomaId) -> Result<f64, String> {
        let entry = self
            .sessions
            .get(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        Ok(entry.zoom_factor)
    }

    pub fn is_exited(&self, koma_id: &KomaId) -> Result<bool, String> {
        let entry = self
            .sessions
            .get(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        Ok(entry.session.is_exited())
    }

    pub fn cwd(&self, koma_id: &KomaId) -> Result<Option<String>, String> {
        let entry = self
            .sessions
            .get(koma_id)
            .ok_or_else(|| format!("Unknown terminal session: {koma_id}"))?;
        Ok(entry.cwd.clone())
    }

    pub fn snapshot_text(
        &mut self,
        koma_id: &KomaId,
        lines: Option<usize>,
        unwrap: bool,
    ) -> Result<String, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Terminal not ready: {koma_id}"))?;
        entry.needs_full_present |= entry.session.drain()?.changed;
        let fetch_lines = lines.map(|n| n.saturating_add(80));
        let (mut rows, _, _) = entry
            .session
            .ai_screen_rows(fetch_lines, unwrap)
            .ok_or_else(|| format!("Terminal not ready: {koma_id}"))?;
        while rows.last().is_some_and(|line| line.trim().is_empty()) {
            rows.pop();
        }
        if let Some(limit) = lines {
            let start = rows.len().saturating_sub(limit);
            rows.drain(..start);
        }
        Ok(rows.join("\n"))
    }

    pub fn run_command(&mut self, koma_id: &KomaId, command: &str) -> Result<bool, String> {
        if command.trim().is_empty() {
            return Err("Terminal command must not be empty".to_owned());
        }
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Terminal not ready: {koma_id}"))?;
        if !entry.session.paste(command) {
            return Ok(false);
        }
        entry.session.send_key(
            KeyCode::ReturnKey,
            KeyModifiers::default(),
            KeyAction::Press,
        )
    }

    pub fn press_chord(&mut self, koma_id: &KomaId, chord: &str) -> Result<bool, String> {
        let (code, mods) = parse_key_chord(chord)?;
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Terminal not ready: {koma_id}"))?;
        let pressed = entry.session.send_key(code, mods, KeyAction::Press)?;
        let _ = entry.session.send_key(code, mods, KeyAction::Release);
        Ok(pressed)
    }

    pub fn signal_foreground(&mut self, koma_id: &KomaId, signal: &str) -> Result<bool, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Terminal not ready: {koma_id}"))?;
        entry.session.signal_foreground(signal)?;
        Ok(true)
    }

    pub fn capture_frame(&mut self, koma_id: &KomaId) -> Result<TerminalFrame, String> {
        let entry = self
            .sessions
            .get_mut(koma_id)
            .ok_or_else(|| format!("Terminal not ready: {koma_id}"))?;
        entry.needs_full_present |= entry.session.drain()?.changed;
        let empty_known = HashSet::new();
        let snap = entry.session.render_snapshot(
            entry.bounds.dpi_scale.max(1.0),
            entry.overlay.focused,
            &empty_known,
        )?;
        Ok(TerminalFrame::from_snapshot(snap, entry.zoom_factor))
    }

    pub fn close(&mut self, koma_id: &KomaId) -> bool {
        self.sessions.remove(koma_id).is_some()
    }

    pub fn reload_settings(&mut self, settings: &TerminalSettings) {
        let colors = settings.to_terminal_colors();
        for entry in self.sessions.values_mut() {
            entry.session.set_colors(&colors);
            entry.needs_full_present = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn spawn_test_terminal(
        command: &str,
        on_wake: Option<WakeCallback>,
    ) -> (TerminalRegistry, KomaId, SurfaceBounds) {
        let mut reg = TerminalRegistry::default();
        let id = KomaId::from("term-1");
        let bounds_1x = SurfaceBounds {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 480.0,
            dpi_scale: 1.0,
        };
        let settings = TerminalSettings::default();
        reg.spawn(
            id.clone(),
            TerminalSpawnConfig {
                grid: SessionGrid {
                    cols: 40,
                    rows: 10,
                    cell_px_w: 10,
                    cell_px_h: 20,
                },
                bounds: bounds_1x,
                cwd: None,
                shell: Some("/bin/sh"),
                command: Some(command),
                extra_env: &[],
                settings: &settings,
                on_wake,
            },
        )
        .unwrap();
        (reg, id, bounds_1x)
    }

    #[cfg(unix)]
    #[test]
    fn snapshot_reads_preserve_pending_actions_and_one_frame_for_the_renderer() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (mut reg, id, _) = spawn_test_terminal(
            "stty -echo; printf r; while read line; do printf x; done",
            Some(std::sync::Arc::new(move || {
                let _ = tx.send(());
            })),
        );
        let wait_output = || rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        wait_output();
        reg.drain_frame(&id).unwrap();

        for png in [false, true] {
            // Bypass write_input, which itself requests a frame.
            let session = &mut reg.sessions.get_mut(&id).unwrap().session;
            session.pty.write(b"\n").unwrap();
            wait_output();
            session.terminal.vt_write(b"\x07");
            if png {
                let captured = reg.capture_frame(&id).unwrap();
                assert_eq!((captured.cols, captured.rows), (40, 10));
                assert!(captured.glyphs.iter().any(|g| g.text == "x"));
            } else {
                assert!(reg.snapshot_text(&id, None, false).unwrap().contains('x'));
            }
            let (actions, frame) = reg.drain_frame(&id).unwrap();
            assert!(frame.is_some());
            assert!(matches!(actions.as_slice(), [KomaTermAction::Bell]));
            let (actions, frame) = reg.drain_frame(&id).unwrap();
            assert!(frame.is_none());
            assert!(actions.is_empty());
        }
    }

    #[cfg(unix)]
    #[test]
    fn registry_produces_frames_at_new_dpi_after_resuming_from_hidden() {
        let (mut reg, id, bounds_1x) = spawn_test_terminal("printf 'hello'", None);
        let mut saw_text = false;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            let (_, snap) = reg.drain_frame(&id).unwrap();
            if snap.is_some_and(|s| s.glyphs.iter().any(|g| g.text == "o")) {
                saw_text = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(saw_text);

        // A stowed PTY can keep running without producing frames.
        reg.update_overlay(
            &id,
            bounds_1x,
            OverlayState {
                visible: false,
                focused: false,
                z_order: 0,
            },
        )
        .unwrap();
        let (_, hidden_snap) = reg.drain_frame(&id).unwrap();
        assert!(hidden_snap.is_none());

        // Resume with DPI change (2.0): forces full present with updated dpi_factor.
        let bounds_2x = SurfaceBounds {
            dpi_scale: 2.0,
            ..bounds_1x
        };
        reg.update_overlay(
            &id,
            bounds_2x,
            OverlayState {
                visible: true,
                focused: true,
                z_order: 1,
            },
        )
        .unwrap();
        let (_, resumed_snap) = reg.drain_frame(&id).unwrap();
        let resumed = resumed_snap.expect("expected full present on resume");
        assert_eq!(resumed.dpi_factor, 2.0);
        assert!(resumed.glyphs.iter().any(|g| g.text == "o"));

        let recolored = TerminalSettings {
            background: Some([12, 34, 56]),
            ..Default::default()
        };
        reg.reload_settings(&recolored);
        let (_, recolored_snap) = reg.drain_frame(&id).unwrap();
        let recolored_snap = recolored_snap.expect("expected full present after reload_settings");
        assert_eq!(
            recolored_snap.default_bg,
            koma_terminal::Rgba::new(12, 34, 56, 255)
        );

        assert!(reg.close(&id));
        assert!(!reg.contains(&id));
    }

    #[test]
    fn restore_command_reconnects_only_permitted_sessions() {
        let prefixes = vec!["tmux ".to_owned(), "zellij ".to_owned()];
        assert_eq!(resolve_restore_command(None, &prefixes), None);
        assert_eq!(
            resolve_restore_command(Some("tmux attach -t work"), &prefixes),
            Some("tmux attach -t work".to_owned())
        );
        assert_eq!(resolve_restore_command(Some("cargo test"), &prefixes), None);
        assert_eq!(resolve_restore_command(Some("echo hi"), &prefixes), None);
    }

    #[cfg(unix)]
    #[test]
    fn routes_input_selection_zoom_scroll_cwd_and_exit_strictly_by_koma_id() {
        let mut reg = TerminalRegistry::default();
        let term_a = KomaId::from("term-a");
        let term_b = KomaId::from("term-b");
        let bounds = SurfaceBounds {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 480.0,
            dpi_scale: 1.0,
        };
        let settings = TerminalSettings::default();
        for (id, cmd) in [(&term_a, "exec /bin/cat"), (&term_b, "exec /bin/cat")] {
            reg.spawn(
                id.clone(),
                TerminalSpawnConfig {
                    grid: SessionGrid {
                        cols: 40,
                        rows: 10,
                        cell_px_w: 10,
                        cell_px_h: 20,
                    },
                    bounds,
                    cwd: None,
                    shell: Some("/bin/sh"),
                    command: Some(cmd),
                    extra_env: &[],
                    settings: &settings,
                    on_wake: None,
                },
            )
            .unwrap();
        }

        // The renderer commits IME as UTF-8 input to the selected terminal.
        assert!(reg
            .write_input(&term_a, "日本語テスト\n".as_bytes())
            .unwrap());

        // Key repeat & bracketed paste on term_a
        assert!(reg
            .send_key(
                &term_a,
                KeyCode::KeyA,
                KeyModifiers::default(),
                KeyAction::Repeat
            )
            .unwrap());
        assert!(reg.paste(&term_a, "hello-paste\n").unwrap());

        // Drain term_a until echoed text appears; term_b must remain clean
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut saw_a = false;
        while std::time::Instant::now() < deadline {
            let (_, snap_a) = reg.drain_frame(&term_a).unwrap();
            if snap_a.is_some_and(|s| s.glyphs.iter().any(|g| g.text == "本")) {
                saw_a = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(saw_a, "expected committed IME text in term_a");

        // Selection + copy on term_a
        assert!(reg.begin_selection(&term_a, 0, 0, 3).unwrap());
        let copied_a = reg.copy_selection(&term_a).unwrap().unwrap_or_default();
        assert!(copied_a.contains("日本語テスト"), "copied_a={copied_a:?}");
        assert!(reg.copy_selection(&term_b).unwrap().is_none());
        assert!(reg.clear_selection(&term_a).unwrap());

        // The grid has ten rows. Include scrollback as well as the last visible line.
        reg.sessions
            .get_mut(&term_a)
            .unwrap()
            .session
            .terminal
            .vt_write(b"\r\nfirst\r\n1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\r\n9\r\nlast");
        assert!(reg.select_all(&term_a).unwrap());
        let all = reg.copy_selection(&term_a).unwrap().unwrap();
        assert!(all.contains("first") && all.contains("last"));
        assert!(reg.copy_selection(&term_b).unwrap().is_none());

        // Zoom & pinch are isolated per KomaId
        assert!((reg.adjust_zoom(&term_a, 2, 1.0).unwrap() - 1.2).abs() < 1e-6);
        assert!((reg.pinch_zoom(&term_a, 1.5).unwrap() - 1.8).abs() < 1e-6);
        assert!((reg.zoom_factor(&term_b).unwrap() - 1.0).abs() < 1e-6);
        assert!((reg.adjust_zoom(&term_a, 0, 1.0).unwrap() - 1.0).abs() < 1e-6);

        // Scrollback works without error
        reg.scroll_viewport(&term_a, -5, None, None).unwrap();
        reg.scroll_to_bottom(&term_a).unwrap();

        // Unknown KomaId returns error
        let missing = KomaId::from("missing");
        assert!(reg
            .send_key(
                &missing,
                KeyCode::KeyA,
                KeyModifiers::default(),
                KeyAction::Press
            )
            .is_err());

        // Close term_a; term_b remains active
        assert!(reg.close(&term_a));
        assert!(!reg.contains(&term_a));
        assert!(reg.contains(&term_b));

        // Send EOF (Ctrl-D) to cat on term_b and verify Exited state
        assert!(reg
            .send_key(
                &term_b,
                KeyCode::KeyD,
                KeyModifiers {
                    control: true,
                    ..Default::default()
                },
                KeyAction::Press,
            )
            .unwrap());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            let (actions, snap) = reg.drain_frame(&term_b).unwrap();
            if actions.iter().any(|a| matches!(a, KomaTermAction::Exited)) {
                assert!(reg.is_exited(&term_b).unwrap());
                assert!(snap.is_some_and(|s| s.exited));
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(reg.is_exited(&term_b).unwrap());
        assert!(reg.close(&term_b));
    }

    #[cfg(unix)]
    #[test]
    fn capture_frame_reads_hidden_terminal_with_images_without_consuming_cache() {
        let (mut reg, id, bounds) = spawn_test_terminal("cat", None);
        // Transmit and place a 1x1 red RGBA Kitty image plus visible text.
        reg.sessions
            .get_mut(&id)
            .unwrap()
            .session
            .terminal
            .vt_write(b"\x1b_Ga=T,f=32,s=1,v=1,c=2,r=1,q=2;/wAA/w==\x1b\\HELLO");

        let (_, initial) = reg.drain_frame(&id).unwrap();
        let initial = initial.expect("initial visible frame");
        assert_eq!(initial.images.len(), 1);
        let cached_keys = reg.sessions.get(&id).unwrap().known_images.clone();
        assert_eq!(cached_keys.len(), 1);

        // Hide the terminal (simulating another Sheet).
        reg.update_overlay(
            &id,
            bounds,
            OverlayState {
                visible: false,
                focused: false,
                z_order: 0,
            },
        )
        .unwrap();
        assert!(reg.drain_frame(&id).unwrap().1.is_none());

        // Non-destructive capture while hidden returns complete glyphs and full image payloads.
        let captured = reg.capture_frame(&id).unwrap();
        assert_eq!((captured.cols, captured.rows), (40, 10));
        let text: String = captured.glyphs.iter().map(|g| g.text.as_str()).collect();
        assert!(text.contains("HELLO"), "unexpected glyphs: {text}");
        assert_eq!(captured.images.len(), 1);
        assert_eq!(captured.images[0].rgba, vec![255, 0, 0, 255]);
        assert_eq!(reg.sessions.get(&id).unwrap().known_images, cached_keys);

        // Subsequent PTY output captured while hidden keeps needs_full_present for later display.
        let session = &mut reg.sessions.get_mut(&id).unwrap().session;
        session.terminal.vt_write(b" WORLD");
        reg.sessions.get_mut(&id).unwrap().needs_full_present = true;
        let captured_again = reg.capture_frame(&id).unwrap();
        let text_again: String = captured_again
            .glyphs
            .iter()
            .map(|g| g.text.as_str())
            .collect();
        assert!(
            text_again.contains("WORLD"),
            "unexpected glyphs: {text_again}"
        );
        assert!(reg.sessions.get(&id).unwrap().needs_full_present);
        assert_eq!(reg.sessions.get(&id).unwrap().known_images, cached_keys);
    }
}
