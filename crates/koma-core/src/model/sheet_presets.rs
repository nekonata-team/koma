use super::{Koma, KomaContent, KomaWidth, PersonalSheetPreset, ProfileState, WorkspaceState};

impl ProfileState {
    pub fn save_current_sheet_as_preset(
        &mut self,
        name: impl Into<String>,
    ) -> Result<PersonalSheetPreset, String> {
        let name = name.into().trim().to_string();
        if name.is_empty() {
            return Err("Preset name cannot be empty".into());
        }
        let sheet = self.workspace.current_sheet();
        if sheet.komas.is_empty() {
            return Err("Cannot save an empty sheet as a preset".into());
        }
        let komas: Vec<String> = sheet
            .komas
            .iter()
            .map(|b| match &b.content {
                KomaContent::Web { url, .. } => url.clone(),
                KomaContent::Terminal { cwd, command } => {
                    let cwd = cwd.as_deref().filter(|s| !s.trim().is_empty());
                    let cmd = command.as_deref().filter(|s| !s.trim().is_empty());
                    let quote_cwd = |c: &str| {
                        if c.chars().any(char::is_whitespace) {
                            format!("\"{c}\"")
                        } else {
                            c.to_string()
                        }
                    };
                    match (cwd, cmd) {
                        (Some(c), Some(m)) => format!(":terminal {} {m}", quote_cwd(c)),
                        (Some(c), None) => format!(":terminal {}", quote_cwd(c)),
                        (None, Some(m)) => format!(":terminal {m}"),
                        (None, None) => ":terminal".into(),
                    }
                }
            })
            .collect();
        if komas.is_empty() {
            return Err("Sheet has no restorable komas".into());
        }
        let preset = PersonalSheetPreset {
            name: name.clone(),
            komas,
        };
        if let Some(existing) = self
            .personal_presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&name))
        {
            *existing = preset.clone();
        } else {
            self.personal_presets.push(preset.clone());
        }
        Ok(preset)
    }
}

impl WorkspaceState {
    pub fn apply_sheet_preset(
        &mut self,
        name: &str,
        inputs: &[String],
        home_dir: Option<&str>,
        new_sheet: bool,
    ) -> Result<(usize, Vec<Koma>), String> {
        self.apply_sheet_preset_with_width(name, inputs, home_dir, new_sheet, KomaWidth::DEFAULT)
    }

    pub fn apply_sheet_preset_with_width(
        &mut self,
        name: &str,
        inputs: &[String],
        home_dir: Option<&str>,
        new_sheet: bool,
        default_width: KomaWidth,
    ) -> Result<(usize, Vec<Koma>), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Preset name cannot be empty".into());
        }
        if inputs.is_empty() {
            return Err("Sheet preset has no komas".into());
        }
        let mut parsed = Vec::with_capacity(inputs.len());
        for raw in inputs {
            parsed.push(crate::input::parse_open_koma_input(raw, home_dir)?);
        }
        let mut removed = Vec::new();
        let idx = if new_sheet {
            let idx = self.add_sheet(false);
            self.sheets[idx].label = name.to_string();
            idx
        } else {
            let sheet = self.current_sheet_mut();
            removed = std::mem::take(&mut sheet.komas);
            sheet.focused_koma_id = None;
            sheet.label = name.to_string();
            self.active_sheet
        };
        for item in parsed {
            let (label, content) = KomaContent::from_input(item);
            self.insert_koma_after_with_width(None, default_width, |_, _| (label, content));
        }
        Ok((idx, removed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_preset_saves_applies_and_stays_atomic_on_invalid_input() {
        let mut state = ProfileState::default();
        state
            .workspace
            .insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None));
        state
            .workspace
            .insert_koma_after_focused("Example".into(), KomaContent::web("https://example.com"));
        let preset = state.save_current_sheet_as_preset("Work").unwrap();
        assert_eq!(preset.name, "Work");
        assert_eq!(
            preset.komas,
            vec![":terminal".to_string(), "https://example.com".to_string()]
        );

        let before = state.clone();
        assert!(state
            .workspace
            .apply_sheet_preset("Bad", &[":terminal".into(), "".into()], None, true)
            .is_err());
        assert_eq!(state, before);

        let (idx, removed) = state
            .workspace
            .apply_sheet_preset("Work", &preset.komas, None, true)
            .unwrap();
        assert_eq!(idx, 1);
        assert!(removed.is_empty());
        assert_eq!(state.workspace.sheets[1].label, "Work");
        assert_eq!(state.workspace.sheets[1].komas.len(), 2);
        assert!(state.workspace.sheets[1].komas[0].is_terminal());
        assert_eq!(
            state.workspace.sheets[1].komas[1].url(),
            Some("https://example.com")
        );
    }

    #[test]
    fn sheet_preset_round_trips_terminal_cwd_with_whitespace() {
        let mut state = ProfileState::default();
        state.workspace.insert_koma_after_focused(
            "Spaces".into(),
            KomaContent::terminal(Some("/Users/test/My Projects".into()), None),
        );
        state.workspace.insert_koma_after_focused(
            "SpacesCmd".into(),
            KomaContent::terminal(
                Some("/Users/test/My Projects".into()),
                Some("cargo test".into()),
            ),
        );

        let preset = state.save_current_sheet_as_preset("Spaces").unwrap();
        assert_eq!(
            preset.komas,
            vec![
                ":terminal \"/Users/test/My Projects\"".to_string(),
                ":terminal \"/Users/test/My Projects\" cargo test".to_string(),
            ]
        );

        let (idx, _) = state
            .workspace
            .apply_sheet_preset("Spaces", &preset.komas, None, true)
            .unwrap();
        let komas = &state.workspace.sheets[idx].komas;
        assert_eq!(komas.len(), 2);
        assert_eq!(komas[0].cwd(), Some("/Users/test/My Projects"));
        assert_eq!(komas[0].command(), None);
        assert_eq!(komas[1].cwd(), Some("/Users/test/My Projects"));
        assert_eq!(komas[1].command(), Some("cargo test"));
    }
}
