use koma_core::input::{expand_tilde, KomaInput};
use koma_core::model::{InsertKomaOptions, Koma, KomaId};
use koma_ipc::protocol::{
    IpcPayload, KomaTextArgs, TerminalCommand, TerminalNewArgs, TerminalTextArgs,
};
use koma_terminal::KomaTerm;
use makepad_widgets::*;

use crate::app::{home_dir_string, App};

pub(in crate::app) const INSTALL_KOMA_SKILL_COMMAND: &str =
    "npx --yes skills@latest add nekonata-team/koma --skill koma --global";

fn run_shell_output(
    cmd: &str,
    shell: Option<&str>,
    envs: &[(String, String)],
    cwd: Option<std::path::PathBuf>,
) -> std::io::Result<std::process::Output> {
    #[cfg(windows)]
    let mut command = {
        let _ = shell;
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", cmd]);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let shell = shell
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| std::env::var("SHELL").ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "/bin/zsh".to_owned());
        let mut c = std::process::Command::new(&shell);
        c.args(["-l", "-c", cmd]);
        c
    };
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    for (k, v) in envs {
        command.env(k, v);
    }
    command.output()
}

pub(in crate::app) fn query_external_sessions(
    cmd: &str,
    shell: Option<&str>,
) -> Result<Vec<String>, String> {
    let out = run_shell_output(cmd, shell, &[], None)
        .map_err(|e| format!("Failed to run session_list_command: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "session_list_command failed ({}): {}",
            out.status,
            stderr.trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

fn first_non_empty_line(bytes: &[u8]) -> Option<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

fn truncate_summary(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

pub(in crate::app) fn run_palette_command(
    cmd: &str,
    shell: Option<&str>,
    envs: &[(String, String)],
) -> String {
    let out = match run_shell_output(cmd, shell, envs, koma_ipc::workspaces::home_dir()) {
        Ok(out) => out,
        Err(e) => return format!("Failed to run command: {e}"),
    };
    if !out.status.success() {
        let detail =
            first_non_empty_line(&out.stderr).or_else(|| first_non_empty_line(&out.stdout));
        return match detail {
            Some(line) => format!(
                "Command failed ({}): {}",
                out.status,
                truncate_summary(&line, 120)
            ),
            None => format!("Command failed ({})", out.status),
        };
    }
    match first_non_empty_line(&out.stdout) {
        Some(line) => truncate_summary(&line, 120),
        None => format!("Done: {}", truncate_summary(cmd, 48)),
    }
}

pub(super) fn trim_terminal_rows(mut rows: Vec<String>, lines: Option<usize>) -> String {
    while rows.last().is_some_and(|r| r.trim().is_empty()) {
        rows.pop();
    }
    if let Some(n) = lines {
        let start = rows.len().saturating_sub(n);
        return rows[start..].join("\n");
    }
    rows.join("\n")
}

impl App {
    pub(in crate::app) fn create_terminal_koma(
        &mut self,
        cx: &mut Cx,
        cwd: Option<String>,
    ) -> Koma {
        self.create_terminal_koma_after(cx, cwd, None)
    }

    pub(in crate::app) fn install_koma_skill(&mut self, cx: &mut Cx) {
        let koma = self.create_terminal_koma(cx, None);
        if let Err(err) = self.with_terminal(cx, &koma.id, |cx, term| {
            term.run_command(cx, INSTALL_KOMA_SKILL_COMMAND)
        }) {
            self.show_toast(
                cx,
                format!(
                    "Koma {} created, skill install command failed: {err}",
                    koma.id
                ),
            );
        }
    }

    fn create_terminal_koma_after(
        &mut self,
        cx: &mut Cx,
        cwd: Option<String>,
        caller: Option<&KomaId>,
    ) -> Koma {
        self.create_koma_after(cx, KomaInput::Terminal { cwd, command: None }, None, caller)
    }

    pub(in crate::app) fn dispatch_terminal_sync(
        &mut self,
        cx: &mut Cx,
        cmd: TerminalCommand,
        caller: Option<&KomaId>,
    ) -> Result<IpcPayload, String> {
        match cmd {
            TerminalCommand::Screenshot(_) | TerminalCommand::ScreenshotPng(_) => unreachable!(),
            TerminalCommand::New(TerminalNewArgs {
                cwd,
                run,
                placement,
                width,
                focus,
            }) => {
                if run
                    .as_deref()
                    .is_some_and(|command| command.trim().is_empty())
                {
                    return Err("Terminal command must not be empty".into());
                }
                let home_dir = home_dir_string();
                let cwd = cwd
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|p| expand_tilde(p, home_dir.as_deref()));
                let target = placement
                    .as_ref()
                    .map(|p| self.resolve_placement(p))
                    .transpose()?;
                let opts = InsertKomaOptions {
                    target,
                    width,
                    focus: (focus || placement.is_some()).then_some(focus),
                };
                let koma = self.create_koma_with_options(
                    cx,
                    KomaInput::Terminal { cwd, command: None },
                    None,
                    caller,
                    opts,
                )?;
                if let Some(command) = run {
                    self.with_terminal(cx, &koma.id, |cx, term| term.run_command(cx, &command))
                        .map_err(|err| {
                            format!("Koma {} created, initial command failed: {err}", koma.id)
                        })?;
                }
                Ok(IpcPayload::KomaId {
                    koma_id: koma.id.into_string(),
                })
            }
            TerminalCommand::Run(args) => {
                self.terminal_input(cx, args, caller, KomaTerm::run_command)
            }
            TerminalCommand::Press(args) => {
                self.terminal_input(cx, args, caller, KomaTerm::press_key)
            }
            TerminalCommand::Kill(args) => {
                self.terminal_input(cx, args, caller, |term, _, signal| {
                    term.signal_foreground(signal)
                })
            }
            TerminalCommand::Text(TerminalTextArgs { koma_id, lines }) => {
                let koma_id = self
                    .state
                    .resolve_terminal(koma_id.map(KomaId::from).as_ref(), caller)?
                    .id
                    .clone();
                let fetch_lines = lines.map(|n| n.saturating_add(80));
                let rows = self
                    .with_strip(cx, |strip, _| strip.terminal_rows(&koma_id, fetch_lines))
                    .flatten()
                    .ok_or_else(|| format!("Terminal not ready: {koma_id}"))?;
                Ok(IpcPayload::Text {
                    koma_id: koma_id.into_string(),
                    text: trim_terminal_rows(rows, lines),
                })
            }
            TerminalCommand::Send(KomaTextArgs { koma_id, text }) => {
                let koma_id = self
                    .state
                    .resolve_terminal(koma_id.map(KomaId::from).as_ref(), caller)?
                    .id
                    .clone();
                let sent = self
                    .with_strip_mut(cx, |strip, _| strip.send_terminal_text(&koma_id, &text))
                    .unwrap_or(false);
                if !sent {
                    return Err(format!("Terminal not ready: {koma_id}"));
                }
                Ok(IpcPayload::KomaId {
                    koma_id: koma_id.into_string(),
                })
            }
        }
    }

    fn terminal_input(
        &self,
        cx: &mut Cx,
        args: KomaTextArgs,
        caller: Option<&KomaId>,
        operation: impl FnOnce(&mut KomaTerm, &mut Cx, &str) -> Result<(), String>,
    ) -> Result<IpcPayload, String> {
        let koma = self
            .state
            .resolve_terminal(args.koma_id.map(KomaId::from).as_ref(), caller)?;
        self.with_terminal(cx, &koma.id, |cx, term| operation(term, cx, &args.text))?;
        Ok(IpcPayload::KomaId {
            koma_id: koma.id.to_string(),
        })
    }

    fn with_terminal(
        &self,
        cx: &mut Cx,
        koma_id: &KomaId,
        operation: impl FnOnce(&mut Cx, &mut KomaTerm) -> Result<(), String>,
    ) -> Result<(), String> {
        self.with_strip(cx, |strip, cx| {
            strip.with_terminal(koma_id, |term| operation(cx, term))
        })
        .ok_or_else(|| "Sheet Strip unavailable".to_string())?
    }
}

#[cfg(all(test, not(windows)))]
mod session_query_tests {
    use super::{query_external_sessions, run_palette_command};

    #[test]
    fn query_external_sessions_runs_via_login_shell_and_parses_lines() {
        let out =
            query_external_sessions("printf ' alpha \\n\\nbeta\\n'", Some("/bin/sh")).unwrap();
        assert_eq!(out, vec!["alpha", "beta"]);
    }

    #[test]
    fn query_external_sessions_reports_nonzero_exit() {
        let err = query_external_sessions("echo boom >&2; exit 2", Some("/bin/sh")).unwrap_err();
        assert!(err.contains("session_list_command failed"));
        assert!(err.contains("boom"));
    }

    #[test]
    fn run_palette_command_passes_env_and_formats_output() {
        let envs = vec![("KOMA_TEST_VAR".into(), "copied 3 links".into())];
        let msg = run_palette_command(
            "printf '%s\\nignored\\n' \"$KOMA_TEST_VAR\"",
            Some("/bin/sh"),
            &envs,
        );
        assert_eq!(msg, "copied 3 links");

        let silent = run_palette_command("true", Some("/bin/sh"), &[]);
        assert_eq!(silent, "Done: true");

        let failed = run_palette_command("echo oops >&2; exit 3", Some("/bin/sh"), &[]);
        assert!(failed.contains("Command failed"));
        assert!(failed.contains("oops"));
    }
}

#[cfg(test)]
mod tests {
    use super::trim_terminal_rows;

    #[test]
    fn trim_terminal_rows_drops_trailing_blanks_before_tail_slice() {
        let rows = vec![
            "line 1".into(),
            "line 2".into(),
            "line 3".into(),
            "".into(),
            "   ".into(),
            "".into(),
        ];
        assert_eq!(trim_terminal_rows(rows.clone(), Some(2)), "line 2\nline 3");
        assert_eq!(trim_terminal_rows(rows, None), "line 1\nline 2\nline 3");
    }
}
