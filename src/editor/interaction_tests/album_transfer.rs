use super::*;
use crate::project::{AlbumSource, NamedProject, Project, ProjectId, ProjectKind, RECORD};
use std::fs;

const ROOT: AlbumSource = AlbumSource::Root(ProjectId::Default);

fn create(w: &Window, name: &str, source: AlbumSource, project: Project) -> ProjectId {
    NamedProject::create(w._dir.path(), name, ProjectKind::Album(source), project)
        .unwrap()
        .info()
        .id
}

fn preview(w: &mut Window, name: &str) {
    w.wait_for_label("Choose an album");
    w.press(&format!("To · {name}"));
    w.wait_for_label("Review images");
}

fn directory_preview(w: &mut Window, query: &str) {
    w.manage("Directory images");
    w.wait_for_label("Create album");
    w.press("Filter paths");
    w.frame(vec![Event::Paste(query.into())]);
    w.press("Select filtered");
    w.press("Add to album");
    w.wait_for_label("Choose an album");
    assert!(!w.labels.iter().any(|(s, _)| s == "To · Linked"));
    preview(w, "Free");
}

fn image(file: &str) -> Item {
    Item::Image {
        file: file.to_owned(),
    }
}

#[test]
fn dirty_target_uses_live_positions_and_one_undo_without_editing_source() {
    let mut w = Window::new();
    w.load();
    let dir = w._dir.path().to_owned();
    let source_bytes = fs::read(dir.join(RECORD)).unwrap();
    let saved = Project::album(vec![image("a.jpg"), image("b.jpg")], false).unwrap();
    let id = create(&w, "Linked", ROOT, saved.clone());
    create(&w, "Free", AlbumSource::Directory, Project::default());
    let mut target =
        Board::read_named(dir.clone(), id, Default::default(), &Default::default()).unwrap();
    target
        .place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
        .unwrap();
    target
        .place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
        .unwrap();
    target.selection.replace(Lane::Ordered, [0]);
    let original = target.project.clone();
    let session = target.session;
    w.editor.background.push(target);
    let source = w.editor.board.as_mut().unwrap();
    source
        .place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 3))
        .unwrap();
    source.selection.replace(Lane::Ordered, [0, 1, 2]);
    let original_source = source.project.clone();
    w.idle();
    w.manage("Add to album");
    assert!(!w.labels.iter().any(|(s, _)| s == "To · Free"));
    preview(&mut w, "Linked");
    w.rect("Existing · Excluded #1 · a.jpg");
    w.rect("Existing · Ordered #1 · b.jpg");
    w.rect("New · 2    Already in album · 2    Missing among new · 0");
    w.press("Choose another album");
    preview(&mut w, "Linked");
    w.press("Add new only");
    let b = w.board();
    assert_eq!(b.session, session);
    assert_eq!(b.project.ordered(), original.ordered());
    assert_eq!(b.project.excluded(), original.excluded());
    assert_eq!(b.project.pending(), [image("c.jpg"), image("d.jpg")]);
    assert!(b.order_dirty && b.can_step(false));
    assert_eq!(b.selection.indices().collect::<Vec<_>>(), [0, 1]);
    let result = b.project.clone();
    assert_eq!(NamedProject::open(&dir, id).unwrap().project, saved);
    w.press("Undo");
    assert_eq!(w.board().project, original);
    assert_eq!(w.board().selection.lane(), Some(Lane::Ordered));
    assert!(w.board().can_step(false));
    w.press("Redo");
    assert_eq!(w.board().project, result);
    w.press("Default •");
    let b = w.board();
    assert_eq!(b.project, original_source);
    assert_eq!(b.selection.indices().collect::<Vec<_>>(), [0, 1, 2]);
    assert!(b.order_dirty && b.can_step(false));
    w.manage("Add to album");
    preview(&mut w, "Linked");
    w.rect("New · 0    Already in album · 4    Missing among new · 0");
    w.rect("Existing · Pending #1 · c.jpg");
    w.press("Add new only");
    w.rect("Review images");
    w.press("Cancel");
    assert_eq!(w.board().project, original_source);
    assert_eq!(fs::read(dir.join(RECORD)).unwrap(), source_bytes);
    w.press("Linked •");
    w.press("Undo");
    assert_eq!(w.board().project, original);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn closed_target_cancel_conflict_and_retry_with_missing_excluded_member() {
    let mut w = Window::new();
    w.load();
    let root = w._dir.path().to_owned();
    let id = create(&w, "Linked", ROOT, Project::default());
    let path = id.record_path(&root);
    let bytes = fs::read(&path).unwrap();
    let b = w.editor.board.as_mut().unwrap();
    b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
        .unwrap();
    b.selection.replace(Lane::Excluded, [0]);
    fs::remove_file(root.join("e.jpg")).unwrap();
    w.idle();
    for step in 0..3 {
        w.manage("Add to album");
        preview(&mut w, "Linked");
        w.rect("Add missing · e.jpg");
        assert_eq!(w.editor.open_projects().count(), 1);
        if step == 0 {
            w.press("Cancel");
            assert_eq!(fs::read(&path).unwrap(), bytes);
        } else if step == 1 {
            fs::write(&path, b"external edit").unwrap();
            w.press("Add to Pending");
            assert!(w.labels.iter().any(|(s, _)| s.contains("changed on disk")));
            w.press("Cancel");
            assert_eq!(fs::read(&path).unwrap(), b"external edit");
            fs::write(&path, &bytes).unwrap();
        } else {
            w.press("Add to Pending");
            break;
        }
        assert_eq!(w.board().id(), ProjectId::Default);
        assert_eq!(w.editor.open_projects().count(), 1);
    }
    assert_eq!(w.board().id(), id);
    assert!(w.board().missing.contains("e.jpg"));
    assert_eq!(w.board().project.pending(), [image("e.jpg")]);
    w.press("Undo");
    assert!(!w.board().has_changes() && w.board().missing.is_empty());
    w.press("Refresh");
    w.wait_for(|w| w.editor.scan.is_none());
    w.press("Redo");
    assert!(w.board().missing.contains("e.jpg"));
    fs::write(root.join("e.jpg"), []).unwrap();
    w.press("Refresh");
    w.wait_for(|w| w.editor.scan.is_none());
    w.press("Undo");
    w.press("Redo");
    assert!(w.board().missing.is_empty());
    w.press("Save order");
    assert_eq!(
        NamedProject::open(&root, id).unwrap().project,
        w.board().project
    );
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn directory_targets_only_unassigned_and_undo_restores_format_and_history() {
    let mut w = Window::new();
    w.load();
    let dir = w._dir.path().to_owned();
    fs::create_dir(dir.join("nested")).unwrap();
    fs::write(dir.join("nested/photo.webp"), []).unwrap();
    create(&w, "Linked", ROOT, Project::default());
    let id = create(&w, "Free", AlbumSource::Directory, Project::default());
    directory_preview(&mut w, "NESTED/");
    assert!(w.labels.iter().any(|(s, _)| s.contains("format v4")));
    w.press("Add to Pending");
    assert_eq!(w.board().id(), id);
    let session = w.board().session;
    let first = w.board().project.clone();
    assert_eq!(first.pending(), [image("nested/photo.webp")]);
    w.press("Undo");
    assert_eq!(w.board().project, Project::default());
    assert!(!w.board().has_changes());
    w.press("Redo");
    assert_eq!(w.board().project, first);
    w.press("Save order");
    assert_eq!(NamedProject::open(&dir, id).unwrap().project, first);
    directory_preview(&mut w, "a.jpg");
    w.press("Add to Pending");
    assert_eq!(w.board().session, session);
    assert_eq!(w.editor.open_projects().count(), 2);
    assert_eq!(
        w.board().project.pending(),
        [image("nested/photo.webp"), image("a.jpg")]
    );
    w.press("Undo");
    assert_eq!(w.board().project, first);
    assert!(!w.board().has_changes());
    w.press("Undo");
    assert!(w.board().has_changes());
    w.press("Save order");
    assert_eq!(
        NamedProject::open(&dir, id).unwrap().project,
        Project::default()
    );
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn nested_existing_positions_and_wrong_source_are_not_silently_accepted() {
    let mut w = Window::new();
    w.load();
    let b = w.editor.board.as_mut().unwrap();
    b.selection.replace(Lane::Ordered, [0]);
    let group = Project::album(b.album_items(None), true).unwrap();
    let id = create(&w, "Linked", ROOT, group);
    w.manage("Add to album");
    preview(&mut w, "Linked");
    w.rect("Existing · Pending #1.1 · a.jpg");
    w.rect("Existing · Pending #1.2 · b.jpg");
    w.press("Cancel");
    w.manage("Add to album");
    NamedProject::open(w._dir.path(), id)
        .unwrap()
        .change_source(AlbumSource::Directory)
        .unwrap();
    w.press("To · Linked");
    w.wait_for_label("Could not prepare project");
    w.press("Cancel");
    w.manage("Add to album");
    assert!(
        w.labels
            .iter()
            .any(|(s, _)| s.contains("No available albums"))
    );
    w.press("Cancel");
    assert_eq!(w.editor.open_projects().count(), 1);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn unsaved_removal_can_be_added_back_and_undone_separately() {
    let mut w = Window::new();
    w.load();
    let dir = w._dir.path().to_owned();
    let saved = Project::album(vec![image("e.jpg"), image("a.jpg")], false).unwrap();
    let id = create(&w, "Linked", ROOT, saved.clone());
    let mut target =
        Board::read_named(dir.clone(), id, Default::default(), &Default::default()).unwrap();
    target.remove_members(["e.jpg".to_owned()].into()).unwrap();
    let after_removal = target.project.clone();
    w.editor.background.push(target);
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Pending, [0]);
    w.idle();
    w.manage("Add to album");
    preview(&mut w, "Linked");
    w.rect("New · 1    Already in album · 0    Missing among new · 0");
    w.press("Add to Pending");
    assert_eq!(
        w.board().project.pending(),
        [image("a.jpg"), image("e.jpg")]
    );
    w.press("Undo");
    assert_eq!(w.board().project, after_removal);
    w.press("Undo");
    assert_eq!(w.board().project, saved);
    assert!(!w.board().has_changes());
    w.press("Redo");
    w.press("Redo");
    assert_eq!(
        w.board().project.pending(),
        [image("a.jpg"), image("e.jpg")]
    );
    assert_eq!(NamedProject::open(&dir, id).unwrap().project, saved);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}
