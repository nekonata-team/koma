use std::cell::RefCell;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use koma_app::data::config::{self, Config};
use koma_app::data::{ghostty_config, persistence};
use koma_ipc::protocol::WorkspaceEndpoint;
use makepad_widgets::*;

use super::feature::profile::{self, ProfileId};
use super::feature::web::views::WebViewRuntime;
use crate::runtime::ipc_server::IpcServer;

use super::{home_dir_string, App};

fn startup_error(err: &str) -> ! {
    eprintln!("[koma:startup] {err}");
    #[expect(
        clippy::exit,
        reason = "fatal startup failure exits before the event loop starts"
    )]
    std::process::exit(1)
}

#[derive(Debug)]
pub(super) struct ProfileOpenError(pub String);

#[derive(Debug)]
pub(super) struct RunCommandResult(pub String);

pub(super) enum WorkspaceRuntime {
    Profile {
        profile: profile::Profile,
        _lock: File,
    },
    Private {
        browser_dir: PathBuf,
    },
}

impl WorkspaceRuntime {
    pub(super) fn state_dir(&self) -> Option<&Path> {
        match self {
            Self::Profile { profile, .. } => Some(&profile.dir),
            Self::Private { .. } => None,
        }
    }
}

impl App {
    pub(super) fn current_profile_id(&self) -> Option<&ProfileId> {
        match self.workspace_runtime.as_ref()? {
            WorkspaceRuntime::Profile { profile, .. } => Some(&profile.id),
            WorkspaceRuntime::Private { .. } => None,
        }
    }

    pub(super) fn open_profile(
        &mut self,
        cx: &mut Cx,
        id: Result<ProfileId, String>,
        create: bool,
        complete: impl FnOnce(Result<WorkspaceEndpoint, String>) + Send + 'static,
    ) {
        match id {
            Ok(id) if !create && self.current_profile_id() == Some(&id) => {
                self.ui.window(cx, ids!(main_window)).show(cx);
                complete(Ok(self.workspace_endpoint()));
            }
            Ok(id) => profile::open(id, create, complete),
            Err(err) => complete(Err(err)),
        }
    }

    pub(super) fn workspace_endpoint(&self) -> WorkspaceEndpoint {
        WorkspaceEndpoint {
            id: self.state.profile_id.clone(),
            is_private: self.is_private_workspace(),
            socket: self.sock_path.clone(),
        }
    }

    pub(super) fn spawn_private_workspace(
        &mut self,
        cx: &mut Cx,
        complete: impl FnOnce(Result<WorkspaceEndpoint, String>) + Send + 'static,
    ) {
        self.show_toast(cx, "Opened Private Workspace");
        profile::open_private_workspace(complete);
    }

    pub(super) fn init_runtime(&mut self, cx: &mut Cx) {
        if self.web_runtime.is_some() {
            return;
        }

        let profile = profile::startup_profile().unwrap_or_else(|err| startup_error(&err));
        let (socket, shared_endpoint) = profile::startup_socket(profile.as_ref());
        let claimed_profile = profile.map(|profile| {
            let Some(lock) = profile.claim().unwrap_or_else(|err| startup_error(&err)) else {
                std::process::exit(0);
            };
            (profile, lock)
        });

        let home = home_dir_string();
        let mut startup_err: Option<String> = None;
        if let Some(cfg_path) = config::config_path(home.as_deref()) {
            match Config::load(&cfg_path) {
                Ok(cfg) => self.config = cfg,
                Err(err) => {
                    eprintln!("[koma:config] {err}");
                    startup_err = Some(err);
                }
            }
        }
        self.sock_path = std::path::absolute(&socket)
            .unwrap_or_else(|err| startup_error(&format!("Could not resolve {socket}: {err}")))
            .display()
            .to_string();
        self.ipc = Some(
            IpcServer::start(self.sock_path.clone(), shared_endpoint)
                .unwrap_or_else(|err| startup_error(&err)),
        );

        let (workspace_runtime, browser_dir) = if let Some((profile, lock)) = claimed_profile {
            let new_state = match persistence::load(&profile.dir) {
                Ok(Some(loaded)) => {
                    self.state = loaded;
                    false
                }
                Ok(None) => true,
                Err(err) => {
                    eprintln!("[koma:state] {err}");
                    startup_err = Some(err);
                    false
                }
            };
            self.state.set_profile_id(profile.id.to_string());
            if new_state {
                if let Err(err) = persistence::save(&profile.dir, &self.state) {
                    startup_err = Some(err);
                }
            }
            profile::publish_endpoint(&profile.dir, &self.sock_path)
                .unwrap_or_else(|err| startup_error(&err));
            let browser_dir = profile.dir.join("browser");
            self.web_dialogs.load_site_permissions(&profile.dir);
            (
                WorkspaceRuntime::Profile {
                    profile,
                    _lock: lock,
                },
                browser_dir,
            )
        } else {
            let pid = std::process::id();
            self.state.is_private = true;
            self.state.profile_id = format!("private-{pid}");
            let browser_dir = std::env::temp_dir().join(format!("koma-private-cef-{pid}"));
            (
                WorkspaceRuntime::Private {
                    browser_dir: browser_dir.clone(),
                },
                browser_dir,
            )
        };
        self.workspace_runtime = Some(workspace_runtime);
        let web_runtime = Rc::new(RefCell::new(WebViewRuntime::new(browser_dir)));
        {
            let mut rt = web_runtime.borrow_mut();
            rt.set_default_page_zoom(self.config.scale.web);
            rt.set_web_navigation_config(
                cx,
                self.config.vimium_enabled,
                self.config.vimium_ignored_hosts.clone(),
            );
        }
        self.web_runtime = Some(Rc::clone(&web_runtime));

        let existing_path = std::env::var_os("PATH");
        self.path_env = match std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        {
            Some(bin_dir) => {
                let paths = std::iter::once(bin_dir).chain(
                    existing_path
                        .as_deref()
                        .filter(|p| !p.is_empty())
                        .into_iter()
                        .flat_map(std::env::split_paths),
                );
                std::env::join_paths(paths)
                    .ok()
                    .and_then(|p| p.into_string().ok())
                    .unwrap_or_else(|| {
                        existing_path
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    })
            }
            None => existing_path
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        };

        let (terminal_settings, diagnostics) = ghostty_config::load(
            home.as_deref().map(std::path::Path::new),
            makepad_widgets::makepad_draw::host_dark().unwrap_or(true),
        );
        for diagnostic in &diagnostics {
            eprintln!("[koma:ghostty] {diagnostic}");
        }
        if startup_err.is_none() {
            startup_err = diagnostics.into_iter().next();
        }
        self.with_strip_mut(cx, |strip, _| {
            let rt = Rc::clone(&web_runtime);
            strip.set_web_koma_binder(move |web, koma_id, url, initial_zoom| {
                web.bind_shared(Rc::clone(&rt), koma_id, url, initial_zoom);
            });
            strip.set_terminal_settings(terminal_settings);
            strip.set_terminal_shell(self.config.terminal.shell.clone());
            strip.set_session_prefixes(self.config.terminal.session_prefixes.clone());
            strip.set_vimium_config(
                self.config.vimium_enabled,
                self.config.vimium_ignored_hosts.clone(),
            );
            strip.set_center_focused(self.config.center_focused);
            strip.set_scale(self.config.scale);
            strip.set_koma_gap(self.config.koma_gap);
            strip.set_koma_radius(self.config.koma_radius);
        });
        {
            let mut rt = web_runtime.borrow_mut();
            for koma in self
                .state
                .sheets()
                .iter()
                .flat_map(|d| d.komas().iter())
                .chain(self.state.drawer.iter())
            {
                if koma.koma_api_enabled() {
                    rt.set_koma_api_enabled(cx, &koma.id, true);
                }
                if let Some(override_val) = koma.vimium_override() {
                    rt.set_vimium_override(cx, &koma.id, Some(override_val));
                }
            }
        }
        self.apply_theme(cx);
        self.sync_strip(cx, true);
        self.sync_sheet_line_menu(cx);
        self.apply_focus(cx);
        self.update_status(cx);
        let is_private = self.is_private_workspace();
        if let Some(ipc) = self.ipc.as_mut().filter(|_| is_private) {
            if let Err(err) = ipc.publish_private_endpoint(&self.state.profile_id) {
                eprintln!("[koma:ipc] {err}");
                if startup_err.is_none() {
                    startup_err = Some(err);
                }
            }
        }
        if let Some(err) = startup_err {
            self.show_toast(cx, err);
        }
    }

    pub(super) fn apply_reloaded_settings(
        &mut self,
        cx: &mut Cx,
        terminal_settings: ghostty_config::TerminalSettings,
    ) {
        if let Some(rt) = &self.web_runtime {
            let mut rt = rt.borrow_mut();
            rt.set_default_page_zoom(self.config.scale.web);
            rt.set_web_navigation_config(
                cx,
                self.config.vimium_enabled,
                self.config.vimium_ignored_hosts.clone(),
            );
        }
        self.with_strip_mut(cx, |strip, _| {
            strip.set_terminal_settings(terminal_settings);
            strip.set_terminal_shell(self.config.terminal.shell.clone());
            strip.set_session_prefixes(self.config.terminal.session_prefixes.clone());
            strip.set_vimium_config(
                self.config.vimium_enabled,
                self.config.vimium_ignored_hosts.clone(),
            );
            strip.set_center_focused(self.config.center_focused);
            strip.set_scale(self.config.scale);
            strip.set_koma_gap(self.config.koma_gap);
            strip.set_koma_radius(self.config.koma_radius);
        });
    }

    pub(super) fn shutdown_runtime(&mut self, cx: &mut Cx, event: &Event) {
        self.save_state(cx);
        self.ipc = None;
        self.ui.handle_event(cx, event, &mut Scope::empty());
        if let Some(runtime) = self.web_runtime.take() {
            runtime.borrow_mut().shutdown(cx);
        }
        if let Some(workspace) = self.workspace_runtime.take() {
            match &workspace {
                WorkspaceRuntime::Profile { profile, .. } => {
                    let _ = profile::clear_endpoint(&profile.dir);
                }
                WorkspaceRuntime::Private { browser_dir } => {
                    let _ = std::fs::remove_dir_all(browser_dir);
                }
            }
        }
    }
}
