use std::collections::HashSet;

use koma_core::model::{
    InsertKomaOptions, KomaContent, KomaInsertFocus, KomaPlacement, KomaSizing, KomaWidth,
    NotificationState, WorkspaceState, DEFAULT_WIDTH_PRESETS, MAX_KOMA_WIDTH, MIN_KOMA_WIDTH,
};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum Op {
    InsertTerminal,
    InsertWeb { focus: KomaInsertFocus, end: bool },
    CloseFocused { prefer_left: bool },
    ReopenClosed,
    PushNotification,
    FocusNotification,
    StowToDrawer,
    PlaceDrawerItem,
    DiscardDrawerItem,
    RestoreDiscardedDrawerItem,
    AddSheet { with_default_terminal: bool },
    RemoveCurrentSheet { force: bool },
    SwitchSheetRelative { delta: isize, wrap: bool },
    MoveCurrentSheet { delta: isize },
    FocusRelativeKoma { delta: isize },
    MoveFocusedKoma { delta: isize },
    MoveFocusedKomaToSheet { delta: isize },
    MoveKomaWithoutFocusing { target: usize },
    ToggleMaximize,
    ResizeFocused { delta: f64 },
    ResizeSheetAll { width: f64 },
    CycleWidthPreset,
    DuplicateFocused,
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        Just(Op::InsertTerminal),
        (
            prop_oneof![
                Just(KomaInsertFocus::Auto),
                Just(KomaInsertFocus::Focus),
                Just(KomaInsertFocus::Preserve)
            ],
            any::<bool>()
        )
            .prop_map(|(focus, end)| Op::InsertWeb { focus, end }),
        any::<bool>().prop_map(|prefer_left| Op::CloseFocused { prefer_left }),
        Just(Op::ReopenClosed),
        Just(Op::PushNotification),
        Just(Op::FocusNotification),
        Just(Op::StowToDrawer),
        Just(Op::PlaceDrawerItem),
        Just(Op::DiscardDrawerItem),
        Just(Op::RestoreDiscardedDrawerItem),
        any::<bool>().prop_map(|with_default_terminal| Op::AddSheet {
            with_default_terminal,
        }),
        any::<bool>().prop_map(|force| Op::RemoveCurrentSheet { force }),
        (-3isize..=3, any::<bool>())
            .prop_map(|(delta, wrap)| Op::SwitchSheetRelative { delta, wrap }),
        (-3isize..=3).prop_map(|delta| Op::MoveCurrentSheet { delta }),
        (-3isize..=3).prop_map(|delta| Op::FocusRelativeKoma { delta }),
        (-3isize..=3).prop_map(|delta| Op::MoveFocusedKoma { delta }),
        (-2isize..=2).prop_map(|delta| Op::MoveFocusedKomaToSheet { delta }),
        (0usize..=3).prop_map(|target| Op::MoveKomaWithoutFocusing { target }),
        Just(Op::ToggleMaximize),
        (-500.0f64..=500.0).prop_map(|delta| Op::ResizeFocused { delta }),
        (1.0f64..=5000.0).prop_map(|width| Op::ResizeSheetAll { width }),
        Just(Op::CycleWidthPreset),
        Just(Op::DuplicateFocused),
    ]
}

fn apply_op(state: &mut WorkspaceState, notifications: &mut NotificationState, op: &Op) {
    let prefixes = vec!["tmux new -As ".to_string()];
    match *op {
        Op::InsertTerminal => {
            state.insert_koma_after_focused("Shell".into(), KomaContent::terminal(None, None));
        }
        Op::InsertWeb { focus, end } => {
            let previous = state.current_sheet().focused_koma_id().cloned();
            let placement = end.then(|| KomaPlacement::EndOf(state.current_sheet().id.clone()));
            let result = state.insert_koma_with_options(
                "Example".into(),
                KomaContent::web("https://example.com"),
                None,
                InsertKomaOptions {
                    placement,
                    focus,
                    ..Default::default()
                },
            );
            let should_focus =
                focus == KomaInsertFocus::Focus || (focus == KomaInsertFocus::Auto && !end);
            assert!(result.is_ok_and(|(new, focused)| {
                let expected = if should_focus {
                    new.id
                } else {
                    previous.unwrap_or(new.id)
                };
                focused == should_focus
                    && state.current_sheet().focused_koma_id() == Some(&expected)
            }));
        }
        Op::CloseFocused { prefer_left } => {
            if let Some(id) = state.focused_koma().map(|k| k.id.clone()) {
                let _ = state.close_koma(&id, prefer_left);
            }
        }
        Op::ReopenClosed => {
            let _ = state.reopen_closed_koma(&prefixes);
        }
        Op::PushNotification => {
            let source = state
                .focused_koma()
                .map(|k| k.id.clone())
                .unwrap_or_else(|| "system".into());
            notifications.push(source, "Notice", "", 0);
        }
        Op::FocusNotification => {
            if let Some(entry) = notifications.entries().first() {
                let id = entry.id.clone();
                let source = entry.koma_id.clone();
                let before = state.focused_koma().map(|k| k.id.clone());
                assert_eq!(notifications.set_unread(&id, false), Ok(&source));
                let expected = state.koma_by_id(&source).map(|k| &k.id).cloned().or(before);
                state.focus_koma_by_id(&source);
                assert_eq!(state.focused_koma().map(|k| &k.id), expected.as_ref());
            }
        }
        Op::StowToDrawer => {
            let _ = state.stow_focused_koma_to_drawer();
        }
        Op::PlaceDrawerItem => {
            let _ = state.place_drawer_item(None);
        }
        Op::DiscardDrawerItem => {
            let _ = state.discard_drawer_item(None);
        }
        Op::RestoreDiscardedDrawerItem => {
            let _ = state.restore_discarded_drawer_item();
        }
        Op::AddSheet {
            with_default_terminal,
        } => {
            let _ = state.add_sheet(with_default_terminal);
        }
        Op::RemoveCurrentSheet { force } => {
            let sheet = state.current_sheet();
            let allowed = state.sheets().len() > 1 && (force || sheet.komas().is_empty());
            let id = sheet.id.clone();
            assert_eq!(state.remove_sheet_by_id(&id, force).is_ok(), allowed);
        }
        Op::SwitchSheetRelative { delta, wrap } => {
            let _ = state.switch_sheet_relative(delta, wrap);
        }
        Op::MoveCurrentSheet { delta } => {
            let _ = state.move_current_sheet(delta);
        }
        Op::FocusRelativeKoma { delta } => {
            let _ = state.focus_relative_koma(delta);
        }
        Op::MoveFocusedKoma { delta } => {
            let _ = state.move_focused_koma(delta);
        }
        Op::MoveFocusedKomaToSheet { delta } => {
            let _ = state.move_focused_koma_to_sheet(delta);
        }
        Op::MoveKomaWithoutFocusing { target } => {
            if let Some(id) = state.current_sheet().focused_koma_id().cloned() {
                let sheet = &state.sheets()[target % state.sheets().len()];
                let placement = match sheet.komas().first() {
                    Some(first) => KomaPlacement::LeftOf(first.id.clone()),
                    None => KomaPlacement::EndOf(sheet.id.clone()),
                };
                assert!(state.move_koma_without_focusing(&id, &placement).is_ok());
            }
        }
        Op::ToggleMaximize => {
            let _ = state.toggle_maximize_focused_koma();
        }
        Op::ResizeFocused { delta } => {
            let _ = state.resize_focused_koma(delta, 1280.0, 12.0);
        }
        Op::ResizeSheetAll { width } => {
            let sheet_id = state.current_sheet().id.clone();
            let _ = state.set_sheet_komas_width(&sheet_id, width);
        }
        Op::CycleWidthPreset => {
            let _ = state.cycle_width_preset(&DEFAULT_WIDTH_PRESETS);
        }
        Op::DuplicateFocused => {
            let _ = state.duplicate_focused_koma(&prefixes, &[], None);
        }
    }
}

fn assert_width_valid(width: KomaWidth) {
    match width {
        KomaWidth::Fixed(width) => {
            let w = width.pixels();
            assert!(
                w.is_finite() && (MIN_KOMA_WIDTH..=MAX_KOMA_WIDTH).contains(&w),
                "invalid fixed width: {w}"
            );
        }
        KomaWidth::Proportional(ratio) => {
            let r = ratio.value();
            assert!(r > 0.0 && r <= 1.0, "invalid proportional width: {r}");
        }
    }
}

fn assert_invariants(state: &WorkspaceState, notifications: &NotificationState) {
    assert!(state.next_sheet_seq() > 0 && state.next_koma_seq() > 0);
    let sheets = state.sheets();
    assert!(!sheets.is_empty(), "workspace must always have >= 1 sheet");
    assert!(
        state.active_sheet_index() < sheets.len(),
        "active_sheet_index out of bounds"
    );

    let mut seen_sheets = HashSet::new();
    let mut seen_komas = HashSet::new();

    for sheet in sheets {
        assert!(
            seen_sheets.insert(sheet.id.clone()),
            "duplicate sheet id: {}",
            sheet.id
        );
        assert_eq!(
            sheet.focused_koma_id().is_none(),
            sheet.komas().is_empty(),
            "only empty sheets may lack a selected Koma: {}",
            sheet.id
        );
        assert_eq!(
            sheet.focused_koma().map(|koma| &koma.id),
            sheet.focused_koma_id(),
            "selected Koma must belong to its Sheet: {}",
            sheet.id
        );
        for koma in sheet.komas() {
            assert!(
                seen_komas.insert(koma.id.clone()),
                "duplicate koma id: {}",
                koma.id
            );
            match koma.sizing {
                KomaSizing::Normal(w) | KomaSizing::Maximized { previous: w } => {
                    assert_width_valid(w);
                }
            }
        }
    }

    let ids: HashSet<_> = notifications
        .entries()
        .iter()
        .map(|entry| &entry.id)
        .collect();
    assert_eq!(ids.len(), notifications.entries().len());

    let drawer = state.drawer();
    for id in drawer.reserved_ids() {
        assert!(
            seen_komas.insert(id.clone()),
            "duplicate koma id in drawer: {id}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn workspace_state_invariants_hold_under_arbitrary_ops(
        start in prop_oneof![Just(1usize), Just(usize::MAX), 1usize..=20],
        ops in prop::collection::vec(op_strategy(), 1..=60),
    ) {
        let mut state = WorkspaceState::restore_layout(
            WorkspaceState::new().sheets().to_vec(), 0, vec![], start, start
        ).unwrap();
        let mut notifications = NotificationState::default();
        assert_invariants(&state, &notifications);
        for op in &ops {
            apply_op(&mut state, &mut notifications, op);
            assert_invariants(&state, &notifications);
        }
    }
}
