use koma_ipc::protocol::{
    DrawerItemContent, DrawerItemSummary, IpcPayload, KomaStatusSummary, KomaSummary,
    KomaSummaryContent, NotificationSummary, PresetSummary, SheetListEntry, SheetSummary,
    StatusSummary, WorkspaceEndpoint,
};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Serialize)]
struct KomaOutput {
    id: String,
    label: String,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    is_focused: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<KomaStatusSummary>,
    #[serde(skip_serializing_if = "is_zero")]
    unread_count: usize,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if takes a reference"
)]
fn is_zero(value: &usize) -> bool {
    *value == 0
}

impl From<KomaSummary> for KomaOutput {
    fn from(koma: KomaSummary) -> Self {
        let (kind, url, cwd) = match koma.content {
            KomaSummaryContent::Terminal { cwd } => ("terminal", None, cwd),
            KomaSummaryContent::Web { url } => ("web", Some(url), None),
        };
        Self {
            id: koma.id,
            label: koma.label,
            kind,
            url,
            is_focused: koma.is_focused,
            cwd,
            status: koma.status.map(|status| *status),
            unread_count: koma.unread_count,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct SheetOutput {
    id: String,
    label: String,
    is_active: bool,
    komas: Vec<KomaOutput>,
}

impl From<SheetSummary> for SheetOutput {
    fn from(sheet: SheetSummary) -> Self {
        Self {
            id: sheet.id,
            label: sheet.label,
            is_active: sheet.is_active,
            komas: sheet.komas.into_iter().map(KomaOutput::from).collect(),
        }
    }
}

#[derive(Serialize)]
struct SheetListOutput {
    id: String,
    label: String,
    is_active: bool,
    koma_count: usize,
}

impl From<SheetListEntry> for SheetListOutput {
    fn from(sheet: SheetListEntry) -> Self {
        Self {
            id: sheet.id,
            label: sheet.label,
            is_active: sheet.is_active,
            koma_count: sheet.koma_count,
        }
    }
}

#[derive(Serialize)]
struct DrawerItemOutput {
    id: String,
    label: String,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

impl From<DrawerItemSummary> for DrawerItemOutput {
    fn from(item: DrawerItemSummary) -> Self {
        let (kind, cwd, url) = match item.content {
            DrawerItemContent::Terminal { cwd } => ("terminal", cwd, None),
            DrawerItemContent::Web { url } => ("web", None, Some(url)),
        };
        Self {
            id: item.id,
            label: item.label,
            kind,
            cwd,
            url,
        }
    }
}

#[derive(Serialize)]
struct PresetOutput {
    name: String,
    komas: Vec<String>,
    personal: bool,
}

impl From<PresetSummary> for PresetOutput {
    fn from(preset: PresetSummary) -> Self {
        Self {
            name: preset.name,
            komas: preset.komas,
            personal: preset.personal,
        }
    }
}

#[derive(Serialize)]
struct NotificationOutput {
    id: String,
    koma_id: String,
    title: String,
    body: String,
    unread: bool,
    created_at_ms: u64,
}

impl From<NotificationSummary> for NotificationOutput {
    fn from(notification: NotificationSummary) -> Self {
        Self {
            id: notification.id,
            koma_id: notification.koma_id,
            title: notification.title,
            body: notification.body,
            unread: notification.unread,
            created_at_ms: notification.created_at_ms,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct StatusOutput {
    koma_id: String,
    sheet_id: String,
    sheet_label: String,
    koma_label: String,
    cwd: Option<String>,
    id: String,
    state: String,
    kind: Option<String>,
    progress: Option<u8>,
    app: String,
    title: String,
    message: String,
    updated_at_ms: u64,
}

impl From<StatusSummary> for StatusOutput {
    fn from(status: StatusSummary) -> Self {
        Self {
            koma_id: status.koma_id,
            sheet_id: status.sheet_id,
            sheet_label: status.sheet_label,
            koma_label: status.koma_label,
            cwd: status.cwd,
            id: status.id,
            state: status.state,
            kind: status.kind,
            progress: status.progress,
            app: status.app,
            title: status.title,
            message: status.message,
            updated_at_ms: status.updated_at_ms,
        }
    }
}

#[derive(Serialize)]
struct WorkspaceEndpointOutput {
    id: String,
    is_private: bool,
    socket: String,
}

impl From<WorkspaceEndpoint> for WorkspaceEndpointOutput {
    fn from(endpoint: WorkspaceEndpoint) -> Self {
        Self {
            id: endpoint.id,
            is_private: endpoint.is_private,
            socket: endpoint.socket,
        }
    }
}

pub(crate) fn ok_json() -> Value {
    json!({ "ok": true })
}

pub(crate) fn workspaces_json(workspaces: Vec<WorkspaceEndpoint>) -> Value {
    let workspaces: Vec<_> = workspaces
        .into_iter()
        .map(WorkspaceEndpointOutput::from)
        .collect();
    json!({ "workspaces": workspaces })
}

pub(crate) fn payload_json(payload: IpcPayload) -> Result<Value, String> {
    let value = match payload {
        IpcPayload::Ack => ok_json(),
        IpcPayload::WorkspaceEndpoint(endpoint) => json!(WorkspaceEndpointOutput::from(endpoint)),
        IpcPayload::ProfileList { profiles } => json!({ "profiles": profiles }),
        IpcPayload::Overview { sheets } => {
            let sheets: Vec<_> = sheets.into_iter().map(SheetOutput::from).collect();
            json!({ "sheets": sheets })
        }
        IpcPayload::PresetList { presets } => {
            let presets: Vec<_> = presets.into_iter().map(PresetOutput::from).collect();
            json!({ "presets": presets })
        }
        IpcPayload::PresetSaved { name } => json!({ "name": name }),
        IpcPayload::PresetApplied { sheet_index } => json!({ "sheet_index": sheet_index }),
        IpcPayload::KomaId { koma_id } => json!({ "koma_id": koma_id }),
        IpcPayload::KomaList { sheet_id, komas } => {
            let komas: Vec<_> = komas.into_iter().map(KomaOutput::from).collect();
            json!({ "sheet_id": sheet_id, "komas": komas })
        }
        IpcPayload::KomaFocused(data) => json!({
            "sheet_id": data.sheet_id,
            "koma": data.koma.map(KomaOutput::from),
        }),
        IpcPayload::KomaExists { koma_id, exists } => {
            json!({ "koma_id": koma_id, "exists": exists })
        }
        IpcPayload::KomaResized { koma_id, width } => {
            json!({ "koma_id": koma_id, "width": width })
        }
        IpcPayload::KomaResizedAll {
            sheet_id,
            width,
            count,
        } => {
            json!({ "sheet_id": sheet_id, "width": width, "count": count })
        }
        IpcPayload::SheetList { sheets } => {
            let sheets: Vec<_> = sheets.into_iter().map(SheetListOutput::from).collect();
            json!({ "sheets": sheets })
        }
        IpcPayload::SheetId { sheet_id } => json!({ "sheet_id": sheet_id }),
        IpcPayload::WebKoma(data) => json!({ "koma_id": data.koma_id, "url": data.url }),
        IpcPayload::WebUrl {
            koma_id,
            url,
            title,
        } => json!({ "koma_id": koma_id, "url": url, "title": title }),
        IpcPayload::WebEval { koma_id, value } => json!({ "koma_id": koma_id, "value": value }),
        IpcPayload::WebSnapshot(data) => {
            json!({ "koma_id": data.koma_id, "snapshot": data.snapshot })
        }
        IpcPayload::WebScriptTarget(_) => {
            return Err("Unexpected Web Koma script target".into());
        }
        IpcPayload::WebRead(data) => json!({
            "koma_id": data.koma_id,
            "title": data.title,
            "url": data.url,
            "markdown": data.markdown,
        }),
        IpcPayload::Text { koma_id, text } => json!({ "koma_id": koma_id, "text": text }),
        IpcPayload::TerminalScreenshot { koma_id, path } => {
            json!({ "koma_id": koma_id, "path": path })
        }
        IpcPayload::TerminalScreenshotPng { .. } => {
            return Err("Unexpected inline terminal screenshot".into());
        }
        IpcPayload::DrawerList { items } => {
            let items: Vec<_> = items.into_iter().map(DrawerItemOutput::from).collect();
            json!({ "items": items })
        }
        IpcPayload::NotificationSent {
            koma_id,
            notification_id,
        } => json!({ "koma_id": koma_id, "notification_id": notification_id }),
        IpcPayload::NotificationList { notifications } => {
            let notifications: Vec<_> = notifications
                .into_iter()
                .map(NotificationOutput::from)
                .collect();
            json!({ "notifications": notifications })
        }
        IpcPayload::StatusList { statuses } => {
            let statuses: Vec<_> = statuses.into_iter().map(StatusOutput::from).collect();
            json!({ "statuses": statuses })
        }
    };
    Ok(value)
}

pub(crate) fn print_json<T: Serialize>(value: &T) -> Result<(), String> {
    let json = serde_json::to_string(value)
        .map_err(|err| format!("Failed to serialize JSON output: {err}"))?;
    println!("{json}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use koma_ipc::protocol::{KomaFocusedData, WebKomaData};

    use super::*;

    #[test]
    fn ack_formats_as_ok_true() {
        assert_eq!(
            payload_json(IpcPayload::Ack).unwrap(),
            json!({ "ok": true })
        );
    }

    #[test]
    fn koma_list_flattens_content_and_omits_terminal_url() {
        let payload = IpcPayload::KomaList {
            sheet_id: "sheet-1".into(),
            komas: vec![
                KomaSummary {
                    id: "k-1".into(),
                    label: "zsh".into(),
                    content: KomaSummaryContent::Terminal {
                        cwd: Some("/tmp/proj".into()),
                    },
                    is_focused: true,
                    status: Some(Box::new(KomaStatusSummary {
                        state: "blocked".into(),
                        kind: Some("question".into()),
                        progress: None,
                        title: "Needs input".into(),
                        message: "Which option?".into(),
                    })),
                    unread_count: 1,
                },
                KomaSummary {
                    id: "k-2".into(),
                    label: "Docs".into(),
                    content: KomaSummaryContent::Web {
                        url: "https://example.com".into(),
                    },
                    is_focused: false,
                    status: None,
                    unread_count: 0,
                },
            ],
        };
        assert_eq!(
            payload_json(payload).unwrap(),
            json!({
                "sheet_id": "sheet-1",
                "komas": [
                    {
                        "id": "k-1", "label": "zsh", "kind": "terminal", "is_focused": true,
                        "cwd": "/tmp/proj",
                        "status": {
                            "state": "blocked", "kind": "question",
                            "title": "Needs input", "message": "Which option?"
                        },
                        "unread_count": 1
                    },
                    { "id": "k-2", "label": "Docs", "kind": "web", "url": "https://example.com", "is_focused": false }
                ]
            })
        );
    }

    #[test]
    fn koma_focused_keeps_null_when_absent() {
        let payload = IpcPayload::KomaFocused(KomaFocusedData {
            sheet_id: "sheet-1".into(),
            koma: None,
        });
        assert_eq!(
            payload_json(payload).unwrap(),
            json!({ "sheet_id": "sheet-1", "koma": null })
        );
    }

    #[test]
    fn drawer_list_flattens_content_and_omits_missing_variant_fields() {
        let payload = IpcPayload::DrawerList {
            items: vec![
                DrawerItemSummary {
                    id: "d-1".into(),
                    label: "shell".into(),
                    content: DrawerItemContent::Terminal { cwd: None },
                },
                DrawerItemSummary {
                    id: "d-2".into(),
                    label: "repo".into(),
                    content: DrawerItemContent::Terminal {
                        cwd: Some("/tmp".into()),
                    },
                },
                DrawerItemSummary {
                    id: "d-3".into(),
                    label: "Docs".into(),
                    content: DrawerItemContent::Web {
                        url: "https://example.com".into(),
                    },
                },
            ],
        };
        assert_eq!(
            payload_json(payload).unwrap(),
            json!({
                "items": [
                    { "id": "d-1", "label": "shell", "kind": "terminal" },
                    { "id": "d-2", "label": "repo", "kind": "terminal", "cwd": "/tmp" },
                    { "id": "d-3", "label": "Docs", "kind": "web", "url": "https://example.com" }
                ]
            })
        );
    }

    #[test]
    fn web_koma_and_koma_id_are_flat() {
        assert_eq!(
            payload_json(IpcPayload::KomaId {
                koma_id: "k-1".into()
            })
            .unwrap(),
            json!({ "koma_id": "k-1" })
        );
        assert_eq!(
            payload_json(IpcPayload::WebKoma(WebKomaData {
                koma_id: "k-2".into(),
                url: Some("https://example.com".into()),
            }))
            .unwrap(),
            json!({ "koma_id": "k-2", "url": "https://example.com" })
        );
    }
}
