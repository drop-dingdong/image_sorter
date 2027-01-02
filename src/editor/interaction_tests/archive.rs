use super::*;
use crate::project::{AlbumSource, NamedProject, Project, ProjectId, ProjectKind, RECORD};
use std::fs;

fn with_excluded() -> Window {
    let mut w = Window::new();
    w.load();
    w.editor.prefs.collapsed = false;
    let b = w.editor.board.as_mut().unwrap();
    b.project
        .move_items(Panel::Pending, &[0, 1], Panel::Excluded, 0)
        .unwrap();
    b.selection.replace(Lane::Excluded, [0]);
    b.focus = Some(Source(Lane::Excluded, 1));
    b.save().unwrap();
    w.idle();
    w.debug_outlines.clear();
    w
}

#[test]
fn archive_selection_cancel_refresh_and_restore_have_one_step_each() {
    let mut w = with_excluded();
    let dir = w._dir.path().to_owned();
    let saved = fs::read(dir.join(RECORD)).unwrap();
    w.press("Archive");
    w.rect("2 shown · 1 selected · 0 missing in this list");
    w.rect("Saving or auto-saving will use order format v6.");
    w.press("Cancel");
    assert!(!w.board().has_changes() && !w.board().can_step(false));
    w.press("Archive");
    w.press("Archive selected");
    assert_eq!(w.board().project.archived(), ["e.jpg"]);
    assert_eq!(w.board().project.excluded(), ["f.jpg"]);
    assert_eq!(w.board().selection.len(), 0);
    assert!(w.board().focus == Some(Source(Lane::Excluded, 0)));
    w.press("Undo");
    assert!(!w.board().has_changes());
    assert!(w.board().selection.indices().eq([0]));
    assert!(w.board().focus == Some(Source(Lane::Excluded, 1)));
    w.press("Redo");
    assert_eq!(fs::read(dir.join(RECORD)).unwrap(), saved);
    w.press("Save order");
    fs::write(dir.join("g.webp"), []).unwrap();
    w.press("Refresh");
    w.wait_for(|w| w.editor.scan.is_none());
    assert_eq!(w.board().project.pending().len(), 1);
    assert_eq!(w.board().project.archived(), ["e.jpg"]);
    w.press("Undo");
    assert_eq!(w.board().project.excluded(), ["e.jpg", "f.jpg"]);
    assert_eq!(
        serde_json::to_value(&w.board().project).unwrap()["version"],
        4
    );
    w.press("Redo");
    w.press("Archive (1)");
    w.rect("Archived (1)");
    w.press("Select all");
    w.press("Restore to Excluded");
    assert_eq!(w.board().project.excluded(), ["f.jpg", "e.jpg"]);
    assert!(w.board().selection.indices().eq([1]));
    w.press("Undo");
    assert_eq!(w.board().project.archived(), ["e.jpg"]);
    w.press("Redo");
    w.press("Save order");
    assert_eq!(Project::open(&dir).unwrap().0, w.board().project);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn archive_all_missing_stays_out_of_search_and_can_be_restored_by_path() {
    let mut w = with_excluded();
    fs::remove_file(w._dir.path().join("e.jpg")).unwrap();
    w.press("Refresh");
    w.wait_for_label("Missing 1");
    w.press("Archive");
    w.press("Select all");
    w.press("Archive selected");
    w.rect("Missing 0");
    w.press("Find images");
    w.wait_for_label("4 / 4 images");
    w.press("Close  Esc");
    w.press("Refresh");
    w.wait_for(|w| w.editor.scan.is_none());
    w.rect("Missing 0");
    w.press("Archive (2)");
    w.rect("Missing · e.jpg");
    w.press("Filter paths");
    w.frame(vec![Event::Paste("e.jpg".into())]);
    w.press("Select filtered");
    w.rect("1 shown · 1 selected · 1 missing in this list");
    w.press("Restore to Excluded");
    w.rect("Missing 1");
    assert_eq!(w.board().project.excluded(), ["e.jpg"]);
    assert_eq!(w.board().project.archived(), ["f.jpg"]);
    fs::write(w._dir.path().join("e.jpg"), []).unwrap();
    w.press("Undo");
    w.press("Refresh");
    w.wait_for(|w| w.editor.scan.is_none());
    assert!(w.board().missing.is_empty());
    assert_eq!(w.board().project.archived(), ["e.jpg", "f.jpg"]);
    assert!(w.board().project.pending().is_empty());
    w.press("Redo");
    assert!(w.board().missing.is_empty());
    assert_eq!(w.board().project.excluded(), ["e.jpg"]);
}

#[test]
fn album_archive_badges_and_filtered_groups_track_edits_and_discard() {
    let mut w = Window::new();
    w.load();
    let root = w.board().project.clone();
    let project = Project::from_json(
        br#"{"version":1,"ordered":[],"pending":[],"excluded":["a.jpg","e.jpg"]}"#,
    )
    .unwrap();
    let id = NamedProject::create(
        w._dir.path(),
        "Picks",
        ProjectKind::Album(AlbumSource::Root(ProjectId::Default)),
        project,
    )
    .unwrap()
    .info()
    .id;
    w.press("Album ▼");
    w.press("Show album references");
    w.wait_for_label("View · Picks");
    w.press("View · Picks");
    w.wait_for_label("Excl");
    w.editor.open_project(id).unwrap();
    w.wait_for(|w| w.editor.active_project() == Some(id));
    w.press("Archive");
    w.press("Select all");
    w.press("Archive selected");
    w.editor.open_project(ProjectId::Default).unwrap();
    w.wait_for_label("Arch");
    w.press("All images ▼");
    w.press("Archived");
    w.rect("1/2");
    w.rect("Ordered  1/3");
    w.rect("Pending  1/2");
    w.press("Archived ▼");
    w.press("In album");
    w.rect("Pending  1/2");
    w.press("In album ▼");
    w.press("Not in album");
    w.rect("f.jpg");
    assert!(!w.labels.iter().any(|(t, _)| t == "e.jpg"));
    w.press("Not in album ▼");
    w.press("All images");
    w.editor.remove_session(id);
    w.wait_for_label("Excl");
    assert_eq!(w.board().project, root);
    assert!(!w.board().has_changes());
}

#[test]
fn context_archive_uses_clicked_card_and_restores_from_collapsed_panel() {
    let mut w = with_excluded();
    w.editor.prefs.pending = 0.4;
    w.editor.board.as_mut().unwrap().selection.clear();
    w.idle();
    let pos = w.rect("e.jpg").center();
    w.click(pos, PointerButton::Secondary);
    w.press("Archive…");
    w.rect("2 shown · 1 selected · 0 missing in this list");
    w.press("Archive selected");
    assert_eq!(w.board().project.archived(), ["e.jpg"]);
    w.editor.prefs.collapsed = true;
    w.idle();
    w.press("Archive (1)");
    w.press("Select all");
    w.press("Restore to Excluded");
    assert!(!w.editor.prefs.collapsed);
    assert_eq!(w.board().project.excluded(), ["f.jpg", "e.jpg"]);
    assert_eq!(w.board().selection.len(), 1);
}

#[test]
fn archive_filter_handles_long_lists_and_leaves_no_hidden_checks() {
    let mut w = Window::new();
    w.load();
    let b = w.editor.board.as_mut().unwrap();
    let files: Vec<_> = (0..200).map(|i| format!("item{i:03}.png")).collect();
    let record = serde_json::json!({
        "version": 1, "ordered": [], "pending": [], "excluded": files
    });
    b.project = Project::from_json(&serde_json::to_vec(&record).unwrap()).unwrap();
    w.idle();
    w.press("Archive");
    w.press("Select all");
    w.press("Filter paths");
    w.frame(vec![Event::Paste("item19".into())]);
    w.rect("10 shown · 10 selected · 0 missing in this list");
    w.press("Archive selected");
    assert_eq!(w.board().project.archived().len(), 10);
    assert_eq!(w.board().project.archived()[0], "item190.png");
    assert_eq!(w.board().project.excluded().len(), 190);
}
