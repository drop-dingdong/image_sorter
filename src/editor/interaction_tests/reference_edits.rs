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

fn drag_to_excluded(w: &mut Window, label: &str) {
    let start = w.rect(label).center();
    let end = w.rect("Drop images here").center();
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    w.frame(vec![Event::PointerMoved(start), pointer(start, true)]);
    w.frame(vec![Event::PointerMoved(start - vec2(0., 20.))]);
    assert!(w.editor.drag.is_some());
    w.frame(vec![Event::PointerMoved(end)]);
    w.frame(vec![pointer(end, false)]);
    w.idle();
}

#[test]
fn dragging_a_shared_image_reviews_before_edit_and_supports_both_choices() {
    let mut w = Window::new();
    w.load();
    let original = w.board().project.clone();
    menu(&mut w, "Duplicate");
    w.press("Duplicate references");
    w.press("Save order");
    w.debug_outlines.clear();
    let before = w.board().project.clone();
    let bytes = fs::read(w._dir.path().join(RECORD)).unwrap();
    for escape in [true, false] {
        drag_to_excluded(&mut w, "e.jpg");
        w.rect("Exclude repeated images?");
        w.rect("1 of 2 dragged  ·  e.jpg");
        assert_eq!(w.board().project, before);
        if escape {
            w.key(Key::Escape)
        } else {
            w.press("Cancel")
        }
        assert!(w.editor.projects.is_none());
        assert!(!w.board().has_changes());
        assert!(w.board().selection.indices().eq([1]));
        assert!(w.board().focus == Some(Source(Lane::Pending, 1)));
    }
    drag_to_excluded(&mut w, "e.jpg");
    w.press("Keep other positions");
    assert_eq!(w.board().project, original);
    w.press("Undo");
    assert_eq!(w.board().project, before);
    assert!(!w.board().has_changes());
    drag_to_excluded(&mut w, "e.jpg");
    w.press("Exclude all positions");
    let excluded = w.board().project.clone();
    assert_eq!(excluded.excluded(), ["e.jpg"]);
    assert_eq!(excluded.pending().len(), 1);
    assert!(!excluded.has_repeated_references());
    assert_eq!(fs::read(w._dir.path().join(RECORD)).unwrap(), bytes);
    w.press("Undo");
    assert_eq!(w.board().project, before);
    assert!(!w.board().has_changes());
    w.press("Redo");
    assert_eq!(w.board().project, excluded);
    w.press("Save order");
    assert_eq!(Project::open(w._dir.path()).unwrap().0, excluded);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn mixed_drag_keeps_other_positions_and_still_excludes_unique_images_in_one_step() {
    let mut w = Window::new();
    w.load();
    menu(&mut w, "Duplicate");
    w.press("Duplicate references");
    let before = w.board().project.clone();
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Pending, [0, 2]);
    w.idle();
    drag_to_excluded(&mut w, "e.jpg");
    w.rect("1 of 1 dragged  ·  f.jpg");
    assert!(
        w.labels
            .iter()
            .any(|(label, _)| label.contains("will still move to Excluded"))
    );
    w.press("Keep other positions");
    assert_eq!(w.board().project.excluded(), ["f.jpg"]);
    assert!(matches!(w.board().project.pending(), [Item::Image{file}] if file=="e.jpg"));
    assert!(w.board().selection.contains(Source(Lane::Excluded, 0)));
    w.press("Undo");
    assert_eq!(w.board().project, before);
    assert!(w.board().selection.indices().eq([0, 2]));
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Pending, [0, 1, 2]);
    w.idle();
    drag_to_excluded(&mut w, "e.jpg");
    w.rect("2 of 2 dragged  ·  e.jpg");
    assert!(!w.labels.iter().any(|(s, _)| s == "Keep other positions"));
    w.press("Exclude all positions");
    assert_eq!(w.board().project.excluded(), ["e.jpg", "f.jpg"]);
    assert!(w.board().selection.indices().eq([0, 1]));
    w.press("Undo");
    assert_eq!(w.board().project, before);
    drag_to_excluded(&mut w, "d.jpg");
    assert!(w.editor.projects.is_none());
    assert_eq!(w.board().project.excluded(), ["d.jpg"]);
    assert!(w.board().project.has_repeated_references());
}

#[test]
fn missing_counts_track_exclusion_undo_refresh_and_file_return() {
    let mut w = Window::new();
    w.load();
    menu(&mut w, "Duplicate");
    w.press("Duplicate references");
    for file in ["e.jpg", "a.jpg"] {
        fs::remove_file(w._dir.path().join(file)).unwrap();
    }
    w.press("Refresh");
    w.wait_for_label("Missing 2 (3)");
    assert!(w.editor.message.contains("Missing 2 (3)"));
    w.press("Missing 2 (3)");
    w.rect("Missing images · 2     Positions · 3");
    w.key(Key::Escape);
    drag_to_excluded(&mut w, "e.jpg");
    w.press("Exclude all positions");
    w.rect("Missing 2");
    w.press("Undo");
    w.rect("Missing 2 (3)");
    fs::write(w._dir.path().join("e.jpg"), []).unwrap();
    w.press("Refresh");
    w.wait_for_label("Missing 1");
    w.press("Redo");
    w.rect("Missing 1");
    assert_eq!(w.board().project.excluded(), ["e.jpg"]);
}
