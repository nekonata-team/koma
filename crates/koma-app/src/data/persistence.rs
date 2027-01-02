//! Profile state saved as JSON under `~/.local/state/koma/` (UI-independent).

use std::path::Path;

use serde::{Deserialize, Serialize};

use koma_core::model::{
    FixedWidth, Koma, KomaContent, KomaId, KomaSizing, KomaWidth, PersonalSheetPreset, ProfileId,
    ProfileState, RecentEntry, SheetId, SheetState, VimiumOverride, WidthRatio, WorkspaceState,
    DEFAULT_KOMA_WIDTH,
};
pub use koma_ipc::workspaces::state_dir;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum SavedKomaContent {
    Terminal {
        /// Absent until a path is given or reported by the shell (OSC 7).
        cwd: Option<String>,
        command: Option<String>,
    },
    Web {
        url: String,
        koma_api_enabled: bool,
        vimium_override: Option<bool>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedKoma {
    id: String,
    label: String,
    content: SavedKomaContent,
    width: f64,
    ratio: Option<f64>,
}

impl SavedKoma {
    fn from_koma(b: &Koma) -> Self {
        let content = match &b.content {
            KomaContent::Terminal { cwd, command } => SavedKomaContent::Terminal {
                cwd: cwd.clone(),
                command: command.clone(),
            },
            KomaContent::Web {
                url,
                koma_api_enabled,
                vimium_override,
            } => SavedKomaContent::Web {
                url: url.clone(),
                koma_api_enabled: *koma_api_enabled,
                vimium_override: match vimium_override {
                    VimiumOverride::Inherit => None,
                    VimiumOverride::Enabled => Some(true),
                    VimiumOverride::Disabled => Some(false),
                },
            },
        };
        // Reopening a workspace keeps the displayed width. The maximize toggle is transient.
        let (width, ratio) = match b.sizing.display_width() {
            KomaWidth::Fixed(width) => (width.pixels(), None),
            KomaWidth::Proportional(ratio) => (DEFAULT_KOMA_WIDTH, Some(ratio.value())),
        };
        Self {
            id: b.id.to_string(),
            label: b.label.clone(),
            content,
            width,
            ratio,
        }
    }

    fn into_koma(self) -> Result<Koma, String> {
        let width = FixedWidth::new(self.width)
            .map_err(|_| format!("Invalid Koma width: {}", self.width))?;
        let width = match self.ratio {
            Some(r) => KomaWidth::Proportional(
                WidthRatio::new(r).ok_or_else(|| format!("Invalid Koma ratio: {r}"))?,
            ),
            None => KomaWidth::Fixed(width),
        };
        let content = match self.content {
            SavedKomaContent::Terminal { cwd, command } => KomaContent::Terminal { cwd, command },
            SavedKomaContent::Web {
                url,
                koma_api_enabled,
                vimium_override,
            } => KomaContent::Web {
                url,
                koma_api_enabled,
                vimium_override: match vimium_override {
                    None => VimiumOverride::Inherit,
                    Some(true) => VimiumOverride::Enabled,
                    Some(false) => VimiumOverride::Disabled,
                },
            },
        };
        let mut koma = Koma::new(self.id.into(), self.label, content);
        koma.sizing = KomaSizing::Normal(width);
        Ok(koma)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedSheet {
    id: String,
    label: String,
    focused_koma_id: Option<String>,
    komas: Vec<SavedKoma>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedRecent {
    input: String,
    label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedPreset {
    name: String,
    komas: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedState {
    version: usize,
    profile_id: String,
    active_sheet: usize,
    next_koma_seq: usize,
    next_sheet_seq: usize,
    sheets: Vec<SavedSheet>,
    drawer: Option<Vec<SavedKoma>>,
    recents: Option<Vec<SavedRecent>>,
    personal_presets: Option<Vec<SavedPreset>>,
}

const VERSION: usize = 2;

pub fn to_json(state: &ProfileState) -> Result<String, String> {
    let profile_id = state
        .profile_id
        .as_ref()
        .ok_or("Cannot save a Private Workspace")?;
    let drawer = state.workspace.drawer().items();
    serde_json::to_string_pretty(&SavedState {
        version: VERSION,
        profile_id: profile_id.to_string(),
        active_sheet: state.workspace.active_sheet_index(),
        next_koma_seq: state.workspace.next_koma_seq(),
        next_sheet_seq: state.workspace.next_sheet_seq(),
        sheets: state
            .workspace
            .sheets()
            .iter()
            .map(|d| SavedSheet {
                id: d.id.to_string(),
                label: d.label.clone(),
                focused_koma_id: d.focused_koma_id().map(ToString::to_string),
                komas: d.komas().iter().map(SavedKoma::from_koma).collect(),
            })
            .collect(),
        drawer: (!drawer.is_empty()).then(|| drawer.iter().map(SavedKoma::from_koma).collect()),
        recents: (!state.recents.is_empty()).then(|| {
            state
                .recents
                .iter()
                .map(|r| SavedRecent {
                    input: r.input.clone(),
                    label: r.label.clone(),
                })
                .collect()
        }),
        personal_presets: (!state.personal_presets.is_empty()).then(|| {
            state
                .personal_presets
                .iter()
                .map(|p| SavedPreset {
                    name: p.name.clone(),
                    komas: p.komas.clone(),
                })
                .collect()
        }),
    })
    .map_err(|e| format!("serialize state: {e}"))
}

enum ParseStateError {
    UnsupportedVersion(usize),
    Corrupt(String),
}

impl ParseStateError {
    fn into_message(self) -> String {
        match self {
            Self::UnsupportedVersion(version) => format!("Unsupported state version {version}"),
            Self::Corrupt(msg) => msg,
        }
    }
}

fn parse_state(text: &str) -> Result<ProfileState, ParseStateError> {
    // A newer schema may not have any of the other fields in SavedState.
    #[derive(Deserialize)]
    struct Header {
        version: usize,
    }
    let invalid = |e| ParseStateError::Corrupt(format!("Invalid state JSON: {e}"));
    let Header { version } = serde_json::from_str(text).map_err(invalid)?;
    if version != VERSION {
        return Err(ParseStateError::UnsupportedVersion(version));
    }
    let saved: SavedState = serde_json::from_str(text).map_err(invalid)?;
    let profile_id = ProfileId::parse(&saved.profile_id).map_err(ParseStateError::Corrupt)?;
    let mut sheets = Vec::new();
    for d in saved.sheets {
        let mut komas = Vec::new();
        for b in d.komas {
            komas.push(b.into_koma().map_err(ParseStateError::Corrupt)?);
        }
        sheets.push(SheetState::from_layout(
            SheetId::from(d.id),
            d.label,
            komas,
            d.focused_koma_id.map(KomaId::from),
        ));
    }
    let mut drawer = Vec::new();
    for b in saved.drawer.unwrap_or_default() {
        drawer.push(b.into_koma().map_err(ParseStateError::Corrupt)?);
    }
    let recents = saved
        .recents
        .unwrap_or_default()
        .into_iter()
        .map(|r| RecentEntry {
            input: r.input,
            label: r.label,
        })
        .collect();
    let personal_presets = saved
        .personal_presets
        .unwrap_or_default()
        .into_iter()
        .map(|p| PersonalSheetPreset {
            name: p.name,
            komas: p.komas,
        })
        .collect();
    let workspace = WorkspaceState::restore_layout(
        sheets,
        saved.active_sheet,
        drawer,
        saved.next_koma_seq,
        saved.next_sheet_seq,
    )
    .map_err(ParseStateError::Corrupt)?;
    Ok(ProfileState {
        profile_id: Some(profile_id),
        workspace,
        recents,
        personal_presets,
    })
}

pub fn from_json(text: &str) -> Result<ProfileState, String> {
    parse_state(text).map_err(ParseStateError::into_message)
}

#[derive(Debug)]
pub enum LoadError {
    Quarantined(String),
    SaveBlocked(String),
}

/// Only a missing file or a successful quarantine permits starting fresh on disk.
pub fn load(dir: &Path) -> Result<Option<ProfileState>, LoadError> {
    use LoadError::{Quarantined, SaveBlocked};
    let path = dir.join("state.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(SaveBlocked(format!("{}: {e}", path.display()))),
    };
    match parse_state(&text) {
        Ok(state) => Ok(Some(state)),
        Err(err @ ParseStateError::UnsupportedVersion(_)) => Err(SaveBlocked(format!(
            "{}: {}",
            path.display(),
            err.into_message()
        ))),
        Err(ParseStateError::Corrupt(err)) => {
            let failed = |e| SaveBlocked(format!("{err}; could not move {}: {e}", path.display()));
            let mut backup = tempfile::Builder::new()
                .prefix("state.json.corrupt-")
                .tempfile_in(dir)
                .map_err(failed)?
                .into_temp_path();
            std::fs::rename(&path, &backup).map_err(failed)?;
            backup.disable_cleanup(true);
            Err(Quarantined(format!("{err}; moved to {}", backup.display())))
        }
    }
}

/// Writes `state.json` atomically (temp file + rename).
pub fn save(dir: &Path, state: &ProfileState) -> Result<(), String> {
    let json = to_json(state)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = dir.join("state.json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, dir.join("state.json")).map_err(|e| format!("save state: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("koma-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn test_profile() -> ProfileState {
        ProfileState {
            profile_id: Some(ProfileId::default()),
            ..Default::default()
        }
    }

    fn saved_state(state: &ProfileState) -> SavedState {
        serde_json::from_str(&to_json(state).unwrap()).unwrap()
    }

    #[test]
    fn rejects_invalid_profile_id_on_restore() {
        let mut saved = saved_state(&test_profile());
        saved.profile_id = "private".into();
        assert!(from_json(&serde_json::to_string(&saved).unwrap()).is_err());
    }

    #[test]
    fn restored_sequences_wrap_without_reusing_live_ids() {
        let mut state = test_profile();
        state
            .workspace
            .insert_koma_after_focused("One".into(), KomaContent::terminal(None, None));
        let mut saved = saved_state(&state);
        saved.next_sheet_seq = usize::MAX;
        saved.next_koma_seq = usize::MAX;
        let mut workspace = from_json(&serde_json::to_string(&saved).unwrap())
            .unwrap()
            .workspace;
        workspace.add_sheet(true);
        workspace.add_sheet(true);
        let sheets = workspace.sheets();
        assert_eq!(sheets[1].id.as_str(), format!("sheet-{}", usize::MAX));
        assert_eq!(
            sheets[1].komas()[0].id.as_str(),
            format!("koma-{}", usize::MAX)
        );
        assert_ne!(sheets[0].id, sheets[2].id);
        assert_ne!(sheets[0].komas()[0].id, sheets[2].komas()[0].id);
    }

    #[test]
    fn private_workspace_cannot_be_saved() {
        let dir = temp_dir("private");
        let state = ProfileState::default();
        assert!(save(&dir, &state).is_err());
        assert!(!dir.exists());
    }

    #[test]
    fn save_and_load_round_trip_keeps_layout() {
        let dir = temp_dir("roundtrip");
        let empty = test_profile();
        assert_eq!(empty.workspace.sheets().len(), 1);
        assert!(empty.workspace.current_sheet().komas().is_empty());
        save(&dir, &empty).unwrap();
        let saved = std::fs::read_to_string(dir.join("state.json")).unwrap();
        assert!(saved.lines().count() > 1);
        assert_eq!(load(&dir).unwrap().unwrap(), empty);

        let mut state = test_profile();
        state.profile_id = Some(ProfileId::parse("work").unwrap());
        let web = state
            .workspace
            .insert_koma_after_focused("Local".into(), KomaContent::web("file:///tmp/index.html"));
        state.workspace.set_koma_api_enabled(&web.id, true);
        state
            .workspace
            .set_vimium_override(&web.id, VimiumOverride::Disabled);
        assert!(state
            .workspace
            .koma_by_id(&web.id)
            .unwrap()
            .koma_api_enabled());
        state
            .workspace
            .cycle_width_preset(&[WidthRatio::new(0.5).unwrap()]);
        state.workspace.add_sheet(true);
        state
            .workspace
            .keep_koma_in_drawer("Docs".into(), KomaContent::web("https://docs.rs"));
        state.record_recent("https://docs.rs", "Docs");
        state.save_current_sheet_as_preset("Coding").unwrap();
        save(&dir, &state).unwrap();
        let loaded = load(&dir).unwrap().unwrap();
        assert_eq!(loaded, state);

        assert!(state.workspace.focus_koma_by_id(&web.id));
        assert!(state.workspace.toggle_maximize_focused_koma());
        save(&dir, &state).unwrap();
        let loaded = load(&dir).unwrap().unwrap();
        assert_eq!(
            loaded.workspace.koma_by_id(&web.id).unwrap().sizing,
            KomaSizing::Normal(KomaWidth::Proportional(WidthRatio::FULL))
        );

        // Unique IDs that do not follow the current allocation format are still valid.
        let mut custom = WorkspaceState::default();
        let mut koma = custom
            .insert_koma_after_focused("Custom".into(), KomaContent::web("https://example.com"));
        koma.id = "custom-web".into();
        let custom = WorkspaceState::restore_layout(
            vec![SheetState::from_layout(
                "custom-sheet".into(),
                "Custom".into(),
                vec![koma],
                Some("custom-web".into()),
            )],
            0,
            vec![],
            1,
            2,
        )
        .unwrap();
        save(
            &dir,
            &ProfileState {
                workspace: custom,
                ..test_profile()
            },
        )
        .unwrap();
        let loaded = load(&dir).unwrap().unwrap();
        assert_eq!(
            loaded
                .workspace
                .sheet_containing_koma(&"custom-web".into())
                .unwrap()
                .id,
            "custom-sheet".into()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_state_is_none_and_corrupt_state_is_quarantined() {
        let dir = temp_dir("corrupt");
        assert_eq!(load(&dir).unwrap(), None);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("state.json"), "{ nope").unwrap();
        assert!(matches!(load(&dir), Err(LoadError::Quarantined(_))));
        assert!(!dir.join("state.json").exists());
        assert_eq!(load(&dir).unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_version_is_not_quarantined() {
        let dir = temp_dir("unsupported-version");
        std::fs::create_dir_all(&dir).unwrap();
        let mut saved = saved_state(&test_profile());
        saved.version = VERSION + 1;
        let json = serde_json::to_string_pretty(&saved).unwrap();
        let path = dir.join("state.json");
        std::fs::write(&path, &json).unwrap();

        let err = load(&dir).unwrap_err();
        assert!(matches!(err, LoadError::SaveBlocked(_)));
        assert!(path.exists());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), json);
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["state.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restored_selection_can_be_stowed_to_drawer() {
        let mut state = test_profile();
        let first = state
            .workspace
            .insert_koma_after_focused("First".into(), KomaContent::terminal(None, None));
        let second = state
            .workspace
            .insert_koma_after_focused("Second".into(), KomaContent::terminal(None, None));
        let mut saved = saved_state(&state);
        saved.sheets[0].focused_koma_id = Some("missing".into());

        let mut restored = from_json(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(
            restored.workspace.stow_focused_koma_to_drawer().unwrap().id,
            first.id
        );
        assert_eq!(
            restored.workspace.current_sheet().focused_koma_id(),
            Some(&second.id)
        );
    }

    #[test]
    fn rejects_duplicate_sheet_ids() {
        let mut state = test_profile();
        state.workspace.add_sheet(false);
        let mut saved = saved_state(&state);
        saved.sheets[1].id = saved.sheets[0].id.clone();
        assert_eq!(
            from_json(&serde_json::to_string(&saved).unwrap()).unwrap_err(),
            format!(
                "Duplicate Sheet ID {} at Sheet positions 1 and 2",
                saved.sheets[0].id
            )
        );
    }

    #[test]
    fn rejects_duplicate_koma_ids_across_sheets_and_drawer() {
        let mut state = test_profile();
        state
            .workspace
            .insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None));
        state.workspace.add_sheet(true);
        let mut saved = saved_state(&state);
        let koma = saved.sheets[0].komas[0].clone();
        let first_sheet = saved.sheets[0].id.clone();
        let second_sheet = saved.sheets[1].id.clone();

        saved.drawer = Some(vec![koma.clone()]);
        assert_eq!(
            from_json(&serde_json::to_string(&saved).unwrap()).unwrap_err(),
            format!(
                "Duplicate Koma ID {}: Sheet {first_sheet}, item 1 and Drawer, item 1",
                koma.id
            )
        );

        saved.drawer = None;
        saved.sheets[1].komas[0] = koma.clone();
        assert_eq!(
            from_json(&serde_json::to_string(&saved).unwrap()).unwrap_err(),
            format!("Duplicate Koma ID {}: Sheet {first_sheet}, item 1 and Sheet {second_sheet}, item 1", koma.id)
        );
    }

    #[test]
    fn rejects_invalid_active_sheet() {
        let mut saved = saved_state(&test_profile());
        saved.active_sheet = saved.sheets.len();
        assert_eq!(
            from_json(&serde_json::to_string(&saved).unwrap()).unwrap_err(),
            "State has no valid active Sheet"
        );
    }
}
