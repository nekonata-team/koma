use koma_core::input::{parse_open_koma_input_with_engine, KomaInput};
use koma_core::model::{InputMode, Koma, KomaContent, KomaId};
use koma_ipc::protocol::{
    DrawerCommand, DrawerItemContent, DrawerItemSummary, DrawerKeepArgs, IpcPayload, KomaTarget,
    WebKomaData,
};
use makepad_widgets::*;

use crate::app::ipc_dispatch::validate_koma_api_url;
use crate::app::ui::overlay_list::{OverlayListItem, OverlayListWidgetRefExt};
use crate::app::{home_dir_string, App, Overlay};

use super::workspace::derive_cwd_label;

impl App {
    pub(in crate::app) fn render_drawer_overlay(&self, cx: &mut Cx) {
        let open = self.overlay == Some(Overlay::Drawer);
        self.ui.view(cx, ids!(drawer_overlay)).set_visible(cx, open);
        if !open {
            return;
        }
        let items = self
            .state
            .drawer
            .iter()
            .map(|item| {
                let detail = item.url().or(item.cwd()).unwrap_or("");
                let primary = if detail.is_empty() {
                    format!("[{}] {}", item.kind_str(), item.label)
                } else {
                    format!("[{}] {} — {}", item.kind_str(), item.label, detail)
                };
                OverlayListItem::simple(primary, item.id.as_str().to_string())
            })
            .collect();
        self.ui
            .overlay_list(cx, ids!(drawer_card.overlay_list))
            .set_items(cx, items, self.state.drawer_selected);
    }

    pub(in crate::app) fn stow_focused_to_drawer(&mut self, cx: &mut Cx) {
        match self.state.stow_focused_koma_to_drawer() {
            Ok(koma) => {
                self.show_toast(cx, format!("Stowed {} to Drawer", koma.label));
                self.sync_after_mutation(cx, true);
            }
            Err(err) => self.show_toast(cx, err),
        }
    }

    pub(in crate::app) fn place_drawer_item(
        &mut self,
        cx: &mut Cx,
        id: Option<&KomaId>,
    ) -> Result<Koma, String> {
        let koma = self.state.place_drawer_item(id)?;
        self.clear_overlay_if(&Overlay::Drawer);
        self.state.mode = InputMode::ContentInput;
        self.sync_after_mutation(cx, true);
        Ok(koma)
    }

    pub(in crate::app) fn discard_drawer_item(
        &mut self,
        cx: &mut Cx,
        id: Option<&KomaId>,
    ) -> Result<Koma, String> {
        let item = self.state.discard_drawer_item(id)?;
        self.with_strip_mut(cx, |strip, cx| strip.remove_koma(cx, &item.id));
        self.web_runtime().borrow_mut().close_koma(cx, &item.id);
        self.sync_after_mutation(cx, false);
        Ok(item)
    }

    pub(in crate::app) fn restore_discarded_drawer_item(
        &mut self,
        cx: &mut Cx,
    ) -> Result<Koma, String> {
        let item = self.state.restore_discarded_drawer_item()?;
        if item.koma_api_enabled() {
            self.enable_koma_api(cx, &item.id);
        }
        if let Some(override_val) = item.vimium_override() {
            if let Some(rt) = &self.web_runtime {
                rt.borrow_mut()
                    .set_vimium_override(cx, &item.id, Some(override_val));
            }
        }
        self.sync_after_mutation(cx, false);
        Ok(item)
    }

    pub(in crate::app) fn dispatch_drawer(
        &mut self,
        cx: &mut Cx,
        cmd: DrawerCommand,
    ) -> Result<IpcPayload, String> {
        match cmd {
            DrawerCommand::List => {
                let items = self
                    .state
                    .drawer
                    .iter()
                    .map(|b| DrawerItemSummary {
                        id: b.id.to_string(),
                        label: b.label.clone(),
                        content: match &b.content {
                            KomaContent::Terminal { cwd, .. } => {
                                DrawerItemContent::Terminal { cwd: cwd.clone() }
                            }
                            KomaContent::Web { url, .. } => {
                                DrawerItemContent::Web { url: url.clone() }
                            }
                        },
                    })
                    .collect();
                Ok(IpcPayload::DrawerList { items })
            }
            DrawerCommand::Keep(DrawerKeepArgs {
                input,
                title,
                koma_api,
            }) => {
                let home_dir = home_dir_string();
                let expanded = self.config.expand_alias(&input)?.unwrap_or(input);
                match parse_open_koma_input_with_engine(
                    &expanded,
                    home_dir.as_deref(),
                    self.config.search_engine,
                )? {
                    KomaInput::Terminal { cwd, .. } => {
                        let label = title.unwrap_or_else(|| derive_cwd_label(cwd.as_deref()));
                        let item = self
                            .state
                            .keep_koma_in_drawer(label, KomaContent::terminal(cwd, None));
                        self.sync_after_mutation(cx, false);
                        Ok(IpcPayload::KomaId {
                            koma_id: item.id.into_string(),
                        })
                    }
                    KomaInput::Web { url, label } => {
                        validate_koma_api_url(koma_api, &url)?;
                        let item = self.state.keep_koma_in_drawer(
                            title.unwrap_or(label),
                            KomaContent::Web {
                                url: url.clone(),
                                koma_api_enabled: koma_api,
                                vimium_override: None,
                            },
                        );
                        if koma_api {
                            self.enable_koma_api(cx, &item.id);
                        }
                        self.sync_after_mutation(cx, false);
                        Ok(IpcPayload::WebKoma(WebKomaData {
                            koma_id: item.id.into_string(),
                            url: Some(url),
                        }))
                    }
                }
            }
            DrawerCommand::Place(KomaTarget { koma_id }) => {
                let koma = self.place_drawer_item(cx, koma_id.map(KomaId::from).as_ref())?;
                Ok(IpcPayload::KomaId {
                    koma_id: koma.id.into_string(),
                })
            }
            DrawerCommand::Discard(KomaTarget { koma_id }) => {
                let item = self.discard_drawer_item(cx, koma_id.map(KomaId::from).as_ref())?;
                Ok(IpcPayload::KomaId {
                    koma_id: item.id.into_string(),
                })
            }
            DrawerCommand::Restore => {
                let item = self.restore_discarded_drawer_item(cx)?;
                Ok(IpcPayload::KomaId {
                    koma_id: item.id.into_string(),
                })
            }
        }
    }
}
