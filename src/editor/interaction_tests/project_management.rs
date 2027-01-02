use super::*;
use crate::project::{AlbumSource, NamedProject, ProjectId, ProjectKind};
use std::fs;

fn create(w: &Window, name: &str, kind: ProjectKind) -> ProjectId {
    NamedProject::create(w._dir.path(), name, kind, w.board().project.clone())
        .unwrap()
        .info()
        .id
}

fn parent() -> Window {
    let mut w = Window::new();
    w.load();
    w.project_form("Duplicate project");
    w.frame(vec![Event::Paste("Parent".into())]);
    w.press("Create");
    w
}

#[test]
fn project_picker_groups_and_folds_without_switching_or_moving_actions() {
    let mut w = parent();
    let id = w.board().id();
    let child = ProjectKind::Album(AlbumSource::Root(id));
    create(&w, "Alpha", child);
    create(&w, "Zulu", child);
    create(&w, "Loose", ProjectKind::Album(AlbumSource::Directory));
    w.press("Projects");
    w.wait_for_label("Loose");
    let row = |w: &Window, label: &str| w.labels.iter().rev().find(|(s, _)| s == label).unwrap().1;
    let default = row(&w, "Default");
    let root = row(&w, "Parent");
    assert!(default.top() < root.top());
    assert!(root.top() < w.rect("Alpha").top());
    assert!(root.left() < w.rect("Alpha").left());
    assert!(w.rect("Alpha").top() < w.rect("Zulu").top());
    assert!(w.rect("Zulu").top() < w.rect("Unassigned").top());
    assert!(w.rect("Unassigned").top() < w.rect("Loose").top());
    let rename = w.rect("Rename project");
    assert!(rename.top() > w.rect("Current root · Parent").top());
    w.press("▼");
    assert!(!w.labels.iter().any(|(s, _)| s == "Alpha" || s == "Zulu"));
    assert_eq!(rename, w.rect("Rename project"));
    w.press("▶");
    w.rect("Alpha");
    assert_eq!(id, w.board().id());
    w.press("Cancel");
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn remove_project_rechecks_preview_and_never_adopts_an_unseen_album() {
    let mut w = parent();
    let dir = w._dir.path().to_owned();
    let root = w.board().id();
    let child = ProjectKind::Album(AlbumSource::Root(root));
    let first = create(&w, "First", child);
    let initial = fs::read(first.record_path(&dir)).unwrap();
    w.manage("Remove project");
    w.press("Unassign all…");
    w.press("Cancel");
    assert_eq!(initial, fs::read(first.record_path(&dir)).unwrap());
    w.manage("Remove project");
    w.press("Unassign all…");
    let second = create(&w, "Second", child);
    w.press("Unassign all and remove");
    w.rect("Unassigned · 0 of 1");
    assert!(
        w.labels
            .iter()
            .any(|(s, _)| s.contains("Linked albums changed"))
    );
    assert_eq!(initial, fs::read(first.record_path(&dir)).unwrap());
    assert_eq!(NamedProject::open(&dir, second).unwrap().info().kind, child);
    assert!(root.record_path(&dir).exists());
}

#[test]
fn remove_project_retries_remaining_sources_and_keeps_dirty_album_history() {
    let mut w = parent();
    let dir = w._dir.path().to_owned();
    let root = w.board().id();
    let saved_root = fs::read(root.record_path(&dir)).unwrap();
    let child = ProjectKind::Album(AlbumSource::Root(root));
    let a = create(&w, "First", child);
    let b = create(&w, "Second", child);
    let unrelated = create(
        &w,
        "Other",
        ProjectKind::Album(AlbumSource::Root(ProjectId::Default)),
    );
    let untouched = fs::read(unrelated.record_path(&dir)).unwrap();
    let mut album =
        Board::read_named(dir.clone(), a, Default::default(), &Default::default()).unwrap();
    let original = album.project.clone();
    album
        .place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
        .unwrap();
    let dirty = album.project.clone();
    w.editor.background.push(album);
    w.idle();
    w.manage("Remove project");
    w.press("Unassign all…");
    let bad = b.record_path(&dir).with_added_extension("bak");
    fs::write(&bad, b"broken").unwrap();
    w.press("Unassign all and remove");
    w.rect("Unassigned · 1 of 2");
    w.rect("Saved · First");
    w.rect("Pending · Second");
    assert_eq!(saved_root, fs::read(root.record_path(&dir)).unwrap());
    assert_eq!(NamedProject::open(&dir, b).unwrap().info().kind, child);
    let backup = a.record_path(&dir).with_added_extension("bak");
    let prior = fs::read(&backup).unwrap();
    fs::remove_file(bad).unwrap();
    w.press("Retry removal");
    assert!(!root.record_path(&dir).exists());
    assert_eq!(prior, fs::read(backup).unwrap());
    assert_eq!(untouched, fs::read(unrelated.record_path(&dir)).unwrap());
    for id in [a, b] {
        let saved = NamedProject::open(&dir, id).unwrap();
        assert_eq!(
            saved.info().kind,
            ProjectKind::Album(AlbumSource::Directory)
        );
        assert_eq!(saved.project, original);
    }
    assert_eq!(w.board().id(), a);
    assert_eq!(w.board().kind(), ProjectKind::Album(AlbumSource::Directory));
    assert_eq!(w.board().project, dirty);
    assert!(w.board().has_changes());
    w.press("Undo");
    assert_eq!(w.board().project, original);
    assert!(!w.board().has_changes());
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn locking_workspace_during_refresh_keeps_project_bar_colors_and_positions() {
    for (multi, overlay) in [(false, false), (true, false), (false, true)] {
        let mut w = Window::new();
        w.load();
        if overlay {
            create(
                &w,
                "Child",
                ProjectKind::Album(AlbumSource::Root(ProjectId::Default)),
            );
            w.press("Album ▼");
            w.press("Show album references");
            w.wait_for_label("View · Child");
            w.press("View · Child");
            w.wait_for_label("Disk snapshot");
        }
        if multi {
            let album = create(
                &w,
                "Child",
                ProjectKind::Album(AlbumSource::Root(ProjectId::Default)),
            );
            let album = Board::read_named(
                w._dir.path().to_owned(),
                album,
                Default::default(),
                &Default::default(),
            )
            .unwrap();
            w.editor.activate(album);
        }
        let ctx = Context::default();
        // 在扫描结果被轮询之前检查启动帧和锁定帧，不依赖文件系统速度。
        let render = |editor: &mut Editor, events: Vec<Event>| {
            let out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 540.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if editor.dialog_open() {
                        lock_workspace(ui);
                    }
                    editor.header(ui, &mut view::Actions::default());
                    editor.project_bar(ui);
                    editor.status_bar(ui);
                },
            );
            out.shapes
                .into_iter()
                .filter_map(|s| {
                    let Shape::Text(t) = s.shape else { return None };
                    let label = t.galley.text();
                    matches!(
                        label,
                        "Refresh"
                            | "Album ▼"
                            | "Projects"
                            | "Reset order"
                            | "Child ▼"
                            | "↻"
                            | "All images ▼"
                            | "Save all"
                            | "Default"
                            | "Child"
                            | "×"
                    )
                    .then(|| {
                        (
                            label.to_owned(),
                            t.galley.rect.translate(t.pos.to_vec2()),
                            t.fallback_color,
                        )
                    })
                })
                .collect::<Vec<_>>()
        };
        render(&mut w.editor, vec![]);
        let idle = render(&mut w.editor, vec![]);
        let pos = idle
            .iter()
            .find(|(t, _, _)| t == "Refresh")
            .unwrap()
            .1
            .center();
        let bar = |labels: Vec<(String, Rect, egui::Color32)>| {
            labels
                .into_iter()
                .filter(|(t, _, _)| t != "Refresh")
                .collect::<Vec<_>>()
        };
        let before = bar(idle);
        assert_eq!(
            before.len(),
            5 + 3 * usize::from(multi) + 4 * usize::from(overlay)
        );
        for keyboard in [false, true] {
            for pressed in [true, false] {
                let events = if keyboard {
                    vec![Event::Key {
                        key: Key::F5,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }]
                } else {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                };
                assert_eq!(before, bar(render(&mut w.editor, events)));
            }
            assert!(w.editor.scan.is_some());
            assert_eq!(before, bar(render(&mut w.editor, vec![])));
            w.editor.scan = None;
            assert_eq!(before, bar(render(&mut w.editor, vec![])));
        }
    }
}

#[test]
fn remove_project_requires_restoring_linked_backups_and_a_valid_root() {
    let mut w = parent();
    let dir = w._dir.path().to_owned();
    let id = w.board().id();
    let child = ProjectKind::Album(AlbumSource::Root(id));
    let path = create(&w, "Album backup", child).record_path(&dir);
    let backup = path.with_added_extension("bak");
    fs::rename(&path, &backup).unwrap();
    w.manage("Remove project");
    w.rect("Restore linked album backups before unassigning all albums.");
    assert!(!w.labels.iter().any(|(s, _)| s == "Unassign all…"));
    w.press("Cancel");
    fs::rename(backup, &path).unwrap();
    let original = fs::read(&path).unwrap();
    w.manage("Remove project");
    w.press("Unassign all…");
    fs::write(id.record_path(&dir).with_added_extension("bak"), b"broken").unwrap();
    w.press("Unassign all and remove");
    w.rect("Unassigned · 0 of 1");
    assert_eq!(fs::read(path).unwrap(), original);
    assert!(id.record_path(&dir).exists());
}

#[test]
fn album_menu_escape_preserves_root_selection_and_album_tabs_disable_it() {
    let mut w = Window::new();
    w.load();
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Pending, [0]);
    w.idle();
    w.press("Album ▼");
    w.rect("Add to album");
    w.key(Key::Escape);
    assert_eq!(w.board().selection.len(), 1);
    w.project_form("New album");
    w.frame(vec![Event::Paste("Example".into())]);
    w.press("Create");
    w.press("Album ▼");
    assert!(
        !w.labels
            .iter()
            .any(|(s, _)| s == "New album" || s == "Add to album")
    );
    w.rect("Reset order");
}
