use super::{Changes, Error, Item, Panel::*, Project, RECORD};
use std::fs;
use tempfile::tempdir;

fn sample() -> Project {
    let mut p = Project::from_json(
        br#"{"version":1,"ordered":[],"pending":["a.png","b.png","c.png","d.png"],"excluded":[]}"#,
    )
    .unwrap();
    for i in 0..4 {
        p.move_item(Pending, 0, Ordered(&[]), i).unwrap();
    }
    p
}

fn image(file: &str) -> Item {
    Item::Image { file: file.into() }
}

#[test]
fn first_open_is_read_only_and_nonrecursive() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    for file in ["图 片.JPEG", "a.png", "b.JPG", "notes.txt"] {
        fs::write(dir.join(file), b"").unwrap();
    }
    fs::create_dir(dir.join("album.png")).unwrap();
    fs::write(dir.join("album.png/nested.png"), b"").unwrap();
    let (mut p, changes) = Project::open(dir).unwrap();
    assert_eq!(p.pending(), ["a.png", "b.JPG", "图 片.JPEG"].map(image));
    assert_eq!(changes.added, ["a.png", "b.JPG", "图 片.JPEG"]);
    assert_eq!(p.refresh(dir).unwrap(), Changes::default());
    assert!(!dir.join(RECORD).exists());
}

#[test]
fn restore_nested_order_and_detect_changes() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    let mut p = sample();
    p.group(&[], 0..2, "内层".into()).unwrap();
    p.group(&[], 0..2, "外层".into()).unwrap();
    p.rename_group(&[0, 0], "子组".into()).unwrap();
    p.move_item(Ordered(&[]), 1, Excluded, 0).unwrap();
    p.export_pattern = Some("a2b3".into());
    p.save(dir).unwrap();
    for name in ["a.png", "c.png", "d.png", "new.png"] {
        fs::write(dir.join(name), b"original").unwrap();
    }
    let (mut loaded, changes) = Project::open(dir).unwrap();
    assert_eq!(changes.added, ["new.png"]);
    assert_eq!(changes.missing, ["b.png"]);
    assert_eq!(loaded.ordered(), p.ordered());
    assert_eq!(loaded.excluded(), ["d.png"]);
    assert_eq!(loaded.pending(), ["new.png"].map(image));
    fs::write(dir.join("b.png"), b"").unwrap();
    assert_eq!(loaded.refresh(dir).unwrap(), Changes::default());
    loaded.save(dir).unwrap();
    assert_eq!(Project::open(dir).unwrap().0, loaded);
    assert_eq!(fs::read(dir.join("a.png")).unwrap(), b"original");
}

#[test]
fn reorder_and_transfer_between_panels() {
    let mut p = sample();
    p.move_item(Ordered(&[]), 0, Ordered(&[]), 3).unwrap();
    assert_eq!(p.ordered()[3], image("a.png"));
    p.move_item(Ordered(&[]), 0, Excluded, 0).unwrap();
    p.move_item(Excluded, 0, Pending, 0).unwrap();
    assert_eq!(p.pending(), ["b.png"].map(image));
    assert!(p.excluded().is_empty());
    p.move_item(Pending, 0, Ordered(&[]), 1).unwrap();
    assert_eq!(
        p.ordered(),
        [
            image("c.png"),
            image("b.png"),
            image("d.png"),
            image("a.png")
        ]
    );
}

#[test]
fn move_into_later_sibling_then_ungroup() {
    let mut p = sample();
    p.group(&[], 1..3, "组".into()).unwrap();
    p.move_item(Ordered(&[]), 0, Ordered(&[1]), 0).unwrap();
    p.ungroup(&[], 0).unwrap();
    assert_eq!(p, sample());
}

#[test]
fn moving_last_child_prunes_empty_ancestors() {
    let mut p = sample();
    for _ in 0..2 {
        p.group(&[], 0..1, "组".into()).unwrap();
    }
    p.move_item(Ordered(&[0, 0]), 0, Pending, 0).unwrap();
    assert_eq!(p.pending(), ["a.png"].map(image));
    assert_eq!(p.ordered().len(), 3);
    assert_eq!(p.ordered()[0], image("b.png"));
}

#[test]
fn invalid_edits_do_not_change_project() {
    let mut p = sample();
    p.group(&[], 0..2, "组".into()).unwrap();
    let before = p.clone();
    assert!(p.move_item(Ordered(&[]), 0, Ordered(&[0]), 0).is_err());
    assert!(p.move_item(Ordered(&[]), 0, Excluded, 0).is_err());
    assert!(p.move_item(Ordered(&[0]), 1, Excluded, 1).is_err());
    assert!(p.rename_group(&[0], " ".into()).is_err());
    assert!(p.group(&[], 0..9, "组".into()).is_err());
    assert!(p.ungroup(&[], 2).is_err());
    assert_eq!(p, before);
}

#[test]
fn validate_records() {
    let mut json = serde_json::json!({"version":1,"ordered":[{"type":"image","file":"a.png"}],"pending":["a.png"],"excluded":[]});
    let parse = |v: &serde_json::Value| Project::from_json(v.to_string().as_bytes());
    assert!(matches!(parse(&json), Err(Error::Duplicate(_))));
    json["pending"][0] = "../outside.png".into();
    assert!(matches!(parse(&json), Err(Error::File(_))));
    json["version"] = 3.into();
    assert!(matches!(parse(&json), Err(Error::Version(3))));
}

#[test]
fn backup_survives_repeated_save_and_corrupt_record() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    let mut p = sample();
    p.save(dir).unwrap();
    let original = fs::read(dir.join(RECORD)).unwrap();
    p.group(&[], 0..2, "组".into()).unwrap();
    p.save(dir).unwrap();
    p.save(dir).unwrap();
    fs::write(dir.join(RECORD), b"{").unwrap();
    assert!(Project::open(dir).is_err());
    assert!(p.save(dir).is_err());
    assert_eq!(fs::read(dir.join(RECORD)).unwrap(), b"{");
    assert_eq!(
        fs::read(dir.join(".image_sorter.json.bak")).unwrap(),
        original
    );
}

#[test]
fn depth_limit_round_trips() {
    let mut p = sample();
    for _ in 0..32 {
        p.group(&[], 0..1, "组".into()).unwrap();
    }
    assert!(matches!(p.group(&[], 0..1, "组".into()), Err(Error::Group)));
    assert_eq!(
        Project::from_json(&serde_json::to_vec(&p).unwrap()).unwrap(),
        p
    );
}

#[test]
fn import_rules_apply_only_to_new_files() {
    use super::{ImportSettings, SortBy};
    let temp = tempdir().unwrap();
    let dir = temp.path();
    for file in ["image10.png", "image2.png", "image1.png", "image3.png"] {
        fs::write(dir.join(file), []).unwrap();
    }
    let (mut p, changes) = Project::open(dir).unwrap();
    assert_eq!(
        changes.added,
        ["image1.png", "image2.png", "image3.png", "image10.png"]
    );
    p.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
    p.move_item(Pending, 1, Excluded, 0).unwrap();
    p.move_item(Pending, 1, Pending, 0).unwrap();
    p.import_settings = ImportSettings {
        by: SortBy::Size,
        descending: true,
        prepend: true,
    };
    p.save(dir).unwrap();
    fs::write(dir.join("a.JPG"), [0]).unwrap();
    fs::write(dir.join("b.png"), [0; 32]).unwrap();
    let (mut q, changes) = Project::open(dir).unwrap();
    assert_eq!(changes.added, ["b.png", "a.JPG"]);
    assert_eq!(
        q.pending(),
        ["b.png", "a.JPG", "image10.png", "image2.png"].map(image)
    );
    assert_eq!(q.ordered(), p.ordered());
    assert_eq!(q.excluded(), p.excluded());
    q.sort_pending(
        dir,
        ImportSettings {
            by: SortBy::Extension,
            ..Default::default()
        },
    );
    assert_eq!(
        q.pending(),
        ["a.JPG", "b.png", "image2.png", "image10.png"].map(image)
    );
    assert_eq!(q.import_settings, p.import_settings);
    assert_eq!(q.refresh(dir).unwrap(), Changes::default());
}

#[test]
fn timestamps_have_deterministic_ties_and_missing_last() {
    use super::{ImportSettings, SortBy};
    use std::time::{Duration, UNIX_EPOCH};
    let temp = tempdir().unwrap();
    let dir = temp.path();
    for (name, seconds) in [
        ("a.png", 200),
        ("x2.jpg", 300),
        ("x10.jpg", 300),
        ("missing.png", 400),
    ] {
        fs::File::create(dir.join(name))
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }
    let (mut p, _) = Project::open(dir).unwrap();
    fs::rename(dir.join("missing.png"), dir.join("hidden")).unwrap();
    for by in [SortBy::Created, SortBy::Modified] {
        p.sort_pending(
            dir,
            ImportSettings {
                by,
                descending: true,
                prepend: false,
            },
        );
        assert_eq!(p.pending().last().unwrap(), &image("missing.png"));
    }
    assert_eq!(
        p.pending(),
        ["x2.jpg", "x10.jpg", "a.png", "missing.png"].map(image)
    );
}

#[test]
fn invalid_batches_and_recursive_moves_leave_the_tree_intact() {
    let mut p = sample();
    p.group(&[], 2..3, "target".into()).unwrap();
    let original = p.clone();
    for indices in [&[][..], &[1, 1], &[3, 1], &[1, 4]] {
        assert!(p.move_items(Ordered(&[]), indices, Excluded, 0).is_err());
        assert!(p.group_items(&[], indices, "new".into()).is_err());
        assert_eq!(p, original);
    }
    assert!(
        p.move_items(Ordered(&[]), &[0, 2], Ordered(&[2]), 0)
            .is_err()
    );
    assert_eq!(p, original);
    p.move_items(Ordered(&[]), &[0, 1], Ordered(&[2]), 1)
        .unwrap();
    let Item::Group(g) = &p.ordered()[0] else {
        panic!()
    };
    assert_eq!(g.children, [image("c.png"), image("a.png"), image("b.png")]);
}

#[test]
fn staged_tree_round_trips_without_reimport_or_export_and_restores_v1() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for file in ["a.png", "b.png", "c.png", "d.png"] {
        fs::write(root.join(file), []).unwrap();
    }
    let mut p = sample();
    p.group(&[], 1..3, "inner".into()).unwrap();
    p.group(&[], 0..2, "暂存".into()).unwrap();
    let initial = p.clone();
    p.save(root).unwrap();
    let v1 = fs::read(root.join(RECORD)).unwrap();
    p.move_item(Ordered(&[]), 0, Pending, 0).unwrap();
    p.save(root).unwrap();
    assert_eq!(fs::read(root.join(".image_sorter.json.bak")).unwrap(), v1);
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join(RECORD)).unwrap()).unwrap();
    assert_eq!(json["version"], 2);
    assert_eq!(json["pending"][0]["children"][1]["name"], "inner");
    let (mut loaded, changes) = Project::open(root).unwrap();
    assert_eq!(changes, Changes::default());
    assert_eq!(loaded, p);
    fs::remove_file(root.join("c.png")).unwrap();
    assert_eq!(loaded.refresh(root).unwrap().missing, ["c.png"]);
    let plan = super::export::Plan::new(&loaded, root, &root.join("out"), "a1b1").unwrap();
    assert_eq!(plan.entries().len(), 1);
    assert_eq!(plan.entries()[0].source, "d.png");
    loaded.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
    assert_eq!(loaded, initial);
    loaded.save(root).unwrap();
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), v1);
}

#[test]
fn sort_pending_keeps_staged_groups_in_order_and_sorts_only_loose_files() {
    let dir = tempdir().unwrap();
    let mut p = sample();
    p.group(&[], 0..1, "A".into()).unwrap();
    p.group(&[], 2..3, "Z".into()).unwrap();
    let z = p.ordered()[2].clone();
    let a = p.ordered()[0].clone();
    p.move_items(Ordered(&[]), &[0, 1, 2, 3], Pending, 0)
        .unwrap();
    p.move_item(Pending, 0, Pending, 3).unwrap();
    p.sort_pending(
        dir.path(),
        super::ImportSettings {
            descending: true,
            ..Default::default()
        },
    );
    assert_eq!(
        p.pending(),
        [z.clone(), a.clone(), image("d.png"), image("b.png")]
    );
    p.sort_pending(dir.path(), Default::default());
    assert_eq!(p.pending(), [z, a, image("b.png"), image("d.png")]);
    let old = p.clone();
    assert!(p.ungroup_pending(3).is_err());
    assert_eq!(p, old);
}

#[test]
fn staged_record_checks_duplicate_files_empty_groups_and_schema() {
    let mut project = sample();
    project.group(&[], 1..3, "group".into()).unwrap();
    project.move_item(Ordered(&[]), 1, Pending, 0).unwrap();
    let mut json = serde_json::to_value(project).unwrap();
    let parse = |v: &serde_json::Value| Project::from_json(v.to_string().as_bytes());
    json["version"] = 1.into();
    assert!(parse(&json).is_err());
    json["version"] = 2.into();
    json["pending"][0]["children"][0]["file"] = "a.png".into();
    assert!(matches!(parse(&json), Err(Error::Duplicate(_))));
    json["pending"][0]["children"] = serde_json::json!([]);
    assert!(matches!(parse(&json), Err(Error::Group)));
}

fn recursive(depth: u8) -> super::ScanOptions {
    super::ScanOptions {
        depth,
        ..Default::default()
    }
}

fn group_item(name: &str, children: Vec<Item>) -> Item {
    Item::Group(super::Group {
        name: name.into(),
        children,
    })
}

#[test]
fn recursion_depth_reopen_and_moved_files_respect_parent_order() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("甲/子")).unwrap();
    fs::create_dir(root.join("乙")).unwrap();
    for file in ["same.jpg", "甲/same.jpg", "乙/same.jpg", "甲/子/a.jpg"] {
        fs::write(root.join(file), file).unwrap();
    }
    let (mut p, _) = Project::open(root).unwrap();
    p.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
    p.save(root).unwrap();
    let changes = p
        .refresh_with_options(root, Default::default(), recursive(1))
        .unwrap();
    assert_eq!(changes.added, ["乙/same.jpg", "甲/same.jpg"]);
    assert_eq!(p.pending().len(), 2);
    assert_eq!(p.ordered(), [image("same.jpg")]);
    p.move_item(Pending, 1, Ordered(&[]), 1).unwrap();
    p.rename_group(&[1], "Travel".into()).unwrap();
    p.save(root).unwrap();
    assert_eq!(serde_json::to_value(&p).unwrap()["version"], 3);
    let (mut q, changes) = Project::open(root).unwrap();
    assert_eq!(q, p);
    assert_eq!(changes, Changes::default());
    fs::write(root.join("甲/2.png"), []).unwrap();
    fs::write(root.join("甲/10.png"), []).unwrap();
    fs::rename(root.join("乙/same.jpg"), root.join("甲/other.jpg")).unwrap();
    let changes = q
        .refresh_with_options(root, Default::default(), recursive(2))
        .unwrap();
    assert_eq!(changes.missing, ["乙/same.jpg"]);
    assert_eq!(
        changes.added,
        ["甲/子/a.jpg", "甲/2.png", "甲/10.png", "甲/other.jpg"]
    );
    assert_eq!(q.ordered(), p.ordered());
    assert_eq!(
        q.pending()[1],
        group_item(
            "甲_new",
            vec![
                group_item("子", vec![image("甲/子/a.jpg")]),
                image("甲/2.png"),
                image("甲/10.png"),
                image("甲/other.jpg")
            ]
        )
    );
    fs::write(root.join("甲/later.jpg"), []).unwrap();
    let shrink = q
        .refresh_with_options(root, Default::default(), recursive(0))
        .unwrap();
    assert_eq!(shrink.missing, ["乙/same.jpg"]);
    assert!(shrink.added.is_empty());
    assert_eq!(q.ordered(), p.ordered());
    q.save(root).unwrap();
    assert_eq!(Project::open(root).unwrap().0, q);
}

#[test]
fn child_is_an_initial_snapshot_with_optional_exclusions_and_new_first() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let child = root.join("gp");
    fs::create_dir(&child).unwrap();
    for name in ["a.png", "b.png", "c.png", "d.png"] {
        fs::write(child.join(name), []).unwrap();
    }
    let mut c = sample();
    c.move_item(Ordered(&[]), 1, Excluded, 0).unwrap();
    c.move_item(Ordered(&[]), 0, Pending, 0).unwrap();
    c.group(&[], 0..2, "CD".into()).unwrap();
    c.save(&child).unwrap();
    let before = fs::read(child.join(RECORD)).unwrap();
    fs::write(child.join("new.png"), []).unwrap();
    let mut plain = Project::default();
    plain
        .refresh_with_options(
            root,
            Default::default(),
            super::ScanOptions {
                prefer_records: false,
                ..recursive(1)
            },
        )
        .unwrap();
    assert_eq!(
        plain.pending(),
        [group_item(
            "gp",
            ["a", "b", "c", "d", "new"]
                .map(|s| image(&format!("gp/{s}.png")))
                .to_vec()
        )]
    );
    for prepend in [true, false] {
        let mut p = Project::default();
        p.refresh_with_options(
            root,
            super::ImportSettings {
                prepend,
                ..Default::default()
            },
            recursive(1),
        )
        .unwrap();
        let mut expected = vec![
            group_item("CD", vec![image("gp/c.png"), image("gp/d.png")]),
            image("gp/a.png"),
        ];
        expected.insert(if prepend { 0 } else { 2 }, image("gp/new.png"));
        assert_eq!(p.pending(), [group_item("gp", expected)]);
        assert_eq!(p.excluded(), ["gp/b.png"]);
        p.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
        p.ungroup(&[], 0).unwrap();
        p.save(root).unwrap();
        assert_eq!(fs::read(child.join(RECORD)).unwrap(), before);
    }
    let saved = Project::load(root).unwrap();
    fs::write(child.join(RECORD), b"{bad").unwrap();
    fs::write(child.join("extra.png"), []).unwrap();
    let plan = saved
        .plan_scan(root, Default::default(), recursive(1))
        .unwrap();
    assert!(plan.notices.is_empty());
    assert_eq!(
        plan.groups,
        [group_item("gp_new", vec![image("gp/extra.png")])]
    );
    assert_eq!(Project::open(root).unwrap().0.ordered(), saved.ordered());
}

#[test]
fn child_records_do_not_extend_physical_scan_depth_even_with_export_filter_off() {
    use super::export::{Layout, Options, Plan};
    let temp = tempdir().unwrap();
    let root = temp.path();
    let inner = root.join("inner");
    let export = root.join("export");
    fs::create_dir(&inner).unwrap();
    for file in ["fig1.jpg", "fig2.jpg", "inner/fig3.jpg", "inner/fig4.jpg"] {
        fs::write(root.join(file), file).unwrap();
    }
    let (mut child, _) = Project::open(&inner).unwrap();
    for i in 0..2 {
        child.move_item(Pending, 0, Ordered(&[]), i).unwrap();
    }
    child.group(&[], 0..2, "Pair".into()).unwrap();
    child.save(&inner).unwrap();

    let (mut parent, _) = Project::open(root).unwrap();
    for i in 0..2 {
        parent.move_item(Pending, 0, Ordered(&[]), i).unwrap();
    }
    parent.group(&[], 0..2, "Pair".into()).unwrap();
    let options = Options {
        layout: Layout::Folders,
        write_record: true,
        ..Default::default()
    };
    Plan::with_options(&parent, root, &export, "a1b1", options)
        .unwrap()
        .execute(|_| {})
        .unwrap();
    assert!(export.join(RECORD).is_file());

    let scan = |depth| super::ScanOptions {
        depth,
        skip_exports: false,
        ..Default::default()
    };
    let shallow = parent.plan_scan(root, Default::default(), scan(1)).unwrap();
    assert_eq!(shallow.changes.added, ["inner/fig3.jpg", "inner/fig4.jpg"]);
    assert_eq!(shallow.inherited, 1);
    assert_eq!(shallow.exports, ["export/"]);
    assert_eq!(shallow.copies, 0);
    shallow.apply(&mut parent);
    let deep = parent.plan_scan(root, Default::default(), scan(2)).unwrap();
    assert_eq!(
        deep.changes.added,
        ["export/a0_Pair/a0.jpg", "export/a0_Pair/a1.jpg"]
    );
    assert_eq!(deep.inherited, 1);
    assert_eq!(deep.copies, 2);
    deep.apply(&mut parent);
    let before = parent.pending().to_vec();
    let changes = parent
        .refresh_with_options(root, Default::default(), scan(1))
        .unwrap();
    assert_eq!(changes, Changes::default());
    assert_eq!(parent.pending(), before);
}

#[test]
fn rooted_export_is_readable_while_parent_filters_only_manifest_paths() {
    use super::export::{Layout, Options, Plan};
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("a.png"), b"a").unwrap();
    let (mut p, _) = Project::open(root).unwrap();
    p.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
    p.group(&[], 0..1, "GP".into()).unwrap();
    for keep_name in [false, true] {
        let out = root.join(if keep_name { "keep" } else { "number" });
        let options = Options {
            layout: Layout::Folders,
            keep_name,
            write_record: true,
            ..Options::default()
        };
        Plan::with_options(&p, root, &out, "a1b1", options)
            .unwrap()
            .execute(|_| {})
            .unwrap();
        assert_eq!(Project::open(&out).unwrap().1, Changes::default());
        fs::write(out.join("a0_GP/later.png"), b"new").unwrap();
    }
    let plan = p.plan_scan(root, Default::default(), recursive(2)).unwrap();
    assert_eq!((plan.exports.len(), plan.copies), (2, 2));
    assert_eq!(
        plan.changes.added,
        ["keep/a0_GP/later.png", "number/a0_GP/later.png"]
    );
    let options = super::ScanOptions {
        skip_exports: false,
        ..recursive(2)
    };
    p.refresh_with_options(root, Default::default(), options)
        .unwrap();
    assert_eq!(p.files().unwrap().len(), 5);
    p.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
    let again = Plan::with_options(
        &p,
        root,
        &root.join("again"),
        "a1b2",
        Options {
            keep_name: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        again
            .entries()
            .iter()
            .any(|e| e.source == "keep/a0_GP/a0_a.png" && e.output.ends_with("_a00_a.png"))
    );
    assert!(
        !again
            .entries()
            .iter()
            .any(|e| e.output.contains("_a0_a.png"))
    );
}

#[test]
fn flatten_only_overflow_and_warn_on_invalid_child_records() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let child = root.join("album");
    fs::create_dir(&child).unwrap();
    fs::write(child.join("x.jpg"), []).unwrap();
    let (mut p, _) = Project::open(&child).unwrap();
    p.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
    for i in 0..32 {
        p.group(&[], 0..1, format!("g{i}")).unwrap();
    }
    p.save(&child).unwrap();
    let mut parent = Project::default();
    let plan = parent
        .plan_scan(root, Default::default(), recursive(1))
        .unwrap();
    assert_eq!(plan.notices.len(), 1);
    assert!(plan.notices[0].contains("flatten in order: 1"));
    plan.apply(&mut parent);
    parent.save(root).unwrap();
    let (reopened, _) = Project::open(root).unwrap();
    let mut items = reopened.pending();
    for _ in 0..32 {
        let [Item::Group(g)] = items else { panic!() };
        items = &g.children;
    }
    assert_eq!(items, [image("album/x.jpg")]);
    fs::write(child.join(RECORD), b"{").unwrap();
    let plan = Project::default()
        .plan_scan(root, Default::default(), recursive(1))
        .unwrap();
    assert!(plan.notices[0].contains("Child order ignored"));
    assert_eq!(plan.changes.added, ["album/x.jpg"]);
}

#[test]
fn recursive_paths_are_validated_and_scan_failure_is_atomic() {
    let dir = tempdir().unwrap();
    let mut p = Project::default();
    p.refresh_with_options(dir.path(), Default::default(), recursive(1))
        .unwrap();
    let old = p.clone();
    assert!(
        p.refresh_with_options(dir.path(), Default::default(), recursive(33))
            .is_err()
    );
    assert_eq!(p, old);
    let mut json = serde_json::to_value(&p).unwrap();
    for name in [
        "../x.jpg",
        "/x.jpg",
        "gp/./x.jpg",
        "gp/../x.jpg",
        "a//x.jpg",
        "gp\\x.jpg",
        "C:/x.jpg",
    ] {
        json["pending"] = serde_json::json!([name]);
        assert!(Project::from_json(json.to_string().as_bytes()).is_err());
    }
}

#[cfg(unix)]
#[test]
fn symlinked_folder_is_never_imported_or_exported() {
    let dir = tempdir().unwrap();
    let other = tempdir().unwrap();
    fs::create_dir(dir.path().join("child")).unwrap();
    fs::write(dir.path().join("child/x.png"), b"original").unwrap();
    fs::write(other.path().join("x.png"), b"wrong").unwrap();
    std::os::unix::fs::symlink(dir.path(), dir.path().join("cycle")).unwrap();
    let mut p = Project::default();
    p.refresh_with_options(dir.path(), Default::default(), recursive(32))
        .unwrap();
    p.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
    fs::rename(dir.path().join("child"), dir.path().join("moved")).unwrap();
    std::os::unix::fs::symlink(other.path(), dir.path().join("child")).unwrap();
    let changes = p.refresh(dir.path()).unwrap();
    assert_eq!(changes.missing, ["child/x.png"]);
    assert_eq!(changes.added, ["moved/x.png"]);
    let out = dir.path().join("out");
    let plan = super::export::Plan::new(&p, dir.path(), &out, "a1b2").unwrap();
    assert!(plan.execute(|_| {}).is_err());
    assert!(!out.exists());
}

#[test]
fn extended_formats_survive_refresh_grouping_export_and_reopen() {
    use super::export::{Layout, Options, Plan};
    let temp = tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("a.jpg"), b"original").unwrap();
    let (mut p, _) = Project::open(dir).unwrap();
    p.save(dir).unwrap();
    let legacy = fs::read(dir.join(RECORD)).unwrap();
    for file in [
        "b.GIF", "c.WebP", "d.bmp", "e.TIF", "f.tiff", "g.txt", ".gif",
    ] {
        fs::write(dir.join(file), file).unwrap();
    }
    assert_eq!(
        p.refresh(dir).unwrap().added,
        ["b.GIF", "c.WebP", "d.bmp", "e.TIF", "f.tiff"]
    );
    p.move_item(Pending, 1, Excluded, 0).unwrap();
    p.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
    p.save(dir).unwrap();
    assert_eq!(
        fs::read(dir.join(".image_sorter.json.bak")).unwrap(),
        legacy
    );
    assert_eq!(p.version, 4);
    assert_eq!(Project::open(dir).unwrap(), (p.clone(), Changes::default()));
    let old_output = dir.join("old");
    Plan::with_options(
        &p,
        dir,
        &old_output,
        "a2b3",
        Options {
            write_record: true,
            ..Default::default()
        },
    )
    .unwrap()
    .execute(|_| {})
    .unwrap();
    assert_eq!(Project::load(&old_output).unwrap().version, 1);

    p.move_item(Pending, 0, Ordered(&[]), 1).unwrap();
    p.group(&[], 1..2, "group".into()).unwrap();
    for (name, layout) in [("flat", Layout::Flat), ("folders", Layout::Folders)] {
        let target = dir.join(name);
        let plan = Plan::with_options(
            &p,
            dir,
            &target,
            "a2b3",
            Options {
                layout,
                keep_name: true,
                write_record: true,
                ..Default::default()
            },
        )
        .unwrap();
        plan.execute(|_| {}).unwrap();
        let (copy, changes) = Project::open(&target).unwrap();
        assert_eq!(changes, Changes::default());
        assert_eq!(copy.version, 4);
        assert!(plan.entries()[1].output.ends_with("c.WebP"));
        assert_eq!(
            fs::read(target.join(&plan.entries()[1].output)).unwrap(),
            b"c.WebP"
        );
    }
    assert!(
        p.refresh_with_options(dir, Default::default(), recursive(2))
            .unwrap()
            .added
            .is_empty()
    );
    p.save(dir).unwrap();
    assert_eq!(Project::open(dir).unwrap().0, p);
}
