//! 候选排列可重复引用，磁盘记录仍受各自版本约束。所有文件均在临时目录中。
use image_sorter::project::{
    AlbumSource, Error, Group, ImagePosition, Item, Lane, MAX_GROUP_DEPTH, NamedProject, Panel,
    Project, ProjectId, ProjectKind, RECORD, ReferenceIndex, ResourceId,
};
use std::fs;
use std::path::Path;
use std::sync::Arc;

fn image(file: &str) -> Item {
    Item::Image { file: file.into() }
}

fn group(children: Vec<Item>) -> Item {
    Item::Group(Group {
        name: "same".into(),
        children,
    })
}

fn resource<'a>(image_root: &'a Path, relative_path: &'a str) -> ResourceId<'a> {
    ResourceId {
        image_root,
        relative_path,
    }
}

#[test]
fn references_keep_each_position_in_display_order_without_touching_disk() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let ordered = [
        image("a.jpg"),
        group(vec![image("a.jpg"), image("a.jpg")]),
        group(vec![image("A.jpg"), group(vec![image("a.jpg")])]),
    ];
    let pending = [
        group(vec![image("sub/a.jpg"), image("a.jpg")]),
        image("a.jpg"),
    ];
    let excluded = ["old.webp".into()];
    let index = ReferenceIndex::from_panels(root, &ordered, &pending, &excluded).unwrap();
    assert_eq!(index.resource_count(), 4);
    assert_eq!(index.occurrence_count(), 9);
    assert_eq!(
        index
            .resources()
            .map(|id| id.relative_path)
            .collect::<Vec<_>>(),
        ["a.jpg", "A.jpg", "sub/a.jpg", "old.webp"]
    );
    let positions = index.positions(resource(root, "a.jpg"));
    assert_eq!(
        positions
            .iter()
            .map(|p| (p.lane, p.indices().collect::<Vec<_>>()))
            .collect::<Vec<_>>(),
        [
            (Lane::Ordered, vec![0]),
            (Lane::Ordered, vec![1, 0]),
            (Lane::Ordered, vec![1, 1]),
            (Lane::Ordered, vec![2, 1, 0]),
            (Lane::Pending, vec![0, 1]),
            (Lane::Pending, vec![1]),
        ]
    );
    assert!(Arc::ptr_eq(&positions[1].parent, &positions[2].parent));
    assert_eq!(
        index.positions(resource(root, "old.webp"))[0].lane,
        Lane::Excluded
    );
    assert!(index.positions(resource(root, "absent.jpg")).is_empty());
    assert!(
        index
            .positions(resource(&root.join("other"), "a.jpg"))
            .is_empty()
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn references_reject_exclusion_conflicts_invalid_paths_and_invalid_groups() {
    let root = Path::new("photos");
    let a = [group(vec![image("a.jpg")])];
    let excluded = ["a.jpg".into(), "a.jpg".into()];
    for (ordered, pending, hidden) in [
        (&a[..], &[][..], &excluded[..1]),
        (&[][..], &a[..], &excluded[..1]),
        (&[][..], &[][..], &excluded[..]),
    ] {
        assert!(
            matches!(ReferenceIndex::from_panels(root,ordered,pending,hidden),
            Err(Error::Duplicate(f)) if f=="a.jpg")
        );
    }
    for bad in ["../a.jpg", "invalid.exe", "sub//a.jpg", "/root.jpg"] {
        assert!(matches!(
            ReferenceIndex::from_panels(root, &[], &[group(vec![image(bad)])], &[]),
            Err(Error::File(_))
        ));
    }
    let mut nested = image("ok.png");
    for _ in 0..MAX_GROUP_DEPTH {
        nested = group(vec![nested]);
    }
    let items = [nested.clone()];
    let index = ReferenceIndex::from_panels(root, &items, &[], &[]).unwrap();
    assert_eq!(
        index.positions(resource(root, "ok.png"))[0].parent.len(),
        MAX_GROUP_DEPTH
    );
    for bad in [
        group(vec![]),
        group(vec![nested]),
        Item::Group(Group {
            name: " ".into(),
            children: vec![image("a.jpg")],
        }),
    ] {
        assert!(matches!(
            ReferenceIndex::from_panels(root, &[bad], &[], &[]),
            Err(Error::Group)
        ));
    }
}

#[test]
fn references_resolve_nested_locations_and_rebuild_after_edits() {
    let root = Path::new("photos");
    let mut project = Project::from_json(
        br#"{"version":2,
        "ordered":[{"type":"group","name":"A","children":[{"type":"image","file":"a.jpg"}]}],
        "pending":[{"type":"group","name":"A","children":[{"type":"image","file":"b.jpg"}]}],
        "excluded":["c.jpg"]}"#,
    )
    .unwrap();
    let snapshot = project.clone();
    let before = snapshot.references(root).unwrap();
    for id in before.resources() {
        let pos = &before.positions(id)[0];
        assert_eq!(snapshot.file_at(pos), Some(id.relative_path));
    }
    for (lane, parent, index) in [
        (Lane::Ordered, vec![], 0),
        (Lane::Ordered, vec![0, 0], 0),
        (Lane::Pending, vec![1], 0),
        (Lane::Pending, vec![0], usize::MAX),
        (Lane::Excluded, vec![0], 0),
        (Lane::Excluded, vec![], 1),
    ] {
        assert_eq!(
            snapshot.file_at(&ImagePosition {
                lane,
                parent: parent.into(),
                index
            }),
            None
        );
    }
    project
        .move_item(Panel::Pending, 0, Panel::Ordered(&[0]), 1)
        .unwrap();
    let after = project.references(root).unwrap();
    let b = resource(root, "b.jpg");
    assert_eq!(before.positions(b)[0].lane, Lane::Pending);
    assert_eq!(after.positions(b)[0].lane, Lane::Ordered);
    assert_eq!(
        after.positions(b)[0].indices().collect::<Vec<_>>(),
        [0, 1, 0]
    );
    assert_eq!(project.file_at(&before.positions(b)[0]), None);
    assert_eq!(project.file_at(&after.positions(b)[0]), Some("b.jpg"));
}

#[test]
fn references_share_identity_across_projects_but_keep_their_own_positions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut project =
        Project::from_json(br#"{"version":1,"ordered":[],"pending":["lost.jpg"],"excluded":[]}"#)
            .unwrap();
    project.save(root).unwrap();
    let default = fs::read(root.join(RECORD)).unwrap();
    let mut album = NamedProject::create(
        root,
        "A",
        ProjectKind::Album(AlbumSource::Root(ProjectId::Default)),
        project.clone(),
    )
    .unwrap();
    album
        .project
        .move_item(Panel::Pending, 0, Panel::Excluded, 0)
        .unwrap();
    album.save().unwrap();
    album.rename("B").unwrap();
    let opened = NamedProject::open(root, album.info().id).unwrap();
    assert_eq!(project.refresh(root).unwrap().missing, ["lost.jpg"]);
    let original = project.references(root).unwrap();
    let copy = opened.project.references(opened.image_root()).unwrap();
    let id = original.resources().next().unwrap();
    assert_eq!(copy.resources().next(), Some(id));
    assert_eq!(original.positions(id)[0].lane, Lane::Pending);
    assert_eq!(copy.positions(id)[0].lane, Lane::Excluded);
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), default);
}

#[test]
fn references_scale_with_many_occurrences_and_unique_resources() {
    let root = Path::new("photos");
    let items: Vec<_> = (0..10_000).map(|i| image(&format!("{i}.png"))).collect();
    let index = ReferenceIndex::from_panels(root, &items, &items, &[]).unwrap();
    assert_eq!(index.resource_count(), 10_000);
    assert_eq!(index.occurrence_count(), 20_000);
    for (i, id) in index.resources().enumerate() {
        let positions = index.positions(id);
        assert_eq!(positions.len(), 2);
        assert_eq!((positions[0].lane, positions[0].index), (Lane::Ordered, i));
        assert_eq!((positions[1].lane, positions[1].index), (Lane::Pending, i));
    }
}

#[test]
fn batch_edits_preserve_card_order_and_never_partially_remove_resources() {
    let mut p=Project::from_json(br#"{"version":1,"ordered":[],"pending":["a.jpg","b.jpg","c.jpg","d.jpg"],"excluded":["e.jpg"]}"#).unwrap();
    let before = p.clone();
    for (panel, indices) in [
        (Panel::Pending, &[][..]),
        (Panel::Pending, &[1, 1]),
        (Panel::Pending, &[2, 1]),
        (Panel::Pending, &[0, 4]),
        (Panel::Ordered(&[0]), &[0]),
        (Panel::Excluded, &[0]),
    ] {
        assert!(p.duplicate_references(panel, indices).is_err());
        assert!(p.remove_references(panel, indices).is_err());
        assert_eq!(p, before);
    }
    assert_eq!(
        p.duplicate_references(Panel::Pending, &[0, 2]).unwrap(),
        3..5
    );
    assert_eq!(
        p.pending(),
        ["a", "b", "c", "a", "c", "d"].map(|f| image(&format!("{f}.jpg")))
    );
    let after = p.clone();
    for indices in [[0, 1], [0, 3]] {
        assert!(matches!(
            p.remove_references(Panel::Pending, &indices),
            Err(Error::LastReference)
        ));
        assert_eq!(p, after);
        assert!(matches!(
            p.move_items(Panel::Pending, &indices, Panel::Excluded, 0),
            Err(Error::SharedExclusion)
        ));
        assert_eq!(p, after);
    }
    p.move_items(Panel::Pending, &[3, 4], Panel::Ordered(&[]), 0)
        .unwrap();
    p.group(&[], 0..2, "inner".into()).unwrap();
    p.group(&[], 0..1, "outer".into()).unwrap();
    p.duplicate_references(Panel::Ordered(&[0]), &[0]).unwrap();
    p.remove_references(Panel::Ordered(&[0, 1]), &[0, 1])
        .unwrap();
    p.remove_references(Panel::Ordered(&[0, 0]), &[0, 1])
        .unwrap();
    assert_eq!(p, before);
}

#[test]
fn album_backup_recovers_repeated_positions_independently() {
    use image_sorter::project::NamedRecovery;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut album = NamedProject::create(
        root,
        "A",
        ProjectKind::Album(AlbumSource::Directory),
        Project::from_json(include_bytes!("../docs/examples/project-v1.json")).unwrap(),
    )
    .unwrap();
    let id = album.info().id;
    let main = id.record_path(root);
    let backup = main.with_added_extension("bak");
    let bytes = fs::read(&main).unwrap();
    album
        .project
        .duplicate_references(Panel::Pending, &[1])
        .unwrap();
    album.save().unwrap();
    assert_eq!(fs::read(&backup).unwrap(), bytes);
    let repeated = NamedProject::open(root, id).unwrap();
    assert_eq!(repeated.project, album.project);
    album
        .project
        .remove_references(Panel::Pending, &[2])
        .unwrap();
    album.save().unwrap();
    fs::write(&main, b"{broken").unwrap();
    NamedRecovery::find(root, id)
        .unwrap()
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(
        NamedProject::open(root, id).unwrap().project,
        repeated.project
    );
    assert!(!root.join(RECORD).exists());
}

#[test]
fn export_copies_ordered_positions_and_writes_an_independent_order() {
    use image_sorter::project::export::{Layout, Options, Plan};
    for archive in [false, true] {
        for layout in [Layout::Flat, Layout::Folders] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path();
            fs::write(root.join("cover.jpg"), b"original").unwrap();
            let mut p =
                Project::from_json(include_bytes!("../docs/examples/project-v5.json")).unwrap();
            if archive {
                fs::write(root.join("skip.jpg"), b"archived").unwrap();
                p.archive_excluded(&[0]).unwrap();
            }
            let target = root.join("copies");
            let plan = Plan::with_options(
                &p,
                root,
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
            assert_eq!(plan.entries().len(), 2);
            assert_ne!(plan.entries()[0].output, plan.entries()[1].output);
            plan.execute(|_| {}).unwrap();
            for entry in plan.entries() {
                assert_eq!(fs::read(target.join(&entry.output)).unwrap(), b"original");
            }
            let (imported, changes) = Project::open(&target).unwrap();
            assert!(!imported.has_repeated_references());
            assert!(imported.archived().is_empty());
            if archive {
                assert_eq!(fs::read(root.join("skip.jpg")).unwrap(), b"archived");
            }
            assert!(changes.missing.is_empty() && changes.added.is_empty());
            assert_eq!(imported.references(&target).unwrap().resource_count(), 2);
            assert!(!root.join(RECORD).exists());
        }
    }
}

#[test]
fn archive_and_restore_preserve_order_and_addressability_without_releasing_membership() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = Project::from_json(
        br#"{"version":4,"ordered":[],"pending":["base.jpg"],"excluded":["a.jpg","b.jpg","c.jpg","d.webp"]}"#,
    )
    .unwrap();
    let original = p.clone();
    for indices in [&[][..], &[2, 1], &[0, 0], &[0, 4]] {
        assert!(p.archive_excluded(indices).is_err());
        assert_eq!(p, original);
    }
    p.archive_excluded(&[0, 2]).unwrap();
    p.archive_excluded(&[1]).unwrap();
    assert!(!p.has_repeated_references());
    assert_eq!(p.archived(), ["a.jpg", "c.jpg", "d.webp"]);
    assert_eq!(p.excluded(), ["b.jpg"]);
    let index = p.references(root).unwrap();
    assert_eq!(index.resource_count(), 5);
    assert_eq!(index.occurrence_count(), 5);
    let pos = &index.positions(resource(root, "c.jpg"))[0];
    assert_eq!((pos.lane, pos.index), (Lane::Archived, 1));
    assert_eq!(p.file_at(pos), Some("c.jpg"));
    assert!(
        p.file_at(&ImagePosition {
            lane: Lane::Archived,
            parent: Arc::from([0]),
            index: 0
        })
        .is_none()
    );
    let saved = p.clone();
    for indices in [&[][..], &[2, 1], &[1, 1], &[0, 3]] {
        assert!(p.restore_archived(indices).is_err());
        assert_eq!(p, saved);
    }
    p.duplicate_references(Panel::Pending, &[0]).unwrap();
    assert!(p.has_repeated_references());
    assert!(matches!(
        p.move_item(Panel::Pending, 0, Panel::Excluded, 0),
        Err(Error::SharedExclusion)
    ));
    p.remove_references(Panel::Pending, &[0]).unwrap();
    assert_eq!(p, saved);
    p.restore_archived(&[0, 2]).unwrap();
    assert_eq!(p.excluded(), ["b.jpg", "a.jpg", "d.webp"]);
    assert_eq!(p.archived(), ["c.jpg"]);
    p.restore_archived(&[0]).unwrap();
    let json = serde_json::to_value(&p).unwrap();
    assert_eq!(json["version"], 4);
    assert!(json.get("archived").is_none());
    assert_eq!(p.excluded(), ["b.jpg", "a.jpg", "d.webp", "c.jpg"]);
}

#[test]
fn archived_album_members_survive_named_save_and_backup_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = Project::from_json(include_bytes!("../docs/examples/project-v6.json")).unwrap();
    let mut album = NamedProject::create(
        root,
        "A",
        ProjectKind::Album(AlbumSource::Directory),
        original.clone(),
    )
    .unwrap();
    let id = album.info().id;
    let path = id.record_path(root);
    album.project.restore_archived(&[0, 1]).unwrap();
    album.save().unwrap();
    let reopened = NamedProject::open(root, id).unwrap();
    assert_eq!(reopened.project, album.project);
    assert!(reopened.project.archived().is_empty());
    fs::write(path, b"{broken").unwrap();
    image_sorter::project::NamedRecovery::find(root, id)
        .unwrap()
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(NamedProject::open(root, id).unwrap().project, original);
}
