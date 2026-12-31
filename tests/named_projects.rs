//! 只通过库接口、临时图片目录和实际磁盘文件验证命名工程。
use image_sorter::project::{
    AlbumSource, Error, NamedProject, Panel, Project, ProjectId, ProjectKind, ProjectList, RECORD,
    ScanOptions,
};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn create(root: &Path, name: &str) -> NamedProject {
    NamedProject::create(root, name, ProjectKind::Root, Project::default()).unwrap()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn discovery_is_read_only_and_first_create_does_not_save_default() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let list = ProjectList::discover(root).unwrap();
    assert_eq!(list.projects.len(), 1);
    assert_eq!(list.projects[0].id, ProjectId::Default);
    assert!(list.issues.is_empty());
    assert!(NamedProject::open(root, ProjectId::Default).is_err());
    for name in [" ", "DEFAULT", "  default ", "a\nb"] {
        assert!(NamedProject::create(root, name, ProjectKind::Root, Project::default()).is_err());
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);

    let a = create(root, "  A  ");
    assert_eq!(a.info().name, "A");
    assert!(NamedProject::create(root, "a", ProjectKind::Root, Project::default()).is_err());
    let b = create(root, "../旅行/精选");
    let path = b.info().id.record_path(root);
    assert_eq!(path.parent().unwrap(), root.join(".image_sorter/projects"));
    assert_eq!(read_json(&path)["name"], "../旅行/精选");
    assert!(!root.join("旅行").exists());
    assert!(!root.join(RECORD).exists());
    assert_eq!(ProjectList::discover(root).unwrap().projects.len(), 3);
}

#[test]
fn independent_snapshots_round_trip_without_scanning_or_modifying_default() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("a.jpg"), b"a").unwrap();
    fs::write(root.join("b.jpg"), b"b").unwrap();
    let (mut original, _) = Project::open(root).unwrap();
    original.save(root).unwrap();
    let default = fs::read(root.join(RECORD)).unwrap();
    original
        .move_item(Panel::Pending, 1, Panel::Ordered(&[]), 0)
        .unwrap();
    let mut a = NamedProject::create(root, "旅行", ProjectKind::Root, original.clone()).unwrap();
    let mut b = NamedProject::create(root, "家庭", ProjectKind::Root, original.clone()).unwrap();
    let a_id = a.info().id;
    let b_id = b.info().id;
    assert_ne!(a_id, b_id);
    let initial = fs::read(a_id.record_path(root)).unwrap();
    let data = read_json(&b_id.record_path(root));
    assert_eq!(data["format_version"], 1);
    assert_eq!(data["project"], serde_json::to_value(&original).unwrap());
    assert_eq!(data["kind"], json!({"type":"root"}));
    assert!(Project::from_json(&initial).is_err());
    fs::write(root.join("c.jpg"), b"c").unwrap();
    a.project
        .move_item(Panel::Ordered(&[]), 0, Panel::Excluded, 0)
        .unwrap();
    a.save().unwrap();
    assert_eq!(
        fs::read(a_id.record_path(root).with_added_extension("bak")).unwrap(),
        initial
    );
    assert_eq!(NamedProject::open(root, b_id).unwrap().project, original);
    let changes = b.project.refresh(root).unwrap();
    assert_eq!(changes.added, ["c.jpg"]);
    b.save().unwrap();
    assert_eq!(NamedProject::open(root, a_id).unwrap().project, a.project);
    assert_eq!(NamedProject::open(root, b_id).unwrap().project, b.project);
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), default);
    assert!(!root.join(".image_sorter.json.bak").exists());
}

#[test]
fn album_sources_are_distinct_and_lost_parent_does_not_hide_the_album() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let id = create(root, "A").info().id;
    for (name, source) in [
        ("one", AlbumSource::Directory),
        ("two", AlbumSource::Root(ProjectId::Default)),
        ("three", AlbumSource::Root(id)),
    ] {
        let kind = ProjectKind::Album(source);
        let album = NamedProject::create(root, name, kind, Project::default()).unwrap();
        let reopened = NamedProject::open(root, album.info().id).unwrap();
        assert_eq!(reopened.info(), album.info());
        let nested = ProjectKind::Album(AlbumSource::Root(album.info().id));
        assert!(NamedProject::create(root, "nested", nested, Project::default()).is_err());
    }
    assert!(ProjectList::discover(root).unwrap().issues.is_empty());
    fs::remove_file(id.record_path(root)).unwrap();
    let list = ProjectList::discover(root).unwrap();
    assert_eq!(list.issues.len(), 1);
    let orphan = list.projects.iter().find(|p| p.name == "three").unwrap();
    assert_eq!(list.issues[0].path, orphan.id.record_path(root));
    assert_eq!(NamedProject::open(root, orphan.id).unwrap().info(), orphan);
    assert!(NamedProject::create(root, "new", orphan.kind, Project::default()).is_err());
}

#[test]
fn bad_files_are_reported_individually_and_external_name_collisions_keep_both_ids() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let a = create(root, "A").info().id;
    let b = create(root, "B").info().id;
    let c = create(root, "C").info().id;
    let path = c.record_path(root);
    let records = path.parent().unwrap();
    let mut same_name = read_json(&b.record_path(root));
    same_name["name"] = json!("A");
    fs::write(b.record_path(root), same_name.to_string()).unwrap();
    fs::write(records.join("invalid.json"), b"{}").unwrap();
    fs::write(records.join("00000000000000000000000000000000.json"), b"{}").unwrap();
    fs::write(&path, fs::read(a.record_path(root)).unwrap()).unwrap();
    let list = ProjectList::discover(root).unwrap();
    assert_eq!(list.issues.len(), 3);
    assert_eq!(list.projects.len(), 3);
    assert_eq!(list.projects[1].name, list.projects[2].name);
    assert_ne!(list.projects[1].id, list.projects[2].id);
    assert!(NamedProject::open(root, c).is_err());
    assert_eq!(NamedProject::open(root, a).unwrap().info().name, "A");
}

#[test]
fn unknown_versions_fields_and_invalid_placements_stay_on_disk() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut p = create(root, "A");
    let id = p.info().id;
    let path = id.record_path(root);
    let data = read_json(&path);
    for (pointer, value) in [
        ("/name", json!(" ")),
        ("/name", json!("Default")),
        ("/id", json!("../x")),
        ("/kind", json!({"type":"album","source": data["id"]})),
        ("/kind", json!({"type":"root","source":"default"})),
        ("/project/pending", json!(["../x.jpg"])),
        ("/project/pending", json!(["x.jpg", "x.jpg"])),
        ("/project/version", json!(5)),
    ] {
        let mut bad = data.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        fs::write(&path, bad.to_string()).unwrap();
        assert!(NamedProject::open(root, id).is_err(), "{bad}");
        assert!(p.save().is_err());
        assert_eq!(read_json(&path), bad);
    }
    let future = br#"{"format_version":4294967296,"unknown":true}"#;
    fs::write(&path, future).unwrap();
    assert!(matches!(
        NamedProject::open(root, id),
        Err(Error::NamedVersion(4294967296))
    ));
    assert!(p.save().is_err());
    assert_eq!(fs::read(&path).unwrap(), future);
    assert!(!path.with_added_extension("bak").exists());
}

#[test]
fn conflicting_save_or_future_backup_never_overwrites_either_file() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut a = create(root, "A");
    let id = a.info().id;
    let mut stale = NamedProject::open(root, id).unwrap();
    let main = id.record_path(root);
    let backup = main.with_added_extension("bak");
    a.project.export_pattern = Some("a1b2".into());
    a.save().unwrap();
    assert!(stale.save().is_err());
    let bytes = fs::read(&main).unwrap();
    let future = br#"{"format_version":2}"#;
    fs::write(&backup, future).unwrap();
    a.project.export_pattern = None;
    assert!(matches!(a.save(), Err(Error::NamedVersion(2))));
    assert_eq!(fs::read(&main).unwrap(), bytes);
    assert_eq!(fs::read(&backup).unwrap(), future);
    fs::remove_file(&main).unwrap();
    assert!(a.save().is_err());
    assert!(!main.exists());
}

fn scan(root: &Path) -> Vec<String> {
    Project::default()
        .refresh_with_options(
            root,
            Default::default(),
            ScanOptions {
                depth: 5,
                ..Default::default()
            },
        )
        .unwrap()
        .added
}

#[test]
fn recursive_scan_skips_only_owned_storage_including_child_directories() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let child = root.join("child");
    fs::create_dir(&child).unwrap();
    for path in [root, child.as_path()] {
        create(path, "A");
        fs::write(path.join(".image_sorter/projects/ignored.jpg"), []).unwrap();
    }
    fs::write(child.join("keep.jpg"), []).unwrap();
    assert_eq!(scan(root), ["child/keep.jpg"]);
}

#[test]
fn existing_storage_path_is_never_claimed_or_hidden() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let store = root.join(".image_sorter");
    let rejected = || {
        assert!(NamedProject::create(root, "A", ProjectKind::Root, Project::default()).is_err());
        assert!(ProjectList::discover(root).is_err());
    };
    fs::write(&store, b"user").unwrap();
    rejected();
    assert_eq!(fs::read(&store).unwrap(), b"user");
    fs::remove_file(&store).unwrap();
    fs::create_dir(&store).unwrap();
    rejected();
    assert_eq!(fs::read_dir(&store).unwrap().count(), 0);
    fs::write(store.join("format"), b"foreign").unwrap();
    fs::write(store.join("original.png"), []).unwrap();
    rejected();
    assert!(!store.join("projects").exists());
    assert_eq!(scan(root), [".image_sorter/original.png"]);
}

#[cfg(unix)]
#[test]
fn links_at_each_storage_level_are_refused() {
    use std::os::unix::fs::symlink;
    for level in [
        ".image_sorter",
        ".image_sorter/format",
        ".image_sorter/projects",
        "record",
    ] {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut a = create(root, "A");
        let id = a.info().id;
        let path = if level == "record" {
            id.record_path(root)
        } else {
            root.join(level)
        };
        let other = root.join("elsewhere");
        fs::rename(&path, &other).unwrap();
        symlink(&other, &path).unwrap();
        assert!(NamedProject::open(root, id).is_err());
        assert!(a.save().is_err());
        if level == "record" {
            assert_eq!(ProjectList::discover(root).unwrap().issues.len(), 1);
        } else {
            assert!(ProjectList::discover(root).is_err());
            assert!(
                NamedProject::create(root, "B", ProjectKind::Root, Project::default()).is_err()
            );
        }
    }
}

#[test]
fn documented_album_keeps_relative_images_when_the_directory_moves() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("before");
    fs::create_dir_all(root.join("旅行")).unwrap();
    create(&root, "A");
    fs::write(root.join("旅行/夜景.webp"), b"pixels").unwrap();
    let path = root.join(".image_sorter/projects/0123456789abcdef0123456789abcdef.json");
    let bytes = include_bytes!("../docs/examples/named-album-v1.json");
    fs::write(&path, bytes).unwrap();
    let list = ProjectList::discover(&root).unwrap();
    assert!(list.issues.is_empty());
    let id = list
        .projects
        .iter()
        .find(|p| p.name == "旅行精选")
        .unwrap()
        .id;
    let moved = dir.path().join("after");
    fs::rename(&root, &moved).unwrap();
    let mut album = NamedProject::open(&moved, id).unwrap();
    assert_eq!(
        album.info().kind,
        ProjectKind::Album(AlbumSource::Root(ProjectId::Default))
    );
    assert_eq!(
        fs::read(album.image_root().join("旅行/夜景.webp")).unwrap(),
        b"pixels"
    );
    album
        .project
        .move_item(Panel::Pending, 0, Panel::Ordered(&[]), 1)
        .unwrap();
    album.save().unwrap();
    assert_eq!(
        fs::read(id.record_path(&moved).with_added_extension("bak")).unwrap(),
        bytes
    );
    assert_eq!(
        NamedProject::open(&moved, id).unwrap().project,
        album.project
    );
    assert!(!moved.join(RECORD).exists());
}

#[test]
fn rename_is_metadata_only_preserves_identity_and_obeys_conflicts() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut a = create(root, "A");
    let id = a.info().id;
    let main = id.record_path(root);
    let backup = main.with_added_extension("bak");
    let original = fs::read(&main).unwrap();
    let mut stale = NamedProject::open(root, id).unwrap();
    let mut b = create(root, "B");
    let parent = ProjectKind::Album(AlbumSource::Root(id));
    let album = NamedProject::create(root, "Album", parent, Project::default()).unwrap();
    for invalid in ["Default", " ", " B ", "a\nb"] {
        assert!(a.rename(invalid).is_err());
    }
    assert_eq!(fs::read(&main).unwrap(), original);
    assert!(!backup.exists());
    a.project.export_pattern = Some("a1b2".into());
    a.rename("  旅行/精选  ").unwrap();
    assert_eq!(a.info().id, id);
    assert_eq!(a.info().name, "旅行/精选");
    assert_eq!(
        NamedProject::open(root, id).unwrap().project,
        Project::default()
    );
    assert_eq!(fs::read(&backup).unwrap(), original);
    assert!(stale.rename("Stale").is_err());
    assert_eq!(stale.info().name, "A");
    assert_eq!(
        NamedProject::open(root, album.info().id)
            .unwrap()
            .info()
            .kind,
        parent
    );
    a.save().unwrap();
    assert_eq!(NamedProject::open(root, id).unwrap().project, a.project);
    assert_eq!(read_json(&backup)["name"], "旅行/精选");
    fs::remove_file(main).unwrap();
    assert!(b.rename("旅行/精选").is_err());
    assert!(!root.join("旅行").exists());
    assert!(!root.join(RECORD).exists());
}

#[test]
fn album_source_changes_are_metadata_only_and_recheck_both_records() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("member.png"), b"original").unwrap();
    let mut parent = create(root, "Root");
    let source = AlbumSource::Root(parent.info().id);
    assert!(parent.change_source(AlbumSource::Directory).is_err());
    let saved = Project::open(root).unwrap().0;
    let mut album = NamedProject::create(
        root,
        "A",
        ProjectKind::Album(AlbumSource::Directory),
        saved.clone(),
    )
    .unwrap();
    let id = album.info().id;
    let main = id.record_path(root);
    let initial = fs::read(&main).unwrap();
    let other = NamedProject::create(
        root,
        "B",
        ProjectKind::Album(AlbumSource::Directory),
        Project::default(),
    )
    .unwrap();
    for target in [id, other.info().id] {
        assert!(album.change_source(AlbumSource::Root(target)).is_err());
    }
    assert_eq!(fs::read(&main).unwrap(), initial);
    album
        .project
        .move_item(Panel::Pending, 0, Panel::Excluded, 0)
        .unwrap();
    album.change_source(source).unwrap();
    let reopened = NamedProject::open(root, id).unwrap();
    assert_eq!(reopened.info().kind, ProjectKind::Album(source));
    assert_eq!(reopened.project, saved);
    assert_eq!(album.project.excluded(), ["member.png"]);
    assert_eq!(fs::read(main.with_added_extension("bak")).unwrap(), initial);
    fs::remove_file(parent.info().id.record_path(root)).unwrap();
    album
        .change_source(AlbumSource::Root(ProjectId::Default))
        .unwrap();
    let previous = fs::read(&main).unwrap();
    assert!(album.change_source(source).is_err());
    assert_eq!(fs::read(&main).unwrap(), previous);
    album.change_source(AlbumSource::Directory).unwrap();
    album.save().unwrap();
    let mut external = NamedProject::open(root, id).unwrap();
    assert_eq!(external.project, album.project);
    external.rename("Changed").unwrap();
    assert!(
        album
            .change_source(AlbumSource::Root(ProjectId::Default))
            .is_err()
    );
    assert_eq!(
        album.info().kind,
        ProjectKind::Album(AlbumSource::Directory)
    );
    assert_eq!(
        NamedProject::open(root, id).unwrap().info(),
        external.info()
    );
    assert_eq!(fs::read(root.join("member.png")).unwrap(), b"original");
}
