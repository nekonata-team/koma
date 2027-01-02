//! Core Koma domain model (UI-independent).

mod drawer;
mod history;
mod ids;
mod layout;
mod notifications;
mod program_status;
mod sheet_presets;

pub use drawer::DrawerState;
pub use ids::{KomaId, NotificationId, ProfileId, SheetId};
pub use notifications::NotificationState;
pub use program_status::{
    ProgramStatusKind, ProgramStatusRecord, ProgramStatusState, ProgramStatusUpdate,
    ProgramStatuses,
};

pub const DEFAULT_KOMA_WIDTH: f64 = 640.0;
pub const MIN_KOMA_WIDTH: f64 = 320.0;
pub const MAX_KOMA_WIDTH: f64 = 4096.0;
pub const KOMA_WIDTH_STEP: f64 = 80.0;
pub const MIN_PROPORTIONAL_WIDTH: f64 = 200.0;
pub const DEFAULT_WIDTH_PRESETS: [WidthRatio; 4] = [
    WidthRatio(1.0 / 3.0),
    WidthRatio(0.5),
    WidthRatio(2.0 / 3.0),
    WidthRatio::FULL,
];
pub const MAX_NOTIFICATIONS: usize = 100;
pub const MAX_RECENTS: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentEntry {
    pub input: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonalSheetPreset {
    pub name: String,
    pub komas: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VimiumOverride {
    #[default]
    Inherit,
    Enabled,
    Disabled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KomaContent {
    Terminal {
        /// Absent until a path is given or reported by the shell (OSC 7).
        cwd: Option<String>,
        command: Option<String>,
    },
    Web {
        url: String,
        /// Whether `window.koma` API injection is enabled on local HTML pages.
        koma_api_enabled: bool,
        vimium_override: VimiumOverride,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalLaunch<'a> {
    Shell,
    Command,
    AttachSession { prefix: &'a str, name: &'a str },
}

impl<'a> TerminalLaunch<'a> {
    /// Interprets the stored command using the current session prefixes.
    pub fn classify(command: Option<&'a str>, session_prefixes: &'a [String]) -> Self {
        let Some(command) = command else {
            return Self::Shell;
        };
        for prefix in session_prefixes.iter().filter(|prefix| !prefix.is_empty()) {
            if let Some(name) = command
                .strip_prefix(prefix.as_str())
                .map(str::trim)
                .filter(|name| !name.is_empty())
            {
                return Self::AttachSession { prefix, name };
            }
        }
        Self::Command
    }
}

impl KomaContent {
    pub fn from_input(input: crate::input::KomaInput) -> (String, Self) {
        use crate::input::KomaInput;

        match input {
            KomaInput::Terminal { cwd, command } => {
                let label = match cwd.as_deref() {
                    Some(path) if !path.trim().is_empty() => {
                        let tail = path
                            .trim_end_matches('/')
                            .rsplit('/')
                            .next()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("/");
                        format!("Shell ({tail})")
                    }
                    Some(_) => "Shell".into(),
                    None => command
                        .as_deref()
                        .and_then(|cmd| cmd.split_whitespace().last())
                        .unwrap_or("Shell")
                        .to_owned(),
                };
                (label, Self::terminal(cwd, command))
            }
            KomaInput::Web { url, label } => (label, Self::web(url)),
        }
    }

    pub fn kind_str(&self) -> &'static str {
        match self {
            Self::Terminal { .. } => "terminal",
            Self::Web { .. } => "web",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Terminal { .. })
    }

    pub fn is_web(&self) -> bool {
        matches!(self, Self::Web { .. })
    }

    pub fn terminal(cwd: Option<String>, command: Option<String>) -> Self {
        Self::Terminal { cwd, command }
    }

    pub fn web(url: impl Into<String>) -> Self {
        Self::Web {
            url: url.into(),
            koma_api_enabled: false,
            vimium_override: VimiumOverride::Inherit,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    ContentInput,
    KomaMode,
    WidthMode,
    Overview,
}

impl InputMode {
    pub fn toggle_overview(&mut self) {
        *self = if *self == Self::Overview {
            Self::ContentInput
        } else {
            Self::Overview
        };
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Koma {
    pub id: KomaId,
    pub label: String,
    pub content: KomaContent,
    pub sizing: KomaSizing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedWidth(f64);

impl FixedWidth {
    pub fn new(width: f64) -> Result<Self, String> {
        if !width.is_finite() || width <= 0.0 {
            return Err("Koma width must be finite and positive".into());
        }
        Ok(Self::clamped(width))
    }

    fn clamped(width: f64) -> Self {
        Self(width.clamp(MIN_KOMA_WIDTH, MAX_KOMA_WIDTH))
    }

    pub fn pixels(self) -> f64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidthRatio(f64);

impl WidthRatio {
    pub const FULL: Self = Self(1.0);

    pub fn new(value: f64) -> Option<Self> {
        (value > 0.0 && value <= 1.0).then_some(Self(value))
    }

    pub fn value(self) -> f64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KomaWidth {
    Fixed(FixedWidth),
    Proportional(WidthRatio),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KomaSizing {
    Normal(KomaWidth),
    Maximized { previous: KomaWidth },
}

impl KomaSizing {
    pub fn display_width(self) -> KomaWidth {
        match self {
            Self::Normal(width) => width,
            Self::Maximized { .. } => KomaWidth::Proportional(WidthRatio::FULL),
        }
    }
}

impl KomaWidth {
    pub const DEFAULT: Self = Self::Fixed(FixedWidth(DEFAULT_KOMA_WIDTH));

    /// Niri-style proportion: `n` equal komas plus gaps exactly fill `usable`.
    pub fn effective_width(self, usable: f64, gap: f64) -> f64 {
        match self {
            Self::Fixed(width) => width.pixels(),
            Self::Proportional(ratio) => {
                let ratio = ratio.value();
                (ratio * usable - (1.0 - ratio) * gap).max(MIN_PROPORTIONAL_WIDTH)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationEntry {
    pub id: NotificationId,
    pub koma_id: KomaId,
    pub title: String,
    pub body: String,
    pub unread: bool,
    pub created_at_ms: u64,
}

impl Koma {
    pub fn new(id: KomaId, label: String, content: KomaContent) -> Self {
        Self {
            id,
            label,
            content,
            sizing: KomaSizing::Normal(KomaWidth::Fixed(FixedWidth(DEFAULT_KOMA_WIDTH))),
        }
    }

    pub fn kind_str(&self) -> &'static str {
        self.content.kind_str()
    }

    pub fn is_terminal(&self) -> bool {
        self.content.is_terminal()
    }

    pub fn is_web(&self) -> bool {
        self.content.is_web()
    }

    pub fn url(&self) -> Option<&str> {
        match &self.content {
            KomaContent::Web { url, .. } => Some(url.as_str()),
            KomaContent::Terminal { .. } => None,
        }
    }

    pub fn cwd(&self) -> Option<&str> {
        match &self.content {
            KomaContent::Terminal { cwd, .. } => cwd.as_deref(),
            KomaContent::Web { .. } => None,
        }
    }

    pub fn command(&self) -> Option<&str> {
        match &self.content {
            KomaContent::Terminal { command, .. } => command.as_deref(),
            KomaContent::Web { .. } => None,
        }
    }

    pub fn koma_api_enabled(&self) -> bool {
        matches!(
            self.content,
            KomaContent::Web {
                koma_api_enabled: true,
                ..
            }
        )
    }

    pub fn effective_width(&self, usable: f64, gap: f64) -> f64 {
        self.sizing.display_width().effective_width(usable, gap)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetState {
    pub id: SheetId,
    pub label: String,
    focused_koma_id: Option<KomaId>,
    komas: Vec<Koma>,
}

impl SheetState {
    /// Use the saved selection if it still belongs to this Sheet.
    pub fn from_layout(
        id: SheetId,
        label: String,
        komas: Vec<Koma>,
        focused_koma_id: Option<KomaId>,
    ) -> Self {
        let focused_koma_id = focused_koma_id
            .filter(|id| komas.iter().any(|koma| &koma.id == id))
            .or_else(|| komas.first().map(|koma| koma.id.clone()));
        Self {
            id,
            label,
            focused_koma_id,
            komas,
        }
    }

    pub fn komas(&self) -> &[Koma] {
        &self.komas
    }

    pub fn focused_koma_id(&self) -> Option<&KomaId> {
        self.focused_koma_id.as_ref()
    }

    pub fn focused_index(&self) -> Option<usize> {
        self.focused_koma_id
            .as_ref()
            .and_then(|id| self.komas.iter().position(|b| &b.id == id))
    }

    pub fn focused_koma(&self) -> Option<&Koma> {
        self.focused_index().and_then(|idx| self.komas.get(idx))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct ClosedKoma {
    koma: Koma,
    original_sheet_id: SheetId,
    original_index: usize,
}

/// State restored together for a Profile. A Private session has no Profile ID.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileState {
    pub profile_id: Option<ProfileId>,
    pub workspace: WorkspaceState,
    pub recents: Vec<RecentEntry>,
    pub personal_presets: Vec<PersonalSheetPreset>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceState {
    active_sheet: usize,
    sheets: Vec<SheetState>,
    next_koma_seq: usize,
    next_sheet_seq: usize,
    drawer: DrawerState,
    closed_komas: Vec<ClosedKoma>,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KomaPlacement {
    EndOf(SheetId),
    LeftOf(KomaId),
    RightOf(KomaId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KomaInsertFocus {
    /// Explicit placement stays in the background. Otherwise follow the caller's focus.
    #[default]
    Auto,
    Focus,
    /// Keep the active Sheet and its selection. An empty Sheet still selects its first Koma.
    Preserve,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InsertKomaOptions {
    pub placement: Option<KomaPlacement>,
    pub width: Option<KomaWidth>,
    pub focus: KomaInsertFocus,
}

impl WorkspaceState {
    /// Clean initial state with one empty Sheet.
    pub fn new() -> Self {
        Self {
            active_sheet: 0,
            next_koma_seq: 1,
            next_sheet_seq: 2,
            sheets: vec![SheetState::from_layout(
                "sheet-1".into(),
                "Sheet 1".into(),
                Vec::new(),
                None,
            )],
            drawer: DrawerState::default(),
            closed_komas: Vec::new(),
        }
    }

    pub fn next_koma_seq(&self) -> usize {
        self.next_koma_seq
    }

    pub fn next_sheet_seq(&self) -> usize {
        self.next_sheet_seq
    }

    pub fn sheets(&self) -> &[SheetState] {
        &self.sheets
    }

    pub fn sheet_containing_koma(&self, id: &KomaId) -> Option<&SheetState> {
        self.sheets
            .iter()
            .find(|sheet| sheet.komas.iter().any(|koma| &koma.id == id))
    }

    pub fn active_sheet_index(&self) -> usize {
        self.active_sheet
    }

    pub fn current_sheet(&self) -> &SheetState {
        &self.sheets[self.active_sheet]
    }

    fn current_sheet_mut(&mut self) -> &mut SheetState {
        &mut self.sheets[self.active_sheet]
    }

    pub fn focused_koma(&self) -> Option<&Koma> {
        self.current_sheet().focused_koma()
    }

    pub fn switch_sheet(&mut self, index: usize) -> bool {
        if index >= self.sheets.len() || index == self.active_sheet {
            return false;
        }
        self.active_sheet = index;
        true
    }

    pub fn switch_sheet_relative(&mut self, delta: isize, wrap: bool) -> bool {
        if self.sheets.len() <= 1 || delta == 0 {
            return false;
        }
        let len = self.sheets.len() as isize;
        let next = if wrap {
            (self.active_sheet as isize + delta).rem_euclid(len) as usize
        } else {
            (self.active_sheet as isize + delta).clamp(0, len - 1) as usize
        };
        if next == self.active_sheet {
            return false;
        }
        self.active_sheet = next;
        true
    }

    /// Moves the Sheet at `index` by `delta`, keeping the active Sheet identity intact.
    pub fn move_sheet(&mut self, index: usize, delta: isize) -> Option<usize> {
        if delta == 0 || index >= self.sheets.len() {
            return None;
        }
        let target = index as isize + delta;
        if target < 0 || target >= self.sheets.len() as isize {
            return None;
        }
        let target = target as usize;
        let sheet = self.sheets.remove(index);
        self.sheets.insert(target, sheet);
        if self.active_sheet == index {
            self.active_sheet = target;
        } else if index < self.active_sheet && self.active_sheet <= target {
            self.active_sheet -= 1;
        } else if target <= self.active_sheet && self.active_sheet < index {
            self.active_sheet += 1;
        }
        Some(target)
    }

    pub fn move_current_sheet(&mut self, delta: isize) -> bool {
        self.move_sheet(self.active_sheet, delta).is_some()
    }

    pub fn focus_koma_by_id(&mut self, koma_id: &KomaId) -> bool {
        let Some((sheet_idx, _)) = self
            .sheets
            .iter()
            .enumerate()
            .find(|(_, d)| d.komas.iter().any(|b| &b.id == koma_id))
        else {
            return false;
        };
        let changed = self.active_sheet != sheet_idx
            || self.sheets[sheet_idx].focused_koma_id.as_ref() != Some(koma_id);
        self.active_sheet = sheet_idx;
        self.sheets[sheet_idx].focused_koma_id = Some(koma_id.clone());
        changed
    }

    pub fn focus_relative_koma(&mut self, delta: isize) -> bool {
        let sheet = self.current_sheet_mut();
        let Some(cur_idx) = sheet.focused_index() else {
            return false;
        };
        let max_idx = sheet.komas.len().saturating_sub(1) as isize;
        let next_idx = (cur_idx as isize + delta).clamp(0, max_idx) as usize;
        if next_idx == cur_idx {
            return false;
        }
        sheet.focused_koma_id = Some(sheet.komas[next_idx].id.clone());
        true
    }

    pub fn move_focused_koma(&mut self, delta: isize) -> bool {
        let sheet = self.current_sheet_mut();
        let Some(cur_idx) = sheet.focused_index() else {
            return false;
        };
        let target = cur_idx as isize + delta;
        if target < 0 || target >= sheet.komas.len() as isize {
            return false;
        }
        sheet.komas.swap(cur_idx, target as usize);
        true
    }

    pub fn move_focused_koma_to_sheet(&mut self, delta: isize) -> bool {
        if delta == 0 || self.sheets.len() <= 1 {
            return false;
        }
        let target = self.active_sheet as isize + delta;
        if target < 0 || target >= self.sheets.len() as isize {
            return false;
        }
        let target_idx = target as usize;
        let Some(koma_id) = self.focused_koma().map(|b| b.id.clone()) else {
            return false;
        };
        let insert_idx = self.sheets[target_idx]
            .focused_index()
            .map(|i| i + 1)
            .unwrap_or(0);
        self.move_koma_to_position(&koma_id, target_idx, insert_idx)
    }

    pub fn move_koma_to_position(
        &mut self,
        koma_id: &KomaId,
        target_sheet_idx: usize,
        target_index: usize,
    ) -> bool {
        let Some(source) = self.koma_position(koma_id) else {
            return false;
        };
        self.place_koma(source, target_sheet_idx, target_index, true)
    }

    fn koma_position(&self, id: &KomaId) -> Option<(usize, usize)> {
        self.sheets.iter().enumerate().find_map(|(index, sheet)| {
            sheet
                .komas
                .iter()
                .position(|k| &k.id == id)
                .map(|pos| (index, pos))
        })
    }

    fn resolve_placement(&self, placement: &KomaPlacement) -> Result<(usize, usize), String> {
        match placement {
            KomaPlacement::EndOf(id) => self
                .sheets
                .iter()
                .enumerate()
                .find(|(_, sheet)| &sheet.id == id)
                .map(|(index, sheet)| (index, sheet.komas.len()))
                .ok_or_else(|| format!("Sheet not found: {id}")),
            KomaPlacement::LeftOf(id) | KomaPlacement::RightOf(id) => {
                let offset = usize::from(matches!(placement, KomaPlacement::RightOf(_)));
                self.koma_position(id)
                    .map(|(index, pos)| (index, pos + offset))
                    .ok_or_else(|| format!("Koma not found: {id}"))
            }
        }
    }

    pub fn move_koma_without_focusing(
        &mut self,
        koma_id: &KomaId,
        placement: &KomaPlacement,
    ) -> Result<bool, String> {
        let source = self
            .koma_position(koma_id)
            .ok_or_else(|| format!("Koma not found: {koma_id}"))?;
        let (sheet, index) = self.resolve_placement(placement)?;
        Ok(self.place_koma(source, sheet, index, false))
    }

    fn place_koma(
        &mut self,
        (src_sheet_idx, src_idx): (usize, usize),
        target_sheet_idx: usize,
        target_index: usize,
        focus_moved: bool,
    ) -> bool {
        if target_sheet_idx >= self.sheets.len() {
            return false;
        }

        let mut adjusted = target_index.min(self.sheets[target_sheet_idx].komas.len());
        if src_sheet_idx == target_sheet_idx {
            if src_idx < adjusted {
                adjusted = adjusted.saturating_sub(1);
            }
            if src_idx == adjusted && !focus_moved {
                return false;
            }
            if src_idx == adjusted && self.active_sheet == target_sheet_idx {
                let sheet = &mut self.sheets[src_sheet_idx];
                let id = &sheet.komas[src_idx].id;
                let changed = sheet.focused_koma_id.as_ref() != Some(id);
                sheet.focused_koma_id = Some(id.clone());
                return changed;
            }
        }

        let src_sheet = &mut self.sheets[src_sheet_idx];
        let koma = src_sheet.komas.remove(src_idx);
        if src_sheet_idx != target_sheet_idx
            && (focus_moved || src_sheet.focused_koma_id.as_ref() == Some(&koma.id))
        {
            src_sheet.focused_koma_id = if src_sheet.komas.is_empty() {
                None
            } else {
                let next_idx = src_idx.min(src_sheet.komas.len() - 1);
                Some(src_sheet.komas[next_idx].id.clone())
            };
        }

        let target_sheet = &mut self.sheets[target_sheet_idx];
        let target_was_empty = src_sheet_idx != target_sheet_idx && target_sheet.komas.is_empty();
        let clamped = adjusted.min(target_sheet.komas.len());
        if focus_moved || target_was_empty {
            target_sheet.focused_koma_id = Some(koma.id.clone());
        }
        target_sheet.komas.insert(clamped, koma);
        if focus_moved {
            self.active_sheet = target_sheet_idx;
        }
        true
    }

    pub fn set_koma_width(&mut self, koma_id: &KomaId, width: f64) -> Result<f64, String> {
        let width = FixedWidth::new(width)?;
        let koma = self
            .koma_by_id_mut(koma_id)
            .ok_or_else(|| format!("Koma not found: {koma_id}"))?;
        koma.sizing = KomaSizing::Normal(KomaWidth::Fixed(width));
        Ok(width.pixels())
    }

    pub fn set_sheet_komas_width(
        &mut self,
        sheet_id: &SheetId,
        width: f64,
    ) -> Result<(f64, usize), String> {
        let width = FixedWidth::new(width)?;
        let sheet = self
            .sheets
            .iter_mut()
            .find(|sheet| &sheet.id == sheet_id)
            .ok_or_else(|| format!("Sheet not found: {sheet_id}"))?;
        for koma in &mut sheet.komas {
            koma.sizing = KomaSizing::Normal(KomaWidth::Fixed(width));
        }
        Ok((width.pixels(), sheet.komas.len()))
    }

    /// Steps the pixel width (converting a proportional width first).
    pub fn resize_focused_koma(&mut self, delta: f64, usable: f64, gap: f64) -> bool {
        let sheet = self.current_sheet_mut();
        let Some(cur_idx) = sheet.focused_index() else {
            return false;
        };
        let koma = &mut sheet.komas[cur_idx];
        let current = koma.effective_width(usable, gap);
        let requested = current + delta;
        if !requested.is_finite() {
            return false;
        }
        let next = FixedWidth::clamped(requested);
        if (next.pixels() - current).abs() < 0.5 {
            return false;
        }
        koma.sizing = KomaSizing::Normal(KomaWidth::Fixed(next));
        true
    }

    /// Cycles the focused Koma through `presets`; an unlisted width starts at the first.
    pub fn cycle_width_preset(&mut self, presets: &[WidthRatio]) -> bool {
        let Some(&first) = presets.first() else {
            return false;
        };
        let Some(idx) = self.current_sheet().focused_index() else {
            return false;
        };
        let koma = &mut self.current_sheet_mut().komas[idx];
        let current = match koma.sizing.display_width() {
            KomaWidth::Fixed(_) => None,
            KomaWidth::Proportional(ratio) => presets
                .iter()
                .position(|p| (p.value() - ratio.value()).abs() < 1e-3),
        };
        let next = current.map_or(first, |i| presets[(i + 1) % presets.len()]);
        koma.sizing = KomaSizing::Normal(KomaWidth::Proportional(next));
        true
    }

    pub fn apply_width_preset(&mut self, presets: &[WidthRatio], preset_idx: usize) -> bool {
        let Some(&ratio) = presets.get(preset_idx) else {
            return false;
        };
        let Some(idx) = self.current_sheet().focused_index() else {
            return false;
        };
        let koma = &mut self.current_sheet_mut().komas[idx];
        koma.sizing = KomaSizing::Normal(KomaWidth::Proportional(ratio));
        true
    }

    pub fn rename_koma(&mut self, koma_id: &KomaId, name: &str) -> Result<String, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Koma name cannot be empty".into());
        }
        for sheet in &mut self.sheets {
            if let Some(koma) = sheet.komas.iter_mut().find(|b| &b.id == koma_id) {
                koma.label = trimmed.to_string();
                return Ok(koma.label.clone());
            }
        }
        Err(format!("Koma not found: {koma_id}"))
    }

    pub fn rename_sheet(&mut self, sheet_id: &SheetId, name: &str) -> Result<String, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Sheet name cannot be empty".into());
        }
        let Some(sheet) = self.sheets.iter_mut().find(|d| &d.id == sheet_id) else {
            return Err(format!("Sheet not found: {sheet_id}"));
        };
        sheet.label = trimmed.to_string();
        Ok(sheet.label.clone())
    }

    /// Toggles the focused Koma between full width and its previous sizing.
    pub fn toggle_maximize_focused_koma(&mut self) -> bool {
        let Some(idx) = self.current_sheet().focused_index() else {
            return false;
        };
        let koma = &mut self.current_sheet_mut().komas[idx];
        koma.sizing = match koma.sizing {
            KomaSizing::Normal(previous) => KomaSizing::Maximized { previous },
            KomaSizing::Maximized { previous } => KomaSizing::Normal(previous),
        };
        true
    }

    pub fn insert_koma_after_focused(&mut self, label: String, spec: KomaContent) -> Koma {
        self.insert_koma_after(label, spec, None).0
    }

    fn resolve_default_insert_target(&self, caller: Option<&KomaId>) -> (usize, usize, bool) {
        if let Some((sheet, index)) = caller.and_then(|id| self.koma_position(id)) {
            let focused =
                sheet == self.active_sheet && self.sheets[sheet].focused_koma_id() == caller;
            (sheet, index + 1, focused)
        } else {
            let index = self.current_sheet().focused_index().map_or(0, |i| i + 1);
            (self.active_sheet, index, true)
        }
    }

    fn insert_koma_resolved(
        &mut self,
        build: impl FnOnce(&SheetId, &KomaId) -> (String, KomaContent),
        sheet_idx: usize,
        insert_idx: usize,
        should_focus: bool,
        width: KomaWidth,
    ) -> (Koma, bool) {
        let id = self.allocate_koma_id();
        let sheet = &mut self.sheets[sheet_idx];
        let was_empty = sheet.komas.is_empty();
        let (label, spec) = build(&sheet.id, &id);
        let mut koma = Koma::new(id.clone(), label, spec);
        koma.sizing = KomaSizing::Normal(width);
        sheet.komas.insert(insert_idx, koma.clone());
        if should_focus || was_empty {
            sheet.focused_koma_id = Some(id);
        }
        if should_focus {
            self.active_sheet = sheet_idx;
        }
        (koma, should_focus)
    }

    /// Inserts a Koma after `caller` on `caller`'s Sheet when present, or after the
    /// active Sheet's focused Koma. Returns `(koma, focused_in_active_sheet)`.
    pub fn insert_koma_after(
        &mut self,
        label: String,
        spec: KomaContent,
        caller: Option<&KomaId>,
    ) -> (Koma, bool) {
        self.insert_koma_after_with(caller, |_, _| (label, spec))
    }

    pub fn insert_koma_after_with(
        &mut self,
        caller: Option<&KomaId>,
        build: impl FnOnce(&SheetId, &KomaId) -> (String, KomaContent),
    ) -> (Koma, bool) {
        self.insert_koma_after_with_width(caller, KomaWidth::DEFAULT, build)
    }

    pub fn insert_koma_after_with_width(
        &mut self,
        caller: Option<&KomaId>,
        width: KomaWidth,
        build: impl FnOnce(&SheetId, &KomaId) -> (String, KomaContent),
    ) -> (Koma, bool) {
        let (sheet_idx, insert_idx, should_focus) = self.resolve_default_insert_target(caller);
        self.insert_koma_resolved(build, sheet_idx, insert_idx, should_focus, width)
    }

    pub fn insert_koma_with_options(
        &mut self,
        label: String,
        spec: KomaContent,
        caller: Option<&KomaId>,
        opts: InsertKomaOptions,
    ) -> Result<(Koma, bool), String> {
        let (sheet_idx, insert_idx, default_focus) = if let Some(placement) = opts.placement {
            let (sheet, index) = self.resolve_placement(&placement)?;
            (sheet, index, false)
        } else {
            self.resolve_default_insert_target(caller)
        };
        let should_focus = match opts.focus {
            KomaInsertFocus::Auto => default_focus,
            KomaInsertFocus::Focus => true,
            KomaInsertFocus::Preserve => false,
        };
        let width = opts.width.unwrap_or(KomaWidth::DEFAULT);
        Ok(self.insert_koma_resolved(
            |_, _| (label, spec),
            sheet_idx,
            insert_idx,
            should_focus,
            width,
        ))
    }

    pub fn duplicate_focused_koma(
        &mut self,
        session_prefixes: &[String],
        extra_session_names: &[String],
        live_url: Option<String>,
    ) -> Result<Koma, String> {
        let koma_id = self
            .focused_koma()
            .map(|koma| koma.id.clone())
            .ok_or_else(|| "No focused koma to duplicate".to_string())?;
        self.duplicate_koma(&koma_id, session_prefixes, extra_session_names, live_url)
            .ok_or_else(|| "No focused koma to duplicate".to_string())
    }

    /// Duplicates a specific Koma by ID if it is still placed on a Sheet.
    /// Inserts right after the source Koma and focuses the duplicate only if
    /// the source Koma is still the active Sheet's focused Koma.
    pub fn duplicate_koma(
        &mut self,
        koma_id: &KomaId,
        session_prefixes: &[String],
        extra_session_names: &[String],
        live_url: Option<String>,
    ) -> Option<Koma> {
        let (sheet_idx, idx) = self.koma_position(koma_id)?;
        let koma = self.sheets[sheet_idx].komas[idx].clone();
        let width = koma.sizing.display_width();
        match koma.content {
            KomaContent::Web { url, .. } => {
                let url = live_url.unwrap_or(url);
                let label = crate::input::derive_url_label(&url);
                Some(
                    self.insert_koma_after_with_width(Some(koma_id), width, |_, _| {
                        (label, KomaContent::web(url))
                    })
                    .0,
                )
            }
            KomaContent::Terminal { cwd, command } => {
                let command = match TerminalLaunch::classify(command.as_deref(), session_prefixes) {
                    TerminalLaunch::AttachSession { prefix, name } => {
                        self.next_session_command(prefix, name, extra_session_names)
                    }
                    TerminalLaunch::Shell | TerminalLaunch::Command => None,
                };
                let label = if let Some(cmd) = &command {
                    cmd.split_whitespace()
                        .last()
                        .map(str::to_string)
                        .unwrap_or(koma.label)
                } else {
                    koma.label
                };
                Some(
                    self.insert_koma_after_with_width(Some(koma_id), width, |_, _| {
                        (label, KomaContent::terminal(cwd, command))
                    })
                    .0,
                )
            }
        }
    }

    fn next_session_command(
        &self,
        prefix: &str,
        name: &str,
        extra_session_names: &[String],
    ) -> Option<String> {
        let base = name
            .rsplit_once('-')
            .and_then(|(head, tail)| {
                (!head.is_empty() && tail.chars().all(|c| c.is_ascii_digit())).then_some(head)
            })
            .unwrap_or(name);
        for n in 2usize..1000 {
            let candidate_name = format!("{base}-{n}");
            let candidate = format!("{prefix}{candidate_name}");
            let used_externally = extra_session_names.iter().any(|s| s == &candidate_name);
            let used = used_externally
                || self
                    .sheets
                    .iter()
                    .flat_map(|d| d.komas.iter())
                    .chain(self.drawer.items())
                    .any(|b| b.command() == Some(candidate.as_str()));
            if !used {
                return Some(candidate);
            }
        }
        None
    }

    fn remove_focused_koma(&mut self) -> Option<Koma> {
        let id = self.current_sheet().focused_koma_id.clone()?;
        self.remove_koma_by_id(&id)
    }

    fn remove_koma_by_id(&mut self, koma_id: &KomaId) -> Option<Koma> {
        self.take_koma(koma_id, false).map(|(_, _, koma)| koma)
    }

    fn take_koma(&mut self, koma_id: &KomaId, prefer_left: bool) -> Option<(SheetId, usize, Koma)> {
        for sheet in &mut self.sheets {
            if let Some(idx) = sheet.komas.iter().position(|b| &b.id == koma_id) {
                let removed = sheet.komas.remove(idx);
                if sheet.focused_koma_id.as_ref() == Some(koma_id) {
                    sheet.focused_koma_id = if sheet.komas.is_empty() {
                        None
                    } else {
                        let next_idx = if prefer_left {
                            idx.saturating_sub(1)
                        } else {
                            idx.min(sheet.komas.len() - 1)
                        };
                        Some(sheet.komas[next_idx].id.clone())
                    };
                }
                return Some((sheet.id.clone(), idx, removed));
            }
        }
        None
    }

    pub fn add_sheet(&mut self, with_default_terminal: bool) -> usize {
        let index = self.insert_sheet_after_active(None, with_default_terminal);
        self.active_sheet = index;
        index
    }

    pub fn add_named_sheet(&mut self, label: &str, focus: bool) -> Result<&SheetState, String> {
        let label = label.trim();
        if label.is_empty() {
            return Err("Sheet label must not be empty".into());
        }
        let index = self.insert_sheet_after_active(Some(label), false);
        if focus {
            self.active_sheet = index;
        }
        Ok(&self.sheets[index])
    }

    fn insert_sheet_after_active(
        &mut self,
        custom_label: Option<&str>,
        with_default_terminal: bool,
    ) -> usize {
        let (sheet_id, label) = self.allocate_sheet_identity();
        let mut komas = Vec::new();
        if with_default_terminal {
            let koma_id = self.allocate_koma_id();
            komas.push(Koma::new(
                koma_id,
                "Shell".into(),
                KomaContent::terminal(None, None),
            ));
        }
        let index = (self.active_sheet + 1).min(self.sheets.len());
        self.sheets.insert(
            index,
            SheetState::from_layout(
                sheet_id,
                custom_label.map_or(label, str::to_owned),
                komas,
                None,
            ),
        );
        index
    }

    pub fn remove_sheet_by_id(
        &mut self,
        sheet_id: &SheetId,
        force: bool,
    ) -> Result<(SheetState, bool), String> {
        if self.sheets.len() <= 1 {
            return Err("Cannot close the last sheet".into());
        }
        let idx = self
            .sheets
            .iter()
            .position(|s| &s.id == sheet_id)
            .ok_or_else(|| format!("Sheet not found: {sheet_id}"))?;
        if !force && !self.sheets[idx].komas.is_empty() {
            let count = self.sheets[idx].komas.len();
            return Err(format!(
                "Sheet {sheet_id} has {count} open Koma(s); force close is required"
            ));
        }
        let removed = self.sheets.remove(idx);
        let was_active = idx == self.active_sheet;
        if idx < self.active_sheet {
            self.active_sheet -= 1;
        } else if was_active {
            self.active_sheet = idx.saturating_sub(1).min(self.sheets.len() - 1);
        }
        Ok((removed, was_active))
    }

    pub fn update_koma_url(
        &mut self,
        koma_id: &KomaId,
        url: String,
        label: Option<String>,
    ) -> bool {
        let Some(koma) = self.koma_by_id_mut(koma_id) else {
            return false;
        };
        let KomaContent::Web {
            url: current_url,
            koma_api_enabled,
            ..
        } = &mut koma.content
        else {
            return false;
        };
        let mut changed = *current_url != url;
        if changed {
            // The API grant belongs to the URL, even before a Web view exists.
            *koma_api_enabled = false;
            *current_url = url;
        }
        if let Some(new_label) = label.filter(|l| !l.trim().is_empty()) {
            if koma.label != new_label {
                koma.label = new_label;
                changed = true;
            }
        }
        changed
    }

    pub fn update_terminal_metadata(
        &mut self,
        id: &KomaId,
        label: Option<String>,
        cwd: Option<String>,
    ) -> bool {
        let Some(koma) = self
            .sheets
            .iter_mut()
            .flat_map(|sheet| &mut sheet.komas)
            .chain(self.drawer.items_mut())
            .find(|koma| &koma.id == id)
        else {
            return false;
        };
        let KomaContent::Terminal {
            cwd: terminal_cwd, ..
        } = &mut koma.content
        else {
            return false;
        };
        let mut changed = false;
        if let Some(label) = label {
            let trimmed = label.trim();
            let next = if trimmed.is_empty() {
                "Terminal"
            } else {
                trimmed
            };
            if next != koma.label {
                koma.label = next.to_string();
                changed = true;
            }
        }
        if let Some(cwd) = cwd.filter(|cwd| terminal_cwd.as_ref() != Some(cwd)) {
            *terminal_cwd = Some(cwd);
            changed = true;
        }
        changed
    }

    pub fn koma_by_id(&self, id: &KomaId) -> Option<&Koma> {
        self.sheets
            .iter()
            .flat_map(|d| d.komas.iter())
            .find(|b| &b.id == id)
    }

    pub fn set_koma_api_enabled(&mut self, id: &KomaId, enabled: bool) {
        if let Some(koma) = self.koma_by_id_mut(id) {
            if let KomaContent::Web {
                koma_api_enabled, ..
            } = &mut koma.content
            {
                *koma_api_enabled = enabled;
            }
        }
    }

    pub fn set_vimium_override(&mut self, id: &KomaId, value: VimiumOverride) -> bool {
        let Some(Koma {
            content: KomaContent::Web {
                vimium_override, ..
            },
            ..
        }) = self.koma_by_id_mut(id)
        else {
            return false;
        };
        if *vimium_override == value {
            return false;
        }
        *vimium_override = value;
        true
    }

    fn koma_by_id_mut(&mut self, id: &KomaId) -> Option<&mut Koma> {
        self.sheets
            .iter_mut()
            .flat_map(|d| d.komas.iter_mut())
            .find(|b| &b.id == id)
    }

    /// Resolves a target Web Koma using explicit ID, ambient `KOMA_KOMA_ID`, or active Sheet.
    pub fn resolve_web(
        &self,
        explicit_koma_id: Option<&KomaId>,
        caller_koma_id: Option<&KomaId>,
    ) -> Result<&Koma, String> {
        self.resolve_koma_matching(explicit_koma_id, caller_koma_id, "web", Koma::is_web)
    }

    /// Resolves a target Terminal Koma using explicit ID, ambient `KOMA_KOMA_ID`, or active Sheet.
    pub fn resolve_terminal(
        &self,
        explicit_koma_id: Option<&KomaId>,
        caller_koma_id: Option<&KomaId>,
    ) -> Result<&Koma, String> {
        self.resolve_koma_matching(
            explicit_koma_id,
            caller_koma_id,
            "terminal",
            Koma::is_terminal,
        )
    }

    fn resolve_koma_matching(
        &self,
        explicit_koma_id: Option<&KomaId>,
        caller_koma_id: Option<&KomaId>,
        expected_kind: &'static str,
        matches: fn(&Koma) -> bool,
    ) -> Result<&Koma, String> {
        if let Some(id) = explicit_koma_id {
            let koma = self
                .koma_by_id(id)
                .ok_or_else(|| format!("Koma not found: {id}"))?;
            if !matches(koma) {
                return Err(format!(
                    "Koma {id} is {} (expected {expected_kind})",
                    koma.kind_str(),
                ));
            }
            return Ok(koma);
        }

        if let Some(caller_id) = caller_koma_id {
            if let Some(sheet) = self.sheet_containing_koma(caller_id) {
                if let Some(caller) = sheet
                    .komas
                    .iter()
                    .find(|b| &b.id == caller_id && matches(b))
                {
                    return Ok(caller);
                }
                return resolve_in_sheet(sheet, expected_kind, matches);
            }
        }

        resolve_in_sheet(self.current_sheet(), expected_kind, matches)
    }

    fn allocate_koma_id(&mut self) -> KomaId {
        loop {
            let candidate = KomaId::from(format!("koma-{}", self.next_koma_seq));
            // A restored sequence may reach the limit. Reuse only unreserved IDs.
            self.next_koma_seq = self.next_koma_seq.checked_add(1).unwrap_or(1);
            let used = self.koma_by_id(&candidate).is_some()
                || self.drawer.reserved_ids().any(|id| id == &candidate)
                || self
                    .closed_komas
                    .iter()
                    .any(|closed| closed.koma.id == candidate);
            if !used {
                return candidate;
            }
        }
    }

    fn allocate_sheet_identity(&mut self) -> (SheetId, String) {
        loop {
            let seq = self.next_sheet_seq;
            self.next_sheet_seq = seq.checked_add(1).unwrap_or(1);
            let id = SheetId::from(format!("sheet-{seq}"));
            if self.sheets.iter().all(|d| d.id != id) {
                return (id, format!("Sheet {seq}"));
            }
        }
    }
}

fn resolve_in_sheet<'a>(
    sheet: &'a SheetState,
    expected_kind: &'static str,
    matches: fn(&Koma) -> bool,
) -> Result<&'a Koma, String> {
    if let Some(focused) = sheet.focused_koma() {
        if matches(focused) {
            return Ok(focused);
        }
    }
    sheet
        .komas
        .iter()
        .find(|b| matches(b))
        .ok_or_else(|| format!("No {expected_kind} koma on sheet {}", sheet.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambient_targeting_follows_caller_sheet() {
        let mut state = WorkspaceState::new();
        let s1_term = state
            .insert_koma_after_focused("Shell 1".into(), KomaContent::terminal(None, None))
            .id;
        let s1_web = state
            .insert_koma_after_focused("Web 1".into(), KomaContent::web("https://example.com"))
            .id;
        state.add_sheet(true);
        let s2_term = state.focused_koma().unwrap().id.clone();
        let s2_web = state
            .insert_koma_after_focused("Web 2".into(), KomaContent::web("https://example.org"))
            .id;

        assert_eq!(state.resolve_web(None, Some(&s1_term)).unwrap().id, s1_web);
        assert_eq!(state.resolve_web(None, Some(&s2_term)).unwrap().id, s2_web);
        assert_eq!(
            state.resolve_terminal(None, Some(&s2_term)).unwrap().id,
            s2_term
        );
    }

    #[test]
    fn explicit_koma_overrides_ambient_and_rejects_mismatch() {
        let mut state = WorkspaceState::new();
        let s1_term = state
            .insert_koma_after_focused("Shell 1".into(), KomaContent::terminal(None, None))
            .id;
        state.add_sheet(false);
        let s2_web = state
            .insert_koma_after_focused("Web 2".into(), KomaContent::web("https://example.com"))
            .id;

        assert_eq!(
            state.resolve_web(Some(&s2_web), Some(&s1_term)).unwrap().id,
            s2_web
        );
        assert!(state
            .resolve_web(Some(&"missing".into()), Some(&s1_term))
            .is_err());
        assert!(state.resolve_web(Some(&s1_term), Some(&s1_term)).is_err());
    }

    #[test]
    fn koma_insertion_focus_reorder_resize_and_removal_update_sheet() {
        let mut state = WorkspaceState::new();
        let s1_term = state
            .insert_koma_after_focused("Shell 1".into(), KomaContent::terminal(None, None))
            .id;
        let s1_web = state
            .insert_koma_after_focused("Web 1".into(), KomaContent::web("https://example.com"))
            .id;
        state.add_sheet(true);
        let s2_term = state.focused_koma().unwrap().id.clone();
        state.focus_koma_by_id(&s1_term);
        assert_eq!(state.focused_koma().unwrap().id, s1_term);

        let created =
            state.insert_koma_after_focused("Docs".into(), KomaContent::web("https://docs.rs"));
        let ids: Vec<&KomaId> = state.current_sheet().komas.iter().map(|b| &b.id).collect();
        assert_eq!(ids, vec![&s1_term, &created.id, &s1_web]);
        assert_eq!(state.focused_koma().unwrap().id, created.id);

        assert!(state.move_focused_koma(1));
        let moved_ids: Vec<&KomaId> = state.current_sheet().komas.iter().map(|b| &b.id).collect();
        assert_eq!(moved_ids, vec![&s1_term, &s1_web, &created.id]);

        assert!(state.resize_focused_koma(KOMA_WIDTH_STEP, 1260.0, 10.0));
        assert_eq!(
            state.focused_koma().unwrap().sizing,
            KomaSizing::Normal(KomaWidth::Fixed(FixedWidth(
                DEFAULT_KOMA_WIDTH + KOMA_WIDTH_STEP
            )))
        );

        let removed = state.remove_focused_koma().unwrap();
        assert_eq!(removed.id, created.id);
        assert_eq!(state.focused_koma().unwrap().id, s1_web);

        assert!(state.focus_relative_koma(-1));
        assert_eq!(state.focused_koma().unwrap().id, s1_term);

        // Removing a koma on an inactive sheet updates that sheet without altering active focus.
        let sheet2_before = state.sheets[1].komas.len();
        let inactive = state.remove_koma_by_id(&s2_term).unwrap();
        assert_eq!(inactive.id, s2_term);
        assert_eq!(state.sheets[1].komas.len(), sheet2_before - 1);
        assert_ne!(state.sheets[1].focused_koma_id.as_ref(), Some(&s2_term));
        assert_eq!(state.focused_koma().unwrap().id, s1_term);
        assert!(state.remove_koma_by_id(&s2_term).is_none());

        // Closing with prefer-left focuses the left neighbor when one exists.
        let right =
            state.insert_koma_after_focused("Right".into(), KomaContent::terminal(None, None));
        let middle =
            state.insert_koma_after_focused("Middle".into(), KomaContent::terminal(None, None));
        assert_eq!(state.focused_koma().unwrap().id, middle.id);
        let id = state.focused_koma().unwrap().id.clone();
        state.close_koma(&id, true);
        assert_eq!(state.focused_koma().unwrap().id, right.id);
    }

    #[test]
    fn width_ratio_accepts_only_positive_fractions_up_to_one() {
        for invalid in [f64::NEG_INFINITY, -0.5, 0.0, 1.01, f64::INFINITY, f64::NAN] {
            assert!(WidthRatio::new(invalid).is_none());
        }
        assert_eq!(WidthRatio::new(1.0), Some(WidthRatio::FULL));
    }

    #[test]
    fn width_presets_cycle_and_maximize_restores_previous_sizing() {
        let mut state = WorkspaceState::new();
        let term = state
            .insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None))
            .id;
        let presets = DEFAULT_WIDTH_PRESETS;
        assert!(state.cycle_width_preset(&presets));
        assert_eq!(
            state.focused_koma().unwrap().sizing,
            KomaSizing::Normal(KomaWidth::Proportional(presets[0]))
        );
        for expected in [presets[1], presets[2], presets[3], presets[0]] {
            state.cycle_width_preset(&presets);
            assert_eq!(
                state.focused_koma().unwrap().sizing,
                KomaSizing::Normal(KomaWidth::Proportional(expected))
            );
        }
        assert!(!state.cycle_width_preset(&[]));

        // Two 1/2 komas plus one gap fill the usable width.
        state.cycle_width_preset(&presets);
        let half = state.focused_koma().unwrap().effective_width(1000.0, 10.0);
        assert!((half * 2.0 + 10.0 - 1000.0).abs() < 1e-6);

        assert!(state.toggle_maximize_focused_koma());
        assert_eq!(
            state.focused_koma().unwrap().effective_width(1000.0, 10.0),
            1000.0
        );
        assert!(state.toggle_maximize_focused_koma());
        assert_eq!(
            state.focused_koma().unwrap().effective_width(1000.0, 10.0),
            half
        );

        assert!(state.resize_focused_koma(KOMA_WIDTH_STEP, 1000.0, 10.0));
        let koma = state.focused_koma().unwrap();
        assert_eq!(
            koma.sizing,
            KomaSizing::Normal(KomaWidth::Fixed(FixedWidth(half + KOMA_WIDTH_STEP)))
        );

        assert!(state.apply_width_preset(&presets, 2));
        assert_eq!(
            state.focused_koma().unwrap().sizing,
            KomaSizing::Normal(KomaWidth::Proportional(presets[2]))
        );
        assert!(!state.apply_width_preset(&presets, 99));

        assert!(state.apply_width_preset(&presets, 3));
        assert!(state.toggle_maximize_focused_koma());
        assert_eq!(
            state.focused_koma().unwrap().sizing,
            KomaSizing::Maximized {
                previous: KomaWidth::Proportional(WidthRatio::FULL)
            }
        );
        assert!(state.toggle_maximize_focused_koma());
        assert_eq!(
            state.focused_koma().unwrap().sizing,
            KomaSizing::Normal(KomaWidth::Proportional(WidthRatio::FULL))
        );
        assert!(state.toggle_maximize_focused_koma());
        state.set_koma_width(&term, 800.0).unwrap();
        assert_eq!(
            state.focused_koma().unwrap().sizing,
            KomaSizing::Normal(KomaWidth::Fixed(FixedWidth(800.0)))
        );

        assert_eq!(
            state.rename_koma(&term, "  API Server  ").unwrap(),
            "API Server"
        );
        assert_eq!(state.focused_koma().unwrap().label, "API Server");
        assert!(state.rename_koma(&term, "   ").is_err());

        assert_eq!(
            state.rename_sheet(&"sheet-1".into(), "  Work  ").unwrap(),
            "Work"
        );
        assert_eq!(state.current_sheet().label, "Work");
        assert!(state.rename_sheet(&"sheet-1".into(), "").is_err());
    }

    #[test]
    fn width_clamps_within_min_and_max_bounds() {
        let mut state = WorkspaceState::new();
        let id = state
            .insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None))
            .id;

        assert!(!state.resize_focused_koma(f64::NAN, 1000.0, 10.0));
        assert!(state.resize_focused_koma(-DEFAULT_KOMA_WIDTH, 1000.0, 10.0));
        assert_eq!(
            state.focused_koma().unwrap().effective_width(1000.0, 10.0),
            MIN_KOMA_WIDTH
        );
        assert_eq!(state.set_koma_width(&id, 2000.0).unwrap(), 2000.0);
        assert_eq!(
            state.set_koma_width(&id, MAX_KOMA_WIDTH + 500.0).unwrap(),
            MAX_KOMA_WIDTH
        );
        assert_eq!(
            state.set_koma_width(&id, MIN_KOMA_WIDTH - 100.0).unwrap(),
            MIN_KOMA_WIDTH
        );
    }

    #[test]
    fn sheet_creation_and_relative_switching_work() {
        let mut state = WorkspaceState::new();
        let s0 = state.current_sheet().id.clone();
        let s1_idx = state.add_sheet(false);
        let s1 = state.sheets[s1_idx].id.clone();
        state.switch_sheet(0);
        let idx = state.add_sheet(true);
        let s2 = state.sheets[idx].id.clone();
        assert_eq!(idx, 1);
        assert_eq!(state.active_sheet, 1);
        assert_eq!(
            state.sheets().iter().map(|s| &s.id).collect::<Vec<_>>(),
            vec![&s0, &s2, &s1]
        );
        assert_eq!(state.current_sheet().komas.len(), 1);
        assert!(state.focused_koma().unwrap().is_terminal());

        // Adding an unfocused named sheet inserts after active without moving focus.
        let s3 = state
            .add_named_sheet("Unfocused", false)
            .unwrap()
            .id
            .clone();
        assert_eq!(state.active_sheet, 1);
        assert_eq!(
            state.sheets().iter().map(|s| &s.id).collect::<Vec<_>>(),
            vec![&s0, &s2, &s3, &s1]
        );

        assert!(state.switch_sheet_relative(1, true));
        assert_eq!(state.active_sheet, 2);
        assert!(state.switch_sheet_relative(1, true));
        assert_eq!(state.active_sheet, 3);
        assert!(state.switch_sheet_relative(1, true));
        assert_eq!(state.active_sheet, 0);
        assert!(state.switch_sheet_relative(-1, true));
        assert_eq!(state.active_sheet, 3);
        assert!(!state.switch_sheet_relative(1, false));
    }

    #[test]
    fn move_focused_koma_to_sheet_and_position_updates_sheets_cleanly() {
        let mut state = WorkspaceState::new();
        let s1_term = state
            .insert_koma_after_focused("Shell 1".into(), KomaContent::terminal(None, None))
            .id;
        let s1_web = state
            .insert_koma_after_focused("Web 1".into(), KomaContent::web("https://example.com"))
            .id;
        state.add_sheet(true);
        let s2_term = state.focused_koma().unwrap().id.clone();
        let s2_web = state
            .insert_koma_after_focused("Web 2".into(), KomaContent::web("https://example.org"))
            .id;
        state.focus_koma_by_id(&s2_term);
        state.focus_koma_by_id(&s1_term);
        assert!(!state.move_focused_koma_to_sheet(-1));

        // Move s1_term from Sheet 1 to Sheet 2 after focused s2_term.
        assert!(state.move_focused_koma_to_sheet(1));
        assert_eq!(state.active_sheet, 1);
        assert_eq!(
            state.sheets[0]
                .komas
                .iter()
                .map(|b| &b.id)
                .collect::<Vec<_>>(),
            vec![&s1_web]
        );
        assert_eq!(state.sheets[0].focused_koma_id.as_ref(), Some(&s1_web));
        assert_eq!(
            state.sheets[1]
                .komas
                .iter()
                .map(|b| &b.id)
                .collect::<Vec<_>>(),
            vec![&s2_term, &s1_term, &s2_web]
        );
        assert_eq!(state.focused_koma().unwrap().id, s1_term);
        assert_eq!(
            state.sheet_containing_koma(&s1_term),
            Some(state.current_sheet())
        );

        // Same-sheet reorder via drop gap index.
        assert!(state.move_koma_to_position(&s1_term, 1, 3));
        assert_eq!(
            state.sheets[1]
                .komas
                .iter()
                .map(|b| &b.id)
                .collect::<Vec<_>>(),
            vec![&s2_term, &s2_web, &s1_term]
        );

        // Move last koma out of Sheet 1 leaving it empty.
        assert!(state.move_koma_to_position(&s1_web, 1, 0));
        assert!(state.sheets[0].komas.is_empty());
        assert_eq!(state.sheets[0].focused_koma_id, None);
        assert!(!state.move_koma_to_position(&s1_web, 99, 0));
    }

    #[test]
    fn sheet_close_rejects_last_sheet_and_adjusts_active_index() {
        let mut state = WorkspaceState::new();
        let first = state.current_sheet().id.clone();
        assert!(state.remove_sheet_by_id(&first, true).is_err());

        state.add_sheet(false);
        let middle = state.current_sheet().id.clone();
        state.add_sheet(false);
        state.switch_sheet(1);
        state.remove_sheet_by_id(&middle, false).unwrap();
        assert_eq!(state.current_sheet().id, first);
    }

    #[test]
    fn terminal_launch_uses_first_prefix_with_a_session_name() {
        let prefixes = ["".into(), "zmx attach ".into(), "zmx ".into()];
        assert_eq!(
            TerminalLaunch::classify(None, &prefixes),
            TerminalLaunch::Shell
        );
        assert_eq!(
            TerminalLaunch::classify(Some("zmx attach dev"), &prefixes),
            TerminalLaunch::AttachSession {
                prefix: "zmx attach ",
                name: "dev"
            }
        );
        assert_eq!(
            TerminalLaunch::classify(Some("zmx attach dev"), &[]),
            TerminalLaunch::Command
        );
        assert_eq!(
            TerminalLaunch::classify(Some("zmx attach "), &prefixes),
            TerminalLaunch::AttachSession {
                prefix: "zmx ",
                name: "attach"
            }
        );
    }

    #[test]
    fn duplicate_koma_applies_session_prefixes_or_opens_plain_shell() {
        let mut state = WorkspaceState::new();
        state.insert_koma_after_focused(
            "dev".into(),
            KomaContent::terminal(Some("/tmp".into()), Some("zmx attach dev".into())),
        );
        let prefixes = vec!["zmx attach ".to_string()];
        let dup1 = state.duplicate_focused_koma(&prefixes, &[], None).unwrap();
        assert_eq!(dup1.command(), Some("zmx attach dev-2"));
        assert_eq!(dup1.cwd(), Some("/tmp"));

        let dup2 = state
            .duplicate_focused_koma(&prefixes, &["dev-3".into()], None)
            .unwrap();
        assert_eq!(dup2.command(), Some("zmx attach dev-4"));

        let plain = state.duplicate_focused_koma(&[], &[], None).unwrap();
        assert_eq!(plain.command(), None);
        assert_eq!(plain.cwd(), Some("/tmp"));
    }

    #[test]
    fn duplicate_koma_by_id_keeps_other_focus_and_ignores_missing() {
        let mut state = WorkspaceState::new();
        let a = state.insert_koma_after_focused(
            "work".into(),
            KomaContent::terminal(Some("/tmp".into()), Some("zmx attach work".into())),
        );
        let b = state.insert_koma_after_focused(
            "other".into(),
            KomaContent::terminal(Some("/tmp".into()), Some("zmx attach other".into())),
        );
        assert_eq!(state.current_sheet().focused_koma_id(), Some(&b.id));

        let prefixes = vec!["zmx attach ".to_string()];
        let dup = state
            .duplicate_koma(&a.id, &prefixes, &[], None)
            .expect("duplicate by id");
        assert_eq!(dup.command(), Some("zmx attach work-2"));
        assert_eq!(state.current_sheet().komas()[1].id, dup.id);
        assert_eq!(state.current_sheet().focused_koma_id(), Some(&b.id));

        assert!(state.close_koma(&a.id, false).is_some());
        assert!(state.duplicate_koma(&a.id, &prefixes, &[], None).is_none());
    }

    #[test]
    fn duplicate_koma_preserves_display_width() {
        let mut state = WorkspaceState::new();
        let half = KomaWidth::Proportional(WidthRatio::new(0.5).unwrap());
        let (web, _) = state.insert_koma_after_with_width(None, half, |_, _| {
            ("Example".into(), KomaContent::web("https://example.com"))
        });
        let dup_web = state.duplicate_koma(&web.id, &[], &[], None).unwrap();
        assert_eq!(dup_web.sizing, KomaSizing::Normal(half));

        let (term, _) = state.insert_koma_after_with_width(
            None,
            KomaWidth::Fixed(FixedWidth::new(880.0).unwrap()),
            |_, _| ("Shell".into(), KomaContent::terminal(None, None)),
        );
        let dup_term = state.duplicate_koma(&term.id, &[], &[], None).unwrap();
        assert_eq!(
            dup_term.sizing,
            KomaSizing::Normal(KomaWidth::Fixed(FixedWidth::new(880.0).unwrap()))
        );
    }

    #[test]
    fn insert_koma_after_places_next_to_caller_without_stealing_focus_when_inactive() {
        let mut state = WorkspaceState::new();
        let caller =
            state.insert_koma_after_focused("Caller".into(), KomaContent::terminal(None, None));
        let sibling =
            state.insert_koma_after_focused("Sibling".into(), KomaContent::terminal(None, None));
        // Active sheet now focuses `sibling`; inserting after `caller` keeps focus on `sibling`.
        let (same_sheet, focused_active) = state.insert_koma_after(
            "AfterCaller".into(),
            KomaContent::terminal(None, None),
            Some(&caller.id),
        );
        assert!(!focused_active);
        assert_eq!(state.focused_koma().map(|k| &k.id), Some(&sibling.id));
        assert_eq!(
            state.sheets[0]
                .komas
                .iter()
                .map(|k| k.id.clone())
                .collect::<Vec<_>>(),
            vec![caller.id.clone(), same_sheet.id, sibling.id]
        );

        // Switch to another sheet and insert after `caller` on sheet 0 without changing active sheet.
        let sheet2_idx = state.add_sheet(false);
        state.switch_sheet(sheet2_idx);
        let sheet2_id = state.current_sheet().id.clone();
        assert_eq!(state.current_sheet().id, sheet2_id);
        let (other_sheet, focused_active) = state.insert_koma_after(
            "Background".into(),
            KomaContent::web("https://example.com"),
            Some(&caller.id),
        );
        assert!(!focused_active);
        assert_eq!(state.current_sheet().id, sheet2_id);
        assert_eq!(
            state.sheets[0].komas[1].id, other_sheet.id,
            "should insert right after caller on sheet 0"
        );

        // When caller is focused on the active sheet, the new Koma takes focus.
        state.switch_sheet(0);
        state.focus_koma_by_id(&caller.id);
        let (focused_new, focused_active) = state.insert_koma_after(
            "FocusedNew".into(),
            KomaContent::terminal(None, None),
            Some(&caller.id),
        );
        assert!(focused_active);
        assert_eq!(state.focused_koma().map(|k| &k.id), Some(&focused_new.id));
    }

    #[test]
    fn relative_placement_preserves_focus_and_rejects_missing_anchors() {
        let mut state = WorkspaceState::new();
        let anchor =
            state.insert_koma_after_focused("Anchor".into(), KomaContent::terminal(None, None));
        let (other, _) = state
            .insert_koma_with_options(
                "Other".into(),
                KomaContent::terminal(None, None),
                Some(&anchor.id),
                InsertKomaOptions {
                    placement: Some(KomaPlacement::LeftOf(anchor.id.clone())),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(state.current_sheet().komas()[0].id, other.id);
        assert!(state
            .move_koma_without_focusing(&other.id, &KomaPlacement::RightOf(anchor.id.clone()))
            .unwrap());
        assert_eq!(state.current_sheet().komas()[1].id, other.id);
        assert_eq!(state.focused_koma().unwrap().id, anchor.id);

        let before = state.clone();
        assert!(state
            .move_koma_without_focusing(&other.id, &KomaPlacement::LeftOf("missing".into()))
            .is_err());
        assert_eq!(state, before);
    }

    #[test]
    fn insert_koma_with_options_and_remove_sheet_by_id() {
        let mut state = WorkspaceState::new();
        let sheet1_id = state.current_sheet().id.clone();
        let sheet2_id = state.add_named_sheet("Work", false).unwrap().id.clone();

        let (placed, focused) = state
            .insert_koma_with_options(
                "Docs".into(),
                KomaContent::web("https://example.com"),
                None,
                InsertKomaOptions {
                    placement: Some(KomaPlacement::EndOf(sheet2_id.clone())),
                    width: Some(KomaWidth::Fixed(FixedWidth::new(880.0).unwrap())),
                    focus: KomaInsertFocus::Preserve,
                },
            )
            .unwrap();
        assert!(!focused);
        assert_eq!(state.active_sheet_index(), 0);
        assert_eq!(
            placed.sizing,
            KomaSizing::Normal(KomaWidth::Fixed(FixedWidth(880.0)))
        );
        assert_eq!(state.sheets[1].komas[0].id, placed.id);
        // Removing a non-empty sheet by ID requires force.
        assert!(state.remove_sheet_by_id(&sheet2_id, false).is_err());
        let (removed, was_active) = state.remove_sheet_by_id(&sheet2_id, true).unwrap();
        assert_eq!(removed.id, sheet2_id);
        assert!(!was_active);
        assert_eq!(state.active_sheet_index(), 0);
        assert!(state.remove_sheet_by_id(&sheet1_id, true).is_err());
    }

    #[test]
    fn move_sheet_reorders_and_preserves_active_sheet_identity() {
        let mut state = WorkspaceState::new();
        let s0 = state.current_sheet().id.clone();
        let s1 = state.add_named_sheet("Two", true).unwrap().id.clone();
        let s2 = state.add_named_sheet("Three", true).unwrap().id.clone();
        state.switch_sheet(1);

        // Moving active sheet down follows its identity.
        assert!(state.move_current_sheet(1));
        assert_eq!(state.active_sheet_index(), 2);
        assert_eq!(state.current_sheet().id, s1);
        assert_eq!(
            state.sheets().iter().map(|s| &s.id).collect::<Vec<_>>(),
            vec![&s0, &s2, &s1]
        );
        // Bounds are no-ops.
        assert!(!state.move_current_sheet(1));
        assert_eq!(state.move_sheet(0, -1), None);

        // Moving an inactive sheet across the active sheet updates active_sheet index.
        assert_eq!(state.move_sheet(0, 2), Some(2));
        assert_eq!(state.active_sheet_index(), 1);
        assert_eq!(state.current_sheet().id, s1);
        assert_eq!(
            state.sheets().iter().map(|s| &s.id).collect::<Vec<_>>(),
            vec![&s2, &s1, &s0]
        );
    }

    #[test]
    fn update_terminal_metadata_resets_blank_title_to_default() {
        let mut state = WorkspaceState::new();
        let koma = state.insert_koma_after_focused(
            "Terminal".to_string(),
            KomaContent::terminal(Some("/tmp/repo".into()), None),
        );
        assert!(state.update_terminal_metadata(&koma.id, Some("codex".into()), None));
        assert_eq!(state.koma_by_id(&koma.id).unwrap().label, "codex");

        assert!(state.update_terminal_metadata(&koma.id, Some("  ".into()), None));
        assert_eq!(state.koma_by_id(&koma.id).unwrap().label, "Terminal");
        assert!(!state.update_terminal_metadata(&koma.id, Some("".into()), None));
    }

    #[test]
    fn set_sheet_komas_width_updates_all_komas_clamps_and_handles_empty_sheet() {
        let mut state = WorkspaceState::new();
        let sheet_id = state.current_sheet().id.clone();

        // Empty sheet succeeds with count 0.
        assert_eq!(
            state.set_sheet_komas_width(&sheet_id, 500.0),
            Ok((500.0, 0))
        );

        let k1 = state.insert_koma_after_focused("A".into(), KomaContent::terminal(None, None));
        let k2 = state.insert_koma_after_focused("B".into(), KomaContent::terminal(None, None));
        assert!(state.toggle_maximize_focused_koma());

        assert_eq!(
            state.set_sheet_komas_width(&sheet_id, 500.0),
            Ok((500.0, 2))
        );
        for id in [&k1.id, &k2.id] {
            assert_eq!(
                state.koma_by_id(id).unwrap().sizing,
                KomaSizing::Normal(KomaWidth::Fixed(FixedWidth(500.0)))
            );
        }

        // Clamps to MIN/MAX bounds and rejects non-positive / non-finite / unknown sheet.
        assert_eq!(
            state.set_sheet_komas_width(&sheet_id, 10.0),
            Ok((MIN_KOMA_WIDTH, 2))
        );
        assert_eq!(
            state.set_sheet_komas_width(&sheet_id, MAX_KOMA_WIDTH + 999.0),
            Ok((MAX_KOMA_WIDTH, 2))
        );
        assert!(state.set_sheet_komas_width(&sheet_id, 0.0).is_err());
        assert!(state.set_sheet_komas_width(&sheet_id, f64::NAN).is_err());
        assert!(state
            .set_sheet_komas_width(&SheetId::from("missing"), 500.0)
            .is_err());
    }
}
