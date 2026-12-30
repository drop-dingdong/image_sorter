//! 两行工具栏。文件夹和导入偏好始终可用，当前工程的命令集中在第二行。
use super::{Editor, Next, export, header_button, preferences, search, subfolders, view};
use egui::{Button, Key, Modifiers, Ui, vec2};

impl Editor {
    pub(super) fn header(&mut self, ui: &mut Ui, actions: &mut view::Actions) {
        let popup_open = egui::Popup::is_any_open(ui.ctx());
        let shortcut = !self.dialog_open() && self.drag.is_none();
        let open = ui.horizontal(|ui| self.folder_row(ui, shortcut)).inner;
        ui.add(egui::Separator::default().horizontal().spacing(4.));
        if open {
            self.request(Next::Open(self.directory.clone().into()));
        }
        let shortcut = shortcut && !self.dialog_open();
        ui.horizontal(|ui| self.command_row(ui, shortcut, actions));
        // egui 关闭工具栏菜单时只读取 Esc。不要再让同一次按键清空多选或退出分组。
        if popup_open && !egui::Popup::is_any_open(ui.ctx()) {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
    }

    fn folder_row(&mut self, ui: &mut Ui, shortcut: bool) -> bool {
        const OPEN: f32 = 64.;
        const REFRESH: f32 = 68.;
        const SUBFOLDERS: f32 = 122.;
        ui.spacing_mut().item_spacing.x = 6.;
        ui.set_height(26.);
        ui.spacing_mut().interact_size.y = 24.;
        ui.strong("Folder");
        // 优先留出可编辑的路径宽度，剩余空间连续分配给 Import。
        let import_width = (ui.available_width() - 650.).clamp(92., 236.);
        let width = ui.available_width()
            - import_width
            - OPEN
            - REFRESH
            - SUBFOLDERS
            - 4. * ui.spacing().item_spacing.x;
        let enter = self.address.show(
            ui,
            &mut self.directory,
            self.board.as_ref().map(|b| b.dir.as_path()),
            width.max(120.),
            shortcut,
        );
        let open = ui
            .add_enabled_ui(!self.directory.is_empty(), |ui| {
                ui.add_sized(vec2(OPEN, 24.), Button::new("Open"))
            })
            .inner
            .on_hover_text(
                "Open from disk using the saved order. Only new files use Import settings.",
            )
            .clicked()
            || enter;
        let refresh = ui.add_enabled_ui(self.board.is_some(), |ui| {
                ui.add_sized([REFRESH, 24.], Button::new("Refresh"))
                    .on_hover_text(if self.board.as_ref().is_some_and(|b| !b.kind().discovers_images()) {
                        "Check album members only. New files in the folder are not added."
                    } else {
                        "Refresh the open project and keep unsaved edits, history and browsing position. F5 in the address only reloads suggestions."
                    })
                    .clicked()
            }).inner;
        ui.allocate_ui(vec2(import_width, 24.), |ui| {
            preferences::import_menu(ui, &mut self.prefs.initial, import_width);
        });
        let mut label = "Subfolders".to_owned();
        if let Some(b) = &self.board {
            let depth = b.project.scan_options().depth;
            if depth > 0 {
                label.push_str(&format!(" {depth}"));
            }
            if b.scan_changed() {
                label.push_str(" •");
            }
        }
        let subfolders = ui
            .add_enabled_ui(
                self.board
                    .as_ref()
                    .is_some_and(|b| b.kind().discovers_images()),
                |ui| {
                    ui.add_sized([SUBFOLDERS, 24.], Button::new(label))
                        .on_hover_text(
                            "Preview subfolders and change the scan depth for the open project.",
                        )
                        .clicked()
                },
            )
            .inner;
        if let Some(b) = &self.board {
            let refresh =
                refresh || shortcut && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5));
            if refresh || subfolders {
                self.scan = Some(subfolders::Dialog::new(
                    b,
                    self.prefs.initial,
                    refresh,
                    &self.cache,
                ));
            }
        }
        open
    }

    fn command_row(&mut self, ui: &mut Ui, shortcut: bool, actions: &mut view::Actions) {
        ui.spacing_mut().item_spacing.x = ((ui.available_width() - 768.) / 33. + 5.).clamp(5., 9.);
        ui.spacing_mut().interact_size.y = 24.;
        let loaded = self.board.is_some();
        let keys = shortcut && loaded && !ui.ctx().egui_wants_keyboard_input();
        let redo_key =
            keys && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z));
        let undo_key =
            keys && !redo_key && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z));
        for (redo, label, key, hint) in [
            (false, "Undo", undo_key, "Ctrl+Z"),
            (true, "Redo", redo_key, "Ctrl+Shift+Z"),
        ] {
            let enabled = self.board.as_ref().is_some_and(|b| b.can_step(redo));
            if (header_button(ui, enabled, label)
                .on_hover_text(super::help::shortcut(hint))
                .clicked()
                || key && enabled)
                && let Some(b) = &mut self.board
            {
                b.step(redo);
                self.message = label.into();
            }
        }
        ui.separator();
        let can_save = self.board.as_ref().is_some_and(|b| b.can_save());
        let save = header_button(ui, can_save, "Save order")
            .on_hover_text(super::help::shortcut(
                "Ctrl+S · Save the active tab’s order and settings.",
            ))
            .on_disabled_hover_text(if loaded {
                "No unsaved changes."
            } else {
                "Open a folder first."
            });
        if (save.clicked()
            || shortcut && can_save && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)))
            && let Some(b) = &mut self.board
        {
            self.message = match b.save() {
                Ok(()) => "Saved".into(),
                Err(e) => format!("Save failed: {e}"),
            };
        }
        if ui.checkbox(&mut self.prefs.autosave, "Auto-save")
            .on_hover_text("Save each tab after 3 seconds without order edits. Settings alone do not trigger auto-save.")
            .changed()
        {
            self.reset_autosave(std::time::Instant::now());
        }
        ui.separator();
        let (label, help) = if self.board.as_ref().is_some_and(|b| b.pattern_changed()) {
            (
                "Export •",
                "Ctrl+E · Export settings have changed. Ctrl+S saves them with the order.",
            )
        } else {
            (
                "Export",
                "Ctrl+E · Export all ordered images, including all groups.",
            )
        };
        let export = ui
            .add_enabled_ui(loaded, |ui| {
                ui.add_sized([72., 24.], Button::new(label))
                    .on_hover_text(super::help::shortcut(help))
            })
            .inner;
        if let Some(b) = &self.board
            && (export.clicked()
                || shortcut && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::E)))
        {
            self.export = Some(export::Dialog::new(b));
            self.drag = None;
        }
        ui.separator();
        let find = header_button(ui, loaded, "Find images").on_hover_text(super::help::shortcut(
            "Ctrl+F · Search the project and preview matching images.",
        ));
        if let Some(b) = &self.board
            && shortcut
            && self.export.is_none()
            && (find.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)))
        {
            self.search = Some(search::Search::new(b));
            ui.ctx().request_repaint();
        }
        let preview = self
            .board
            .as_ref()
            .is_some_and(|b| b.can_preview_selection());
        actions.preview_selection = header_button(ui, preview, "Preview selection")
            .on_disabled_hover_text(super::help::shortcut("Select images or an Ordered group with Ctrl-click, Shift-click or a selection box."))
            .on_hover_text("Space previews selected images and Ordered groups. Pending groups only show thumbnails.")
            .clicked();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let help = ui
                .button("Help")
                .on_hover_text("F1 · Shortcuts, license and GitHub repository");
            if shortcut
                && !self.dialog_open()
                && self.search.is_none()
                && (help.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)))
            {
                self.help = Some(super::help::Page::Shortcuts);
            }
            self.prefs.menu(ui);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::{Board, Lane},
        project::SortBy,
    };
    use egui::{Context, Event, PointerButton, RawInput, Rect, Shape};
    use std::{collections::HashMap, fs};

    fn frame(
        ctx: &Context,
        editor: &mut Editor,
        width: f32,
        events: Vec<Event>,
    ) -> HashMap<String, Rect> {
        let out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 540.))),
                events,
                ..Default::default()
            },
            |ui| {
                egui::Frame::new().inner_margin(16).show(ui, |ui| {
                    editor.header(ui, &mut view::Actions::default());
                    editor.status_bar(ui);
                    assert!(ui.available_height() > 385.);
                });
            },
        );
        out.shapes
            .into_iter()
            .filter_map(|s| {
                let Shape::Text(t) = s.shape else { return None };
                Some((
                    t.galley.text().to_owned(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                ))
            })
            .collect()
    }

    fn click(ctx: &Context, editor: &mut Editor, text: &str) {
        let pos = frame(ctx, editor, 800., vec![])[text].center();
        for pressed in [true, false] {
            frame(
                ctx,
                editor,
                800.,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    }

    #[test]
    fn import_resizes_continuously_without_shifting_the_address_or_other_controls() {
        let ctx = Context::default();
        egui_extras::install_image_loaders(&ctx);
        let mut editor = Editor {
            directory: "folder".into(),
            ..Default::default()
        };
        editor.prefs.initial.descending = true;
        let mut previous = frame(&ctx, &mut editor, 800., vec![]);
        for width in 801..=1024 {
            let labels = frame(&ctx, &mut editor, width as f32, vec![]);
            for name in ["Open", "Refresh", "Subfolders"] {
                let dx = labels[name].left() - previous[name].left();
                assert!((-0.1..=1.1).contains(&dx), "{width} {name} moved {dx}");
            }
            assert_eq!(labels["folder"].left(), previous["folder"].left());
            previous = labels;
        }
    }

    #[test]
    fn layout_is_stable_across_import_options_and_selection() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.jpg"), []).unwrap();
        let mut editor = Editor {
            directory: dir.path().display().to_string(),
            board: Some(Board::open(dir.path().into(), Default::default()).unwrap()),
            message: "Long scan feedback ".repeat(8),
            ..Default::default()
        };
        let ctx = Context::default();
        egui_extras::install_image_loaders(&ctx);
        for width in [800., 900., 1180., 1600.] {
            editor.board.as_mut().unwrap().status.show_selection = false;
            let labels = frame(&ctx, &mut editor, width, vec![]);
            assert!(labels.contains_key("Images 1"));
            assert!(labels["New 1"].top() > 475.);
            assert!(
                labels["Unsaved"].right() <= width - 15.,
                "{width} {labels:?}"
            );
            assert!(
                labels["Images 1"].right() < labels["New 1"].left(),
                "{width} {labels:?}"
            );
            assert!(labels["View"].right() <= width - 15., "{width} {labels:?}");
            assert!(labels["Subfolders"].right() < width - 16.);
            assert!(labels["Preview selection"].right() < labels["View"].left());
            assert!(labels["View"].right() < labels["Help"].left());
            assert!(labels["Help"].right() <= width - 15.);
            assert!(!labels.contains_key("Sort Pending"));
            for by in [
                SortBy::Name,
                SortBy::Created,
                SortBy::Modified,
                SortBy::Extension,
                SortBy::Size,
            ] {
                for descending in [false, true] {
                    editor.prefs.initial.by = by;
                    editor.prefs.initial.descending = descending;
                    editor.prefs.initial.prepend = descending;
                    let current = frame(&ctx, &mut editor, width, vec![]);
                    assert_eq!(
                        current["Subfolders"], labels["Subfolders"],
                        "{width} {current:?}"
                    );
                }
            }
            editor
                .board
                .as_mut()
                .unwrap()
                .selection
                .replace(Lane::Pending, [0]);
            let current = frame(&ctx, &mut editor, width, vec![]);
            assert!(current.contains_key("Selected 1"));
            assert_eq!(current["Preview selection"], labels["Preview selection"]);
            editor.board.as_mut().unwrap().selection.clear();
            assert!(frame(&ctx, &mut editor, width, vec![]).contains_key("Selected 0"));
        }
    }

    #[test]
    fn status_actions_and_import_menu_work_at_minimum_width() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.png");
        fs::write(&old, []).unwrap();
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        fs::remove_file(old).unwrap();
        fs::write(dir.path().join("new.png"), []).unwrap();
        b.refresh(Default::default()).unwrap();
        let mut editor = Editor {
            board: Some(b),
            ..Default::default()
        };
        let ctx = Context::default();
        egui_extras::install_image_loaders(&ctx);
        click(&ctx, &mut editor, "Import");
        click(&ctx, &mut editor, "Modified");
        click(&ctx, &mut editor, "Descending");
        click(&ctx, &mut editor, "New first");
        assert_eq!(editor.prefs.initial.by, SortBy::Modified);
        assert!(editor.prefs.initial.descending && editor.prefs.initial.prepend);
        click(&ctx, &mut editor, "Import");
        click(&ctx, &mut editor, "Auto-save");
        assert!(editor.prefs.autosave);
        click(&ctx, &mut editor, "New 1");
        assert!(editor.board.as_ref().unwrap().reveal);
        click(&ctx, &mut editor, "Missing 1");
        assert!(editor.maintenance.is_some());
    }
}
