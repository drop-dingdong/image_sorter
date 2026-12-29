//! 实际文件上的命名工程恢复、保存竞争与目录迁移。
use image_sorter::project::{
    AlbumSource, Error, NamedProject, NamedRecovery, Project, ProjectId, ProjectKind, ProjectList,
    RECORD,
};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn with_backup(root: &Path, name: &str) -> (NamedProject, PathBuf, PathBuf) {
    let mut p = NamedProject::create(root, name, ProjectKind::Root, Project::default()).unwrap();
    let main = p.info().id.record_path(root);
    let backup = main.with_added_extension("bak");
    p.project.export_pattern = Some("a1b2".into());
    p.save().unwrap();
    (p, main, backup)
}

#[test]
fn detached_backup_reserves_name_but_requires_explicit_restore_before_use() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut p, main, backup) = with_backup(root, "A");
    let id = p.info().id;
    let bytes = fs::read(&backup).unwrap();
    assert!(NamedRecovery::find(root, ProjectId::Default).is_err());
    assert!(NamedRecovery::find(root, id).unwrap().is_none());
    fs::remove_file(&main).unwrap();
    let list = ProjectList::discover(root).unwrap();
    assert_eq!(list.projects.len(), 1);
    assert_eq!(list.recoverable, [p.info().clone()]);
    assert!(list.issues.is_empty());
    assert!(NamedProject::open(root, id).is_err());
    assert!(NamedProject::create(root, "a", ProjectKind::Root, Project::default()).is_err());
    let album = ProjectKind::Album(AlbumSource::Root(id));
    assert!(NamedProject::create(root, "B", album, Project::default()).is_err());
    let recovery = NamedRecovery::find(root, id).unwrap().unwrap();
    assert!(recovery.missing());
    assert_eq!(recovery.info(), p.info());
    assert!(!main.exists());
    assert_eq!(recovery.restore().unwrap(), None);
    assert!(recovery.restore().is_err());
    assert!(p.save().is_err()); // 恢复前打开的较新版本不能覆盖已恢复内容。
    assert_eq!(fs::read(&main).unwrap(), bytes);
    assert_eq!(fs::read(&backup).unwrap(), bytes);
    assert_eq!(
        NamedProject::open(root, id).unwrap().project,
        Project::default()
    );
    assert!(ProjectList::discover(root).unwrap().recoverable.is_empty());
    assert!(NamedProject::create(root, "B", album, Project::default()).is_ok());
    assert!(!root.join(RECORD).exists());
}

#[test]
fn damage_is_preserved_verbatim_and_recovery_is_isolated_by_id() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    Project::default().save(root).unwrap();
    let default = fs::read(root.join(RECORD)).unwrap();
    let (a, main, backup) = with_backup(root, "A");
    let (mut b, other, other_backup) = with_backup(root, "B");
    let id = a.info().id;
    let mut bytes = fs::read(&backup).unwrap();
    bytes.extend_from_slice(b" \n");
    fs::write(&backup, &bytes).unwrap();
    let mut preserved = Vec::new();
    for damage in [b"{broken\xff".as_slice(), br#"{"project":{"version":1}}"#] {
        fs::write(&main, damage).unwrap();
        let list = ProjectList::discover(root).unwrap();
        assert_eq!(list.recoverable, [a.info().clone()]);
        assert_eq!(list.projects[1], *b.info());
        assert_eq!(list.issues.len(), 1);
        assert_eq!(list.issues[0].path, main);
        drop(NamedRecovery::find(root, id).unwrap().unwrap());
        assert_eq!(fs::read(&main).unwrap(), damage);
        let recovery = NamedRecovery::find(root, id).unwrap().unwrap();
        assert!(!recovery.missing());
        b.project.export_pattern = Some("a2b3".into());
        b.save().unwrap();
        let other_pair = (fs::read(&other).unwrap(), fs::read(&other_backup).unwrap());
        let path = recovery.restore().unwrap().unwrap();
        assert_eq!(path.parent(), main.parent());
        let prefix = format!("{}.damaged-", main.file_name().unwrap().to_str().unwrap());
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(&prefix)
        );
        preserved.push((path, damage));
        assert_eq!(fs::read(&main).unwrap(), bytes);
        assert_eq!(fs::read(&backup).unwrap(), bytes);
        assert_eq!(fs::read(&other).unwrap(), other_pair.0);
        assert_eq!(fs::read(&other_backup).unwrap(), other_pair.1);
        assert_eq!(fs::read(root.join(RECORD)).unwrap(), default);
        assert!(ProjectList::discover(root).unwrap().issues.is_empty());
    }
    for (path, damage) in preserved {
        assert_eq!(fs::read(path).unwrap(), damage);
    }
}

#[test]
fn changed_files_or_marker_abort_confirmation_before_writing() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (p, main, backup) = with_backup(root, "A");
    let marker = root.join(".image_sorter/format");
    let find = || NamedRecovery::find(root, p.info().id).unwrap().unwrap();
    fs::remove_file(&main).unwrap();
    let pending = find();
    fs::write(&main, b"appeared").unwrap();
    assert!(pending.restore().is_err());
    assert_eq!(fs::read(&main).unwrap(), b"appeared");

    let pending = find();
    fs::write(&main, b"changed").unwrap();
    assert!(pending.restore().is_err());
    let pending = find();
    let mut new_backup = fs::read(&backup).unwrap();
    new_backup.push(b' ');
    fs::write(&backup, &new_backup).unwrap();
    assert!(pending.restore().is_err());
    let pending = find();
    fs::write(&marker, b"other").unwrap();
    assert!(pending.restore().is_err());
    assert_eq!(fs::read(&main).unwrap(), b"changed");
    assert_eq!(fs::read(&backup).unwrap(), new_backup);
    assert_eq!(fs::read_dir(main.parent().unwrap()).unwrap().count(), 2);
}

#[test]
fn mismatched_ids_and_unknown_versions_are_protected_in_either_slot() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut p, main, backup) = with_backup(root, "A");
    let id = p.info().id;
    let (_, other, _) = with_backup(root, "B");
    let original = fs::read(&main).unwrap();
    let prior = fs::read(&backup).unwrap();
    let foreign = fs::read(&other).unwrap();
    let foreign_id = serde_json::from_slice::<Value>(&foreign).unwrap()["id"].clone();
    for invalid in [
        foreign,
        serde_json::to_vec(&Project::default()).unwrap(),
        json!({"id":foreign_id, "broken":true})
            .to_string()
            .into_bytes(),
        format!(r#"{{"id":{foreign_id},"name":"#).into_bytes(),
        br#"{"format_version":2,"name":"#.to_vec(),
        br#"{"project":{"version":4294967296,"ordered":["#.to_vec(),
        br#"{"id":null}"#.to_vec(),
        br#"{"format_version":2,"new_field":true}"#.to_vec(),
        br#"{"format_version":1,"project":{"version":5,"new_field":1}}"#.to_vec(),
        br#"{"project":{"version":4294967296,"ordered":false}}"#.to_vec(),
    ] {
        fs::write(&main, &invalid).unwrap();
        fs::write(&backup, &prior).unwrap();
        assert!(NamedRecovery::find(root, id).is_err());
        let list = ProjectList::discover(root).unwrap();
        assert!(list.recoverable.is_empty());
        assert_eq!(list.issues[0].path, main);
        assert_eq!(fs::read(&main).unwrap(), invalid);
        assert_eq!(fs::read(&backup).unwrap(), prior);

        fs::write(&main, &original).unwrap();
        fs::write(&backup, &invalid).unwrap();
        p.project.export_pattern = None;
        assert!(p.save().is_err());
        assert_eq!(fs::read(&main).unwrap(), original);
        fs::remove_file(&main).unwrap();
        assert!(NamedRecovery::find(root, id).is_err());
        let list = ProjectList::discover(root).unwrap();
        assert!(list.recoverable.is_empty());
        assert_eq!(list.issues[0].path, backup);
        assert_eq!(fs::read(&backup).unwrap(), invalid);
        assert!(!main.exists());
    }
    fs::write(
        &main,
        br#"{"project":{"version":4294967296,"future":true}}"#,
    )
    .unwrap();
    assert!(matches!(
        NamedProject::open(root, id),
        Err(Error::Version(4294967296))
    ));
}

#[test]
fn relocated_album_recovers_exact_snapshot_and_can_save_again() {
    let dir = tempdir().unwrap();
    let before = dir.path().join("before");
    let after = dir.path().join("after");
    fs::create_dir_all(before.join("旅行")).unwrap();
    fs::write(before.join("旅行/夜景.webp"), b"pixels").unwrap();
    let (a, _, _) = with_backup(&before, "A");
    let source = ProjectKind::Album(AlbumSource::Root(a.info().id));
    let project = Project::from_json(include_bytes!("../docs/examples/project-v4.json")).unwrap();
    let mut album = NamedProject::create(&before, "B", source, project.clone()).unwrap();
    let id = album.info().id;
    let path = id.record_path(&before);
    let initial = fs::read(&path).unwrap();
    album.project.export_pattern = Some("a3b2".into());
    album.save().unwrap();
    fs::remove_file(&path).unwrap();
    let stale = NamedRecovery::find(&before, id).unwrap().unwrap();
    fs::rename(&before, &after).unwrap();
    assert!(stale.restore().is_err());
    assert!(!before.exists());
    let list = ProjectList::discover(&after).unwrap();
    assert_eq!(list.recoverable, [album.info().clone()]);
    NamedRecovery::find(&after, id)
        .unwrap()
        .unwrap()
        .restore()
        .unwrap();
    let mut reopened = NamedProject::open(&after, id).unwrap();
    assert_eq!(reopened.info().kind, source);
    assert_eq!(reopened.project, project);
    assert_eq!(
        fs::read(reopened.image_root().join("旅行/夜景.webp")).unwrap(),
        b"pixels"
    );
    reopened.project.export_pattern = Some("a2b1".into());
    reopened.save().unwrap();
    assert_eq!(
        fs::read(id.record_path(&after).with_added_extension("bak")).unwrap(),
        initial
    );
    assert!(ProjectList::discover(&after).unwrap().issues.is_empty());
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[test]
fn competing_writers_keep_the_winner_and_one_prior_snapshot() {
    use std::{sync::Barrier, thread};
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (a, main, backup) = with_backup(root, "A");
    let id = a.info().id;
    let b = NamedProject::open(root, id).unwrap();
    let original = fs::read(&main).unwrap();
    let barrier = Barrier::new(2);
    let save = |mut writer: NamedProject, pattern: &str| {
        writer.project.export_pattern = Some(pattern.into());
        barrier.wait();
        let saved = writer.save().is_ok();
        (writer, saved)
    };
    let ((a, saved_a), (b, saved_b)) = thread::scope(|s| {
        let first = s.spawn(|| save(a, "a2b1"));
        let second = save(b, "a1b3");
        (first.join().unwrap(), second)
    });
    assert_ne!(saved_a, saved_b);
    let (winner, mut stale) = if saved_a { (a, b) } else { (b, a) };
    assert_ne!(stale.project, winner.project);
    assert!(stale.save().is_err());
    assert_eq!(
        NamedProject::open(root, id).unwrap().project,
        winner.project
    );
    assert_eq!(fs::read(&backup).unwrap(), original);
    assert_eq!(fs::read_dir(main.parent().unwrap()).unwrap().count(), 2);
}

#[cfg(unix)]
#[test]
fn replacing_a_slot_or_directory_with_a_link_aborts_recovery() {
    use std::os::unix::fs::symlink;
    for slot in ["main", "backup", "projects"] {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let (p, main, backup) = with_backup(root, "A");
        fs::write(&main, b"broken").unwrap();
        let bytes = fs::read(&backup).unwrap();
        let find = || NamedRecovery::find(root, p.info().id);
        let pending = find().unwrap().unwrap();
        let path = match slot {
            "main" => main.as_path(),
            "backup" => backup.as_path(),
            _ => main.parent().unwrap(),
        };
        let other = root.join("elsewhere");
        fs::rename(path, &other).unwrap();
        symlink(&other, path).unwrap();
        assert!(find().is_err());
        assert!(pending.restore().is_err());
        assert!(path.is_symlink());
        assert_eq!(fs::read(&main).unwrap(), b"broken");
        assert_eq!(fs::read(&backup).unwrap(), bytes);
    }
}
