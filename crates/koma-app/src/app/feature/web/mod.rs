pub(in crate::app) mod dialogs;
mod ipc;
mod js_bridge;
pub(in crate::app) use js_bridge::WebNavigationConfig;
mod notifications;
pub(in crate::app) mod views;
pub(in crate::app) mod widget;

use std::cell::RefCell;
use std::rc::Rc;

use koma_core::input::{derive_url_label, KomaInput};
use koma_core::model::{InputMode, Koma, KomaContent, KomaId};
use makepad_widgets::*;

use crate::app::App;

pub(in crate::app) use js_bridge::format_markdown_link;
use views::WebViewRuntime;

pub(in crate::app) fn latest_web_url_with(rt: &WebViewRuntime, koma: &Koma) -> Option<String> {
    let KomaContent::Web { url, .. } = &koma.content else {
        return None;
    };
    Some(
        rt.koma_url_title(&koma.id)
            .map(|(url, _)| url)
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| url.clone()),
    )
}

impl App {
    pub(in crate::app) fn web_runtime(&self) -> &Rc<RefCell<WebViewRuntime>> {
        #[expect(
            clippy::expect_used,
            reason = "web_runtime is initialized during App startup"
        )]
        self.web_runtime
            .as_ref()
            .expect("Web runtime is initialized")
    }

    pub(in crate::app) fn enable_koma_api(&self, cx: &mut Cx, id: &KomaId) {
        self.web_runtime()
            .borrow_mut()
            .set_koma_api_enabled(cx, id, true);
    }

    pub(in crate::app) fn latest_web_url(&self, koma_id: &KomaId) -> Option<String> {
        let koma = self.state.koma_by_id(koma_id)?;
        latest_web_url_with(&self.web_runtime().borrow(), koma)
    }

    pub(in crate::app) fn latest_web_url_title(&self, koma_id: &KomaId) -> (String, String) {
        let (live_url, title) = self
            .web_runtime()
            .borrow()
            .koma_url_title(koma_id)
            .unwrap_or_default();
        let url = if !live_url.is_empty() {
            live_url
        } else {
            self.state
                .koma_by_id(koma_id)
                .and_then(|b| b.url().map(str::to_owned))
                .unwrap_or_default()
        };
        (url, title)
    }

    pub(in crate::app) fn create_web_koma(
        &mut self,
        cx: &mut Cx,
        url: String,
        label: Option<String>,
    ) -> Koma {
        self.create_web_koma_after(cx, url, label, None)
    }

    pub(in crate::app) fn create_web_koma_with_view(
        &mut self,
        cx: &mut Cx,
        popup: makepad_browser_view::PopupView,
    ) -> Koma {
        let display_url = if popup.url.is_empty() {
            "about:blank".to_string()
        } else {
            popup.url
        };
        let label = derive_url_label(&display_url);
        let (koma, focused_active) =
            self.state
                .insert_koma_after(label, KomaContent::web(display_url.clone()), None);
        self.web_runtime().borrow_mut().bind_popup_view(
            cx,
            &koma.id,
            popup.view_id,
            &display_url,
            popup.popup_token,
        );
        if focused_active {
            self.state.mode = InputMode::ContentInput;
        }
        self.sync_after_mutation(cx, focused_active);
        if !focused_active {
            self.show_created_koma_toast(cx, &koma);
        }
        koma
    }

    pub(in crate::app) fn create_web_koma_after(
        &mut self,
        cx: &mut Cx,
        url: String,
        label: Option<String>,
        caller: Option<&KomaId>,
    ) -> Koma {
        let label = label.unwrap_or_else(|| derive_url_label(&url));
        self.create_koma_after(cx, KomaInput::Web { url, label }, None, caller)
    }

    pub(in crate::app) fn open_devtools_for_focused_web(
        &mut self,
        cx: &mut Cx,
    ) -> Result<Koma, String> {
        let target = self
            .state
            .focused_koma()
            .filter(|b| b.is_web())
            .or_else(|| {
                self.state
                    .current_sheet()
                    .komas()
                    .iter()
                    .find(|b| b.is_web())
            })
            .cloned()
            .ok_or_else(|| "No Web Koma in current sheet".to_string())?;
        let url = self
            .web_runtime()
            .borrow()
            .resolve_devtools_url(&target.id)?;
        let koma = self.create_web_koma(cx, url, Some(format!("DevTools: {}", target.label)));
        Ok(koma)
    }

    pub(in crate::app) fn focused_web_id(&self) -> Option<KomaId> {
        self.state
            .focused_koma()
            .filter(|b| b.is_web())
            .map(|b| b.id.clone())
    }
}
