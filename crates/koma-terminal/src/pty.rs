//! The PTY owns the shell. The session owns the VT and drains its output on the UI thread.
use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::SyncSender;
use std::sync::Arc;

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

pub type WakeCallback = Arc<dyn Fn() + Send + Sync>;

pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    child: RefCell<Box<dyn Child + Send + Sync>>,
    writer: RefCell<Box<dyn Write + Send>>,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols,
        rows,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Returns the command-execution flag for a Windows shell executable.
///
/// - `cmd` / `cmd.exe` -> `"/c"`
/// - `pwsh` / `powershell` -> `"-Command"`
/// - Other shells (e.g., `nu`, `bash`, `zsh`, `sh`, `fish`) -> `"-c"`
pub fn windows_command_flag(shell: &str) -> &'static str {
    let base = shell.rsplit(['\\', '/']).next().unwrap_or(shell);
    let lower = base.to_ascii_lowercase();
    let name = lower.strip_suffix(".exe").unwrap_or(&lower);
    match name {
        "cmd" => "/c",
        "pwsh" | "powershell" => "-Command",
        _ => "-c",
    }
}

fn shell_command(
    shell: Option<&str>,
    command: Option<&str>,
    env: &[(String, String)],
    cwd: Option<&Path>,
) -> io::Result<CommandBuilder> {
    #[cfg(unix)]
    let mut cmd = {
        let shell = shell
            .map(str::to_owned)
            .or_else(|| {
                env.iter()
                    .find(|(k, v)| k == "SHELL" && !v.is_empty())
                    .map(|(_, v)| v.clone())
            })
            .or_else(|| std::env::var("SHELL").ok())
            .unwrap_or_else(|| "/bin/zsh".into());
        let mut cmd = CommandBuilder::new(shell);
        cmd.arg("-l");
        if let Some(command) = command {
            cmd.args(["-c", command]);
        }
        cmd
    };
    #[cfg(windows)]
    let mut cmd = {
        let shell = shell.filter(|s| !s.is_empty()).unwrap_or("cmd.exe");
        let mut cmd = CommandBuilder::new(shell);
        if let Some(command) = command {
            cmd.args([windows_command_flag(shell), command]);
        }
        cmd
    };
    // portable-pty silently substitutes HOME when the directory is missing.
    let dir = match cwd {
        Some(dir) => dir.to_owned(),
        None => std::env::current_dir()?,
    };
    if !dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("Invalid terminal cwd: {}", dir.display()),
        ));
    }
    cmd.cwd(dir);
    cmd.env_remove("NO_COLOR");
    cmd.env_remove("KOMA_PROFILE_ID");
    cmd.env_remove("KOMA_KOMA_ID");
    // xterm-ghostty is only safe once its terminfo entry is available on every target.
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "koma");
    cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    for (key, value) in env {
        cmd.env(key, value);
    }
    Ok(cmd)
}

impl Pty {
    pub fn spawn(
        (cols, rows): (u16, u16),
        shell: Option<&str>,
        command: Option<&str>,
        env: &[(String, String)],
        cwd: Option<&Path>,
        output: SyncSender<Vec<u8>>,
        on_wake: Option<WakeCallback>,
    ) -> io::Result<Rc<Self>> {
        let cmd = shell_command(shell, command, env, cwd)?;
        let pair = native_pty_system()
            .openpty(size(cols, rows))
            .map_err(io::Error::other)?;
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;
        let child = pair.slave.spawn_command(cmd).map_err(io::Error::other)?;
        drop(pair.slave);
        let pty = Self {
            master: pair.master,
            child: RefCell::new(child),
            writer: RefCell::new(writer),
        };
        std::thread::Builder::new()
            .name("koma-pty-read".into())
            .spawn(move || {
                let mut buf = vec![0; 65536];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if output.send(buf[..n].to_vec()).is_err() {
                                // Drain pending PTY output so the child can finish exiting (observed on macOS).
                                let _ = io::copy(&mut reader, &mut io::sink());
                                return;
                            }
                            if let Some(wake) = on_wake.as_ref() {
                                wake();
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                drop(output);
                if let Some(wake) = on_wake.as_ref() {
                    wake();
                }
            })?;
        Ok(Rc::new(pty))
    }

    pub fn child_exited(&self) -> bool {
        matches!(self.child.borrow_mut().try_wait(), Ok(Some(_)))
    }

    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        self.writer.borrow_mut().write_all(bytes)
    }

    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.master
            .resize(size(cols, rows))
            .map_err(io::Error::other)
    }

    #[cfg(unix)]
    pub fn signal_foreground(&self, name: &str) -> io::Result<()> {
        let name = name.to_ascii_uppercase();
        let name = name.strip_prefix("SIG").unwrap_or(&name);
        let signal = match name {
            "HUP" => libc::SIGHUP,
            "INT" => libc::SIGINT,
            "QUIT" => libc::SIGQUIT,
            "KILL" => libc::SIGKILL,
            "TERM" => libc::SIGTERM,
            "USR1" => libc::SIGUSR1,
            "USR2" => libc::SIGUSR2,
            "CONT" => libc::SIGCONT,
            "STOP" => libc::SIGSTOP,
            "TSTP" => libc::SIGTSTP,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("Unknown signal: {name}"),
                ))
            }
        };
        #[cfg(target_os = "macos")]
        let result = {
            let fd = self
                .master
                .as_raw_fd()
                .ok_or_else(|| io::Error::other("Missing PTY descriptor"))?;
            // Darwin's TIOCSIG is _IO('t', 95). tcgetpgrp on a master may fail on macOS.
            const TIOCSIG: libc::c_ulong = 0x2000_745f;
            // SAFETY: the master owns fd for this call. TIOCSIG takes a signal number by value.
            unsafe { libc::ioctl(fd, TIOCSIG, signal) }
        };
        #[cfg(not(target_os = "macos"))]
        let result = {
            let group = self
                .master
                .process_group_leader()
                .filter(|g| *g > 0)
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        "Terminal has no foreground process group",
                    )
                })?;
            // SAFETY: the PTY supplied a positive foreground process group.
            unsafe { libc::killpg(group, signal) }
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[cfg(windows)]
    pub fn signal_foreground(&self, _name: &str) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Foreground signals require macOS or Linux",
        ))
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        let child = self.child.get_mut();
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        #[cfg(unix)]
        if let Some(pid) = child
            .process_id()
            .and_then(|id| i32::try_from(id).ok())
            .filter(|id| *id > 0)
        {
            // SAFETY: portable-pty starts a new session. The unreaped child still owns its PID.
            unsafe {
                libc::killpg(pid, libc::SIGKILL);
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_cwd_must_not_run_the_command_in_home() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(matches!(
            shell_command(None, Some("pwd"), &[], Some(&file)),
            Err(err) if err.kind() == io::ErrorKind::NotADirectory
        ));
    }

    #[test]
    fn windows_command_flag_matches_shell_family() {
        assert_eq!(windows_command_flag("cmd"), "/c");
        assert_eq!(windows_command_flag("cmd.exe"), "/c");
        assert_eq!(windows_command_flag(r"C:\Windows\System32\CMD.EXE"), "/c");
        assert_eq!(windows_command_flag("pwsh"), "-Command");
        assert_eq!(windows_command_flag("powershell.exe"), "-Command");
        assert_eq!(windows_command_flag("nu"), "-c");
        assert_eq!(
            windows_command_flag(r"C:\Program Files\nu\bin\nu.exe"),
            "-c"
        );
        assert_eq!(windows_command_flag("bash"), "-c");
    }

    #[cfg(windows)]
    #[test]
    fn windows_shell_command_uses_shell_specific_flag() -> io::Result<()> {
        let nu = shell_command(Some("nu"), Some("echo ok"), &[], None)?;
        assert_eq!(nu.get_argv(), &["nu", "-c", "echo ok"]);
        let pwsh = shell_command(Some("pwsh.exe"), Some("Write-Output ok"), &[], None)?;
        assert_eq!(
            pwsh.get_argv(),
            &["pwsh.exe", "-Command", "Write-Output ok"]
        );
        let default = shell_command(None, Some("echo ok"), &[], None)?;
        assert_eq!(default.get_argv(), &["cmd.exe", "/c", "echo ok"]);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn configured_shell_wins_and_child_receives_overrides() -> io::Result<()> {
        let env = [
            ("SHELL".into(), "/bin/sh".into()),
            ("TERM".into(), "vt100".into()),
        ];
        let cmd = shell_command(Some("/bin/zsh"), Some("printf ok"), &env, None)?;
        assert_eq!(cmd.get_argv(), &["/bin/zsh", "-l", "-c", "printf ok"]);
        assert_eq!(cmd.get_env("TERM"), Some(std::ffi::OsStr::new("vt100")));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn shell_command_clears_inherited_koma_profile_and_koma_id() -> io::Result<()> {
        let cmd = shell_command(Some("/bin/sh"), Some("true"), &[], None)?;
        assert_eq!(cmd.get_env("KOMA_PROFILE_ID"), None);
        assert_eq!(cmd.get_env("KOMA_KOMA_ID"), None);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn spawn_and_drop_reaps_running_child_without_hanging() -> io::Result<()> {
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        let pty = Pty::spawn(
            (80, 24),
            Some("/bin/sh"),
            Some("printf ready; sleep 30"),
            &[],
            None,
            tx,
            None,
        )?;
        let mut seen = Vec::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if let Ok(chunk) = rx.recv_timeout(std::time::Duration::from_millis(100)) {
                seen.extend_from_slice(&chunk);
                if seen.windows(5).any(|w| w == b"ready") {
                    break;
                }
            }
        }
        assert!(seen.windows(5).any(|w| w == b"ready"));
        assert!(!pty.child_exited());
        drop(pty);
        assert!(rx.recv_timeout(std::time::Duration::from_secs(5)).is_err());
        Ok(())
    }
}
