//! 用文档中的固定数据验证磁盘格式，不依赖当前序列化器来构造输入。
use super::{
    Error, Panel, Project, RECORD,
    storage::{BACKUP, RecordTarget, Recovery},
};
use serde_json::{Value, json};
use std::fs;

const V5: &[u8] = include_bytes!("../../docs/examples/project-v5.json");
const EXAMPLES: [&[u8]; 4] = [
    include_bytes!("../../docs/examples/project-v1.json"),
    include_bytes!("../../docs/examples/project-v2.json"),
    include_bytes!("../../docs/examples/project-v3.json"),
    include_bytes!("../../docs/examples/project-v4.json"),
];

#[test]
fn documented_records_round_trip_in_all_versions() {
    for (index, bytes) in EXAMPLES.into_iter().chain([V5]).enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let expected = Project::from_json(bytes).unwrap();
        assert_eq!(expected.version as usize, index + 1);
        assert_eq!(
            serde_json::to_value(&expected).unwrap(),
            serde_json::from_slice::<Value>(bytes).unwrap()
        );
        fs::write(root.join(RECORD), bytes).unwrap();
        let (opened, changes) = Project::open(root).unwrap();
        assert_eq!(opened, expected);
        assert_eq!(changes.missing.len(), expected.files().unwrap().len());
        assert!(changes.added.is_empty());
        assert_eq!(fs::read(root.join(RECORD)).unwrap(), bytes);
        assert!(!root.join(BACKUP).exists());
        opened.save(root).unwrap();
        assert_eq!(fs::read(root.join(BACKUP)).unwrap(), bytes);
        assert_eq!(Project::open(root).unwrap().0, expected);
        assert!(!root.join(".image_sorter").exists());
    }
}

#[test]
fn legacy_records_reject_project_metadata_and_repeated_occurrences() {
    for bytes in EXAMPLES {
        let data: Value = serde_json::from_slice(bytes).unwrap();
        for field in ["id", "name", "kind", "source"] {
            let mut record = data.clone();
            record[field] = json!("foreign");
            assert!(matches!(
                Project::from_json(&serde_json::to_vec(&record).unwrap()),
                Err(Error::Json(_))
            ));
        }
        let mut duplicate = data;
        duplicate["ordered"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type": "image", "file": "extra.jpg"}));
        duplicate["excluded"]
            .as_array_mut()
            .unwrap()
            .push(json!("extra.jpg"));
        assert!(matches!(
            Project::from_json(&serde_json::to_vec(&duplicate).unwrap()),
            Err(Error::Duplicate(_))
        ));
    }
}

#[test]
fn old_minimal_record_keeps_optional_defaults_and_pending_shape_after_edit() {
    let mut p = Project::from_json(
        br#"{"version":1,"ordered":[],"pending":["a.jpg","b.jpg"],"excluded":[]}"#,
    )
    .unwrap();
    assert_eq!(p.import_settings, Default::default());
    assert_eq!(p.export_pattern, None);
    p.move_item(Panel::Pending, 0, Panel::Ordered(&[]), 0)
        .unwrap();
    p.group(&[], 0..1, "one".into()).unwrap();
    p.move_item(Panel::Ordered(&[]), 0, Panel::Pending, 0)
        .unwrap();
    let staged = serde_json::to_value(&p).unwrap();
    assert_eq!(staged["version"], 2);
    assert_eq!(staged["pending"][1]["file"], "b.jpg");
    p.ungroup_pending(0).unwrap();
    let flat = serde_json::to_value(&p).unwrap();
    assert_eq!(flat["version"], 1);
    assert_eq!(flat["pending"], json!(["a.jpg", "b.jpg"]));
}

#[test]
fn incompatible_fields_and_versions_cannot_be_silently_discarded_on_save() {
    let mut invalid = Vec::new();
    for (index, field, value) in [
        (0, "version", json!(0)),
        (
            0,
            "pending",
            json!(["a.jpg", {"type":"image","file":"b.jpg"}]),
        ),
        (0, "pending", json!(["a.webp"])),
        (0, "import_settings", json!({"future_setting": true})),
        (0, "future_field", json!(true)),
        (1, "pending", json!(["a.png"])),
        (2, "recursion", json!({"depth":33})),
        (2, "recursion", json!(null)),
        (2, "recursion", json!({"future_setting":true})),
        (3, "version", json!(3)),
    ] {
        let mut data: Value = serde_json::from_slice(EXAMPLES[index]).unwrap();
        data[field] = value;
        invalid.push(serde_json::to_vec(&data).unwrap());
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join(BACKUP), EXAMPLES[0]).unwrap();
    for data in invalid {
        fs::write(root.join(RECORD), &data).unwrap();
        assert!(
            Project::open(root).is_err(),
            "{}",
            String::from_utf8_lossy(&data)
        );
        assert!(Project::default().save(root).is_err());
        assert_eq!(fs::read(root.join(RECORD)).unwrap(), data);
        assert_eq!(fs::read(root.join(BACKUP)).unwrap(), EXAMPLES[0]);
    }
}

#[test]
fn future_versions_are_protected_in_either_record_slot() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let future = br#"{"future":true,"version":4294967296}"#;
    let truncated = br#"{"version":6,"ordered":["#;
    for (main, backup) in [
        (future.as_slice(), EXAMPLES[0]),
        (EXAMPLES[0], future.as_slice()),
        (truncated.as_slice(), EXAMPLES[0]),
        (EXAMPLES[0], truncated.as_slice()),
    ] {
        fs::write(root.join(RECORD), main).unwrap();
        fs::write(root.join(BACKUP), backup).unwrap();
        assert!(Recovery::find(root.to_owned()).unwrap().is_none());
        assert!(Project::default().save(root).is_err());
        assert_eq!(fs::read(root.join(RECORD)).unwrap(), main);
        assert_eq!(fs::read(root.join(BACKUP)).unwrap(), backup);
    }
    assert!(matches!(
        Project::from_json(future),
        Err(Error::Version(4294967296))
    ));
}

#[cfg(unix)]
#[test]
fn neither_record_slot_can_replace_a_symlink() {
    use std::os::unix::fs::symlink;
    for (slot, other) in [(RECORD, BACKUP), (BACKUP, RECORD)] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(other), EXAMPLES[0]).unwrap();
        fs::write(root.join("elsewhere"), EXAMPLES[1]).unwrap();
        symlink("elsewhere", root.join(slot)).unwrap();
        assert!(Project::default().save(root).is_err());
        assert!(root.join(slot).is_symlink());
        assert_eq!(fs::read(root.join("elsewhere")).unwrap(), EXAMPLES[1]);
        assert_eq!(fs::read(root.join(other)).unwrap(), EXAMPLES[0]);
    }
}

#[test]
fn rejected_saves_leave_both_slots_unchanged_and_clean_up_staging() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let project = Project::default();
    fs::write(root.join(RECORD), EXAMPLES[0]).unwrap();
    fs::write(root.join(BACKUP), EXAMPLES[1]).unwrap();
    // 打开时还没有主记录，或磁盘上已保存了别的排列。
    for expected in [None, Some(EXAMPLES[2])] {
        assert!(
            RecordTarget::default_in(root)
                .write(&project, Some(expected))
                .is_err()
        );
        assert_eq!(fs::read(root.join(RECORD)).unwrap(), EXAMPLES[0]);
        assert_eq!(fs::read(root.join(BACKUP)).unwrap(), EXAMPLES[1]);
    }
    fs::remove_file(root.join(BACKUP)).unwrap();
    fs::create_dir(root.join(BACKUP)).unwrap();
    assert!(project.save(root).is_err());
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), EXAMPLES[0]);
    assert!(root.join(BACKUP).is_dir());
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn save_and_recovery_share_a_short_lived_directory_lock() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join(BACKUP), EXAMPLES[2]).unwrap();
    let recovery = Recovery::find(root.to_owned()).unwrap().unwrap();
    let lock = fs::File::open(root).unwrap();
    lock.try_lock().unwrap();
    assert!(Project::default().save(root).is_err());
    assert!(recovery.restore().is_err());
    assert!(!root.join(RECORD).exists());
    drop(lock);
    assert!(recovery.restore().unwrap().is_none());
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), EXAMPLES[2]);
    Project::default().save(root).unwrap();
    assert_eq!(fs::read(root.join(BACKUP)).unwrap(), EXAMPLES[2]);
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
}

#[test]
fn only_removing_the_last_extended_record_lowers_the_version() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut project = Project::from_json(EXAMPLES[3]).unwrap();
    let changes = project.refresh(root).unwrap();
    assert!(changes.missing.contains(&"旅行/夜景.webp".to_owned()));
    for (name, version) in [("旅行/夜景.webp", 4), ("skip.tif", 3)] {
        project = project
            .repair(root, [name.to_owned()].into(), None, &Default::default())
            .unwrap()
            .project;
        assert_eq!(project.version, version);
        project.save(root).unwrap();
        assert_eq!(Project::open(root).unwrap().0, project);
    }
    assert_eq!(
        Project::from_json(&fs::read(root.join(BACKUP)).unwrap())
            .unwrap()
            .version,
        4
    );
}

#[test]
fn partial_import_settings_in_records_still_use_old_defaults() {
    let project = Project::from_json(br#"{"version":1,"ordered":[],"pending":[],"excluded":[],"import_settings":{"prepend":true}}"#).unwrap();
    assert_eq!(
        project.import_settings,
        super::ImportSettings {
            prepend: true,
            ..Default::default()
        }
    );
}

#[cfg(windows)]
#[test]
fn incompatible_image_names_stay_in_the_record_without_opening_windows_devices() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let data =
        br#"{"version":1,"ordered":[],"pending":["nul.png","photo:part.jpg"],"excluded":[]}"#;
    fs::write(root.join(RECORD), data).unwrap();
    let (project, changes) = Project::open(root).unwrap();
    assert_eq!(changes.missing, ["nul.png", "photo:part.jpg"]);
    assert_eq!(project.pending().len(), 2);
    assert!(Recovery::find(root.into()).unwrap().is_none());
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), data);
}

#[test]
fn misplaced_named_records_are_never_replaced_by_default_recovery_or_rotation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let named = include_bytes!("../../docs/examples/named-album-v1.json").as_slice();
    for (main, backup) in [(named, EXAMPLES[0]), (EXAMPLES[0], named)] {
        fs::write(root.join(RECORD), main).unwrap();
        fs::write(root.join(BACKUP), backup).unwrap();
        assert!(!matches!(Recovery::find(root.into()), Ok(Some(_))));
        assert!(Project::default().save(root).is_err());
        assert_eq!(fs::read(root.join(RECORD)).unwrap(), main);
        assert_eq!(fs::read(root.join(BACKUP)).unwrap(), backup);
    }
}

#[test]
fn candidate_references_do_not_relax_legacy_read_write_or_export_checks() {
    use super::{NamedProject, ProjectKind, ResourceId, export};
    for bytes in EXAMPLES {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let valid = Project::from_json(bytes).unwrap();
        fs::write(root.join(RECORD), bytes).unwrap();
        let mut named = NamedProject::create(root, "A", ProjectKind::Root, valid.clone()).unwrap();
        let main = named.info().id.record_path(root);
        let original = fs::read(&main).unwrap();
        let mut candidate = valid;
        let item = super::Item::Image {
            file: "repeated.jpg".into(),
        };
        std::sync::Arc::make_mut(&mut candidate.ordered).push(item.clone());
        std::sync::Arc::make_mut(&mut candidate.pending).push(item);
        let key = ResourceId {
            image_root: root,
            relative_path: "repeated.jpg",
        };
        assert_eq!(candidate.references(root).unwrap().positions(key).len(), 2);
        let data = serde_json::to_vec(&candidate).unwrap();
        assert!(matches!(
            Project::from_json(&data),
            Err(Error::Duplicate(_))
        ));
        assert!(matches!(candidate.save(root), Err(Error::Duplicate(_))));
        assert!(matches!(candidate.refresh(root), Err(Error::Duplicate(_))));
        assert!(export::Plan::new(&candidate, root, &root.join("copies"), "a2b3").is_err());
        assert!(!root.join("copies").exists());
        assert!(matches!(
            NamedProject::create(root, "B", ProjectKind::Root, candidate.clone()),
            Err(Error::Duplicate(_))
        ));
        named.project = candidate;
        assert!(matches!(named.save(), Err(Error::Duplicate(_))));
        assert_eq!(fs::read(root.join(RECORD)).unwrap(), bytes);
        assert_eq!(fs::read(&main).unwrap(), original);
        assert!(!root.join(BACKUP).exists());
        assert!(!main.with_added_extension("bak").exists());

        let mut envelope: Value = serde_json::from_slice(&original).unwrap();
        envelope["project"] = serde_json::from_slice(&data).unwrap();
        fs::write(&main, serde_json::to_vec(&envelope).unwrap()).unwrap();
        assert!(matches!(
            NamedProject::open(root, named.info().id),
            Err(Error::Duplicate(_))
        ));
    }
}

#[test]
fn duplicate_and_remove_across_every_legacy_format() {
    for bytes in EXAMPLES {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let original = Project::from_json(bytes).unwrap();
        fs::write(root.join(RECORD), bytes).unwrap();
        let mut p = original.clone();
        let panel = if p.ordered().is_empty() {
            Panel::Pending
        } else {
            Panel::Ordered(&[])
        };
        assert_eq!(p.duplicate_references(panel, &[0]).unwrap(), 1..2);
        assert!(p.has_repeated_references());
        p.save(root).unwrap();
        assert_eq!(fs::read(root.join(BACKUP)).unwrap(), bytes);
        let repeated = Project::open(root).unwrap().0;
        assert_eq!(repeated, p);
        p.remove_references(panel, &[1]).unwrap();
        assert_eq!(p, original);
        p.save(root).unwrap();
        assert_eq!(Project::open(root).unwrap().0, original);
        fs::write(root.join(RECORD), b"{broken").unwrap();
        Recovery::find(root.into())
            .unwrap()
            .unwrap()
            .restore()
            .unwrap();
        assert_eq!(Project::open(root).unwrap().0, repeated);
    }
}

#[test]
fn repeated_format_requires_real_repeats_and_disjoint_exclusion() {
    let v5: Value = serde_json::from_slice(V5).unwrap();
    for excluded in [json!(["skip.jpg", "skip.jpg"]), json!(["cover.jpg"])] {
        let mut invalid = v5.clone();
        invalid["excluded"] = excluded;
        assert!(matches!(
            Project::from_json(&serde_json::to_vec(&invalid).unwrap()),
            Err(Error::Duplicate(_))
        ));
    }
    for bytes in EXAMPLES {
        let mut invalid: Value = serde_json::from_slice(bytes).unwrap();
        invalid["version"] = json!(5);
        assert!(Project::from_json(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
}

#[test]
fn relink_replaces_all_missing_occurrences_without_consuming_another_shared_image() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("new.webp"), []).unwrap();
    let p = Project::from_json(V5).unwrap();
    let missing = std::collections::HashSet::from(["cover.jpg".to_owned()]);
    let mut twice = p.clone();
    twice.duplicate_references(Panel::Pending, &[1]).unwrap();
    assert!(
        twice
            .repair(
                root,
                missing.clone(),
                Some("new.webp".into()),
                &Default::default()
            )
            .is_err()
    );
    let repaired = p
        .clone()
        .repair(
            root,
            missing.clone(),
            Some("new.webp".into()),
            &Default::default(),
        )
        .unwrap()
        .project;
    assert_eq!(repaired.pending().len(), 1);
    assert_eq!(
        repaired
            .references(root)
            .unwrap()
            .positions(super::ResourceId {
                image_root: root,
                relative_path: "new.webp"
            })
            .len(),
        3
    );
    let cleaned = p
        .repair(root, missing, None, &Default::default())
        .unwrap()
        .project;
    assert!(cleaned.ordered().is_empty());
    assert_eq!(cleaned.version, 4);
}

#[test]
fn child_order_import_only_uses_the_first_position_without_upgrading_the_parent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let child = root.join("child");
    fs::create_dir(&child).unwrap();
    fs::write(child.join(RECORD), V5).unwrap();
    fs::write(child.join("cover.jpg"), []).unwrap();
    fs::write(child.join("skip.jpg"), []).unwrap();
    let mut parent = Project::default();
    let plan = parent
        .plan_scan(
            root,
            Default::default(),
            super::ScanOptions {
                depth: 1,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(plan.notices.iter().any(|s| s.contains("first position")));
    plan.apply(&mut parent);
    assert_eq!(parent.version, 3);
    assert_eq!(parent.excluded(), ["child/skip.jpg"]);
    assert_eq!(parent.references(root).unwrap().occurrence_count(), 2);
    parent.save(root).unwrap();
    assert_eq!(Project::open(root).unwrap().0, parent);
    assert_eq!(fs::read(child.join(RECORD)).unwrap(), V5);
}
