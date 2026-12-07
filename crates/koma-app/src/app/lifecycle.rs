use std::cell::RefCell;
use std::rc::Rc;

use koma_app::data::config::{self, Config};
use koma_app::data::{ghostty_config, persistence};
use koma_ipc::protocol::WorkspaceEndpoint;
use makepad_widgets::*;

use super::feature::profile;
use super::feature::web::views::WebViewRuntime;
use crate::runtime::ipc_server::IpcServer;

use super::{home_dir_string, App};

fn startup_error(err: String) -> ! {
    eprintln!("[koma:startup] {err}");
    std::process::exit(1)
}

#[derive(Debug)]
pub(super) struct ProfileOpenError(pub String);

impl App {
    pub(super) fn open_profile(
        &mut self,
        cx: &mut Cx,
        id: String,
        create: bool,
        complete: impl FnOnce(Result<WorkspaceEndpoint, String>) + Send + 'static,
    ) {
        profile::open(
            self.workspace_endpoint(),
            id,
            create,
            || self.ui.window(cx, ids!(main_window)).show(cx),
            complete,
        );
    }

    pub(super) fn workspace_endpoint(&self) -> WorkspaceEndpoint {
        WorkspaceEndpoint {
            id: self.state.profile_id.clone(),
            is_private: self.is_private,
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

        let profile = profile::startup_profile().unwrap_or_else(|err| startup_error(err));
        self.is_private = profile.is_none();
        if let Some(profile) = &profile {
            match profile.claim().unwrap_or_else(|err| startup_error(err)) {
                Some(lock) => self.profile_lock = Some(lock),
                None => std::process::exit(0),
            }
        }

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
        let (socket, shared_endpoint) = profile::startup_socket(profile.as_ref());
        self.sock_path = std::path::absolute(&socket)
            .unwrap_or_else(|err| startup_error(format!("Could not resolve {socket}: {err}")))
            .display()
            .to_string();
        self.ipc = Some(
            IpcServer::start(self.sock_path.clone(), shared_endpoint)
                .unwrap_or_else(|err| startup_error(err)),
        );

        let browser_dir = if let Some(profile) = profile {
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
            self.state.set_profile_id(profile.id);
            if new_state {
                if let Err(err) = persistence::save(&profile.dir, &self.state) {
                    startup_err = Some(err);
                }
            }
            profile::publish_endpoint(&profile.dir, &self.sock_path)
                .unwrap_or_else(|err| startup_error(err));
            let browser_dir = profile.dir.join("browser");
            self.web_dialogs.load_site_permissions(&profile.dir);
            self.state_dir = Some(profile.dir);
            browser_dir
        } else {
            let pid = std::process::id();
            self.state.is_private = true;
            self.state.profile_id = format!("private-{pid}");
            let cef_dir = std::env::temp_dir().join(format!("koma-private-cef-{pid}"));
            self.private_cef_dir = Some(cef_dir.clone());
            cef_dir
        };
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
                .flat_map(|d| d.komas.iter())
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
        if let Some(ipc) = self.ipc.as_mut().filter(|_| self.is_private) {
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
        if !self.is_private {
            self.save_state(cx);
        }
        self.ipc = None;
        self.ui.handle_event(cx, event, &mut Scope::empty());
        if let Some(runtime) = self.web_runtime.take() {
            runtime.borrow_mut().shutdown(cx);
        }
        if let Some(dir) = self.private_cef_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
        if let Some(dir) = &self.state_dir {
            let _ = profile::clear_endpoint(dir);
        }
    }
}
