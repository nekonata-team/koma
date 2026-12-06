//! In-flight Browser Host requests completed on the UI thread.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use koma_core::model::KomaId;
use makepad_browser_view::{BrowserViews, ViewId, ViewState};
use makepad_widgets::Cx;

const SCRIPT_TARGET_WAIT: Duration = Duration::from_secs(8);
const LOAD_WAIT: Duration = Duration::from_secs(8);

type Completion<T> = Box<dyn FnOnce(Result<T, String>)>;

struct Request<T> {
    koma_id: KomaId,
    complete: Option<Completion<T>>,
}

impl<T> Request<T> {
    fn new(koma_id: KomaId, complete: impl FnOnce(Result<T, String>) + 'static) -> Self {
        Self {
            koma_id,
            complete: Some(Box::new(complete)),
        }
    }

    fn finish(&mut self, result: Result<T, String>) {
        if let Some(complete) = self.complete.take() {
            complete(result);
        }
    }
}

pub(crate) struct ScriptTarget {
    pub port: u16,
    pub id: String,
}

struct PendingScriptTarget {
    request: Request<ScriptTarget>,
    started: Instant,
}

#[derive(Clone, Copy)]
pub(crate) enum LoadKind {
    Open { allow_blank: bool },
    Navigate,
    Reload,
}

struct PendingLoad {
    request: Request<Option<String>>,
    kind: LoadKind,
    start_epoch: u64,
    seen_loading: bool,
    started: Instant,
}

#[derive(Default)]
pub(crate) struct BrowserRequests {
    evaluations: HashMap<u64, Request<String>>,
    script_targets: Vec<PendingScriptTarget>,
    loads: Vec<PendingLoad>,
}

impl BrowserRequests {
    pub fn evaluate(
        &mut self,
        cx: &mut Cx,
        views: &mut BrowserViews,
        koma_id: &KomaId,
        view: Option<ViewId>,
        expression: &str,
        complete: impl FnOnce(Result<String, String>) + 'static,
    ) {
        let Some(view) = view else {
            complete(Err(format!("Web view not open: {koma_id}")));
            return;
        };
        let evaluation = views.evaluate(view, expression);
        self.evaluations
            .insert(evaluation, Request::new(koma_id.clone(), complete));
        views.service(cx);
    }

    pub fn complete_evaluation(&mut self, id: u64, result: Result<String, String>) {
        if let Some(mut request) = self.evaluations.remove(&id) {
            request.finish(result);
        } else if let Err(err) = result {
            eprintln!("[koma:web] eval {id}: {err}");
        }
    }

    pub fn wait_for_script_target(
        &mut self,
        cx: &mut Cx,
        views: &BrowserViews,
        koma_id: KomaId,
        view: Option<ViewId>,
        complete: impl FnOnce(Result<ScriptTarget, String>) + 'static,
    ) {
        if let Some(result) = script_target(views, view) {
            complete(result);
            return;
        }
        cx.start_timeout(SCRIPT_TARGET_WAIT.as_secs_f64());
        self.script_targets.push(PendingScriptTarget {
            request: Request::new(koma_id, complete),
            started: Instant::now(),
        });
    }

    pub fn wait_for_load(
        &mut self,
        cx: &mut Cx,
        views: &BrowserViews,
        koma_id: KomaId,
        view: Option<ViewId>,
        kind: LoadKind,
        complete: impl FnOnce(Result<Option<String>, String>) + 'static,
    ) {
        let state = view.and_then(|id| views.state(id));
        cx.start_timeout(LOAD_WAIT.as_secs_f64());
        self.loads.push(PendingLoad {
            request: Request::new(koma_id, complete),
            kind,
            start_epoch: state.map_or(0, |s| s.navigation_epoch),
            seen_loading: !matches!(kind, LoadKind::Reload) || state.is_some_and(|s| s.loading),
            started: Instant::now(),
        });
    }

    pub fn poll(&mut self, views: &BrowserViews, view_for: impl Fn(&KomaId) -> Option<ViewId>) {
        self.script_targets.retain_mut(|pending| {
            let id = &pending.request.koma_id;
            let result = script_target(views, view_for(id)).or_else(|| {
                (pending.started.elapsed() >= SCRIPT_TARGET_WAIT)
                    .then(|| Err(format!("DevTools target not ready: {id}")))
            });
            if let Some(result) = result {
                pending.request.finish(result);
                false
            } else {
                true
            }
        });

        self.loads.retain_mut(|pending| {
            let id = &pending.request.koma_id;
            let result = view_for(id)
                .and_then(|view| views.state(view))
                .and_then(|state| {
                    if let Some(error) = &state.error {
                        return Some(Err(error.clone()));
                    }
                    let finished = match pending.kind {
                        LoadKind::Open { allow_blank } => initial_load_finished(state, allow_blank),
                        LoadKind::Navigate | LoadKind::Reload => load_wait_step(
                            &mut pending.seen_loading,
                            pending.start_epoch,
                            state.loading,
                            state.navigation_epoch,
                        ),
                    };
                    finished.then(|| Ok((!state.url.is_empty()).then(|| state.url.clone())))
                })
                .or_else(|| {
                    (pending.started.elapsed() >= LOAD_WAIT)
                        .then(|| Err(format!("Timed out waiting for page load: {id}")))
                });
            if let Some(result) = result {
                pending.request.finish(result);
                false
            } else {
                true
            }
        });
    }

    pub fn cancel_koma(&mut self, koma_id: &KomaId) {
        for mut pending in self
            .script_targets
            .extract_if(.., |p| &p.request.koma_id == koma_id)
        {
            pending
                .request
                .finish(Err(format!("Web Koma closed: {koma_id}")));
        }
        for mut pending in self.loads.extract_if(.., |p| &p.request.koma_id == koma_id) {
            pending
                .request
                .finish(Err(format!("Web Koma closed: {koma_id}")));
        }
        for (_, mut request) in self.evaluations.extract_if(|_, p| &p.koma_id == koma_id) {
            request.finish(Err(format!("Web Koma closed: {koma_id}")));
        }
    }

    pub fn shutdown(&mut self) {
        let error = "Browser host is shutting down";
        for (_, mut request) in self.evaluations.drain() {
            request.finish(Err(error.into()));
        }
        for mut pending in self.script_targets.drain(..) {
            pending.request.finish(Err(error.into()));
        }
        for mut pending in self.loads.drain(..) {
            pending.request.finish(Err(error.into()));
        }
    }
}

fn script_target(
    views: &BrowserViews,
    view: Option<ViewId>,
) -> Option<Result<ScriptTarget, String>> {
    let state = views.state(view?)?;
    if let Some(error) = &state.error {
        return Some(Err(error.clone()));
    }
    Some(match state.devtools_target.as_ref()? {
        Ok(id) => Ok(ScriptTarget {
            port: views.devtools_port()?,
            id: id.clone(),
        }),
        Err(err) => Err(err.clone()),
    })
}

fn initial_load_finished(state: &ViewState, allow_blank: bool) -> bool {
    // Browser Host opens about:blank to register the document-start scripts.
    // A committed destination can also be the final URL of a redirect.
    !state.loading
        && state.navigation_epoch != 0
        && !state.url.is_empty()
        && (allow_blank || state.url != "about:blank")
}

fn load_wait_step(seen_loading: &mut bool, start_epoch: u64, loading: bool, epoch: u64) -> bool {
    if loading {
        *seen_loading = true;
        return false;
    }
    *seen_loading || epoch > start_epoch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_one_koma_only_cancels_its_requests() {
        let mut requests = BrowserRequests::default();
        let (sender, receiver) = std::sync::mpsc::channel();
        let closed = KomaId::from("closed");
        let active = KomaId::from("active");
        let evaluation_reply = sender.clone();
        requests.evaluations.insert(
            1,
            Request::new(closed.clone(), move |result| {
                evaluation_reply.send(result.map(|_| ())).unwrap();
            }),
        );
        let target_reply = sender.clone();
        requests.script_targets.push(PendingScriptTarget {
            request: Request::new(closed.clone(), move |result| {
                target_reply.send(result.map(|_| ())).unwrap();
            }),
            started: Instant::now(),
        });
        requests.loads.push(PendingLoad {
            request: Request::new(closed.clone(), move |result| {
                sender.send(result.map(|_| ())).unwrap();
            }),
            kind: LoadKind::Navigate,
            start_epoch: 0,
            seen_loading: true,
            started: Instant::now(),
        });
        let (active_reply, active_result) = std::sync::mpsc::channel();
        requests.evaluations.insert(
            2,
            Request::new(active, move |result| active_reply.send(result).unwrap()),
        );

        requests.cancel_koma(&closed);
        requests.complete_evaluation(1, Ok("late reply".into()));
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![Err("Web Koma closed: closed".into()); 3],
        );
        assert!(active_result.try_recv().is_err());

        requests.shutdown();
        assert_eq!(
            active_result.try_recv().unwrap(),
            Err("Browser host is shutting down".into())
        );
    }

    #[test]
    fn load_wait_step_handles_reload_and_fast_epoch_advance() {
        let mut seen = false;
        assert!(!load_wait_step(&mut seen, 3, false, 3));
        assert!(!seen);
        assert!(!load_wait_step(&mut seen, 3, true, 3));
        assert!(seen);
        assert!(load_wait_step(&mut seen, 3, false, 4));

        let mut fast = false;
        assert!(load_wait_step(&mut fast, 3, false, 4));
    }

    #[test]
    fn opening_waits_for_a_loaded_document_beyond_the_setup_page() {
        let mut state = ViewState::default();
        state.url = "https://example.test/initial".into();
        assert!(!initial_load_finished(&state, false));

        state.url = "about:blank".into();
        state.navigation_epoch = 1;
        assert!(!initial_load_finished(&state, false));
        assert!(initial_load_finished(&state, true));

        state.url = "https://example.test/redirected".into();
        state.navigation_epoch = 2;
        state.loading = true;
        assert!(!initial_load_finished(&state, false));
        state.loading = false;
        assert!(initial_load_finished(&state, false));
    }
}
