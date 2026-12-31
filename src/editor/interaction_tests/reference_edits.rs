use super::*;
use crate::project::{Project, RECORD};
use std::fs;

fn menu(w: &mut Window, choice: &str) {
    w.click(w.rect("e.jpg").center(), PointerButton::Secondary);
    w.press(choice);
}

#[test]
fn duplicate_confirmation_cancel_save_refresh_and_keep_clicked() {
    let mut w = Window::new();
    w.load();
    w.debug_outlines.clear();
    let dir = w._dir.path().to_owned();
    let original = w.board().project.clone();
    let bytes = fs::read(dir.join(RECORD)).unwrap();
    menu(&mut w, "Duplicate");
    w.rect("Duplicate references?");
    w.press("Cancel");
    assert_eq!(w.board().project, original);
    assert!(!w.board().has_changes() && !w.board().can_step(false));
    menu(&mut w, "Duplicate");
    w.press("Duplicate references");
    let repeated = w.board().project.clone();
    assert!(repeated.has_repeated_references());
    assert_eq!(repeated.pending().len(), 3);
    assert!(w.board().focus == Some(Source(Lane::Pending, 1)));
    assert!(w.board().selection.indices().eq([1]));
    assert_eq!(fs::read(dir.join(RECORD)).unwrap(), bytes);
    w.press("Undo");
    assert_eq!(w.board().project, original);
    assert!(!w.board().has_changes());
    w.press("Redo");
    assert_eq!(w.board().project, repeated);
    w.press("Save order");
    assert_eq!(Project::open(&dir).unwrap().0, repeated);
    w.press("Refresh");
    w.wait_for(|w| w.editor.scan.is_none());
    assert_eq!(w.board().project, repeated);
    menu(&mut w, "Duplicate");
    assert_eq!(w.board().reference_count("e.jpg"), 3);
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Pending, [0, 1]);
    w.idle();
    menu(&mut w, "Keep this one in selection");
    assert_eq!(w.board().project, repeated);
    assert!(w.board().selection.indices().eq([0]));
    assert!(!w.board().has_changes());
    menu(&mut w, "Remove reference");
    assert_eq!(w.board().project, original);
    w.press("Undo");
    assert_eq!(w.board().project, repeated);
    assert!(!w.board().has_changes());
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn removal_prunes_an_empty_group_and_undo_restores_the_original_level() {
    let mut w = Window::new();
    w.load();
    let b = w.editor.board.as_mut().unwrap();
    let original = b.project.clone();
    let first = Source(Lane::Ordered, 0);
    b.edit_references(first, ReferenceEdit::Duplicate).unwrap();
    let repeated = b.project.clone();
    b.path = vec![0];
    b.selection.replace(Lane::Ordered, [0, 1]);
    b.focus = Some(first);
    b.edit_references(first, ReferenceEdit::Remove).unwrap();
    assert_eq!(b.project, original);
    assert!(b.path.is_empty() && b.focus.is_none());
    b.step(false);
    assert_eq!(b.project, repeated);
    assert_eq!(b.path, [0]);
    assert!(b.selection.indices().eq([0, 1]));
    b.step(true);
    assert_eq!(b.project, original);
    assert!(b.path.is_empty());
}

#[test]
fn new_album_flattens_repeats_and_removing_a_member_warns_about_other_positions() {
    let mut w = Window::new();
    w.load();
    menu(&mut w, "Duplicate");
    w.press("Duplicate references");
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Pending, [0, 1]);
    w.idle();
    w.project_form("New album");
    assert!(w.labels.iter().any(|(s, _)| s.contains("each image once")));
    w.frame(vec![Event::Paste("Example".into())]);
    w.press("Create");
    assert_eq!(w.board().project.pending().len(), 1);
    menu(&mut w, "Duplicate");
    w.press("Duplicate references");
    let repeated = w.board().project.clone();
    menu(&mut w, "Remove from album…");
    assert!(w.labels.iter().any(|(s, _)| s.contains("All 2 positions")));
    w.press("Remove");
    assert!(w.board().project.pending().is_empty());
    assert!(!w.board().project.has_repeated_references());
    w.press("Undo");
    assert_eq!(w.board().project, repeated);
}
