use super::*;
use Lane::*;
use Target::*;

fn names(items: &[Item]) -> Vec<&str> {
    items
        .iter()
        .map(|item| match item {
            Item::Image { file } => file.as_str(),
            Item::Group(g) => g.name.as_str(),
        })
        .collect()
}

fn fixture() -> (tempfile::TempDir, Board) {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"] {
        std::fs::write(dir.path().join(name), []).unwrap();
    }
    let board = Board::open(dir.path().into(), Default::default()).unwrap();
    (dir, board)
}

fn ordered_fixture() -> (tempfile::TempDir, Board) {
    let (dir, mut b) = fixture();
    b.project
        .move_items(Panel::Pending, &[0, 1, 2, 3], Panel::Ordered(&[]), 0)
        .unwrap();
    b.save().unwrap();
    b.selection.click(Source(Ordered, 3), false, true);
    b.selection.click(Source(Ordered, 1), false, true);
    b.focus = Some(Source(Ordered, 2));
    (dir, b)
}

#[test]
fn scan_uses_the_image_root_and_save_keeps_the_opened_record_target() {
    use crate::project::RECORD;
    use std::fs;

    // 用两个临时目录验证职责分离，无需引入命名工程的磁盘格式。
    let images = tempfile::tempdir().unwrap();
    let records = tempfile::tempdir().unwrap();
    let root = images.path();
    let store = records.path();
    fs::write(root.join("a.jpg"), []).unwrap();
    fs::write(root.join(RECORD), b"unrelated").unwrap();
    fs::write(store.join("unrelated.jpg"), []).unwrap();
    let original = br#"{"version":1,"ordered":[],"pending":["a.jpg"],"excluded":[]}"#;
    fs::write(store.join(RECORD), original).unwrap();
    let target = RecordTarget::default_in(store);
    let bytes = target.previous().unwrap();
    let mut board = Board::from_record(
        root.into(),
        target,
        Default::default(),
        bytes,
        &ScanProgress::default(),
    )
    .unwrap();
    assert!(board.missing.is_empty() && board.new_files.is_empty());
    assert_eq!(names(board.project.pending()), ["a.jpg"]);
    board.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
    fs::write(root.join("b.jpg"), []).unwrap();
    board.refresh(Default::default()).unwrap();
    assert_eq!(names(board.project.pending()), ["b.jpg"]);
    board.save().unwrap();
    assert_eq!(Project::load(store).unwrap(), board.project);
    assert_eq!(
        fs::read(store.join(".image_sorter.json.bak")).unwrap(),
        original
    );
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), b"unrelated");
    assert!(!root.join(".image_sorter.json.bak").exists());
}

#[test]
fn drag_preserves_display_order_and_gathers_at_either_selected_slot() {
    for (target, first, expected) in [
        (Gap(Ordered, 0), 0, ["b.jpg", "d.jpg", "a.jpg", "c.jpg"]),
        (Gap(Ordered, 1), 1, ["a.jpg", "b.jpg", "d.jpg", "c.jpg"]),
        (Center(1), 1, ["a.jpg", "b.jpg", "d.jpg", "c.jpg"]),
        (Center(3), 2, ["a.jpg", "c.jpg", "b.jpg", "d.jpg"]),
    ] {
        let (_dir, mut b) = ordered_fixture();
        b.place(Source(Ordered, 3), target).unwrap();
        assert_eq!(names(b.current()), expected);
        assert_eq!(
            b.selection.items_for(Source(Ordered, first)),
            [first, first + 1]
        );
        b.place(Source(Ordered, first), Gap(Ordered, first + 2))
            .unwrap();
        assert_eq!(b.undo.len(), 1);
        b.selection.clear();
        b.step(false);
        assert!(!b.order_dirty && b.focus == Some(Source(Ordered, 2)));
        assert_eq!(b.selection.items_for(Source(Ordered, 3)), [1, 3]);
        b.selection.click(Source(Ordered, 2), true, false);
        assert_eq!(b.selection.items_for(Source(Ordered, 2)), [1, 2]);
        b.step(true);
        assert_eq!(names(b.current()), expected);
        assert_eq!(
            b.selection.items_for(Source(Ordered, first)),
            [first, first + 1]
        );
    }
}

#[test]
fn batch_grouping_obeys_drop_target_and_context_menu() {
    let (_dir, mut b) = ordered_fixture();
    b.place(Source(Ordered, 3), Center(0)).unwrap();
    let [Item::Group(g), Item::Image { file }] = b.current() else {
        panic!()
    };
    assert_eq!(file, "c.jpg");
    assert_eq!(names(&g.children), ["a.jpg", "b.jpg", "d.jpg"]);
    assert!(b.selection.contains(Source(Ordered, 0)));
    b.step(false);
    b.group_at(3).unwrap();
    assert_eq!(names(b.current()), ["a.jpg", "Group_1", "c.jpg"]);
    let Item::Group(g) = &b.current()[1] else {
        panic!()
    };
    assert_eq!(names(&g.children), ["b.jpg", "d.jpg"]);
    assert!(b.selection.contains(Source(Ordered, 1)));
    assert!(!b.can_step(true));
    b.selection.click(Source(Ordered, 0), false, true);
    b.group_at(1).unwrap();
    let Item::Group(g) = &b.current()[0] else {
        panic!()
    };
    assert_eq!(names(&g.children), ["a.jpg", "Group_1"]);
}

#[test]
fn batch_append_targets_group_even_when_its_index_shifts() {
    let (_dir, mut b) = ordered_fixture();
    b.project.group(&[], 2..3, "target".into()).unwrap();
    b.place(Source(Ordered, 3), Center(2)).unwrap();
    let Item::Group(g) = &b.current()[1] else {
        panic!()
    };
    assert_eq!(names(&g.children), ["c.jpg", "b.jpg", "d.jpg"]);
    assert!(b.focus == Some(Source(Ordered, 1)));
    assert_eq!(b.selection.len(), 0);
}

#[test]
fn batch_exclusion_and_prepend_refresh_preserve_both_history_endpoints() {
    let (dir, mut b) = fixture();
    b.selection.replace(Pending, [1, 3]);
    b.place(Source(Pending, 3), Gap(Excluded, 0)).unwrap();
    assert_eq!(b.project.excluded(), ["b.jpg", "d.jpg"]);
    assert_eq!(names(b.project.pending()), ["a.jpg", "c.jpg"]);
    std::fs::write(dir.path().join("e.jpg"), []).unwrap();
    b.refresh(ImportSettings {
        prepend: true,
        ..Default::default()
    })
    .unwrap();
    b.step(false);
    assert_eq!(b.selection.items_for(Source(Pending, 2)), [2, 4]);
    assert_eq!(
        names(b.project.pending()),
        ["e.jpg", "a.jpg", "b.jpg", "c.jpg", "d.jpg"]
    );
    b.step(true);
    assert_eq!(b.selection.items_for(Source(Excluded, 0)), [0, 1]);
    b.place(Source(Excluded, 1), Gap(Ordered, 0)).unwrap();
    assert_eq!(names(b.current()), ["b.jpg", "d.jpg"]);
    b.selection.replace(Pending, [0, 2]);
    b.place(Source(Pending, 0), Center(1)).unwrap();
    let Item::Group(g) = &b.current()[1] else {
        panic!()
    };
    assert_eq!(names(&g.children), ["d.jpg", "e.jpg", "c.jpg"]);
}

#[test]
fn mixed_selection_never_partially_moves_to_excluded() {
    let (_dir, mut b) = ordered_fixture();
    b.project.group(&[], 3..4, "group".into()).unwrap();
    b.save().unwrap();
    assert!(b.place(Source(Ordered, 1), Gap(Excluded, 0)).is_err());
    assert_eq!(b.project, b.baseline);
    assert_eq!(b.selection.items_for(Source(Ordered, 1)), [1, 3]);
    assert!(!b.order_dirty && !b.can_step(false));
    b.place(Source(Ordered, 1), Gap(Pending, 0)).unwrap();
    assert_eq!(names(b.project.pending()), ["b.jpg", "group"]);
    let staged = b.project.clone();
    assert!(b.place(Source(Pending, 0), Gap(Excluded, 0)).is_err());
    assert_eq!(b.project, staged);
    assert_eq!(b.selection.items_for(Source(Pending, 0)), [0, 1]);
}

#[test]
fn staging_the_last_subgroup_prunes_empty_parents_and_undo_restores_the_path() {
    let (_dir, mut b) = ordered_fixture();
    for group in ["inner", "middle", "outer"] {
        b.project.group(&[], 0..2, group.into()).unwrap();
    }
    // 移走 wrapper 中唯一的子组后，仍在包含 d.jpg 的 outer 内。
    b.project.group(&[0], 0..1, "wrapper".into()).unwrap();
    b.path = vec![0, 0];
    b.selection.replace(Ordered, [0]);
    b.place(Source(Ordered, 0), Gap(Pending, 0)).unwrap();
    assert_eq!(b.path, [0]);
    assert_eq!(names(b.current()), ["d.jpg"]);
    assert_eq!(names(b.project.pending()), ["middle"]);
    b.step(false);
    assert_eq!(b.path, [0, 0]);
    assert_eq!(names(b.current()), ["middle"]);
    assert!(b.selection.contains(Source(Ordered, 0)));
}

#[test]
fn staged_split_preserves_subgroups_and_one_step_history() {
    let (_dir, mut b) = ordered_fixture();
    b.project.group(&[], 1..3, "inner".into()).unwrap();
    b.project.group(&[], 0..2, "outer".into()).unwrap();
    b.selection.replace(Ordered, [0]);
    b.place(Source(Ordered, 0), Gap(Pending, 0)).unwrap();
    assert!(!b.can_preview_selection());
    b.save().unwrap();
    b.ungroup_pending(0).unwrap();
    assert_eq!(names(b.project.pending()), ["a.jpg", "inner"]);
    assert_eq!(b.selection.items_for(Source(Pending, 0)), [0, 1]);
    assert!(b.can_preview_selection());
    b.step(false);
    assert!(!b.order_dirty);
    assert_eq!(names(b.project.pending()), ["outer"]);
    assert_eq!(b.selection.len(), 1);
    b.step(true);
    assert_eq!(b.selection.len(), 2);
    b.place(Source(Pending, 1), Center(0)).unwrap();
    let Item::Group(g) = &b.current()[0] else {
        panic!()
    };
    assert_eq!(names(&g.children), ["d.jpg", "a.jpg", "inner"]);
}

#[test]
fn open_and_refresh_insert_new_images_without_regrouping_pending() {
    for sorted in [false, true] {
        for prepend in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            for file in ["fig1.jpg", "fig2.jpg", "fig3.jpg", "inside.jpg"] {
                std::fs::write(root.join(file), []).unwrap();
            }
            let mut b = Board::open(root.into(), Default::default()).unwrap();
            b.place(Source(Pending, 3), Gap(Ordered, 0)).unwrap();
            b.group_at(0).unwrap();
            b.project.rename_group(&[0], "gp1".into()).unwrap();
            b.place(Source(Ordered, 0), Gap(Pending, 2)).unwrap();
            if sorted {
                b.project.sort_pending(root, Default::default());
            }
            b.save().unwrap();
            for file in ["fig5.jpg", "fig4.jpg"] {
                std::fs::write(root.join(file), []).unwrap();
            }
            let order = ImportSettings {
                prepend,
                ..Default::default()
            };
            let expected = match (sorted, prepend) {
                (false, false) => [
                    "fig1.jpg", "fig2.jpg", "gp1", "fig3.jpg", "fig4.jpg", "fig5.jpg",
                ],
                (false, true) => [
                    "fig4.jpg", "fig5.jpg", "fig1.jpg", "fig2.jpg", "gp1", "fig3.jpg",
                ],
                (true, false) => [
                    "gp1", "fig1.jpg", "fig2.jpg", "fig3.jpg", "fig4.jpg", "fig5.jpg",
                ],
                (true, true) => [
                    "gp1", "fig4.jpg", "fig5.jpg", "fig1.jpg", "fig2.jpg", "fig3.jpg",
                ],
            };
            let reopened = Board::open(root.into(), order).unwrap();
            b.refresh(order).unwrap();
            for board in [&b, &reopened] {
                assert_eq!(names(board.project.pending()), expected);
            }
            assert!(matches!(
                reopened.tile(reopened.focus.unwrap()),
                Tile::File("fig4.jpg")
            ));
            assert!(!b.reveal);
            b.locate_new();
            assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("fig4.jpg")));
        }
    }
}

#[test]
fn new_first_uses_each_history_states_leading_groups() {
    let (dir, mut b) = fixture();
    b.project
        .move_items(Panel::Pending, &[0, 1], Panel::Ordered(&[]), 0)
        .unwrap();
    b.project.group(&[], 0..2, "G".into()).unwrap();
    b.selection.replace(Ordered, [0]);
    b.place(Source(Ordered, 0), Gap(Pending, 0)).unwrap();
    b.selection.replace(Pending, [0, 2]);
    b.focus = Some(Source(Pending, 0));
    b.ungroup_pending(0).unwrap();
    b.step(false);
    std::fs::write(dir.path().join("new.jpg"), []).unwrap();
    b.refresh(ImportSettings {
        prepend: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        names(b.project.pending()),
        ["G", "new.jpg", "c.jpg", "d.jpg"]
    );
    assert!(b.focus == Some(Source(Pending, 0)));
    assert_eq!(b.selection.items_for(Source(Pending, 0)), [0, 3]);
    b.step(true);
    assert_eq!(
        names(b.project.pending()),
        ["new.jpg", "a.jpg", "b.jpg", "c.jpg", "d.jpg"]
    );
    assert_eq!(b.selection.items_for(Source(Pending, 1)), [1, 2]);
    assert!(b.focus == Some(Source(Pending, 1)));
    b.step(false);
    assert!(b.focus == Some(Source(Pending, 0)));
    assert_eq!(b.selection.items_for(Source(Pending, 0)), [0, 3]);
    b.step(false);
    assert_eq!(names(b.project.pending()), ["new.jpg", "c.jpg", "d.jpg"]);
    b.step(true);
    assert_eq!(b.selection.items_for(Source(Pending, 0)), [0]);
    b.save().unwrap();
    std::fs::write(dir.path().join("next.jpg"), []).unwrap();
    let reopened = Board::open(
        dir.path().into(),
        ImportSettings {
            prepend: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        names(reopened.project.pending()),
        ["G", "next.jpg", "new.jpg", "c.jpg", "d.jpg"]
    );
    assert!(reopened.focus == Some(Source(Pending, 1)));
}

#[test]
fn up_moves_batches_after_the_group_and_only_leaves_when_empty() {
    let (_dir, mut b) = ordered_fixture();
    b.project.group(&[], 0..4, "outer".into()).unwrap();
    b.path.push(0);
    b.place(Source(Ordered, 3), Parent).unwrap();
    assert_eq!(names(b.current()), ["a.jpg", "c.jpg"]);
    assert_eq!(names(b.project.ordered()), ["outer", "b.jpg", "d.jpg"]);
    b.selection.replace(Ordered, [0, 1]);
    b.place(Source(Ordered, 0), Parent).unwrap();
    assert!(b.path.is_empty());
    assert_eq!(names(b.current()), ["a.jpg", "c.jpg", "b.jpg", "d.jpg"]);
    assert_eq!(b.selection.items_for(Source(Ordered, 0)), [0, 1]);
    b.step(false);
    assert_eq!(b.path, [0]);
    b.step(false);
    assert_eq!(b.selection.items_for(Source(Ordered, 1)), [1, 3]);
}

#[test]
fn ungroup_history_retains_both_locations_despite_navigation() {
    let (_dir, mut b) = fixture();
    b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
    b.group_at(0).unwrap();
    b.path.push(0);
    b.place(Source(Pending, 0), Gap(Ordered, 1)).unwrap();
    b.place(Source(Pending, 0), Center(1)).unwrap();
    b.path.push(1);
    b.focus = Some(Source(Ordered, 0));
    b.save().unwrap();
    b.ungroup().unwrap();
    assert_eq!(b.path, [0]);
    assert_eq!(b.current().len(), 3);
    assert!(b.focus == Some(Source(Ordered, 1)));

    // 解组后和撤销后都曾浏览其他位置，不能用当前路径覆盖编辑时的路径。
    b.path.clear();
    b.focus = None;
    b.step(false);
    assert!(!b.order_dirty);
    assert_eq!(b.path, [0, 1]);
    assert!(b.focus == Some(Source(Ordered, 0)) && b.reveal);
    assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("b.jpg")));
    b.path.clear();
    b.focus = None;
    b.step(true);
    assert_eq!(b.path, [0]);
    assert!(b.focus == Some(Source(Ordered, 1)) && b.reveal);
    assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("b.jpg")));
}

#[test]
fn self_drop_is_inert_and_explicit_single_groups_have_unique_names() {
    let (_dir, mut b) = fixture();
    for i in 0..2 {
        b.place(Source(Pending, 0), Gap(Ordered, i)).unwrap();
    }
    b.save().unwrap();
    let steps = b.undo.len();
    b.place(Source(Ordered, 0), Center(0)).unwrap();
    assert_eq!(b.undo.len(), steps);
    assert!(!b.order_dirty);
    b.group_at(0).unwrap();
    b.group_at(1).unwrap();
    for i in 0..2 {
        b.path = vec![i];
        assert_eq!(b.group_name(), format!("Group_{}", i + 1));
        assert_eq!(b.current().len(), 1);
    }
}

#[test]
fn inverse_edits_cancel_autosave_even_with_compact_json() {
    let (dir, original) = fixture();
    let record = dir.path().join(crate::project::RECORD);
    let compact = serde_json::to_vec(&original.project).unwrap();
    std::fs::write(&record, &compact).unwrap();
    let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
    b.place(Source(Pending, 1), Gap(Excluded, 0)).unwrap();
    assert!(b.order_dirty && b.deadline.is_some());
    b.place(Source(Excluded, 0), Gap(Pending, 1)).unwrap();
    assert!(!b.order_dirty && b.deadline.is_none());
    b.step(false);
    assert!(b.order_dirty && b.deadline.is_some());
    b.step(true);
    assert!(!b.order_dirty && b.deadline.is_none());
    assert_eq!(std::fs::read(record).unwrap(), compact);
}

#[test]
fn refresh_of_unsaved_folder_only_sorts_new_files_and_keeps_history() {
    let (dir, mut b) = fixture();
    b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
    let descending = ImportSettings {
        descending: true,
        ..Default::default()
    };
    b.refresh(descending).unwrap();
    assert_eq!(names(b.project.pending()), ["b.jpg", "c.jpg", "d.jpg"]);
    assert!(b.new_files.is_empty());
    for name in ["e.jpg", "f.jpg"] {
        std::fs::write(dir.path().join(name), []).unwrap();
    }
    b.refresh(descending).unwrap();
    assert_eq!(
        names(b.project.pending()),
        ["b.jpg", "c.jpg", "d.jpg", "f.jpg", "e.jpg"]
    );
    assert!(b.focus.is_none() && !b.reveal);
    b.locate_new();
    assert!(b.focus == Some(Source(Pending, 3)) && b.reveal);
    assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("a.jpg")));
    b.step(false);
    assert_eq!(
        names(b.project.pending()),
        ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "f.jpg", "e.jpg"]
    );
    assert!(!dir.path().join(crate::project::RECORD).exists());
}

#[test]
fn selection_survives_prepend_and_undo_without_marking_project_dirty() {
    let (dir, mut b) = fixture();
    b.save().unwrap();
    b.selection.replace(Pending, [0, 2]);
    assert!(!b.order_dirty && b.deadline.is_none() && !b.can_step(false));
    b.place(Source(Pending, 1), Gap(Ordered, 0)).unwrap();
    b.step(false);
    assert!(b.selection.contains(Source(Pending, 2)));
    std::fs::write(dir.path().join("e.jpg"), []).unwrap();
    b.refresh(ImportSettings {
        prepend: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(b.selection.len(), 2);
    assert!(b.selection.contains(Source(Pending, 1)));
    assert!(b.selection.contains(Source(Pending, 3)));
    b.step(true);
    assert_eq!(b.selection.len(), 0);
    b.step(false);
    assert!(b.selection.contains(Source(Pending, 3)));
    assert!(matches!(b.tile(Source(Pending, 3)), Tile::File("c.jpg")));
}

#[test]
fn prepend_refresh_keeps_pending_focus_and_existing_exclusions() {
    let (dir, mut b) = fixture();
    b.place(Source(Pending, 0), Gap(Excluded, 0)).unwrap();
    b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
    b.focus = Some(Source(Pending, 1));
    b.group_at(0).unwrap();
    b.step(false);
    for name in ["x2.jpg", "x10.jpg"] {
        std::fs::write(dir.path().join(name), []).unwrap();
    }
    b.refresh(ImportSettings {
        prepend: true,
        descending: true,
        ..Default::default()
    })
    .unwrap();
    b.step(true);
    assert!(b.focus == Some(Source(Ordered, 0)));
    b.step(false);
    assert_eq!(
        names(b.project.pending()),
        ["x10.jpg", "x2.jpg", "c.jpg", "d.jpg"]
    );
    assert_eq!(b.project.excluded(), ["a.jpg"]);
    assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("d.jpg")));
}

#[test]
fn drag_save_and_reopen_with_new_and_missing_files() {
    let (dir, mut b) = fixture();
    b.place(Source(Pending, 1), Gap(Ordered, 0)).unwrap();
    b.place(Source(Pending, 0), Center(0)).unwrap();
    b.place(Source(Pending, 0), Center(0)).unwrap();
    b.place(Source(Pending, 0), Gap(Excluded, 0)).unwrap();
    b.project.save(&b.dir).unwrap();
    std::fs::rename(dir.path().join("b.jpg"), dir.path().join("new.jpg")).unwrap();
    let mut reopened = Board::open(b.dir.clone(), Default::default()).unwrap();
    assert_eq!(reopened.project.ordered(), b.project.ordered());
    assert_eq!(reopened.project.excluded(), ["d.jpg"]);
    assert_eq!(names(reopened.project.pending()), ["new.jpg"]);
    assert!(reopened.missing.contains("b.jpg"));
    reopened.path.push(0);
    assert!(matches!(
        reopened.tile(Source(Ordered, 0)),
        Tile::File("b.jpg")
    ));
    reopened.place(Source(Ordered, 0), Parent).unwrap();
    assert_eq!(reopened.path, [0]);
    assert_eq!(reopened.current().len(), 2);
    reopened.path.pop();
    assert!(matches!(
        reopened.tile(Source(Ordered, 1)),
        Tile::File("b.jpg")
    ));
}

#[test]
fn move_out_keeps_group_until_last_item_and_history_restores_both_levels() {
    let (_dir, mut b) = fixture();
    b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
    b.place(Source(Pending, 0), Center(0)).unwrap();
    b.group_at(0).unwrap();
    b.path = vec![0, 0];
    b.place(Source(Ordered, 0), Parent).unwrap();
    assert_eq!(b.path, [0, 0]);
    assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("b.jpg")));
    b.place(Source(Ordered, 0), Parent).unwrap();
    assert_eq!(b.path, [0]);
    assert!(b.focus == Some(Source(Ordered, 0)) && b.reveal);
    assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("b.jpg")));
    assert!(matches!(b.tile(Source(Ordered, 1)), Tile::File("a.jpg")));
    b.step(false);
    assert_eq!(b.path, [0, 0]);
    b.step(true);
    assert_eq!(b.path, [0]);
    assert_eq!(b.current().len(), 2);
}

#[test]
fn pruning_uses_surviving_ancestor_even_if_a_sibling_takes_the_vacated_index() {
    for lane in [Pending, Excluded] {
        let (_dir, mut b) = fixture();
        b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
        b.group_at(0).unwrap();
        b.path.push(0);
        b.group_at(0).unwrap();
        b.group_at(0).unwrap();
        b.place(Source(Pending, 0), Gap(Ordered, 1)).unwrap();
        b.group_at(1).unwrap();
        b.path.extend([0, 0]);
        b.place(Source(Ordered, 0), Gap(lane, 0)).unwrap();
        assert_eq!(b.path, [0]);
        assert!(matches!(b.tile(Source(Ordered, 0)), Tile::Folder(_)));
        assert!(matches!(b.tile(Source(lane, 0)), Tile::File("a.jpg")));
        b.step(false);
        assert_eq!(b.path, [0, 0, 0]);
        assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("a.jpg")));
    }
}

#[test]
fn reorder_and_group_forward_then_remove_last_child() {
    let (_dir, mut b) = fixture();
    for i in 0..4 {
        b.place(Source(Pending, 0), Gap(Ordered, i)).unwrap();
    }
    b.place(Source(Ordered, 0), Gap(Ordered, 3)).unwrap();
    assert!(matches!(b.tile(Source(Ordered, 2)), Tile::File("a.jpg")));
    b.place(Source(Ordered, 0), Center(1)).unwrap();
    b.path.push(0);
    assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("c.jpg")));
    assert!(matches!(b.tile(Source(Ordered, 1)), Tile::File("b.jpg")));
    for _ in 0..2 {
        b.place(Source(Ordered, 0), Gap(Pending, 0)).unwrap();
    }
    assert!(b.path.is_empty());
    assert_eq!(names(b.project.pending()), ["b.jpg", "c.jpg"]);
    assert_eq!(b.current().len(), 2);
}

mod history_tests {
    use super::*;
    use std::fs;

    #[test]
    fn refresh_preserves_history_and_new_files() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["x2.jpg", "x10.jpg"] {
            fs::write(dir.path().join(name), []).unwrap();
        }
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.save().unwrap();
        b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
            .unwrap();
        b.step(false);
        assert!(!b.order_dirty);
        b.step(true);
        assert_eq!(b.current().len(), 1);
        fs::write(dir.path().join("new.png"), []).unwrap();
        b.refresh(Default::default()).unwrap();
        b.step(false);
        assert_eq!(names(b.project.pending()), ["x2.jpg", "x10.jpg", "new.png"]);
        b.step(true);
        assert_eq!(names(b.project.pending()), ["x10.jpg", "new.png"]);
        b.step(false);
        b.edit(|b| {
            b.project.sort_pending(&b.dir, Default::default());
            Ok(())
        })
        .unwrap();
        assert!(!b.can_step(true));
        b.step(false);
        assert_eq!(names(b.project.pending()), ["x2.jpg", "x10.jpg", "new.png"]);
    }

    #[test]
    fn external_change_blocks_save_and_preserves_disk() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.png"), []).unwrap();
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.save().unwrap();
        b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
            .unwrap();
        Project::default().save(dir.path()).unwrap();
        assert!(b.save().is_err());
        assert!(b.order_dirty);
        assert!(b.deadline.is_none());
        assert_eq!(Project::load(dir.path()).unwrap(), Project::default());
    }

    #[test]
    fn import_choice_survives_discard_and_is_independent_of_old_project_rules() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = Project::default();
        old.import_settings.descending = true;
        old.save(dir.path()).unwrap();
        for name in ["x2.jpg", "x10.jpg"] {
            fs::write(dir.path().join(name), []).unwrap();
        }
        let settings = ImportSettings {
            descending: true,
            ..Default::default()
        };
        let normal = Board::open(dir.path().into(), Default::default()).unwrap();
        let custom = Board::open(dir.path().into(), settings).unwrap();
        assert_eq!(names(normal.project.pending()), ["x2.jpg", "x10.jpg"]);
        assert_eq!(names(custom.project.pending()), ["x10.jpg", "x2.jpg"]);
    }
}

mod recursive_history {
    use super::*;
    use std::fs;

    #[test]
    fn refresh_shifts_group_and_file_positions_on_both_history_branches() {
        for prepend in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            fs::create_dir(root.join("folder")).unwrap();
            for name in ["a.jpg", "b.jpg", "folder/a.jpg", "folder/b.jpg"] {
                fs::write(root.join(name), []).unwrap();
            }
            let order = ImportSettings {
                prepend,
                ..Default::default()
            };
            let mut board = Board::open(root.into(), order).unwrap();
            let options = ScanOptions {
                depth: 1,
                ..Default::default()
            };
            let plan = board.project.plan_scan(root, order, options).unwrap();
            assert_eq!(board.project.pending().len(), 2);
            board.apply_scan(plan, false);
            assert_eq!(board.project.pending().len(), 3);
            assert_eq!(board.unsaved().imported, 4);
            assert!(board.scan_changed() && !board.can_step(false));
            board.save().unwrap();
            board.selection.replace(Lane::Pending, [0, 2]);
            board.focus = Some(Source(Lane::Pending, 2));
            board
                .place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
                .unwrap();
            board.step(false);
            fs::write(root.join("folder/x.jpg"), []).unwrap();
            fs::write(root.join("c.jpg"), []).unwrap();
            board.refresh(order).unwrap();
            let before = board.project.clone();
            assert_eq!(before.pending().len(), 5);
            assert_eq!(board.unsaved().order, OrderChange::Unchanged);
            let expected = if prepend { [1, 4] } else { [0, 3] };
            assert_eq!(board.selection.indices().collect::<Vec<_>>(), expected);
            board.step(true);
            assert_eq!(board.current().len(), 2);
            assert_eq!(board.project.pending().len(), 3);
            fs::write(root.join("folder/y.jpg"), []).unwrap();
            board.refresh(order).unwrap();
            assert_eq!(board.unsaved().order, OrderChange::Undo(1));
            board.step(false);
            assert_eq!(board.unsaved().order, OrderChange::Unchanged);
            assert_eq!(board.project.pending().len(), 6);
            let expected = if prepend { [2, 5] } else { [0, 4] };
            assert_eq!(board.selection.indices().collect::<Vec<_>>(), expected);
            assert!(board.focus == Some(Source(Lane::Pending, expected[1])));
            assert!(
                board
                    .project
                    .pending()
                    .iter()
                    .any(|i| matches!(i,Item::Group(g) if g.name=="folder_new_2"))
            );
            board.step(true);
            board.save().unwrap();
            let reopened = Board::open(root.into(), order).unwrap();
            assert_eq!(reopened.project, board.project);
            assert!(reopened.new_files.is_empty() && !reopened.has_changes());
        }
    }

    #[test]
    fn depth_only_change_is_a_setting_and_does_not_trigger_autosave() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.save().unwrap();
        let opts = ScanOptions {
            depth: 3,
            ..Default::default()
        };
        let plan = b
            .project
            .plan_scan(dir.path(), Default::default(), opts)
            .unwrap();
        b.apply_scan(plan, false);
        assert!(b.scan_changed() && b.has_changes());
        assert!(!b.order_dirty && b.deadline.is_none() && !b.can_step(false));
        b.save().unwrap();
        assert_eq!(Project::open(dir.path()).unwrap().0.scan_options(), opts);
    }
}

#[test]
#[ignore = "10,000 recorded paths, 40 edits, 40 undos and 40 redos in an isolated test process"]
fn measure_large_history() {
    let dir = tempfile::tempdir().unwrap();
    let files: Vec<_> = (0..10_000)
        .map(|i| format!("test_album_2026_sample_image_{i:05}.jpg"))
        .collect();
    let record = serde_json::json!({"version":1,"ordered":[],"pending":files,"excluded":[]});
    std::fs::write(dir.path().join(crate::project::RECORD), record.to_string()).unwrap();
    drop(record);
    let mut board = Board::open(dir.path().into(), Default::default()).unwrap();
    let started = Instant::now();
    for i in 0..40 {
        board
            .place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, i))
            .unwrap();
    }
    eprintln!("40 edits: {:?}", started.elapsed());
    assert_eq!(board.undo.len(), 40);
    assert_eq!(board.unsaved().order, OrderChange::Undo(40));
    let started = Instant::now();
    for _ in 0..40 {
        board.step(false);
    }
    assert_eq!(board.project, board.baseline);
    assert!(!board.order_dirty);
    for _ in 0..40 {
        board.step(true);
    }
    assert_eq!(board.project.ordered().len(), 40);
    assert_eq!(board.project.pending().len(), 9960);
    eprintln!("40 undos + 40 redos: {:?}", started.elapsed());
}

#[test]
fn equal_references_do_not_dirty_the_board_and_moving_one_restores_exact_positions() {
    let dir = tempfile::tempdir().unwrap();
    let project: Project = crate::project::Project::from_json(
        br#"{
        "version":5,"ordered":[{"type":"image","file":"a.jpg"},{"type":"image","file":"a.jpg"}],
        "pending":["a.jpg","b.jpg"],"excluded":[]
    }"#,
    )
    .unwrap();
    let mut b = Board::snapshot(
        dir.path().into(),
        Record::Default {
            target: RecordTarget::default_in(dir.path()),
            saved: None,
        },
        project.clone(),
    );
    b.edit(|b| {
        b.project
            .move_item(Panel::Ordered(&[]), 0, Panel::Ordered(&[]), 1)
    })
    .unwrap();
    assert!(!b.has_changes() && !b.can_step(false) && b.deadline.is_none());
    b.place(Source(Ordered, 1), Gap(Pending, 2)).unwrap();
    assert!(b.has_changes() && b.can_step(false));
    let moved = b.project.clone();
    assert_eq!(names(moved.ordered()), ["a.jpg"]);
    assert_eq!(names(moved.pending()), ["a.jpg", "b.jpg", "a.jpg"]);
    b.step(false);
    assert_eq!(b.project, project);
    assert!(!b.has_changes() && !b.can_step(false) && b.can_step(true));
    b.step(true);
    assert_eq!(b.project, moved);
    assert!(b.has_changes());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn exclusion_across_nested_and_staged_groups_restores_navigation_and_exact_history() {
    use crate::project::ExclusionScope::{AllPositions, DraggedOnly};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = Project::from_json(
        br#"{
        "version":5,
        "ordered":[
            {"type":"group","name":"same","children":[{"type":"image","file":"a.jpg"}]},
            {"type":"group","name":"same","children":[
                {"type":"group","name":"nested","children":[{"type":"image","file":"a.jpg"}]},
                {"type":"image","file":"b.jpg"}]}],
        "pending":[
            {"type":"group","name":"same","children":[{"type":"image","file":"a.jpg"}]},
            {"type":"image","file":"a.jpg"},
            {"type":"image","file":"keep.png"}],
        "excluded":["x.png","y.png"]
    }"#,
    )
    .unwrap();
    original.save(root).unwrap();
    let mut b = Board::open(root.into(), Default::default()).unwrap();
    let missing = b.missing.clone();
    b.path = vec![1, 0];
    b.selection.replace(Ordered, [0]);
    b.focus = Some(Source(Ordered, 0));
    b.resolve_exclusion(Source(Ordered, 0), 1, DraggedOnly)
        .unwrap();
    assert_eq!(b.path, [1]);
    assert_eq!(names(b.current()), ["b.jpg"]);
    assert_eq!(b.reference_count("a.jpg"), 3);
    assert_eq!(b.project.excluded(), ["x.png", "y.png"]);
    b.step(false);
    assert_eq!(b.project, original);
    assert_eq!(b.path, [1, 0]);
    assert!(b.focus == Some(Source(Ordered, 0)));
    assert!(b.selection.contains(Source(Ordered, 0)));
    assert!(!b.has_changes() && !b.can_step(false));

    b.selection.replace(Pending, [1]);
    b.focus = Some(Source(Pending, 1));
    b.resolve_exclusion(Source(Pending, 1), 1, AllPositions)
        .unwrap();
    assert_eq!(b.path, [0]);
    assert_eq!(names(b.current()), ["b.jpg"]);
    assert_eq!(names(b.project.pending()), ["keep.png"]);
    assert_eq!(b.project.excluded(), ["x.png", "a.jpg", "y.png"]);
    assert!(b.selection.contains(Source(Excluded, 1)));
    assert!(b.focus.is_none() && !b.can_step(true));
    assert_eq!(b.missing, missing);
    assert_eq!(serde_json::to_value(&b.project).unwrap()["version"], 1);
    let after = b.project.clone();
    b.save().unwrap();
    assert_eq!(Project::open(root).unwrap().0, after);
    b.step(false);
    assert!(b.has_changes() && !b.can_step(false));
    assert_eq!(b.project, original);
    assert_eq!(b.path, [1, 0]);
    assert!(b.selection.contains(Source(Pending, 1)));
    assert!(b.focus == Some(Source(Pending, 1)));
    assert_eq!(b.reference_count("a.jpg"), 4);
    b.step(true);
    assert!(!b.has_changes());
    assert_eq!(b.path, [0]);
    assert_eq!(b.project, after);
    assert_eq!(b.missing, missing);
}

#[test]
fn exclusion_keeps_unrelated_repeats_and_refresh_extends_both_history_states() {
    use crate::project::ExclusionScope::AllPositions;
    let (dir, mut b) = fixture();
    b.edit_references(Source(Pending, 0), ReferenceEdit::Duplicate)
        .unwrap();
    b.edit_references(Source(Pending, 2), ReferenceEdit::Duplicate)
        .unwrap();
    b.save().unwrap();
    b.selection.replace(Pending, [0, 1, 4]);
    b.resolve_exclusion(Source(Pending, 0), 0, AllPositions)
        .unwrap();
    assert_eq!(b.project.excluded(), ["a.jpg", "c.jpg"]);
    assert_eq!(names(b.project.pending()), ["b.jpg", "b.jpg", "d.jpg"]);
    assert!(b.project.has_repeated_references());
    b.step(false);
    std::fs::write(dir.path().join("new.jpg"), []).unwrap();
    b.refresh(ImportSettings {
        prepend: true,
        ..Default::default()
    })
    .unwrap();
    assert!(b.selection.indices().eq([1, 2, 5]));
    let refreshed = b.project.clone();
    b.step(true);
    assert_eq!(
        names(b.project.pending()),
        ["new.jpg", "b.jpg", "b.jpg", "d.jpg"]
    );
    assert_eq!(b.project.excluded(), ["a.jpg", "c.jpg"]);
    b.step(false);
    assert_eq!(b.project, refreshed);
    assert!(b.selection.indices().eq([1, 2, 5]));
}

#[test]
fn excluding_in_an_album_preserves_membership_and_the_separate_root_order() {
    use crate::project::{ExclusionScope::AllPositions, RECORD};
    let (dir, mut root) = fixture();
    root.edit_references(Source(Pending, 0), ReferenceEdit::Duplicate)
        .unwrap();
    root.save().unwrap();
    let original = std::fs::read(dir.path().join(RECORD)).unwrap();
    let kind = ProjectKind::Album(AlbumSource::Root(ProjectId::Default));
    let named = NamedProject::create(dir.path(), "Album", kind, root.project.clone()).unwrap();
    let mut album = Board::created(named, HashSet::new());
    album
        .resolve_exclusion(Source(Pending, 0), 0, AllPositions)
        .unwrap();
    album.save().unwrap();
    let mut reopened = Board::read_named(
        dir.path().into(),
        album.id(),
        Default::default(),
        &Default::default(),
    )
    .unwrap();
    assert_eq!(reopened.project.excluded(), ["a.jpg"]);
    assert_eq!(
        reopened
            .project
            .references(dir.path())
            .unwrap()
            .resource_count(),
        4
    );
    reopened
        .place(Source(Excluded, 0), Gap(Pending, 0))
        .unwrap();
    assert_eq!(
        names(reopened.project.pending()),
        ["a.jpg", "b.jpg", "c.jpg", "d.jpg"]
    );
    assert_eq!(root.reference_count("a.jpg"), 2);
    assert_eq!(std::fs::read(dir.path().join(RECORD)).unwrap(), original);
    assert!(dir.path().join("a.jpg").is_file());
}
