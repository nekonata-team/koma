//! Runtime work pending after a session processes IPC requests.

use koma_core::model::KomaId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalLaunch {
    pub koma_id: KomaId,
    pub cwd: Option<String>,
    pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalIpcRequest {
    pub request_id: u64,
    pub op: String,
    pub koma_id: KomaId,
    pub cwd: Option<String>,
    pub text: Option<String>,
    pub lines: Option<u32>,
    pub unwrap: bool,
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebIpcRequest {
    pub request_id: u64,
    pub op: String,
    pub koma_id: KomaId,
    pub url: Option<String>,
    pub script: Option<String>,
    pub target: Option<String>,
    pub text: Option<String>,
    pub within: Option<String>,
    pub full: bool,
    pub wait: bool,
    pub koma_api: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventBatch {
    pub focus_window: bool,
    pub state_changed: bool,
    pub(super) save_requested: bool,
    pub config_reloaded: bool,
    pub toast: Option<String>,
    pub handled_requests: usize,
    pub terminal_launches: Vec<TerminalLaunch>,
    pub terminal_requests: Vec<TerminalIpcRequest>,
    pub web_requests: Vec<WebIpcRequest>,
}

impl EventBatch {
    pub(super) fn workspace_edited(&mut self) {
        self.state_changed = true;
        self.save_requested = true;
    }
}
