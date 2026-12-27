//! Serde + ts-rs DTO definitions for the Desktop (Electron) N-API boundary.

use crate::input::RouteDecision;
use koma_core::model::{KomaId, SheetId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! id_serde_mods {
    ($mod_name:ident, $opt_mod_name:ident, $id_ty:ident) => {
        pub(crate) mod $mod_name {
            use super::$id_ty;
            use serde::{Deserialize, Deserializer, Serializer};

            pub fn serialize<S: Serializer>(id: &$id_ty, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(id.as_str())
            }

            pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<$id_ty, D::Error> {
                String::deserialize(d).map($id_ty::from)
            }
        }

        pub(crate) mod $opt_mod_name {
            use super::$id_ty;
            use serde::{Deserialize, Deserializer, Serializer};

            pub fn serialize<S: Serializer>(id: &Option<$id_ty>, s: S) -> Result<S::Ok, S::Error> {
                match id {
                    Some(v) => s.serialize_str(v.as_str()),
                    None => s.serialize_none(),
                }
            }

            pub fn deserialize<'de, D: Deserializer<'de>>(
                d: D,
            ) -> Result<Option<$id_ty>, D::Error> {
                Option::<String>::deserialize(d).map(|opt| opt.map($id_ty::from))
            }
        }
    };
}

id_serde_mods!(koma_id_serde, opt_koma_id_serde, KomaId);
id_serde_mods!(sheet_id_serde, opt_sheet_id_serde, SheetId);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopInputMode {
    ContentInput,
    KomaMode,
    WidthMode,
    Overview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopKomaKind {
    Terminal,
    Web,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopWidthKind {
    Fixed,
    Proportional,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopCenterFocused {
    Never,
    OnOverflow,
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopSearchEngine {
    Duckduckgo,
    Google,
    Brave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopThemeAppearance {
    Dark,
    Light,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopProgramStatusState {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopProgramStatusStateInput {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopProgramStatusKind {
    None,
    Permission,
    Question,
    Auth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopStartStatus {
    Started,
    Delegated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopAction {
    FocusPrevKoma,
    FocusNextKoma,
    MoveKomaLeft,
    MoveKomaRight,
    SwitchSheetPrev,
    SwitchSheetNext,
    SwitchSheetPrevWrap,
    SwitchSheetNextWrap,
    MoveKomaSheetPrev,
    MoveKomaSheetNext,
    MoveSheetUp,
    MoveSheetDown,
    #[serde(rename = "switch-sheet-1")]
    SwitchSheet1,
    #[serde(rename = "switch-sheet-2")]
    SwitchSheet2,
    #[serde(rename = "switch-sheet-3")]
    SwitchSheet3,
    #[serde(rename = "switch-sheet-4")]
    SwitchSheet4,
    #[serde(rename = "switch-sheet-5")]
    SwitchSheet5,
    #[serde(rename = "switch-sheet-6")]
    SwitchSheet6,
    #[serde(rename = "switch-sheet-7")]
    SwitchSheet7,
    #[serde(rename = "switch-sheet-8")]
    SwitchSheet8,
    #[serde(rename = "switch-sheet-9")]
    SwitchSheet9,
    #[serde(rename = "apply-width-preset-1")]
    ApplyWidthPreset1,
    #[serde(rename = "apply-width-preset-2")]
    ApplyWidthPreset2,
    #[serde(rename = "apply-width-preset-3")]
    ApplyWidthPreset3,
    #[serde(rename = "apply-width-preset-4")]
    ApplyWidthPreset4,
    #[serde(rename = "apply-width-preset-5")]
    ApplyWidthPreset5,
    #[serde(rename = "apply-width-preset-6")]
    ApplyWidthPreset6,
    #[serde(rename = "apply-width-preset-7")]
    ApplyWidthPreset7,
    #[serde(rename = "apply-width-preset-8")]
    ApplyWidthPreset8,
    #[serde(rename = "apply-width-preset-9")]
    ApplyWidthPreset9,
    Palette,
    AddSheet,
    OpenNewSheetPrompt,
    OpenSaveSheetPresetPrompt,
    OpenPrivateWorkspace,
    NewProfile,
    SwitchProfile,
    ShowDefaultBrowser,
    SetDefaultBrowser,
    InstallKomaSkill,
    DuplicateFocusedKoma,
    CloseFocusedKoma,
    CloseFocusedKomaFocusLeft,
    RequestCloseCurrentSheet,
    ReopenClosedKoma,
    ToggleOverview,
    ExitOverview,
    ToggleMaximizeFocusedKoma,
    ResizeKomaWider,
    ResizeKomaNarrower,
    Drawer,
    StowFocusedToDrawer,
    Notifications,
    Status,
    SheetOverlay,
    EnterContentInput,
    ToggleInputMode,
    OverviewZoomIn,
    OverviewZoomOut,
    OverviewZoomReset,
    EditFocusedUrl,
    RenameFocusedKoma,
    RenameCurrentSheet,
    WidthMode,
    CenterFocusedKoma,
    ToggleVimium,
    HistoryBackFocusedWeb,
    HistoryForwardFocusedWeb,
    ReloadFocusedWeb,
    ContentZoomIn,
    ContentZoomOut,
    ContentZoomReset,
    #[serde(rename = "open-devtools")]
    OpenDevtools,
    ScreenshotFocusedKoma,
    CopyFocusedKomaScreenshot,
    CopyFocusedKomaId,
    CopyCurrentSheetId,
    Shortcuts,
    CycleWidthPreset,
    CreateTerminal,
    ReloadConfig,
}

impl DesktopAction {
    pub fn from_route_decision(decision: RouteDecision) -> Option<Self> {
        use RouteDecision as R;
        const SWITCH_SHEETS: [DesktopAction; 9] = [
            DesktopAction::SwitchSheet1,
            DesktopAction::SwitchSheet2,
            DesktopAction::SwitchSheet3,
            DesktopAction::SwitchSheet4,
            DesktopAction::SwitchSheet5,
            DesktopAction::SwitchSheet6,
            DesktopAction::SwitchSheet7,
            DesktopAction::SwitchSheet8,
            DesktopAction::SwitchSheet9,
        ];
        const WIDTH_PRESETS: [DesktopAction; 9] = [
            DesktopAction::ApplyWidthPreset1,
            DesktopAction::ApplyWidthPreset2,
            DesktopAction::ApplyWidthPreset3,
            DesktopAction::ApplyWidthPreset4,
            DesktopAction::ApplyWidthPreset5,
            DesktopAction::ApplyWidthPreset6,
            DesktopAction::ApplyWidthPreset7,
            DesktopAction::ApplyWidthPreset8,
            DesktopAction::ApplyWidthPreset9,
        ];
        Some(match decision {
            R::FocusRelativeKoma(d) if d < 0 => Self::FocusPrevKoma,
            R::FocusRelativeKoma(d) if d > 0 => Self::FocusNextKoma,
            R::MoveFocusedKoma(d) if d < 0 => Self::MoveKomaLeft,
            R::MoveFocusedKoma(d) if d > 0 => Self::MoveKomaRight,
            R::SwitchSheetRelative(d, false) if d < 0 => Self::SwitchSheetPrev,
            R::SwitchSheetRelative(d, false) if d > 0 => Self::SwitchSheetNext,
            R::SwitchSheetRelative(d, true) if d < 0 => Self::SwitchSheetPrevWrap,
            R::SwitchSheetRelative(d, true) if d > 0 => Self::SwitchSheetNextWrap,
            R::MoveFocusedKomaToSheet(d) if d < 0 => Self::MoveKomaSheetPrev,
            R::MoveFocusedKomaToSheet(d) if d > 0 => Self::MoveKomaSheetNext,
            R::MoveCurrentSheet(d) if d < 0 => Self::MoveSheetUp,
            R::MoveCurrentSheet(d) if d > 0 => Self::MoveSheetDown,
            R::SwitchSheet(i) => *SWITCH_SHEETS.get(i)?,
            R::ApplyWidthPreset(i) => *WIDTH_PRESETS.get(i)?,
            R::OpenKomaPrompt => Self::Palette,
            R::AddSheet => Self::AddSheet,
            R::OpenNewSheetPrompt => Self::OpenNewSheetPrompt,
            R::OpenSaveSheetPresetPrompt => Self::OpenSaveSheetPresetPrompt,
            R::OpenPrivateWorkspace => Self::OpenPrivateWorkspace,
            R::NewProfile => Self::NewProfile,
            R::SwitchProfile => Self::SwitchProfile,
            R::ShowDefaultBrowser => Self::ShowDefaultBrowser,
            R::SetDefaultBrowser => Self::SetDefaultBrowser,
            R::InstallKomaSkill => Self::InstallKomaSkill,
            R::DuplicateFocusedKoma => Self::DuplicateFocusedKoma,
            R::CloseFocusedKoma => Self::CloseFocusedKoma,
            R::CloseFocusedKomaFocusLeft => Self::CloseFocusedKomaFocusLeft,
            R::CloseCurrentSheet => Self::RequestCloseCurrentSheet,
            R::ReopenClosedKoma => Self::ReopenClosedKoma,
            R::ToggleOverview => Self::ToggleOverview,
            R::ExitOverview => Self::ExitOverview,
            R::ToggleMaximizeFocusedKoma => Self::ToggleMaximizeFocusedKoma,
            R::ResizeFocusedKoma(d) if d > 0 => Self::ResizeKomaWider,
            R::ResizeFocusedKoma(d) if d < 0 => Self::ResizeKomaNarrower,
            R::ToggleDrawer => Self::Drawer,
            R::StowFocusedToDrawer => Self::StowFocusedToDrawer,
            R::ToggleNotifications => Self::Notifications,
            R::ToggleStatus => Self::Status,
            R::ToggleSheetMenu => Self::SheetOverlay,
            R::EnterContentInput => Self::EnterContentInput,
            R::ToggleMode => Self::ToggleInputMode,
            R::OverviewZoom(d) if d > 0 => Self::OverviewZoomIn,
            R::OverviewZoom(d) if d < 0 => Self::OverviewZoomOut,
            R::OverviewZoomReset => Self::OverviewZoomReset,
            R::EditFocusedUrl => Self::EditFocusedUrl,
            R::RenameFocusedKoma => Self::RenameFocusedKoma,
            R::RenameCurrentSheet => Self::RenameCurrentSheet,
            R::EnterWidthMode => Self::WidthMode,
            R::CenterFocusedKoma => Self::CenterFocusedKoma,
            R::ToggleVimium => Self::ToggleVimium,
            R::HistoryBackFocusedWeb => Self::HistoryBackFocusedWeb,
            R::HistoryForwardFocusedWeb => Self::HistoryForwardFocusedWeb,
            R::ReloadFocusedWeb => Self::ReloadFocusedWeb,
            R::ContentZoom(d) if d > 0 => Self::ContentZoomIn,
            R::ContentZoom(d) if d < 0 => Self::ContentZoomOut,
            R::ContentZoom(_) => Self::ContentZoomReset,
            R::OpenDevTools => Self::OpenDevtools,
            R::ScreenshotFocusedKoma => Self::ScreenshotFocusedKoma,
            R::CopyFocusedKomaScreenshot => Self::CopyFocusedKomaScreenshot,
            R::CopyFocusedKomaId => Self::CopyFocusedKomaId,
            R::CopyCurrentSheetId => Self::CopyCurrentSheetId,
            R::ToggleShortcuts => Self::Shortcuts,
            R::CycleWidthPreset => Self::CycleWidthPreset,
            R::CreateTerminal => Self::CreateTerminal,
            R::ReloadConfig => Self::ReloadConfig,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopStartOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub app_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub private: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub create_profile: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub state_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub config_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub socket_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub host_dark: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopWorkspaceShortcut {
    pub chord: String,
    pub action: DesktopAction,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopConfigSnapshot {
    pub default_gap: f64,
    pub default_radius: f64,
    pub center_focused: DesktopCenterFocused,
    pub width_step: f64,
    pub width_presets: Vec<f64>,
    pub web_zoom: f64,
    pub web_search_engine: DesktopSearchEngine,
    pub theme_appearance: DesktopThemeAppearance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub theme_accent: Option<String>,
    pub vimium_enabled: bool,
    pub vimium_ignored_hosts: Vec<String>,
    pub vimium_hint_characters: String,
    pub workspace_shortcuts: Vec<DesktopWorkspaceShortcut>,
    pub koma_shortcuts: Vec<DesktopWorkspaceShortcut>,
    pub overview_shortcuts: Vec<DesktopWorkspaceShortcut>,
    pub width_shortcuts: Vec<DesktopWorkspaceShortcut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub terminal_shell: Option<String>,
    pub terminal_copy_on_select: bool,
    pub terminal_font_family: Vec<String>,
    pub terminal_font_family_bold: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub terminal_bold_weight: Option<f64>,
    pub terminal_font_size: f64,
    pub terminal_cell_height_scale: f64,
    pub terminal_cell_height_pixels: f64,
    pub terminal_ligatures: bool,
    pub shortcut_help: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopKomaSnapshot {
    #[serde(with = "koma_id_serde")]
    #[ts(type = "KomaId")]
    pub id: KomaId,
    pub label: String,
    pub kind: DesktopKomaKind,
    pub detail: String,
    pub header_primary: String,
    pub header_secondary: String,
    pub width_kind: DesktopWidthKind,
    pub width_value: f64,
    pub maximized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub vimium_override: Option<bool>,
    pub koma_api_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSheetSnapshot {
    #[serde(with = "sheet_id_serde")]
    #[ts(type = "SheetId")]
    pub id: SheetId,
    pub label: String,
    #[serde(default, with = "opt_koma_id_serde")]
    #[ts(optional, type = "KomaId | null")]
    pub focused_koma_id: Option<KomaId>,
    pub komas: Vec<DesktopKomaSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSheetPresetSnapshot {
    pub name: String,
    pub komas: Vec<String>,
    pub personal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopDrawerItemSnapshot {
    #[serde(with = "koma_id_serde")]
    #[ts(type = "KomaId")]
    pub id: KomaId,
    pub label: String,
    pub kind: DesktopKomaKind,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopNotificationSnapshot {
    pub id: String,
    #[serde(with = "koma_id_serde")]
    #[ts(type = "KomaId")]
    pub koma_id: KomaId,
    pub title: String,
    pub body: String,
    pub unread: bool,
    pub created_at_ms: f64,
    pub source_exists: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source_context: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopStatusSnapshot {
    #[serde(with = "koma_id_serde")]
    #[ts(type = "KomaId")]
    pub koma_id: KomaId,
    #[serde(with = "sheet_id_serde")]
    #[ts(type = "SheetId")]
    pub sheet_id: SheetId,
    pub sheet_label: String,
    pub koma_label: String,
    pub detail: String,
    pub id: String,
    pub state: DesktopProgramStatusState,
    pub kind: DesktopProgramStatusKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub progress: Option<u8>,
    pub app: String,
    pub title: String,
    pub message: String,
    pub updated_at_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopWorkspaceSnapshot {
    pub mode: DesktopInputMode,
    #[ts(type = "number")]
    pub active_sheet_index: usize,
    pub sheets: Vec<DesktopSheetSnapshot>,
    pub presets: Vec<DesktopSheetPresetSnapshot>,
    pub drawer: Vec<DesktopDrawerItemSnapshot>,
    pub notifications: Vec<DesktopNotificationSnapshot>,
    #[ts(type = "number")]
    pub unread_notification_count: usize,
    pub statuses: Vec<DesktopStatusSnapshot>,
    pub config: DesktopConfigSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopConfirmCloseSheet {
    #[serde(with = "sheet_id_serde")]
    #[ts(type = "SheetId")]
    pub sheet_id: SheetId,
    pub label: String,
    #[ts(type = "number")]
    pub koma_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopTerminalLaunch {
    #[serde(with = "koma_id_serde")]
    #[ts(type = "KomaId")]
    pub koma_id: KomaId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopCommandResult {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "opt_koma_id_serde"
    )]
    #[ts(optional, type = "KomaId")]
    pub created_koma_id: Option<KomaId>,
    pub snapshot: DesktopWorkspaceSnapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub toast: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub confirm_close_sheet: Option<DesktopConfirmCloseSheet>,
    pub terminal_launches: Vec<DesktopTerminalLaunch>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopStartResult {
    pub status: DesktopStartStatus,
    pub session_id: String,
    pub is_private: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub state_dir: Option<String>,
    pub user_data_dir: String,
    pub web_partition: String,
    pub socket_path: String,
    pub warnings: Vec<String>,
    pub config: DesktopConfigSnapshot,
    pub restored_terminals: Vec<DesktopTerminalLaunch>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopTerminalIpcRequest {
    #[ts(type = "number")]
    pub request_id: u64,
    pub op: String,
    #[serde(with = "koma_id_serde")]
    #[ts(type = "KomaId")]
    pub koma_id: KomaId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub lines: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopWebIpcRequest {
    #[ts(type = "number")]
    pub request_id: u64,
    pub op: String,
    #[serde(with = "koma_id_serde")]
    #[ts(type = "KomaId")]
    pub koma_id: KomaId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub script: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub within: Option<String>,
    pub full: bool,
    pub wait: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub koma_api: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopEventBatch {
    pub focus_window: bool,
    pub state_changed: bool,
    pub config_reloaded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub toast: Option<String>,
    #[ts(type = "number")]
    pub handled_requests: usize,
    pub terminal_launches: Vec<DesktopTerminalLaunch>,
    pub terminal_requests: Vec<DesktopTerminalIpcRequest>,
    pub web_requests: Vec<DesktopWebIpcRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DesktopIpcReply {
    #[ts(type = "number")]
    pub request_id: u64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub secondary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "op", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum DesktopCommand {
    UpdateTerminalCwd {
        #[serde(with = "koma_id_serde")]
        #[ts(type = "KomaId")]
        koma_id: KomaId,
        target: String,
    },
    UpdateTerminalTitle {
        #[serde(with = "koma_id_serde")]
        #[ts(type = "KomaId")]
        koma_id: KomaId,
        label: String,
    },
    MoveKoma {
        #[serde(with = "koma_id_serde")]
        #[ts(type = "KomaId")]
        koma_id: KomaId,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_sheet_id_serde"
        )]
        #[ts(optional, type = "SheetId")]
        target_sheet_id: Option<SheetId>,
        #[ts(type = "number")]
        target_index: usize,
    },
    ExitOverview {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_sheet_id_serde"
        )]
        #[ts(optional, type = "SheetId")]
        sheet_id: Option<SheetId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        index: Option<usize>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_koma_id_serde"
        )]
        #[ts(optional, type = "KomaId")]
        koma_id: Option<KomaId>,
    },
    PaletteOpen {
        target: String,
    },
    ReloadConfig,
    SetInputMode {
        mode: DesktopInputMode,
    },
    ToggleInputMode,
    StowFocusedToDrawer,
    MoveFocusedKoma {
        #[ts(type = "number")]
        delta: isize,
    },
    MoveFocusedKomaToSheet {
        #[ts(type = "number")]
        delta: isize,
    },
    DuplicateFocusedKoma,
    PlaceDrawerItem {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_koma_id_serde"
        )]
        #[ts(optional, type = "KomaId")]
        koma_id: Option<KomaId>,
    },
    DiscardDrawerItem {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_koma_id_serde"
        )]
        #[ts(optional, type = "KomaId")]
        koma_id: Option<KomaId>,
    },
    RestoreDrawerItem,
    PushNotification {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_koma_id_serde"
        )]
        #[ts(optional, type = "KomaId")]
        koma_id: Option<KomaId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        target: Option<String>,
    },
    MarkNotificationRead {
        notification_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        unread: Option<bool>,
    },
    FocusNotificationSource {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        notification_id: Option<String>,
    },
    ApplyProgramStatus {
        #[serde(with = "koma_id_serde")]
        #[ts(type = "KomaId")]
        koma_id: KomaId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        status_id: Option<String>,
        status_state: DesktopProgramStatusStateInput,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        status_kind: Option<DesktopProgramStatusKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        status_progress: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        status_app: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        status_title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        status_message: Option<String>,
    },
    ClearCompletedStatus {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_koma_id_serde"
        )]
        #[ts(optional, type = "KomaId")]
        koma_id: Option<KomaId>,
    },
    ClearActiveStatus {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_koma_id_serde"
        )]
        #[ts(optional, type = "KomaId")]
        koma_id: Option<KomaId>,
    },
    FocusStatusSource {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_koma_id_serde"
        )]
        #[ts(optional, type = "KomaId")]
        koma_id: Option<KomaId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        index: Option<usize>,
    },
    SwitchSheet {
        #[ts(type = "number")]
        index: usize,
    },
    SwitchSheetRelative {
        #[ts(type = "number")]
        delta: isize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        wrap: Option<bool>,
    },
    AddSheet,
    AddNamedSheet {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        focus: Option<bool>,
    },
    MoveCurrentSheet {
        #[ts(type = "number")]
        delta: isize,
    },
    RenameSheet {
        #[serde(with = "sheet_id_serde")]
        #[ts(type = "SheetId")]
        sheet_id: SheetId,
        name: String,
    },
    RequestCloseCurrentSheet,
    CloseCurrentSheet,
    CloseSheet {
        #[serde(with = "sheet_id_serde")]
        #[ts(type = "SheetId")]
        sheet_id: SheetId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        force: Option<bool>,
    },
    SaveSheetPreset {
        name: String,
    },
    ApplySheetPreset {
        name: String,
    },
    FocusKoma {
        #[serde(with = "koma_id_serde")]
        #[ts(type = "KomaId")]
        koma_id: KomaId,
    },
    FocusRelativeKoma {
        #[ts(type = "number")]
        delta: isize,
    },
    SetKomaWidth {
        #[serde(with = "koma_id_serde")]
        #[ts(type = "KomaId")]
        koma_id: KomaId,
        width: f64,
    },
    ResizeFocusedKoma {
        #[ts(type = "number")]
        step: isize,
        usable_width: f64,
    },
    ToggleMaximizeFocusedKoma,
    ApplyWidthPreset {
        #[ts(type = "number")]
        index: usize,
    },
    CycleWidthPreset,
    CreateKoma {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        kind: Option<DesktopKomaKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        label: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "opt_koma_id_serde"
        )]
        #[ts(optional, type = "KomaId")]
        koma_id: Option<KomaId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        focus: Option<bool>,
    },
    CloseKoma {
        #[serde(with = "koma_id_serde")]
        #[ts(type = "KomaId")]
        koma_id: KomaId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        prefer_left: Option<bool>,
    },
    RenameKoma {
        #[serde(with = "koma_id_serde")]
        #[ts(type = "KomaId")]
        koma_id: KomaId,
        name: String,
    },
    SetWebVimiumOverride {
        #[serde(with = "koma_id_serde")]
        #[ts(type = "KomaId")]
        koma_id: KomaId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        vimium_override: Option<bool>,
    },
    CloseFocusedKoma {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        prefer_left: Option<bool>,
    },
    ReopenClosedKoma,
    ToggleOverview,
}

pub fn export_desktop_ts_declarations() -> String {
    use crate::palette::DesktopPaletteCandidate;

    let cfg = ts_rs::Config::default();
    let decls = [
        DesktopCenterFocused::decl(&cfg),
        DesktopSearchEngine::decl(&cfg),
        DesktopThemeAppearance::decl(&cfg),
        DesktopInputMode::decl(&cfg),
        DesktopKomaKind::decl(&cfg),
        DesktopWidthKind::decl(&cfg),
        DesktopProgramStatusState::decl(&cfg),
        DesktopProgramStatusStateInput::decl(&cfg),
        DesktopProgramStatusKind::decl(&cfg),
        DesktopStartStatus::decl(&cfg),
        DesktopAction::decl(&cfg),
        DesktopStartOptions::decl(&cfg),
        DesktopWorkspaceShortcut::decl(&cfg),
        DesktopConfigSnapshot::decl(&cfg),
        DesktopKomaSnapshot::decl(&cfg),
        DesktopSheetSnapshot::decl(&cfg),
        DesktopSheetPresetSnapshot::decl(&cfg),
        DesktopDrawerItemSnapshot::decl(&cfg),
        DesktopNotificationSnapshot::decl(&cfg),
        DesktopStatusSnapshot::decl(&cfg),
        DesktopWorkspaceSnapshot::decl(&cfg),
        DesktopConfirmCloseSheet::decl(&cfg),
        DesktopTerminalLaunch::decl(&cfg),
        DesktopCommandResult::decl(&cfg),
        DesktopStartResult::decl(&cfg),
        DesktopTerminalIpcRequest::decl(&cfg),
        DesktopWebIpcRequest::decl(&cfg),
        DesktopEventBatch::decl(&cfg),
        DesktopIpcReply::decl(&cfg),
        DesktopPaletteCandidate::decl(&cfg),
        DesktopCommand::decl(&cfg),
    ];
    decls
        .into_iter()
        .map(|d| format!("export {d}"))
        .collect::<Vec<_>>()
        .join("\n\n")
}
