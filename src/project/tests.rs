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
