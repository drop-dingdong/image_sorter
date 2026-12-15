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
    assert_eq!(p.pending(), ["a.png", "b.JPG", "图 片.JPEG"]);
    assert_eq!(changes.added, p.pending());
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
    assert_eq!(loaded.pending(), ["new.png"]);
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
    assert_eq!(p.pending(), ["b.png"]);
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
    assert_eq!(p.pending(), ["a.png"]);
    assert_eq!(p.ordered().len(), 3);
    assert_eq!(p.ordered()[0], image("b.png"));
}

#[test]
fn invalid_edits_do_not_change_project() {
    let mut p = sample();
    p.group(&[], 0..2, "组".into()).unwrap();
    let before = p.clone();
    assert!(p.move_item(Ordered(&[]), 0, Ordered(&[0]), 0).is_err());
    assert!(p.move_item(Ordered(&[]), 0, Pending, 0).is_err());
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
    json["version"] = 2.into();
    assert!(matches!(parse(&json), Err(Error::Version(2))));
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
