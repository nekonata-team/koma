use koma_app::data::{
    config::{self, Config},
    ghostty_config,
};
use makepad_widgets::*;

use crate::app::{home_dir_string, App};

impl App {
    pub(in crate::app) fn apply_theme(&mut self, cx: &mut Cx) {
        let host_dark = makepad_widgets::makepad_draw::host_dark().unwrap_or(true);
        let is_dark = self.config.theme.appearance.is_dark(host_dark);
        let base_theme = if is_dark {
            BaseTheme::Dark
        } else {
            BaseTheme::Light
        };
        set_base_theme(cx, base_theme);
        set_app_theme_tokens(cx, self.config.theme.app_theme_tokens_script());
        cx.request_style_reload();
        self.with_strip_mut(cx, |strip, _| strip.set_theme(is_dark));
        self.ui.redraw(cx);
    }

    pub(in crate::app) fn reload_configs(&mut self, cx: &mut Cx) -> Result<(), String> {
        let home = home_dir_string();
        if let Some(cfg_path) = config::config_path(home.as_deref()) {
            self.config = Config::load(&cfg_path)?;
        }
        let (terminal_settings, diagnostics) = ghostty_config::load(
            home.as_deref().map(std::path::Path::new),
            makepad_widgets::makepad_draw::host_dark().unwrap_or(true),
        );
        for diagnostic in &diagnostics {
            eprintln!("[koma:ghostty] {diagnostic}");
        }
        self.apply_reloaded_settings(cx, terminal_settings);
        self.apply_theme(cx);
        if let Some(first_err) = diagnostics.into_iter().next() {
            return Err(first_err);
        }
        Ok(())
    }
}
