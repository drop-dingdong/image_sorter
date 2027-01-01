use super::*;
use crate::project::{AlbumSource, NamedProject, Project, ProjectId, ProjectKind, RECORD};
use std::fs;

const ROOT: AlbumSource = AlbumSource::Root(ProjectId::Default);

fn create(w: &Window, name: &str, source: AlbumSource) -> ProjectId {
    let album = Project::from_json(
        br#"{
        "version":5,
        "ordered":[{"type":"group","name":"Travel","children":[
            {"type":"image","file":"a.jpg"},{"type":"image","file":"e.jpg"}]}],
        "pending":["e.jpg","a.jpg"],"excluded":["d.jpg"]
    }"#,
    )
    .unwrap();
    NamedProject::create(w._dir.path(), name, ProjectKind::Album(source), album)
        .unwrap()
        .info()
        .id
}

fn show(w: &mut Window) {
    w.press("Album ▼");
    w.press("Show album references");
    w.wait_for_label("View · Picks");
    assert!(!w.labels.iter().any(|(t, _)| t == "View · Free"));
    w.press("View · Picks");
    w.wait_for_label("In 2");
}

#[test]
fn read_only_overlay_tracks_group_moves_and_failed_reads() {
    let mut w = Window::new();
    w.load();
    w.debug_outlines.clear();
    let id = create(&w, "Picks", ROOT);
    create(&w, "Free", AlbumSource::Directory);
    let path = id.record_path(w._dir.path());
    let bytes = fs::read(&path).unwrap();
    let source = fs::read(w._dir.path().join(RECORD)).unwrap();
    show(&mut w);
    w.rect("Disk snapshot");
    w.rect("Excl");
    w.rect("No");
    w.rect("1/2");
    w.rect("0/1");
    assert_eq!(w.editor.open_projects().count(), 1);
    assert!(!w.board().has_changes() && !w.board().can_step(false));
    w.press("Change album");
    w.wait_for_label("View · Picks");
    w.press("Cancel");
    w.rect("In 2");
    w.editor
        .board
        .as_mut()
        .unwrap()
        .place(Source(Lane::Ordered, 2), Target::Gap(Lane::Ordered, 0))
        .unwrap();
    w.idle();
    w.rect("1/2");
    w.rect("0/1");
    w.press("Undo");
    w.rect("1/2");
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::write(&path, b"{broken").unwrap();
    w.press("Reload");
    w.wait_for_label("Unknown");
    w.rect("?");
    assert!(
        !w.labels
            .iter()
            .any(|(t, _)| matches!(t.as_str(), "No" | "In 2" | "1/2"))
    );
    fs::write(&path, &bytes).unwrap();
    w.press("Refresh");
    w.wait_for_label("In 2");
    w.press("Hide");
    assert!(w.board().album_view.is_none());
    assert_eq!(fs::read(w._dir.path().join(RECORD)).unwrap(), source);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn live_album_tracks_edits_undo_and_background_discard() {
    let mut w = Window::new();
    w.load();
    let id = create(&w, "Picks", ROOT);
    show(&mut w);
    w.editor.open_project(id).unwrap();
    w.wait_for(|w| w.editor.active_project() == Some(id));
    w.editor
        .board
        .as_mut()
        .unwrap()
        .edit_references(Source(Lane::Pending, 0), ReferenceEdit::Duplicate)
        .unwrap();
    for (count, next) in [("In 3", "Undo"), ("In 2", "Redo"), ("In 3", "")] {
        w.editor.open_project(ProjectId::Default).unwrap();
        w.wait_for_label(count);
        if next.is_empty() {
            break;
        }
        w.editor.open_project(id).unwrap();
        w.idle();
        w.press(next);
    }
    w.editor.remove_session(id);
    w.wait_for_label("Disk snapshot");
    w.rect("In 2");
    assert!(!w.board().can_step(false));
}

#[test]
fn directory_view_preserves_selection_and_filters_unassigned_albums() {
    let mut w = Window::new();
    w.load();
    w.debug_outlines.clear();
    create(&w, "Picks", ROOT);
    create(&w, "Free", AlbumSource::Directory);
    w.manage("Directory images");
    w.wait_for_label("Create album");
    w.press("Filter paths");
    w.frame(vec![Event::Paste("e.jpg".into())]);
    w.press("Select filtered");
    w.press("Show album references");
    w.wait_for_label("View · Free");
    assert!(!w.labels.iter().any(|(t, _)| t == "View · Picks"));
    w.press("View · Free");
    w.wait_for_label("In 2");
    w.rect("1 shown · 6 total · 1 selected");
    w.press("Change album");
    w.wait_for_label("Back");
    w.press("Back");
    w.press("Hide");
    w.rect("1 shown · 6 total · 1 selected");
    w.press("Cancel");
    assert!(w.board().album_view.is_none());
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn nested_coverage_counts_distinct_members_and_clears_on_target_change() {
    let mut w = Window::new();
    w.load();
    create(&w, "Picks", ROOT);
    NamedProject::create(
        w._dir.path(),
        "Empty",
        ProjectKind::Album(ROOT),
        Project::default(),
    )
    .unwrap();
    w.editor.board.as_mut().unwrap().project=Project::from_json(br#"{
        "version":5,
        "ordered":[{"type":"group","name":"Repeated","children":[
          {"type":"image","file":"a.jpg"},
          {"type":"group","name":"Inner","children":[
            {"type":"image","file":"a.jpg"},{"type":"image","file":"d.jpg"},{"type":"image","file":"c.jpg"}
          ]}]}],
        "pending":["e.jpg","f.jpg"],"excluded":["b.jpg"]
    }"#).unwrap();
    w.idle();
    show(&mut w);
    let pos = w.rect("2/3").center();
    w.frame(vec![Event::PointerMoved(pos)]);
    w.wait_for_label("Album images · 2 of 3");
    w.rect("Positions · 3    Excluded · 1");
    w.press("Change album");
    w.wait_for_label("View · Empty");
    w.press("View · Empty");
    w.wait_for_label("0/3");
    assert!(!w.labels.iter().any(|(t, _)| t == "In 2"));
}

#[test]
fn a_reassigned_target_is_no_longer_a_valid_overlay() {
    let mut w = Window::new();
    w.load();
    let id = create(&w, "Picks", ROOT);
    show(&mut w);
    w.editor.open_project(id).unwrap();
    w.wait_for(|w| w.editor.active_project() == Some(id));
    w.editor
        .board
        .as_mut()
        .unwrap()
        .change_source(AlbumSource::Directory)
        .unwrap();
    w.editor.open_project(ProjectId::Default).unwrap();
    w.wait_for_label("Unknown");
    w.press("Change album");
    w.wait_for_label("No available albums for this source.");
}
