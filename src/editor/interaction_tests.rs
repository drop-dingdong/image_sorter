//! 以最小窗口运行真实工作区，检查弹窗、跨帧输入和布局切换，不写入用户偏好。
mod album_transfer;
mod album_view;
mod archive;
mod project_management;
mod reference_edits;
use super::*;
use crate::project::{Item, Panel};
use egui::{Context, Event, PointerButton, Pos2, RawInput, Rect, Shape, vec2};

struct Window {
    ctx: Context,
    editor: Editor,
    labels: Vec<(String, Rect)>,
    debug_outlines: Vec<Rect>,
    opened_urls: Vec<String>,
    _dir: tempfile::TempDir,
}

impl Window {
    fn new() -> Self {
        let ctx = Context::default();
        egui_extras::install_image_loaders(&ctx);
        Self {
            ctx,
            editor: Editor::default(),
            labels: vec![],
            debug_outlines: vec![],
            opened_urls: vec![],
            _dir: tempfile::tempdir().unwrap(),
        }
    }

    fn load(&mut self) {
        let root = self._dir.path();
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg", "f.jpg"] {
            std::fs::write(root.join(name), []).unwrap();
        }
        let mut b = Board::open(root.into(), Default::default()).unwrap();
        b.project
            .move_items(Panel::Pending, &[0, 1, 2, 3], Panel::Ordered(&[]), 0)
            .unwrap();
        b.project.group(&[], 0..2, "same".into()).unwrap();
        b.project.group(&[], 1..2, "same".into()).unwrap();
        b.save().unwrap();
        self.editor.directory = root.display().to_string();
        self.editor.board = Some(b);
        self.idle();
    }

    fn board(&self) -> &Board {
        self.editor.board.as_ref().unwrap()
    }

    fn frame(&mut self, events: Vec<Event>) {
        let output = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 540.))),
                events,
                ..Default::default()
            },
            |ui| self.editor.show(ui),
        );
        for command in output.platform_output.commands {
            if let egui::OutputCommand::OpenUrl(url) = command {
                self.opened_urls.push(url.url);
            }
        }
        // egui 调试版会在两帧间控件 ID 异常变化时额外绘制红框。
        self.debug_outlines
            .extend(output.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Rect(r)
                    if r.stroke.color == egui::Color32::RED
                        && r.stroke_kind == egui::StrokeKind::Outside =>
                {
                    Some(r.rect)
                }
                _ => None,
            }));
        self.labels = output
            .shapes
            .into_iter()
            .filter_map(|s| {
                let Shape::Text(t) = s.shape else { return None };
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                // egui 可能保留被完全裁掉的绘图指令。此处只把真正可见的文字交给交互测试。
                let visible = s.clip_rect.intersect(rect);
                visible
                    .is_positive()
                    .then(|| (t.galley.text().to_owned(), visible))
            })
            .collect();
    }

    fn idle(&mut self) {
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn rect(&self, label: &str) -> Rect {
        self.labels
            .iter()
            .find(|(t, _)| t == label)
            .unwrap_or_else(|| panic!("missing {label} in {:?}", self.labels))
            .1
    }

    fn key(&mut self, key: Key) {
        self.frame(
            [true, false]
                .into_iter()
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect(),
        );
        self.idle();
    }

    fn click(&mut self, pos: Pos2, button: PointerButton) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        self.idle();
    }

    fn press(&mut self, label: &str) {
        self.click(self.rect(label).center(), PointerButton::Primary);
    }
}

#[test]
fn closing_after_staging_groups_keeps_status_message_stable() {
    for choice in ["Discard", "Save and exit", "Cancel"] {
        let mut w = Window::new();
        w.load();
        let b = w.editor.board.as_mut().unwrap();
        b.selection.replace(Lane::Ordered, [0, 1]);
        b.place(Source(Lane::Ordered, 0), Target::Gap(Lane::Pending, 0))
            .unwrap();
        w.editor.message = "Ready".into();
        w.idle();
        w.debug_outlines.clear();
        w.editor.request(Next::Close);
        w.idle();
        w.press(choice);
        assert!(w.editor.confirm.is_none());
        assert_eq!(w.editor.board.is_some(), choice == "Cancel");
        assert!(
            w.debug_outlines.is_empty(),
            "{choice}: {:?}",
            w.debug_outlines
        );
    }
}

#[test]
fn help_centers_actions_next_to_single_and_wrapped_descriptions() {
    let mut w = Window::new();
    w.idle();
    w.key(Key::F1);
    // 从帮助正文开始查找，跳过工具栏上的同名按钮（如 Refresh）。
    let rows = w
        .labels
        .iter()
        .skip_while(|(text, _)| text != "Folder address");
    for (action, description) in [
        ("Up / Down", "Choose a suggestion."),
        ("Esc", "Dismiss suggestions"),
        ("Refresh", "Scan the open folder"),
        ("Ctrl + click", "Toggle a card."),
    ] {
        let name = help::shortcut(action);
        let left = rows.clone().find(|(text, _)| text == &name).unwrap().1;
        let right = rows
            .clone()
            .find(|(text, _)| text.starts_with(description))
            .unwrap()
            .1;
        assert!(
            (left.center().y - right.center().y).abs() <= 1.,
            "{action}: {left:?} vs {right:?}"
        );
    }
}

#[test]
fn help_shows_the_local_license_and_opens_github_only_on_request() {
    let mut w = Window::new();
    w.idle();
    w.press("Help");
    w.idle();
    let close = w.rect("Close");
    w.press("License");
    w.rect("MIT License");
    w.rect(env!("CARGO_PKG_REPOSITORY"));
    assert!(
        w.labels
            .iter()
            .any(|(s, _)| s.starts_with("Permission is hereby granted"))
    );
    assert_eq!(close, w.rect("Close"));
    assert!(w.opened_urls.is_empty());
    w.press("GitHub");
    assert_eq!(
        w.opened_urls,
        ["https://github.com/drop-dingdong/image_sorter"]
    );
    w.press("Back to shortcuts");
    w.rect("Keyboard and mouse shortcuts");
    w.press("License");
    w.key(Key::Escape);
    assert!(!w.editor.dialog_open());
    w.key(Key::F1);
    w.rect("Keyboard and mouse shortcuts");
}

#[test]
fn empty_and_loaded_toolbar_match_and_help_does_not_change_selection() {
    let mut w = Window::new();
    w.idle();
    let commands = [
        "Undo",
        "Redo",
        "Save order",
        "Auto-save",
        "Export",
        "Find images",
        "Preview selection",
        "View",
        "Help",
    ];
    let positions = commands.map(|name| w.rect(name));
    for action in [
        "Undo",
        "Redo",
        "Save order",
        "Export",
        "Find images",
        "Preview selection",
    ] {
        w.press(action);
        assert!(w.editor.search.is_none() && !w.editor.dialog_open());
    }
    w.press("Auto-save");
    assert!(w.editor.prefs.autosave);
    w.key(Key::F1);
    assert!(w.editor.help.is_some());
    let close = w.rect("Close");
    let version = w.rect(concat!("Image Sorter ", env!("CARGO_PKG_VERSION")));
    assert!(close.bottom() <= 540. && version.bottom() <= 540.);
    assert!(version.left() > close.right());
    w.rect(if cfg!(target_os = "macos") {
        "Cmd + L"
    } else {
        "Ctrl + L"
    });
    w.key(Key::Escape);
    assert!(w.editor.help.is_none());
    w.load();
    assert_eq!(positions, commands.map(|name| w.rect(name)));
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Ordered, [1]);
    w.press("Help");
    assert!(w.editor.help.is_some());
    w.press("Close");
    assert!(w.editor.help.is_none() && w.board().selection.len() == 1);
    assert!(!w.board().has_changes());
}

#[test]
fn f2_only_renames_one_ordered_group_and_enter_is_undoable() {
    let mut w = Window::new();
    w.load();
    for (lane, indices) in [
        (Lane::Ordered, vec![0, 1]),
        (Lane::Ordered, vec![2]),
        (Lane::Pending, vec![0]),
    ] {
        w.editor
            .board
            .as_mut()
            .unwrap()
            .selection
            .replace(lane, indices);
        w.key(Key::F2);
        assert!(w.editor.rename.is_none());
    }
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Ordered, [1]);
    w.key(Key::F2);
    assert!(w.editor.rename.is_some());
    w.frame(vec![Event::Text("测试".into())]);
    w.key(Key::Enter);
    assert!(w.editor.rename.is_none(), "{:?}", w.labels);
    let b = w.board();
    assert!(matches!(&b.current()[0], Item::Group(g) if g.name == "same"));
    assert!(matches!(&b.current()[1], Item::Group(g) if g.name == "测试"));
    w.press("Undo");
    assert!(!w.board().has_changes());
    w.press("Redo");
    assert!(matches!(&w.board().current()[1], Item::Group(g) if g.name == "测试"));
}

#[test]
fn group_navigation_rename_cancel_and_ungroup_restore_path() {
    let mut w = Window::new();
    w.load();
    let pos = w.rect("same").center();
    let pending = w.rect("Sort");
    w.click(pos, PointerButton::Primary);
    w.click(pos, PointerButton::Primary);
    assert!(w.editor.viewer.is_none() && w.editor.rename.is_none());
    assert_eq!(w.board().path, [0]);
    assert_eq!(w.rect("Sort"), pending);
    w.press("same/");
    w.press("same/");
    assert!(w.editor.rename.is_some(), "{:?}", w.labels);
    w.frame(vec![Event::Text("  ".into())]);
    w.key(Key::Enter);
    assert!(w.editor.rename.is_some());
    w.key(Key::Escape);
    assert!(!w.board().can_step(false));
    assert_eq!(w.board().group_name(), "same");
    w.key(Key::F2);
    w.frame(vec![Event::Text("inside".into())]);
    w.press("Rename");
    assert_eq!(w.board().group_name(), "inside");
    w.press("Group");
    w.press("Ungroup");
    assert!(w.board().path.is_empty());
    assert_eq!(w.board().current().len(), 4);
    w.press("Undo");
    assert_eq!(w.board().path, [0]);
    w.press("Up");
    assert!(w.board().path.is_empty());
    assert!(w.board().focus == Some(Source(Lane::Ordered, 0)));
}

#[test]
fn right_click_ungroup_and_pending_sort_are_separate_undo_steps() {
    let mut w = Window::new();
    w.load();
    w.click(w.rect("same").center(), PointerButton::Secondary);
    w.press("Ungroup");
    assert_eq!(w.board().current().len(), 4);
    assert_eq!(w.board().selection.len(), 2);
    w.press("Sort");
    w.press("Descending");
    assert_eq!(
        w.board().project.pending()[0],
        Item::Image {
            file: "f.jpg".into()
        }
    );
    w.press("Undo");
    assert_eq!(
        w.board().project.pending()[0],
        Item::Image {
            file: "e.jpg".into()
        }
    );
    w.press("Undo");
    assert_eq!(w.board().current().len(), 3);
    assert!(!w.board().has_changes());
}

#[test]
fn dragging_to_up_moves_the_child_out_instead_of_appending() {
    let mut w = Window::new();
    w.load();
    w.press("same");
    let start = w.rect("a.jpg").center();
    let up = w.rect("Up").center();
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    w.frame(vec![Event::PointerMoved(start), pointer(start, true)]);
    w.frame(vec![Event::PointerMoved(start - vec2(0., 20.))]);
    assert!(w.editor.drag.is_some());
    w.frame(vec![Event::PointerMoved(up)]);
    w.frame(vec![pointer(up, false)]);
    w.idle();
    assert_eq!(w.board().path, [0]);
    assert!(matches!(w.board().current(), [Item::Image {file}] if file == "b.jpg"));
    assert!(matches!(&w.board().project.ordered()[1], Item::Image {file} if file == "a.jpg"));
    w.press("Undo");
    assert_eq!(w.board().current().len(), 2);
    w.press("./");
    assert!(w.board().path.is_empty());
}

#[test]
fn long_paths_fit_and_hidden_ancestors_are_addressable_in_narrow_panel() {
    let mut w = Window::new();
    w.load();
    w.editor.prefs.split = 0.45;
    let b = w.editor.board.as_mut().unwrap();
    b.project.rename_group(&[0], "abc".repeat(33)).unwrap();
    b.project.group(&[0], 0..1, "abc".repeat(33)).unwrap();
    b.project.group(&[0, 0], 0..1, "abc".repeat(33)).unwrap();
    b.path = vec![0, 0, 0];
    w.idle();
    let group = w.rect("Group");
    let current = w
        .labels
        .iter()
        .find(|(t, _)| t.starts_with("abc") && t.ends_with('/'))
        .unwrap()
        .1;
    assert!(current.right() < group.left());
    assert!(group.right() < w.rect("Pending  2").left());
    w.press("…/");
    let pos = w
        .labels
        .iter()
        .find(|(t, _)| t.starts_with("1  abc"))
        .unwrap()
        .1
        .center();
    w.click(pos, PointerButton::Primary);
    assert_eq!(w.board().path, [0]);
}

#[test]
fn current_name_context_menu_and_f2_leave_staged_groups_read_only() {
    let mut w = Window::new();
    w.load();
    w.click(w.rect("same").center(), PointerButton::Secondary);
    w.press("Enter group");
    w.click(w.rect("same/").center(), PointerButton::Secondary);
    w.press("Rename");
    assert!(w.editor.rename.is_some());
    w.press("Cancel");
    assert!(!w.board().has_changes());
    w.key(Key::Escape);
    assert!(w.board().path.is_empty());
    let b = w.editor.board.as_mut().unwrap();
    b.place(Source(Lane::Ordered, 0), Target::Gap(Lane::Pending, 0))
        .unwrap();
    b.selection.replace(Lane::Pending, [0]);
    w.idle();
    w.key(Key::F2);
    assert!(w.editor.rename.is_none());
    assert!(w.board().selection.contains(Source(Lane::Pending, 0)));
}

impl Window {
    fn focus_address(&mut self) {
        self.frame(vec![Event::Key {
            key: Key::L,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        self.idle();
    }

    fn address(&mut self, text: &str) {
        self.focus_address();
        self.frame(vec![Event::Paste(text.into())]);
        assert_eq!(self.editor.directory, text);
    }

    fn wait_for(&mut self, test: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !test(self) {
            assert!(
                start.elapsed().as_secs() < 5,
                "Timed out: {:?}",
                self.labels
            );
            std::thread::sleep(std::time::Duration::from_millis(3));
            self.frame(vec![]);
        }
        self.idle();
    }

    fn wait_for_label(&mut self, label: &str) {
        self.wait_for(|w| w.labels.iter().any(|(t, _)| t == label));
    }
}

#[test]
fn address_completion_keys_do_not_open_or_edit_the_board() {
    let mut w = Window::new();
    w.load();
    let dir = w._dir.path().to_path_buf();
    for name in ["图乙", "图甲", "图丙"] {
        std::fs::create_dir(dir.join(name)).unwrap();
    }
    std::fs::write(dir.join("图文件"), []).unwrap();
    let prefix = dir.join("图").display().to_string();
    w.address(&prefix);
    let slash = std::path::MAIN_SEPARATOR;
    w.wait_for_label(&format!("图乙{slash}"));
    assert!(!w.labels.iter().any(|(t, _)| t.starts_with("图文件")));
    w.key(Key::ArrowLeft);
    w.key(Key::ArrowRight);
    w.key(Key::ArrowRight);
    assert_eq!(w.editor.directory, prefix);
    w.key(Key::ArrowDown);
    w.key(Key::ArrowDown);
    assert!(
        w.labels.iter().any(|(s, _)| s == &format!("乙{slash}")),
        "{:?}",
        w.labels
    );
    w.key(Key::Enter);
    assert_eq!(w.editor.directory, format!("{prefix}乙{slash}"));
    assert_eq!(w.board().dir, dir);
    assert!(w.editor.confirm.is_none());
    w.frame(vec![Event::Text("next".into())]);
    assert_eq!(w.editor.directory, format!("{prefix}乙{slash}next"));
    w.wait_for_label("No matching folder");
    w.key(Key::Escape);
    assert_eq!(w.editor.directory, format!("{prefix}乙{slash}next"));
    w.key(Key::Escape);
    assert_eq!(w.editor.directory, dir.display().to_string());
    w.address(&prefix);
    w.key(Key::Tab);
    w.wait_for(|w| w.editor.directory == format!("{prefix}丙{slash}"));
    w.key(Key::Enter);
    w.wait_for(|w| w.board().dir == dir.join("图丙"));
    assert_eq!(w.editor.directory, w.board().dir.display().to_string());
}

#[test]
fn address_mouse_scroll_refresh_and_background_results() {
    let mut w = Window::new();
    let dir = w._dir.path().to_path_buf();
    for i in (0..30).rev() {
        std::fs::create_dir(dir.join(format!("Photo {i:02}"))).unwrap();
    }
    let slash = std::path::MAIN_SEPARATOR;
    // 先打开单项弹层，再在同一窗口显示长列表，防止沿用旧高度。
    w.address(&dir.join("Photo 00").display().to_string());
    w.wait_for_label(&format!("Photo 00{slash}"));
    w.address(&dir.join("Bad parent").join("X").display().to_string());
    w.address(&dir.join("Pho").display().to_string());
    w.wait_for_label(&format!("Photo 00{slash}"));
    let rows = |w: &Window| {
        w.labels
            .iter()
            .filter(|(s, _)| s.starts_with("Photo ") && s.ends_with(slash))
            .map(|(s, _)| s.clone())
            .collect::<Vec<_>>()
    };
    let first = rows(&w);
    assert_eq!(first.len(), 8);
    let full_height = w.rect(&first[0]).height();
    assert!(full_height > 10.);
    assert!(
        first
            .iter()
            .all(|label| w.rect(label).height() == full_height)
    );
    w.debug_outlines.clear();
    for i in 0..30 {
        w.key(Key::ArrowDown);
        let visible = rows(&w);
        assert!(
            visible.contains(&format!("Photo {i:02}{slash}")),
            "{visible:?}"
        );
        assert_eq!(
            w.rect(&format!("Photo {i:02}{slash}")).height(),
            full_height
        );
        if i < 8 {
            assert_eq!(visible, first);
        }
    }
    // 到底后反向走七步都应留在最后一屏，再往上才逐行滚动。
    let last = rows(&w);
    for i in (0..29).rev() {
        w.key(Key::ArrowUp);
        let visible = rows(&w);
        if i >= 22 {
            assert_eq!(visible, last);
        } else {
            assert_eq!(visible[0], format!("Photo {i:02}{slash}"));
        }
    }
    // 滚轮可以独立浏览列表，再按方向键应把原选择的下一项带回视口。
    w.frame(vec![
        Event::PointerMoved(w.rect(&first[3]).center()),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -320.),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        },
    ]);
    for _ in 0..30 {
        w.frame(vec![]);
    }
    assert!(!rows(&w).contains(&first[1]));
    w.key(Key::ArrowDown);
    assert_eq!(w.rect(&first[1]).height(), full_height);
    w.key(Key::Escape);
    w.key(Key::ArrowUp);
    w.wait_for_label(&format!("Photo 29{slash}"));
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
    w.press(&format!("Photo 29{slash}"));
    let at = format!("{}{slash}", dir.join("Photo 29").display());
    assert_eq!(w.editor.directory, at);
    w.frame(vec![Event::Text("new".into())]);
    w.wait_for_label("No matching folder");
    std::fs::create_dir(dir.join("Photo 29").join("new folder")).unwrap();
    w.key(Key::F5);
    w.wait_for_label(&format!("new folder{slash}"));
    w.press(&format!("new folder{slash}"));
    assert_eq!(w.editor.directory, format!("{at}new folder{slash}"));
    assert!(w.editor.board.is_none());
}

#[test]
fn escape_closes_settings_before_clearing_multiple_selected_cards() {
    for lane in [Lane::Ordered, Lane::Pending] {
        let mut w = Window::new();
        w.load();
        for menu in ["Import", "View"] {
            w.editor
                .board
                .as_mut()
                .unwrap()
                .selection
                .replace(lane, [0, 1]);
            w.idle();
            w.press(menu);
            assert!(egui::Popup::is_any_open(&w.ctx));
            w.key(Key::Escape);
            assert!(!egui::Popup::is_any_open(&w.ctx));
            let selection = &w.board().selection;
            assert_eq!(selection.lane(), Some(lane), "{menu}");
            assert!(selection.indices().eq([0, 1]), "{menu} / {lane:?}");
            w.key(Key::Escape);
            assert_eq!(w.board().selection.len(), 0);
        }
    }
}

#[test]
fn settings_allow_multiple_changes_and_escape_only_closes_the_menu() {
    let mut w = Window::new();
    w.load();
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Ordered, [0]);
    for (menu, first, second) in [
        ("View", "File names", "Hover preview"),
        ("Import", "Modified", "Descending"),
    ] {
        w.press(menu);
        w.press(first);
        w.press(second);
        w.rect(first);
        w.key(Key::Escape);
        assert!(!egui::Popup::is_any_open(&w.ctx));
        assert_eq!(w.board().selection.len(), 1, "{menu}");
        w.press(menu);
        w.rect(first);
        w.press(menu);
        assert!(!egui::Popup::is_any_open(&w.ctx));
        w.press(menu);
        w.press("Folder");
        assert!(!egui::Popup::is_any_open(&w.ctx));
    }
    let prefs = &w.editor.prefs;
    assert!(!prefs.names && !prefs.hover_preview);
    assert_eq!(prefs.initial.by, crate::project::SortBy::Modified);
    assert!(prefs.initial.descending);
    assert!(!w.board().can_step(false));
}

#[test]
fn real_edits_end_address_editing_even_without_a_draft() {
    let mut w = Window::new();
    w.load();
    let current = w.editor.directory.clone();
    w.focus_address();
    let id = egui::Id::new("project-dir");
    assert!(w.ctx.memory(|m| m.has_focus(id)));
    assert!(w.editor.address.editing);
    w.press("Sort");
    w.press("Descending");
    assert!(w.board().can_step(false));
    assert!(!w.ctx.memory(|m| m.has_focus(id)));
    assert!(!w.editor.address.editing);
    assert_eq!(w.editor.directory, current);

    let draft = w._dir.path().join("another").display().to_string();
    w.address(&draft);
    w.press("Sort");
    w.press("Descending"); // 已是降序，这次没有改变工程。
    assert!(!egui::Popup::is_any_open(&w.ctx));
    assert_eq!(w.editor.directory, draft);
    w.press("Undo");
    assert_eq!(w.editor.directory, current);
}

#[cfg(windows)]
#[test]
fn typing_a_drive_waits_for_the_separator_and_accepts_both_slashes() {
    let mut w = Window::new();
    let dir = w._dir.path().to_owned();
    std::fs::create_dir(dir.join("album")).unwrap();
    w.address("C");
    w.key(Key::F5);
    w.idle();
    assert!(!w.labels.iter().any(|(s, _)| s == "No matching folder"));
    w.frame(vec![Event::Text(":".into())]);
    w.key(Key::Tab);
    assert_eq!(w.editor.directory, "C:");
    assert!(!w.labels.iter().any(|(s, _)| s == "No matching folder"));
    for separator in ["/", r"\"] {
        let parent = dir.display().to_string().replace('\\', separator);
        w.address(&format!("{parent}{separator}al"));
        w.wait_for_label(r"album\");
        w.key(Key::Tab);
        assert_eq!(
            w.editor.directory,
            format!("{parent}{separator}album{separator}")
        );
    }
}

#[test]
fn address_draft_survives_preferences_but_edits_and_cancel_restore_current_folder() {
    let mut w = Window::new();
    w.load();
    let old = w.editor.directory.clone();
    let path = w._dir.path().join("another");
    std::fs::create_dir(&path).unwrap();
    let next = path.display().to_string();
    w.address(&next);
    w.press("Import");
    w.press("Modified");
    w.press("Import");
    assert_eq!(w.editor.directory, next);
    assert_eq!(w.board().dir, w._dir.path());
    w.press("Sort");
    w.press("Descending");
    assert_eq!(w.editor.directory, old);
    assert!(w.board().can_step(false));
    w.address(&next);
    w.key(Key::Enter);
    w.wait_for_label("Save before opening the folder?");
    w.press("Cancel");
    assert_eq!(w.editor.directory, old);
    assert!(w.board().can_step(false));
    w.address(&next);
    w.press("Undo");
    assert_eq!(w.editor.directory, old);
    assert!(w.board().can_step(true));
}

#[test]
fn address_exact_enter_and_live_refresh_leave_the_project_alone_until_open() {
    let mut w = Window::new();
    w.load();
    let dir = w._dir.path().to_path_buf();
    let next = dir.join("album");
    std::fs::create_dir(dir.join("album-b")).unwrap();
    let path = next.display().to_string();
    w.address(&path);
    let slash = std::path::MAIN_SEPARATOR;
    let other = format!("album-b{slash}");
    w.wait_for_label(&other);
    let end = w.rect(&path).right();
    assert!(w.rect(&other).left() < end, "{:?}", w.labels);
    assert!(w.rect(&other).left() > end - 55.);
    assert!(w.labels.iter().any(|(s, _)| s == &format!("-b{slash}")));
    // 不触发手动刷新。焦点仍在输入框时，缓存到期应能发现后来创建的目录。
    std::fs::create_dir(&next).unwrap();
    w.wait_for_label(&format!("album{slash}"));
    assert_eq!(w.board().dir, dir);
    w.key(Key::Enter);
    w.wait_for(|w| w.board().dir == next);
    assert_eq!(w.editor.directory, path);
    assert!(!w.editor.dialog_open());
}

#[test]
fn address_bad_parent_and_failed_open_preserve_the_old_project() {
    let mut w = Window::new();
    w.load();
    let old = w.editor.directory.clone();
    let path = w
        ._dir
        .path()
        .join("not here")
        .join("missing")
        .display()
        .to_string();
    w.address(&path);
    w.wait_for(|w| {
        w.labels
            .iter()
            .any(|(s, _)| s.starts_with("Cannot read folder"))
    });
    w.key(Key::Enter);
    w.wait_for(|w| w.editor.message.contains("failed"));
    assert_eq!(w.editor.directory, path);
    assert_eq!(w.board().dir, w._dir.path());
    assert_eq!(w.board().current().len(), 3);
    w.address(&path);
    w.key(Key::Escape);
    assert_eq!(w.editor.directory, old);
}

#[test]
fn address_hint_is_visible_at_the_end_of_a_scrolled_path() {
    let mut w = Window::new();
    let dir = w._dir.path().join("long path ".repeat(9) + "root");
    std::fs::create_dir_all(dir.join("album")).unwrap();
    let slash = std::path::MAIN_SEPARATOR;
    let path = dir.join("al").display().to_string();
    w.address(&path);
    w.wait_for_label(&format!("album{slash}"));
    let hint = format!("bum{slash}");
    assert!(w.rect(&hint).left() >= w.rect(&path).right() - 0.5);
    assert!(w.rect(&hint).right() < w.rect("Open").left());
    assert!(w.rect(&hint).width() > 25.);
    w.key(Key::ArrowLeft);
    assert!(!w.labels.iter().any(|(s, _)| s == &hint));
    w.key(Key::End);
    assert_eq!(w.editor.directory, path);
    w.rect(&hint);
    w.press("Open");
    w.wait_for(|w| w.editor.message.contains("failed"));
    assert!(w.editor.board.is_none());
    assert_eq!(w.editor.directory, path);
}

#[test]
fn address_uses_literal_spaces_case_and_aligned_directory_names() {
    let mut w = Window::new();
    w.load();
    let dir = w._dir.path().to_path_buf();
    for name in ["album", "Zoo", " Album"] {
        std::fs::create_dir(dir.join(name)).unwrap();
    }
    let slash = std::path::MAIN_SEPARATOR;
    let parent = format!("{}{slash}", dir.display());
    w.address(&parent);
    w.wait_for_label(&format!("Zoo{slash}"));
    let album = w.rect(&format!("album{slash}"));
    assert!(w.rect(&format!("Zoo{slash}")).top() < album.top());
    assert!(
        (album.left() - w.rect(&parent).right()).abs() < 1.1,
        "{:?}",
        w.labels
    );
    w.frame(vec![Event::Text(" ".into())]);
    w.wait_for_label(&format!(" Album{slash}"));
    w.key(Key::Tab);
    assert_eq!(w.editor.directory, format!("{parent} Album{slash}"));
    w.idle();
    w.key(Key::F5);
    assert!(w.editor.scan.is_none());
    w.address(&format!("{parent}A"));
    w.wait_for_label("No matching folder");
    std::fs::create_dir(dir.join("April")).unwrap();
    let start = w.ctx.input(|i| i.time);
    w.key(Key::F5);
    w.wait_for_label(&format!("April{slash}"));
    assert!(w.ctx.input(|i| i.time) - start < 3.);
    assert!(w.editor.scan.is_none());
}

#[test]
fn status_and_preview_reach_the_bottom_of_the_window() {
    let mut w = Window::new();
    w.load();
    let status_gap = 540. - w.rect("Saved").bottom();
    w.press("e.jpg");
    assert!(w.editor.viewer.is_some());
    let caption_gap = 540. - w.rect("e.jpg").bottom();
    assert!(
        status_gap <= 10. && caption_gap <= 16.,
        "status {status_gap}, preview {caption_gap}"
    );
}

#[test]
fn address_error_outlives_the_popup_and_clears_on_correction_or_cancel() {
    // 在无事件帧读取实际描边，避免 read_response 在鼠标点击帧改变焦点。
    fn border(w: &mut Window) -> egui::Color32 {
        let output = w.ctx.run_ui(Default::default(), |ui| w.editor.show(ui));
        let field = w.ctx.read_response(egui::Id::new("project-dir")).unwrap();
        output
            .shapes
            .iter()
            .rev()
            .find_map(|s| match &s.shape {
                Shape::Rect(r)
                    if r.stroke_kind == egui::StrokeKind::Inside
                        && r.rect == field.rect.expand(r.stroke.width - 1.) =>
                {
                    Some(r.stroke.color)
                }
                _ => None,
            })
            .expect("address outline")
    }

    let mut w = Window::new();
    w.load();
    let current = w.editor.directory.clone();
    let dir = w._dir.path().join("c");
    std::fs::create_dir(&dir).unwrap();
    let valid = dir.display().to_string();
    let invalid = format!("{valid}e");
    let red = egui::Color32::RED;
    let green = egui::Color32::from_rgb(0, 122, 54);
    w.focus_address();
    assert_eq!(border(&mut w), egui::Color32::from_rgb(25, 96, 163));

    // 仅输入前缀时也属于地址草稿，绿色不代表该目录已经存在。
    let album = w._dir.path().join("album");
    std::fs::create_dir(&album).unwrap();
    w.address(&w._dir.path().join("alb").display().to_string());
    w.wait_for_label(&format!("album{}", std::path::MAIN_SEPARATOR));
    assert_eq!(border(&mut w), green);

    w.address(&invalid);
    w.wait_for_label("No matching folder");
    assert_eq!(border(&mut w), red);
    w.press("Folder");
    assert!(!w.labels.iter().any(|(s, _)| s == "No matching folder"));
    assert_eq!(w.editor.directory, invalid);
    assert_eq!(border(&mut w), red);

    w.address(&valid);
    w.wait_for_label(&format!("c{}", std::path::MAIN_SEPARATOR));
    assert_eq!(border(&mut w), green);
    w.press("Folder");
    assert_eq!(border(&mut w), green);

    w.address(&invalid);
    w.wait_for_label("No matching folder");
    w.key(Key::Escape);
    assert_eq!(border(&mut w), red);
    w.key(Key::Escape);
    assert_eq!(w.editor.directory, current);
    assert_eq!(border(&mut w), egui::Color32::from_gray(154));

    w.address(&invalid);
    w.wait_for_label("No matching folder");
    w.key(Key::Enter);
    w.wait_for(|w| w.editor.message.contains("failed"));
    assert_eq!(border(&mut w), red);
    std::fs::create_dir(&invalid).unwrap();
    w.click(w.rect(&invalid).center(), PointerButton::Primary);
    w.wait_for_label(&format!("ce{}", std::path::MAIN_SEPARATOR));
    assert_eq!(border(&mut w), green);
    w.key(Key::Enter);
    w.wait_for(|w| w.board().dir == std::path::Path::new(&invalid));
    assert_eq!(border(&mut w), egui::Color32::from_gray(154));
}

#[test]
fn same_folder_projects_restore_independent_card_positions_until_closed() {
    use crate::project::{NamedProject, ProjectId, ProjectKind};
    let mut w = Window::new();
    let root = w._dir.path();
    for i in 0..60 {
        std::fs::write(root.join(format!("p{i:02}.jpg")), []).unwrap();
    }
    let mut b = Board::open(root.into(), Default::default()).unwrap();
    b.save().unwrap();
    let id = NamedProject::create(root, "B", ProjectKind::Root, b.project.clone())
        .unwrap()
        .info()
        .id;
    b.focus = Some(Source(Lane::Pending, 59));
    b.reveal = true;
    w.editor.install(b);
    w.idle();
    let last = w.rect("p59.jpg");
    w.editor.open_project(id).unwrap();
    w.wait_for(|w| w.editor.active_project() == Some(id));
    let first = w.rect("p00.jpg");
    let b = w.editor.board.as_mut().unwrap();
    b.focus = Some(Source(Lane::Pending, 25));
    b.reveal = true;
    w.idle();
    let middle = w.rect("p25.jpg");
    w.editor.open_project(ProjectId::Default).unwrap();
    w.idle();
    assert_eq!(w.rect("p59.jpg"), last);
    w.editor.open_project(id).unwrap();
    w.idle();
    assert_eq!(w.rect("p25.jpg"), middle);
    w.editor.close_project(id).unwrap();
    w.idle();
    w.editor.open_project(id).unwrap();
    w.wait_for(|w| w.editor.active_project() == Some(id));
    assert_eq!(w.rect("p00.jpg"), first);
    assert!(w.debug_outlines.is_empty());
}

impl Window {
    fn project_form(&mut self, command: &str) {
        self.manage(command);
        self.wait_for_label(if command == "Rename project" {
            "Rename"
        } else {
            "Create"
        });
    }
}

#[test]
fn project_tabs_duplicate_unsaved_order_rename_and_close_without_saving_source() {
    use crate::project::{NamedProject, ProjectId, RECORD};
    let mut w = Window::new();
    w.load();
    let path = w._dir.path().join(RECORD);
    let initial = std::fs::read(&path).unwrap();
    let b = w.editor.board.as_mut().unwrap();
    b.place(Source(Lane::Pending, 1), Target::Gap(Lane::Excluded, 0))
        .unwrap();
    let edited = b.project.clone();
    std::fs::write(w._dir.path().join("late.jpg"), []).unwrap();
    w.idle();
    w.project_form("Duplicate project");
    w.frame(vec![Event::Paste("Trip".into())]);
    w.press("Create");
    let id = w.editor.active_project().unwrap();
    assert_ne!(id, ProjectId::Default, "{:?}", w.labels);
    assert_eq!(w.board().project, edited);
    assert!(!w.board().has_changes() && w.board().new_files.is_empty());
    assert_eq!(
        NamedProject::open(w._dir.path(), id).unwrap().project,
        edited
    );
    assert_eq!(std::fs::read(&path).unwrap(), initial);
    let first = w.rect("Default •");
    let second = w.rect("Trip");
    assert!(first.right() < second.left() && second.right() < 800.);
    w.press("Default •");
    assert_eq!(w.editor.active_project(), Some(ProjectId::Default));
    assert_eq!(w.board().project, edited);
    assert!(w.board().has_changes() && w.board().can_step(false));
    assert_eq!(w.rect("Trip"), second);
    w.press("Trip");
    w.editor
        .board
        .as_mut()
        .unwrap()
        .place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
        .unwrap();
    let unsaved = w.board().project.clone();
    w.project_form("Rename project");
    w.frame(vec![Event::Paste(" 2".into())]);
    w.press("Rename");
    let renamed = NamedProject::open(w._dir.path(), id).unwrap();
    assert_eq!(renamed.info().name, "Trip 2");
    assert_eq!(renamed.project, edited);
    assert_eq!(w.board().project, unsaved);
    assert!(w.board().has_changes() && w.board().can_step(false));
    let close = w
        .labels
        .iter()
        .filter(|(s, _)| s == "×")
        .map(|(_, r)| r.center())
        .next_back()
        .unwrap();
    w.click(close, PointerButton::Primary);
    w.press("Cancel");
    assert_eq!(w.board().id(), id);
    w.click(close, PointerButton::Primary);
    w.press("Save and close");
    assert_eq!(w.board().id(), ProjectId::Default);
    assert_eq!(
        NamedProject::open(w._dir.path(), id).unwrap().project,
        unsaved
    );
    assert_eq!(std::fs::read(path).unwrap(), initial);
}

#[test]
fn project_picker_new_root_scans_independently_and_reopens_a_closed_tab() {
    use crate::project::{ProjectId, ProjectList};
    let mut w = Window::new();
    w.load();
    let original = w.board().project.clone();
    std::fs::write(w._dir.path().join("late.jpg"), []).unwrap();
    w.project_form("New root project");
    w.frame(vec![Event::Paste("Fresh".into())]);
    w.press("Create");
    w.wait_for_label("Fresh");
    let id = w.board().id();
    assert_ne!(id, ProjectId::Default);
    assert_eq!(w.board().project.pending().len(), 7);
    assert!(w.board().project.ordered().is_empty());
    let session = w.board().session;
    w.editor.close_project(id).unwrap();
    w.idle();
    assert_eq!(w.board().project, original);
    w.press("Projects");
    w.wait_for_label("Fresh");
    w.press("Fresh");
    w.wait_for(|w| w.board().id() == id);
    assert_ne!(w.board().session, session);
    w.project_form("Duplicate project");
    w.frame(vec![Event::Paste("fresh".into())]);
    w.press("Create");
    w.wait_for_label("Project name already exists");
    w.press("Cancel");
    assert_eq!(w.board().id(), id);
    assert_eq!(
        ProjectList::discover(w._dir.path()).unwrap().projects.len(),
        2
    );
}

#[test]
fn project_picker_restores_by_id_or_cancels_without_writing() {
    use crate::project::{NamedProject, ProjectKind};
    let mut w = Window::new();
    w.load();
    let mut named = NamedProject::create(
        w._dir.path(),
        "Rescue",
        ProjectKind::Root,
        w.board().project.clone(),
    )
    .unwrap();
    let id = named.info().id;
    let main = id.record_path(w._dir.path());
    let saved = std::fs::read(&main).unwrap();
    named.project.export_pattern = Some("a1b2".into());
    named.save().unwrap();
    std::fs::remove_file(&main).unwrap();
    let first = w.board().session;
    for button in ["Cancel", "Restore and open"] {
        w.press("Projects");
        w.wait_for_label("Available backups");
        w.press("Rescue");
        w.wait_for_label("Restore and open");
        w.press(button);
        if button == "Cancel" {
            assert_eq!(w.board().session, first);
            assert!(!main.exists());
        } else {
            w.wait_for(|w| w.board().id() == id);
            assert_eq!(std::fs::read(&main).unwrap(), saved);
            assert_eq!(w.editor.open_projects().count(), 2);
        }
    }
}

#[test]
fn project_picker_duplicates_album_members_and_retains_source() {
    use crate::project::{AlbumSource, NamedProject, ProjectId, ProjectKind};
    let mut w = Window::new();
    w.load();
    let kind = ProjectKind::Album(AlbumSource::Root(ProjectId::Default));
    let album =
        NamedProject::create(w._dir.path(), "Album A", kind, w.board().project.clone()).unwrap();
    let id = album.info().id;
    std::fs::write(w._dir.path().join("not-member.jpg"), []).unwrap();
    w.editor.open_project(id).unwrap();
    w.wait_for(|w| w.board().id() == id);
    w.project_form("Duplicate project");
    w.frame(vec![Event::Paste("Album B".into())]);
    w.press("Create");
    assert_ne!(w.board().id(), id);
    assert_eq!(w.board().kind(), kind);
    assert_eq!(w.board().project, album.project);
    assert_eq!(w.editor.open_projects().count(), 3);
    w.press("Album A");
    assert_eq!(w.board().id(), id);
    assert!(!w.board().has_changes());
}

impl Window {
    fn two_changed_tabs(&mut self) {
        self.load();
        self.editor
            .board
            .as_mut()
            .unwrap()
            .place(Source(Lane::Pending, 1), Target::Gap(Lane::Excluded, 0))
            .unwrap();
        self.project_form("Duplicate project");
        self.frame(vec![Event::Paste("Trip".into())]);
        self.press("Create");
        self.editor
            .board
            .as_mut()
            .unwrap()
            .place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
            .unwrap();
        self.idle();
        self.debug_outlines.clear();
    }
}

#[test]
fn save_all_reports_partial_success_and_keeps_background_edits_for_retry() {
    use crate::project::{NamedProject, Project, RECORD};
    let mut w = Window::new();
    w.two_changed_tabs();
    let path = w._dir.path().join(RECORD);
    let initial = std::fs::read(&path).unwrap();
    let id = w.board().id();
    let first = w.editor.background[0].project.clone();
    let second = w.board().project.clone();
    std::fs::write(&path, b"external").unwrap();
    w.press("Save all");
    w.rect("Save results");
    w.rect("Failed · auto-save paused");
    w.rect("Trip");
    assert!(w.labels.iter().any(|(s, _)| s.starts_with("Default · ")));
    assert_eq!(std::fs::read(&path).unwrap(), b"external");
    assert_eq!(
        NamedProject::open(w._dir.path(), id).unwrap().project,
        second
    );
    w.press("Done");
    w.rect("Default !");
    w.press("Save failed (1)");
    w.rect("Failed · auto-save paused");
    w.press("Done");
    assert_eq!(w.board().id(), id);
    assert!(!w.board().has_changes());
    assert!(w.editor.background[0].has_changes());
    std::fs::write(&path, initial).unwrap();
    w.press("Save all");
    w.rect("Save results");
    w.press("Done");
    assert_eq!(Project::load(w._dir.path()).unwrap(), first);
    assert!(
        w.editor
            .boards()
            .all(|b| !b.has_changes() && b.save_error.is_none())
    );
    assert!(!w.labels.iter().any(|(s, _)| s.contains("Save failed")));
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn save_shortcut_only_writes_front_and_autosave_toggle_schedules_background() {
    use crate::project::RECORD;
    let mut w = Window::new();
    w.two_changed_tabs();
    let path = w._dir.path().join(RECORD);
    let initial = std::fs::read(&path).unwrap();
    w.frame(vec![Event::Key {
        key: Key::S,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }]);
    w.idle();
    assert!(!w.board().has_changes());
    assert_eq!(std::fs::read(&path).unwrap(), initial);
    w.editor.background[0].deadline = Some(Instant::now());
    w.press("Auto-save");
    assert!(w.editor.background[0].deadline.unwrap() > Instant::now());
    w.press("Auto-save");
    assert!(w.editor.background[0].deadline.is_none());
    assert_eq!(std::fs::read(&path).unwrap(), initial);
    w.press("Auto-save");
    w.editor.background[0].deadline = Some(Instant::now());
    w.idle();
    assert_ne!(std::fs::read(&path).unwrap(), initial);
    assert_eq!(w.board().name(), "Trip");
    assert!(w.editor.boards().all(|b| !b.has_changes()));
    assert!(w.debug_outlines.is_empty());
}

#[test]
fn closing_background_tab_guards_against_autosave_and_preserves_front_edits() {
    use crate::project::RECORD;
    let mut w = Window::new();
    w.two_changed_tabs();
    let path = w._dir.path().join(RECORD);
    let initial = std::fs::read(&path).unwrap();
    let active = w.board().session;
    let edit = w.board().project.clone();
    w.press("×");
    w.press("Cancel");
    assert_eq!(w.editor.open_projects().count(), 2);
    w.press("×");
    w.editor.prefs.autosave = true;
    w.editor.background[0].deadline = Some(Instant::now());
    w.idle();
    assert_eq!(std::fs::read(&path).unwrap(), initial);
    std::fs::write(&path, b"external").unwrap();
    w.press("Save and close");
    w.rect("Save before closing this tab?");
    assert_eq!(w.editor.open_projects().count(), 2);
    assert!(w.editor.background[0].save_error.is_some());
    w.press("Discard");
    assert_eq!(w.editor.open_projects().count(), 1);
    assert_eq!(w.board().session, active);
    assert!(w.board().has_changes());
    assert_eq!(w.board().project, edit);
    assert_eq!(std::fs::read(path).unwrap(), b"external");
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn album_from_root_selection_removes_a_group_and_refreshes_only_members() {
    use crate::project::{AlbumSource, NamedProject, ProjectId, ProjectKind, RECORD};
    let mut w = Window::new();
    w.load();
    let original = std::fs::read(w._dir.path().join(RECORD)).unwrap();
    let source = w.editor.board.as_mut().unwrap();
    source
        .place(Source(Lane::Pending, 1), Target::Gap(Lane::Excluded, 0))
        .unwrap();
    source.selection.replace(Lane::Ordered, [0, 2]);
    let snapshot = source.project.clone();
    w.idle();
    w.project_form("New album");
    w.rect("Images · 3");
    w.frame(vec![Event::Paste("Picks".into())]);
    w.press("Keep groups");
    w.press("Create");
    let id = w.board().id();
    assert_eq!(
        w.board().kind(),
        ProjectKind::Album(AlbumSource::Root(ProjectId::Default))
    );
    assert_eq!(
        w.board().project.pending(),
        &[snapshot.ordered()[0].clone(), snapshot.ordered()[2].clone()]
    );
    assert!(w.board().project.ordered().is_empty() && w.board().project.excluded().is_empty());
    assert!(!w.board().has_changes() && !w.board().can_step(false));
    let before = w.board().project.clone();
    for choice in ["Cancel", "Remove"] {
        w.click(w.rect("same").center(), PointerButton::Secondary);
        w.press("Remove from album…");
        w.rect("Images · 2");
        w.press(choice);
        if choice == "Cancel" {
            assert_eq!(w.board().project, before);
            assert!(!w.board().can_step(false));
        }
    }
    assert_eq!(w.board().project.pending().len(), 1);
    std::fs::write(w._dir.path().join("late.jpg"), []).unwrap();
    w.press("Refresh");
    w.wait_for(|w| w.editor.scan.is_none());
    assert!(w.editor.message.contains("Album members checked"));
    assert_eq!(w.board().project.pending().len(), 1);
    w.press("Undo");
    assert_eq!(w.board().project, before);
    w.press("Redo");
    w.press("Save order");
    assert_eq!(
        NamedProject::open(w._dir.path(), id).unwrap().project,
        w.board().project
    );
    w.press("Default •");
    assert_eq!(w.board().project, snapshot);
    assert_eq!(w.board().selection.indices().collect::<Vec<_>>(), [0, 2]);
    assert!(w.board().can_step(false) && w.board().order_dirty);
    assert_eq!(std::fs::read(w._dir.path().join(RECORD)).unwrap(), original);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn album_creation_empty_or_from_excluded_never_discovers_unselected_images() {
    use crate::project::{AlbumSource, ProjectKind, ProjectList};
    let mut w = Window::new();
    w.load();
    w.project_form("New album");
    w.press("Cancel");
    assert_eq!(
        ProjectList::discover(w._dir.path()).unwrap().projects.len(),
        1
    );
    w.project_form("New album");
    w.frame(vec![Event::Paste("Empty".into())]);
    w.press("Create");
    assert_eq!(w.board().name(), "Empty");
    assert!(w.board().project.files().unwrap().is_empty());
    w.press("Projects");
    w.wait_for_label("Duplicate project");
    assert!(!w.labels.iter().any(|(s, _)| s == "New album"));
    w.press("Cancel");
    w.press("Refresh");
    w.wait_for(|w| w.editor.scan.is_none());
    assert!(!w.board().has_changes() && w.board().project.files().unwrap().is_empty());
    w.press("Default");
    w.project_form("Duplicate project");
    w.frame(vec![Event::Paste("Source".into())]);
    w.press("Create");
    let root = w.board().id();
    let b = w.editor.board.as_mut().unwrap();
    b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
        .unwrap();
    b.selection.replace(Lane::Excluded, [0]);
    let file = b.project.excluded()[0].clone();
    std::fs::remove_file(w._dir.path().join(&file)).unwrap();
    w.press("Refresh");
    w.wait_for(|w| w.editor.scan.is_none());
    w.project_form("New album");
    w.rect("Missing images will be included as missing records.");
    w.frame(vec![Event::Paste("One".into())]);
    w.press("Create");
    assert_eq!(
        w.board().kind(),
        ProjectKind::Album(AlbumSource::Root(root))
    );
    assert!(w.board().missing.contains(&file));
    assert_eq!(
        w.board().project.pending(),
        [Item::Image { file: file.clone() }]
    );
    assert!(w.board().project.excluded().is_empty());
    w.click(w.rect(&file).center(), PointerButton::Secondary);
    w.press("Remove from album…");
    w.press("Remove");
    assert!(w.board().missing.is_empty() && w.board().project.files().unwrap().is_empty());
    w.press("Undo");
    assert!(w.board().missing.contains(&file));
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn album_excluded_is_a_member_and_context_menu_respects_the_selection() {
    let mut w = Window::new();
    w.load();
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Ordered, [0, 2]);
    w.idle();
    w.project_form("New album");
    w.frame(vec![Event::Paste("Flat".into())]);
    w.press("Create");
    let b = w.editor.board.as_mut().unwrap();
    assert_eq!(b.project.pending().len(), 3);
    b.place(Source(Lane::Pending, 2), Target::Gap(Lane::Excluded, 0))
        .unwrap();
    let excluded = b.project.excluded()[0].clone();
    assert_eq!(b.project.files().unwrap().len(), 3);
    b.selection.replace(Lane::Pending, [0, 1]);
    w.editor.prefs.collapsed = false;
    w.editor.prefs.pending = 0.5;
    w.idle();
    w.click(w.rect(&excluded).center(), PointerButton::Secondary);
    w.press("Remove from album…");
    w.rect("Images · 1");
    w.press("Remove");
    assert_eq!(w.board().selection.len(), 2);
    assert!(w.board().project.excluded().is_empty());
    assert_eq!(w.board().project.files().unwrap().len(), 2);
    let Tile::File(first) = w.board().tile(Source(Lane::Pending, 0)) else {
        panic!()
    };
    w.click(w.rect(first).center(), PointerButton::Secondary);
    w.press("Remove from album…");
    w.rect("Images · 2");
    w.press("Remove");
    assert!(w.board().project.files().unwrap().is_empty());
    w.press("Undo");
    w.press("Undo");
    assert_eq!(w.board().project.excluded(), [excluded]);
    assert_eq!(w.board().project.files().unwrap().len(), 3);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

impl Window {
    fn manage(&mut self, label: &str) {
        match label {
            "New album" | "Add to album" => self.press("Album ▼"),
            "Reset order" => (),
            _ => self.press("Projects"),
        }
        self.wait_for_label(label);
        self.press(label);
        if label == "Add to album" {
            self.wait_for_label("Choose an album");
        }
    }
}

#[test]
fn directory_album_is_independent_and_source_preview_keeps_dirty_edits() {
    use crate::project::{AlbumSource, NamedProject, ProjectId, ProjectKind, RECORD};
    let mut w = Window::new();
    w.load();
    let root = w._dir.path().to_owned();
    let default = std::fs::read(root.join(RECORD)).unwrap();
    std::fs::create_dir(root.join("nested")).unwrap();
    std::fs::write(root.join("nested/photo.webp"), []).unwrap();
    w.manage("Directory images");
    w.wait_for_label("Create album");
    w.press("Cancel");
    assert!(!root.join(".image_sorter").exists());
    w.manage("Directory images");
    w.wait_for_label("Create album");
    w.press("Filter paths");
    w.frame(vec![Event::Paste("NEST".into())]);
    w.press("Select filtered");
    w.rect("1 shown · 7 total · 1 selected");
    w.press("Album name");
    w.frame(vec![Event::Paste("Independent".into())]);
    w.press("Create album");
    let id = w.board().id();
    assert_eq!(w.board().kind(), ProjectKind::Album(AlbumSource::Directory));
    let saved = w.board().project.clone();
    assert_eq!(
        saved.pending(),
        [Item::Image {
            file: "nested/photo.webp".into()
        }]
    );
    let b = w.editor.board.as_mut().unwrap();
    b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
        .unwrap();
    let edited = b.project.clone();
    for confirm in [false, true] {
        w.manage("Change source");
        w.press("Root · Default");
        w.wait_for_label("Save source");
        w.rect("Not covered by new source · 1");
        w.rect("nested/photo.webp");
        w.press(if confirm { "Save source" } else { "Cancel" });
        let kind = ProjectKind::Album(if confirm {
            AlbumSource::Root(ProjectId::Default)
        } else {
            AlbumSource::Directory
        });
        assert_eq!(w.board().kind(), kind);
        assert_eq!(w.board().project, edited);
        assert!(w.board().has_changes());
        let reopened = NamedProject::open(&root, id).unwrap();
        assert_eq!(reopened.info().kind, kind);
        assert_eq!(reopened.project, saved);
    }
    w.press("Undo");
    assert_eq!(w.board().project, saved);
    assert!(!w.board().has_changes());
    w.press("Redo");
    w.press("Save order");
    assert_eq!(NamedProject::open(&root, id).unwrap().project, edited);
    assert_eq!(std::fs::read(root.join(RECORD)).unwrap(), default);
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn reset_order_handles_excluded_missing_and_group_navigation_in_one_step() {
    let mut w = Window::new();
    w.load();
    let b = w.editor.board.as_mut().unwrap();
    b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
        .unwrap();
    b.path = vec![0];
    b.selection.replace(Lane::Ordered, [1]);
    b.focus = Some(Source(Lane::Ordered, 1));
    b.missing.insert("b.jpg".into());
    let original = b.project.clone();
    w.idle();
    w.manage("Reset order");
    w.press("Cancel");
    assert_eq!(w.board().project, original);
    for include in [false, true] {
        w.manage("Reset order");
        if include {
            w.press("Include Excluded (1)");
        }
        w.press("Reset");
        w.wait_for(|w| w.editor.projects.is_none());
        let b = w.board();
        assert!(b.project.ordered().is_empty() && b.path.is_empty() && b.focus.is_none());
        assert_eq!(b.project.excluded().is_empty(), include);
        assert_eq!(b.project.files().unwrap(), original.files().unwrap());
        assert!(b.missing.contains("b.jpg"));
        let names = crate::project::Project::member_paths(b.project.pending()).unwrap();
        assert!(names.is_sorted() && names.len() == b.project.pending().len());
        let result = b.project.clone();
        w.press("Undo");
        assert_eq!(w.board().project, original);
        assert_eq!(w.board().path, [0]);
        assert!(w.board().focus == Some(Source(Lane::Ordered, 1)));
        assert_eq!(w.board().selection.indices().collect::<Vec<_>>(), [1]);
        w.press("Redo");
        assert_eq!(w.board().project, result);
        w.manage("Reset order");
        w.press("Reset");
        w.wait_for(|w| w.editor.projects.is_none());
        w.press("Undo");
        assert_eq!(w.board().project, original);
    }
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn remove_project_requires_detaching_albums_and_keeps_their_tabs() {
    use crate::project::{AlbumSource, ProjectKind, ProjectList};
    let mut w = Window::new();
    w.load();
    w.project_form("Duplicate project");
    w.frame(vec![Event::Paste("Parent".into())]);
    w.press("Create");
    let id = w.board().id();
    w.project_form("New album");
    w.frame(vec![Event::Paste("Child".into())]);
    w.press("Create");
    w.press("Parent");
    w.manage("Remove project");
    assert!(!w.labels.iter().any(|(s, _)| s == "Confirm removal"));
    let pos = w
        .labels
        .iter()
        .rev()
        .find(|(s, _)| s == "Child")
        .unwrap()
        .1
        .center();
    w.click(pos, PointerButton::Primary);
    w.manage("Change source");
    w.press("Directory images (Unassigned)");
    w.wait_for_label("Save source");
    w.press("Save source");
    w.press("Parent");
    w.manage("Remove project");
    w.press("Cancel");
    assert!(id.record_path(w._dir.path()).exists());
    w.manage("Remove project");
    w.press("Confirm removal");
    assert_eq!(w.board().name(), "Child");
    assert_eq!(w.board().kind(), ProjectKind::Album(AlbumSource::Directory));
    assert_eq!(w.editor.open_projects().count(), 2);
    assert_eq!(
        ProjectList::discover(w._dir.path()).unwrap().projects.len(),
        2
    );
    assert!(!id.record_path(w._dir.path()).exists());
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}

#[test]
fn album_source_disappearing_after_preview_leaves_the_original_session_intact() {
    use crate::project::{AlbumSource, NamedProject, ProjectId, ProjectKind};
    let mut w = Window::new();
    w.load();
    let dir = w._dir.path().to_owned();
    let parent =
        NamedProject::create(&dir, "Other", ProjectKind::Root, w.board().project.clone()).unwrap();
    let ProjectId::Named(id) = parent.info().id else {
        unreachable!()
    };
    w.editor
        .board
        .as_mut()
        .unwrap()
        .selection
        .replace(Lane::Pending, [0]);
    w.project_form("New album");
    w.frame(vec![Event::Paste("Trial".into())]);
    w.press("Create");
    let file = w.board().id().record_path(&dir);
    let initial = std::fs::read(&file).unwrap();
    let b = w.editor.board.as_mut().unwrap();
    b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
        .unwrap();
    let session = b.session;
    let edited = b.project.clone();
    w.manage("Remove project");
    assert!(!w.labels.iter().any(|(s, _)| s == "Confirm removal"));
    w.press("Cancel");
    w.manage("Change source");
    w.press(&format!("Root · Other · {:.8}", format!("{id:032x}")));
    w.wait_for_label("Save source");
    w.rect("Not covered by new source · 0");
    std::fs::remove_file(parent.info().id.record_path(&dir)).unwrap();
    w.press("Save source");
    assert!(
        w.labels
            .iter()
            .any(|(s, _)| s.contains("must belong to a root project"))
    );
    w.press("Cancel");
    assert_eq!(std::fs::read(file).unwrap(), initial);
    assert_eq!(w.board().session, session);
    assert_eq!(
        w.board().kind(),
        ProjectKind::Album(AlbumSource::Root(ProjectId::Default))
    );
    assert_eq!(w.board().project, edited);
    assert!(w.board().has_changes() && w.board().can_step(false));
    assert!(w.debug_outlines.is_empty(), "{:?}", w.debug_outlines);
}
