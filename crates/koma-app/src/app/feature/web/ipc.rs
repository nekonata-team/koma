//! Web commands and conversion of browser results into IPC replies.

use koma_core::input::{resolve_web_url_with_engine, KomaInput};
use koma_core::model::{InsertKomaOptions, KomaId};
use koma_ipc::protocol::{
    IpcPayload, IpcResponse, KomaTarget, KomaTextArgs, WebClickArgs, WebCommand, WebEvalArgs,
    WebFillArgs, WebKomaData, WebNavigateArgs, WebNewArgs, WebReadArgs, WebReadData, WebReloadArgs,
    WebScriptTargetData, WebSnapshotArgs, WebSnapshotData,
};
use makepad_micro_serde::{DeJson, DeJsonErr, DeJsonState};
use makepad_widgets::Cx;

use crate::app::ipc_dispatch::{send_result, validate_koma_api_url, IpcReply};
use crate::app::{home_dir_string, App};
use crate::runtime::browser_requests::LoadKind;

use super::js_bridge::{
    build_koma_click_expr, build_koma_fill_expr, build_koma_press_expr, build_koma_read_expr,
    build_koma_scroll_expr, build_koma_snapshot_expr, build_koma_text_expr,
};
use super::views::WebViewRuntime;

impl App {
    pub(in crate::app) fn dispatch_web(
        &mut self,
        cx: &mut Cx,
        cmd: WebCommand,
        caller: Option<&KomaId>,
        reply: IpcReply,
    ) {
        match cmd {
            WebCommand::Devtools => {
                send_result(
                    reply,
                    self.open_devtools_for_focused_web(cx).map(|koma| {
                        let url = koma.url().map(str::to_owned);
                        IpcPayload::WebKoma(WebKomaData {
                            koma_id: koma.id.into_string(),
                            url,
                        })
                    }),
                );
            }
            WebCommand::New(WebNewArgs {
                url: raw_url,
                koma_api,
                placement,
                width,
                focus,
                wait,
            }) => {
                let result = (|| {
                    let home_dir = home_dir_string();
                    let (url, label) = resolve_web_url_with_engine(
                        &raw_url,
                        home_dir.as_deref(),
                        self.config.search_engine,
                    )?;
                    validate_koma_api_url(koma_api, &url)?;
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
                        KomaInput::Web {
                            url: url.clone(),
                            label,
                        },
                        None,
                        caller,
                        opts,
                    )?;
                    if koma_api {
                        self.state.set_koma_api_enabled(&koma.id, true);
                        self.web_runtime()
                            .borrow_mut()
                            .set_koma_api_enabled(cx, &koma.id, true);
                        self.save_state(cx);
                    }
                    Ok((koma.id, url))
                })();
                match result {
                    Ok((koma_id, url)) if wait => {
                        let kind = LoadKind::Open {
                            allow_blank: url.eq_ignore_ascii_case("about:blank"),
                        };
                        reply_when_loaded(
                            cx,
                            &mut self.web_runtime().borrow_mut(),
                            koma_id,
                            url,
                            kind,
                            reply,
                        );
                    }
                    Ok((koma_id, url)) => send_result(
                        reply,
                        Ok(IpcPayload::WebKoma(WebKomaData {
                            koma_id: koma_id.into_string(),
                            url: Some(url),
                        })),
                    ),
                    Err(err) => send_result(reply, Err(err)),
                }
            }
            WebCommand::Navigate(WebNavigateArgs {
                koma_id,
                url: raw_url,
                wait,
            }) => {
                let result = (|| {
                    let koma_id = self.resolve_web_koma(koma_id, caller)?;
                    let home_dir = home_dir_string();
                    let (url, label) = resolve_web_url_with_engine(
                        &raw_url,
                        home_dir.as_deref(),
                        self.config.search_engine,
                    )?;
                    if !self.web_runtime().borrow_mut().navigate(cx, &koma_id, &url) {
                        return Err(format!("Web view not open: {koma_id}"));
                    }
                    self.state
                        .update_koma_url(&koma_id, url.clone(), Some(label));
                    self.sync_after_mutation(cx, false);
                    Ok((koma_id, url))
                })();
                match result {
                    Ok((koma_id, url)) if wait => {
                        reply_when_loaded(
                            cx,
                            &mut self.web_runtime().borrow_mut(),
                            koma_id,
                            url,
                            LoadKind::Navigate,
                            reply,
                        );
                    }
                    Ok((koma_id, url)) => send_result(
                        reply,
                        Ok(IpcPayload::WebKoma(WebKomaData {
                            koma_id: koma_id.into_string(),
                            url: Some(url),
                        })),
                    ),
                    Err(err) => send_result(reply, Err(err)),
                }
            }
            WebCommand::Back(KomaTarget { koma_id }) => {
                let result = self.resolve_web_koma(koma_id, caller).and_then(|koma_id| {
                    if !self.web_runtime().borrow_mut().go_back(cx, &koma_id) {
                        return Err(format!("Web view not open: {koma_id}"));
                    }
                    Ok(IpcPayload::KomaId {
                        koma_id: koma_id.into_string(),
                    })
                });
                send_result(reply, result);
            }
            WebCommand::Forward(KomaTarget { koma_id }) => {
                let result = self.resolve_web_koma(koma_id, caller).and_then(|koma_id| {
                    if !self.web_runtime().borrow_mut().go_forward(cx, &koma_id) {
                        return Err(format!("Web view not open: {koma_id}"));
                    }
                    Ok(IpcPayload::KomaId {
                        koma_id: koma_id.into_string(),
                    })
                });
                send_result(reply, result);
            }
            WebCommand::Reload(WebReloadArgs {
                koma_id,
                koma_api,
                wait,
            }) => {
                let result = (|| {
                    let koma_id = self.resolve_web_koma(koma_id, caller)?;
                    if let Some(enable) = koma_api {
                        let current_url = self.latest_web_url(&koma_id).unwrap_or_default();
                        validate_koma_api_url(enable, &current_url)?;
                        self.state.set_koma_api_enabled(&koma_id, enable);
                        self.web_runtime()
                            .borrow_mut()
                            .set_koma_api_enabled(cx, &koma_id, enable);
                        self.save_state(cx);
                    }
                    if !self.web_runtime().borrow_mut().reload(cx, &koma_id) {
                        return Err(format!("Web view not open: {koma_id}"));
                    }
                    Ok(koma_id)
                })();
                match result {
                    Ok(koma_id) if wait => {
                        self.web_runtime().borrow_mut().wait_for_load(
                            cx,
                            koma_id.clone(),
                            LoadKind::Reload,
                            move |result| {
                                send_result(
                                    reply,
                                    result.map(|_| IpcPayload::KomaId {
                                        koma_id: koma_id.into_string(),
                                    }),
                                );
                            },
                        );
                    }
                    Ok(koma_id) => send_result(
                        reply,
                        Ok(IpcPayload::KomaId {
                            koma_id: koma_id.into_string(),
                        }),
                    ),
                    Err(err) => send_result(reply, Err(err)),
                }
            }
            WebCommand::Read(WebReadArgs { koma_id, within }) => {
                self.with_resolved_web_koma(koma_id, caller, reply, |rt, id, reply| {
                    let expression = build_koma_read_expr(within.as_deref());
                    evaluate_for_ipc(rt, cx, &id, &expression, reply, parse_read_response);
                });
            }
            WebCommand::Text(KomaTarget { koma_id }) => {
                self.with_resolved_web_koma(koma_id, caller, reply, |rt, id, reply| {
                    let expression = build_koma_text_expr();
                    evaluate_for_ipc(rt, cx, &id, &expression, reply, parse_text_response);
                });
            }
            WebCommand::Click(WebClickArgs { koma_id, selector }) => {
                self.with_resolved_web_koma(koma_id, caller, reply, |rt, id, reply| {
                    let expression = build_koma_click_expr(&selector);
                    evaluate_for_ipc(rt, cx, &id, &expression, reply, parse_action_response);
                });
            }
            WebCommand::Fill(WebFillArgs {
                koma_id,
                selector,
                text,
            }) => {
                self.with_resolved_web_koma(koma_id, caller, reply, |rt, id, reply| {
                    let expression = build_koma_fill_expr(&selector, &text);
                    evaluate_for_ipc(rt, cx, &id, &expression, reply, parse_action_response);
                });
            }
            WebCommand::Url(KomaTarget { koma_id }) => {
                let result = self.resolve_web_koma(koma_id, caller).map(|koma_id| {
                    let (url, title) = self.latest_web_url_title(&koma_id);
                    IpcPayload::WebUrl {
                        koma_id: koma_id.into_string(),
                        url,
                        title,
                    }
                });
                send_result(reply, result);
            }
            WebCommand::Eval(WebEvalArgs { koma_id, script }) => {
                self.with_resolved_web_koma(koma_id, caller, reply, |rt, id, reply| {
                    let expression = script.trim().trim_end_matches(';');
                    evaluate_for_ipc(rt, cx, &id, expression, reply, |id, value| {
                        IpcResponse::Ok(IpcPayload::WebEval {
                            koma_id: id.into_string(),
                            value,
                        })
                    });
                });
            }
            WebCommand::ScriptTarget(KomaTarget { koma_id }) => {
                self.with_resolved_web_koma(koma_id, caller, reply, |rt, id, reply| {
                    rt.wait_for_script_target(cx, id.clone(), move |result| {
                        send_result(
                            reply,
                            result.map(|target| {
                                IpcPayload::WebScriptTarget(WebScriptTargetData {
                                    koma_id: id.into_string(),
                                    port: target.port,
                                    target_id: target.id,
                                })
                            }),
                        );
                    });
                });
            }
            WebCommand::Snapshot(WebSnapshotArgs {
                koma_id,
                within,
                full,
            }) => {
                self.with_resolved_web_koma(koma_id, caller, reply, |rt, id, reply| {
                    let expression = build_koma_snapshot_expr(within.as_deref(), full);
                    evaluate_for_ipc(rt, cx, &id, &expression, reply, parse_snapshot_response);
                });
            }
            WebCommand::Type(KomaTextArgs { koma_id, text }) => {
                let result = self.resolve_web_koma(koma_id, caller).and_then(|koma_id| {
                    self.web_runtime()
                        .borrow_mut()
                        .commit_text(cx, &koma_id, &text)?;
                    Ok(IpcPayload::KomaId {
                        koma_id: koma_id.into_string(),
                    })
                });
                send_result(reply, result);
            }
            WebCommand::Press(KomaTextArgs { koma_id, text }) => {
                self.with_resolved_web_koma(koma_id, caller, reply, |rt, id, reply| {
                    let expression = build_koma_press_expr(&text);
                    evaluate_for_ipc(rt, cx, &id, &expression, reply, parse_action_response);
                });
            }
            WebCommand::Scroll(KomaTextArgs { koma_id, text }) => {
                self.with_resolved_web_koma(koma_id, caller, reply, |rt, id, reply| {
                    let expression = build_koma_scroll_expr(&text);
                    evaluate_for_ipc(rt, cx, &id, &expression, reply, parse_action_response);
                });
            }
            WebCommand::BenchSpawnWebs { count } => {
                let mut rt = self.web_runtime().borrow_mut();
                let mut total = rt.view_count();
                let result = (|| {
                    for i in 1..=count {
                        let bid = KomaId::from(format!("bench-web-{i}"));
                        let url = if i % 2 == 1 {
                            "https://example.com"
                        } else {
                            "https://makepad.nl"
                        };
                        total = rt.open_extra_koma(cx, &bid, url)?;
                    }
                    Ok(IpcPayload::BenchSpawnWebs { total_views: total })
                })();
                send_result(reply, result);
            }
        }
    }

    fn resolve_web_koma(
        &self,
        koma_id: Option<String>,
        caller_koma_id: Option<&KomaId>,
    ) -> Result<KomaId, String> {
        self.state
            .resolve_web(koma_id.map(KomaId::from).as_ref(), caller_koma_id)
            .map(|b| b.id.clone())
    }

    fn with_resolved_web_koma(
        &self,
        koma_id: Option<String>,
        caller: Option<&KomaId>,
        reply: IpcReply,
        f: impl FnOnce(&mut WebViewRuntime, KomaId, IpcReply),
    ) {
        match self.resolve_web_koma(koma_id, caller) {
            Ok(id) => f(&mut self.web_runtime().borrow_mut(), id, reply),
            Err(e) => {
                let _ = reply.send(IpcResponse::err(e));
            }
        }
    }
}

fn reply_when_loaded(
    cx: &mut Cx,
    runtime: &mut WebViewRuntime,
    koma_id: KomaId,
    url: String,
    kind: LoadKind,
    reply: IpcReply,
) {
    runtime.wait_for_load(cx, koma_id.clone(), kind, move |result| {
        send_result(
            reply,
            result.map(|loaded_url| {
                IpcPayload::WebKoma(WebKomaData {
                    koma_id: koma_id.into_string(),
                    url: loaded_url.or(Some(url)),
                })
            }),
        );
    });
}

fn evaluate_for_ipc(
    runtime: &mut WebViewRuntime,
    cx: &mut Cx,
    koma_id: &KomaId,
    expr: &str,
    reply: IpcReply,
    convert: impl FnOnce(KomaId, String) -> IpcResponse + 'static,
) {
    let id = koma_id.clone();
    runtime.evaluate(cx, koma_id, expr, move |result| {
        let response = match result {
            Ok(value) => convert(id, value),
            Err(error) => IpcResponse::err(error),
        };
        let _ = reply.send(response);
    });
}

#[derive(DeJson)]
struct SnapshotResult {
    ok: bool,
    snapshot: Option<String>,
    error: Option<String>,
}

#[derive(DeJson)]
struct ReadResult {
    ok: bool,
    markdown: Option<String>,
    title: Option<String>,
    url: Option<String>,
    error: Option<String>,
}

#[derive(DeJson)]
struct TextResult {
    ok: bool,
    text: Option<String>,
    error: Option<String>,
}

#[derive(DeJson)]
struct ActionResult {
    ok: bool,
    error: Option<String>,
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "matches evaluate_for_ipc callback signature"
)]
fn parse_snapshot_response(koma_id: KomaId, val: String) -> IpcResponse {
    match SnapshotResult::deserialize_json(&val) {
        Ok(res) if res.ok => IpcResponse::Ok(IpcPayload::WebSnapshot(WebSnapshotData {
            koma_id: koma_id.into_string(),
            snapshot: res.snapshot,
        })),
        Ok(res) => IpcResponse::err(res.error.unwrap_or_else(|| "Snapshot failed".into())),
        Err(e) => IpcResponse::err(format!("Snapshot parse failed: {e:?}")),
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "matches evaluate_for_ipc callback signature"
)]
fn parse_read_response(koma_id: KomaId, val: String) -> IpcResponse {
    match ReadResult::deserialize_json(&val) {
        Ok(res) if res.ok => IpcResponse::Ok(IpcPayload::WebRead(WebReadData {
            koma_id: koma_id.into_string(),
            markdown: res.markdown,
            title: res.title,
            url: res.url,
        })),
        Ok(res) => IpcResponse::err(res.error.unwrap_or_else(|| "Read failed".into())),
        Err(e) => IpcResponse::err(format!("Read parse failed: {e:?}")),
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "matches evaluate_for_ipc callback signature"
)]
fn parse_text_response(koma_id: KomaId, val: String) -> IpcResponse {
    match TextResult::deserialize_json(&val) {
        Ok(res) if res.ok => IpcResponse::Ok(IpcPayload::Text {
            koma_id: koma_id.into_string(),
            text: res.text.unwrap_or_default(),
        }),
        Ok(res) => IpcResponse::err(res.error.unwrap_or_else(|| "Text failed".into())),
        Err(e) => IpcResponse::err(format!("Text parse failed: {e:?}")),
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "matches evaluate_for_ipc callback signature"
)]
fn parse_action_response(koma_id: KomaId, val: String) -> IpcResponse {
    match ActionResult::deserialize_json(&val) {
        Ok(res) if res.ok => IpcResponse::Ok(IpcPayload::KomaId {
            koma_id: koma_id.into_string(),
        }),
        Ok(res) => IpcResponse::err(res.error.unwrap_or_else(|| "Action failed".into())),
        Err(e) => IpcResponse::err(format!("Action parse failed: {e:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_result_parses_ok_and_error() {
        let ok_json = r#"{"ok":true,"snapshot":"@e1 [link] \"Products\"\n  @e2 [button] \"Get Started Now!\""}"#;
        let ok = SnapshotResult::deserialize_json(ok_json).unwrap();
        assert!(ok.ok);
        assert!(ok.snapshot.unwrap().contains("@e1"));
        assert!(ok.error.is_none());

        let err_json = r#"{"ok":false,"error":"Scope not found"}"#;
        let err = SnapshotResult::deserialize_json(err_json).unwrap();
        assert!(!err.ok);
        assert_eq!(err.error.as_deref(), Some("Scope not found"));
    }
}
