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
