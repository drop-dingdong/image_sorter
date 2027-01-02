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
    w.press("Picks ▼");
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
    w.press("↻");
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
    w.press("×");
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
    w.press("All images ▼");
    w.press("Not in album");
    w.rect("0 shown · 6 total · 1 selected");
    w.press("Not in album ▼");
    w.press("In album");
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
    w.press("Picks ▼");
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
    w.press("Picks ▼");
    w.wait_for_label("No available albums for this source.");
}

#[test]
fn filters_keep_original_positions_and_find_individual_group_members() {
    let mut w = Window::new();
    w.load();
    create(&w, "Picks", ROOT);
    show(&mut w);
    w.debug_outlines.clear();
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Pending, [0, 1]);
    w.idle();
    w.press("All images ▼");
    w.press("Not in album");
    w.rect("Ordered  2/3");
    w.rect("Pending  1/2");
    w.rect("1/2");
    w.rect("0/1");
    assert!(
        !w.labels
            .iter()
            .any(|(t, _)| matches!(t.as_str(), "d.jpg" | "e.jpg"))
    );
    assert_eq!(w.board().selection.indices().collect::<Vec<_>>(), [1]);
    w.editor.board.as_mut().unwrap().selection.clear();
    w.frame(vec![
        Event::PointerMoved(w.rect("f.jpg").center()),
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
    ]);
    w.idle();
    assert_eq!(w.board().selection.indices().collect::<Vec<_>>(), [1]);
    w.press("Find images");
    w.wait_for_label("3 / 6 images");
    w.press("Reset");
    w.rect("6 / 6 images");
    w.press("Close  Esc");
    w.press("Not in album ▼");
    w.press("Repeated");
    w.rect("Ordered  1/3");
    w.rect("e.jpg");
    assert_eq!(w.board().selection.len(), 0);
    w.press("Repeated ▼");
    w.press("Excluded");
    w.rect("d.jpg");
    w.rect("Pending  0/2");
    w.press("×");
    w.rect("Ordered  3");
    assert!(!w.board().has_changes() && !w.board().can_step(false));
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn direct_submission_can_stay_on_root_and_updates_live_filter_and_history() {
    let mut w = Window::new();
    w.load();
    let id = create(&w, "Picks", ROOT);
    let path = id.record_path(w._dir.path());
    let saved = fs::read(&path).unwrap();
    show(&mut w);
    w.debug_outlines.clear();
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Pending, [1]);
    w.idle();
    let count = w.rect("Selected 1");
    let name = w.rect("Picks ▼");
    assert!(name.right() < count.left() && (name.center().y - count.center().y).abs() < 3.);
    w.press("Add");
    w.wait_for_label("Review images");
    w.rect("Album · Picks");
    assert!(
        !w.labels
            .iter()
            .any(|(t, _)| matches!(t.as_str(), "Choose another album" | "Restore excluded"))
    );
    w.press("Switch to album after adding");
    w.press("Add to Pending");
    w.wait_for_label("In 1");
    assert_eq!(w.editor.active_project(), Some(ProjectId::Default));
    assert!(!w.board().can_step(false));
    assert_eq!(w.board().selection.indices().collect::<Vec<_>>(), [1]);
    w.rect("Open · unsaved");
    w.press("All images ▼");
    w.press("In album");
    w.rect("Pending  2/2");
    let arrow = w
        .labels
        .iter()
        .find(|(t, r)| t == "▼" && r.top() > 500.)
        .unwrap()
        .1
        .center();
    w.click(arrow, PointerButton::Primary);
    w.press("Copy arrangement");
    w.wait_for_label("Review arrangement");
    w.press("Copy to Pending");
    w.wait_for(|w| w.labels.iter().filter(|(t, _)| t == "In 2").count() == 2);
    assert_eq!(w.editor.active_project(), Some(ProjectId::Default));
    w.editor.open_project(id).unwrap();
    w.idle();
    w.press("Undo");
    w.press("Undo");
    assert!(!w.board().has_changes());
    w.editor.open_project(ProjectId::Default).unwrap();
    w.wait_for_label("Pending  1/2");
    assert_eq!(w.board().selection.len(), 0);
    assert_eq!(fs::read(path).unwrap(), saved);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn narrow_status_bar_keeps_the_album_menu_and_project_state_accessible() {
    let mut w = Window::new();
    w.load();
    let name = "My very long album name with many words and a long ending";
    create(&w, name, ROOT);
    let b = w.editor.board.as_mut().unwrap();
    b.remember_pattern("photos_{number}");
    b.place(Source(Lane::Pending, 1), Target::Gap(Lane::Ordered, 0))
        .unwrap();
    w.idle();
    w.press("Album ▼");
    w.press("Show album references");
    w.wait_for_label(&format!("View · {name}"));
    w.press(&format!("View · {name}"));
    w.wait_for_label("In 2");
    w.press("All images ▼");
    w.press("Not in album");
    w.rect("Unsaved · Settings changed");
    let album = w
        .labels
        .iter()
        .find(|(t, r)| t.ends_with(" ▼") && r.top() > 500. && t.contains('…'))
        .unwrap()
        .1;
    let hide = w.rect("×");
    let stats = w
        .labels
        .iter()
        .find(|(t, r)| r.top() > 500. && (t.starts_with("Selected ") || t.starts_with("Images ")))
        .unwrap()
        .1;
    assert!(
        album.left() >= 15. && album.right() < w.rect("↻").left() && hide.right() < stats.left()
    );
    w.click(album.center(), PointerButton::Primary);
    w.wait_for_label(&format!("View · {name}"));
    w.press("Cancel");
    w.press("×");
    assert!(w.board().album_view.is_none());
}
