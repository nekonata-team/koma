//! The PTY owns the shell. The session owns the VT and drains its output on the UI thread.
use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::SyncSender;

use makepad_widgets::makepad_platform::thread::SignalToUI;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

pub(crate) struct Pty {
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
        let mut cmd = CommandBuilder::new(shell.unwrap_or("cmd.exe"));
        if let Some(command) = command {
            cmd.args(["/c", command]);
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
    cmd.env_remove("MAKEPAD_HIDE_WINDOWS");
    cmd.env_remove("MAKEPAD_STDIN_LOOP");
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
    pub(crate) fn spawn(
        cols: u16,
        rows: u16,
        shell: Option<&str>,
        command: Option<&str>,
        env: &[(String, String)],
        cwd: Option<&Path>,
        output: SyncSender<Vec<u8>>,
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
                                return;
                            }
                            SignalToUI::set_ui_signal();
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                drop(output);
                SignalToUI::set_ui_signal();
            })?;
        Ok(Rc::new(pty))
    }

    pub(crate) fn child_exited(&self) -> bool {
        matches!(self.child.borrow_mut().try_wait(), Ok(Some(_)))
    }

    pub(crate) fn write(&self, bytes: &[u8]) -> io::Result<()> {
        self.writer.borrow_mut().write_all(bytes)
    }

    pub(crate) fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.master
            .resize(size(cols, rows))
            .map_err(io::Error::other)
    }

    #[cfg(unix)]
    pub(crate) fn signal_foreground(&self, name: &str) -> io::Result<()> {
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
    pub(crate) fn signal_foreground(&self, _name: &str) -> io::Result<()> {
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
        assert!(cmd.get_env("MAKEPAD_HIDE_WINDOWS").is_none());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn spawn_and_drop_reaps_running_child_without_hanging() -> io::Result<()> {
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        let pty = Pty::spawn(
            80,
            24,
            Some("/bin/sh"),
            Some("printf ready; sleep 30"),
            &[],
            None,
            tx,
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
