//! 工程窗口只维护选择和导航。图片顺序及分组始终从 Project 读取。
mod board;
mod cache;
mod confirmation;
mod decode;
mod export;
mod fonts;
mod maintenance;
mod preferences;
mod scan_job;
mod scroll;
mod search;
mod selection;
mod subfolders;
#[cfg(target_os = "linux")]
mod system_thumbnails;
mod view;
mod viewer;
use crate::dir::{InputState, RectHintInput};

use board::{Board, Lane, Source, Target, Tile};
use confirmation::Next;
use egui::{Key, Modifiers, Ui, vec2};
use preferences::{Preferences, sort_controls};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Default)]
pub struct Editor {
    directory: String,
    board: Option<Board>,
    message: String,
    confirm: Option<confirmation::Dialog>,
    export: Option<export::Dialog>,
    scan: Option<subfolders::Dialog>,
    maintenance: Option<maintenance::Dialog>,
    drag: Option<view::Drag>,
    group_name: String,
    cache: cache::Cache,
    prefs: Preferences,
    prefs_dirty: bool,
    viewer: Option<viewer::Viewer>,
    search: Option<search::Search>,
}

fn lock_workspace(ui: &mut Ui) {
    // 后台操作即刻锁定编辑。进度窗口出现前保持工作区亮度，避免短任务闪屏。
    let opacity = ui.opacity();
    ui.disable();
    if ui.memory(|m| m.top_modal_layer().is_none()) {
        ui.set_opacity(opacity);
    }
}

// add_enabled 在父级已锁定时会跳过置灰。单独的作用域保留按钮自身的禁用样式。
fn header_button(ui: &mut Ui, enabled: bool, label: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| ui.button(label)).inner
}

impl Editor {
    pub fn new() -> Self {
        Self {
            prefs: Preferences::load(),
            ..Default::default()
        }
    }

    pub fn with_fonts(ctx: &egui::Context) -> Self {
        let mut editor = Self::new();
        if !fonts::install(ctx) {
            editor.message =
                "No Chinese font found. Install Noto Sans CJK or set IMAGE_SORTER_FONT.".into();
        }
        editor
    }

    fn dialog_open(&self) -> bool {
        self.confirm.is_some()
            || self.export.is_some()
            || self.scan.is_some()
            || self.maintenance.is_some()
    }

    fn header(&mut self, ui: &mut Ui, actions: &mut view::Actions) {
        let shortcut = !self.dialog_open() && self.drag.is_none();
        let mut open = false;
        ui.horizontal(|ui| {
            ui.heading("Image Sorter");
            let width = (ui.available_width() - 505.).clamp(170., 620.);
            let rect = ui.allocate_space(vec2(width, 30.)).1;
            RectHintInput::new_with_specifal_font_size(
                &mut self.directory,
                &mut InputState::Active,
                "project-dir",
                17.,
                rect,
            )
            .show_with_action(ui, None);
            open = ui
                .button("Open folder")
                .on_hover_text(
                    "Open from disk using the saved order. Only new files use Import settings.",
                )
                .clicked();
            if let Some(b) = &mut self.board {
                if ui
                    .button("Refresh")
                    .on_hover_text(
                        "F5 · Scan for new and missing images. Keep unsaved edits and history.",
                    )
                    .clicked()
                    || shortcut && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5))
                {
                    self.scan = Some(subfolders::Dialog::new(
                        b,
                        self.prefs.initial,
                        true,
                        &self.cache,
                    ));
                }
                let save = header_button(ui, b.can_save(), "Save order")
                    .on_hover_text("Ctrl+S · Save the order and project settings together.")
                    .on_disabled_hover_text("No unsaved changes.");
                if save.clicked()
                    || shortcut
                        && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S))
                        && b.can_save()
                {
                    self.message = match b.save() {
                        Ok(()) => "Saved".into(),
                        Err(e) => format!("Save failed: {e}"),
                    };
                }
                let (label, help) = if b.pattern_changed() {
                    (
                        "Export •",
                        "Ctrl+E · Export settings have changed. Ctrl+S saves them with the order.",
                    )
                } else {
                    ("Export", "Ctrl+E · Export ordered images.")
                };
                if ui.button(label).on_hover_text(help).clicked()
                    || shortcut && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::E))
                {
                    self.export = Some(export::Dialog::new(b));
                    self.drag = None;
                }
                let depth = b.project.scan_options().depth;
                let mut label = if depth > 0 {
                    format!("Subfolders {depth}")
                } else {
                    "Subfolders".to_owned()
                };
                if b.scan_changed() {
                    label.push_str(" •");
                }
                if ui
                    .button(label)
                    .on_hover_text(
                        "Preview subfolders and change the scan depth for the open project.",
                    )
                    .clicked()
                {
                    self.scan = Some(subfolders::Dialog::new(
                        b,
                        self.prefs.initial,
                        false,
                        &self.cache,
                    ));
                }
            }
            self.prefs.menu(ui);
        });
        if open {
            self.request(Next::Open(PathBuf::from(&self.directory)));
        }
        ui.horizontal_wrapped(|ui| self.controls(ui, shortcut));
        ui.horizontal(|ui| {
            if let Some(b) = &self.board {
                let mut missing =
                    egui::RichText::new(format!("{} missing", b.missing.len())).strong();
                if !b.missing.is_empty() {
                    missing = missing.color(egui::Color32::DARK_RED);
                }
                if header_button(ui, !b.missing.is_empty(), missing)
                    .on_disabled_hover_text("Refresh to check for missing images.")
                    .on_hover_text("Locate, relink or remove missing image records.")
                    .clicked() && shortcut && !self.dialog_open()
                {
                    self.maintenance = Some(maintenance::Dialog::new(b));
                }
                let count = b.selection.len();
                let text = if count == 0 { "Preview selection".to_owned() } else { format!("Preview {count} selected") };
                let help = "Space previews selected images and Ordered groups. Pending groups only show thumbnails.";
                actions.preview_selection = header_button(ui, b.can_preview_selection(), &text)
                    .on_disabled_hover_text("Select images or an Ordered group with Ctrl-click, Shift-click or a selection box.")
                    .on_hover_text(help)
                    .clicked();
                let find = ui.button("Find images").on_hover_text("Ctrl+F · Search the project and preview matching images.");
                if shortcut && !self.dialog_open() && (find.clicked()
                    || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F))) {
                    self.search = Some(search::Search::new(b));
                    ui.ctx().request_repaint();
                }
            }
            if !self.message.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(&self.message).strong()).truncate())
                    .on_hover_text(&self.message);
            }
            if let Some(b) = &self.board {
                ui.add(egui::Label::new(b.dir.display().to_string()).truncate())
                    .on_hover_text(b.dir.display().to_string());
            }
        });
    }

    fn controls(&mut self, ui: &mut Ui, shortcut: bool) {
        ui.strong("Import").on_hover_text(
            "Sort new files on Open or Refresh. Use Sort Pending for existing files.",
        );
        sort_controls(ui, &mut self.prefs.initial);
        ui.checkbox(&mut self.prefs.initial.prepend, "New first")
            .on_hover_text(
                "Insert new images before the first individual image in Pending. Leave existing cards in order.\nUse Sort Pending to move all groups to the front.",
            );
        if let Some(b) = &mut self.board {
            ui.separator();
            if let Some(order) = preferences::pending_menu(ui) {
                let result = b.edit(|b| {
                    b.project.sort_pending(&b.dir, order);
                    if b.selection.lane() == Some(Lane::Pending) {
                        b.selection.clear();
                    }
                    b.focus = None;
                    Ok(())
                });
                self.message = match result {
                    Ok(()) => "Pending sorted".into(),
                    Err(e) => e.to_string(),
                };
            }
            let keys = shortcut && !ui.ctx().egui_wants_keyboard_input();
            // egui 允许额外的 Shift，先消费更具体的重做组合键。
            let redo_key = keys
                && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z));
            let undo_key =
                keys && !redo_key && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z));
            for (redo, label, key) in [(false, "Undo", undo_key), (true, "Redo", redo_key)] {
                if header_button(ui, b.can_step(redo), label).clicked() || key && b.can_step(redo) {
                    b.step(redo);
                    self.group_name = b.group_name().into();
                    self.message = label.into();
                }
            }
            if b.order_dirty {
                ui.strong("Unsaved");
            }
        }
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let old = self.prefs.clone();
        ui.painter()
            .rect_filled(ui.max_rect(), 0., egui::Color32::from_rgb(248, 249, 252));
        egui::Frame::new().inner_margin(16).show(ui, |ui| {
            if ui.ctx().input(|i| i.viewport().close_requested())
                && (self.dialog_open() || self.board.as_ref().is_some_and(Board::has_changes))
            {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if !self.dialog_open() {
                    self.request(Next::Close);
                }
            }
            if self.dialog_open() {
                self.drag = None;
                lock_workspace(ui);
            }
            self.cache.receive(ui.ctx());
            if self.search.is_some() {
                self.search_screen(ui);
                return;
            }
            if let (Some(b), Some(viewer)) = (&mut self.board, &mut self.viewer) {
                if let Some(exit) = viewer.show(ui, b, &mut self.cache) {
                    self.cache.leave_viewer();
                    viewer.finish(b, exit);
                    if exit == viewer::Exit::Locate {
                        self.group_name = b.group_name().to_owned();
                    }
                    self.viewer = None;
                }
                return;
            }
            if self.drag.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                self.drag = None;
                ui.ctx().stop_dragging();
            }
            let mut actions = view::Actions::default();
            self.header(ui, &mut actions);
            if self.search.is_some() {
                lock_workspace(ui);
            }
            ui.separator();
            if let Some(b) = &mut self.board {
                view::workspace(
                    ui,
                    b,
                    &mut self.group_name,
                    &mut actions,
                    self.drag,
                    &mut self.prefs,
                    &mut self.cache,
                );
                if let Some(index) = actions.split_pending {
                    self.message = match b.ungroup_pending(index) {
                        Ok(()) => "Pending group split. Undo restores the group.".into(),
                        Err(e) => e.to_string(),
                    };
                } else if let Some(index) = actions.group_at {
                    self.message = match b.group_at(index) {
                        Ok(()) => "Group created".into(),
                        Err(e) => e.to_string(),
                    };
                } else if actions.preview_selection && !actions.navigate {
                    self.viewer = viewer::Viewer::selected(b);
                } else if let Some(src) = actions.clicked {
                    match b.tile(src) {
                        Tile::File(_) => self.viewer = Some(viewer::Viewer::opened(b, src, ui)),
                        Tile::Folder(_) if src.0 == Lane::Pending => {
                            b.selection.replace(Lane::Pending, [src.1]);
                            self.message =
                                "Drag to Ordered to edit, or Split to ungroup here.".into();
                        }
                        Tile::Folder(g) => {
                            self.group_name = g.name.clone();
                            b.focus = None;
                            b.selection.clear();
                            b.path.push(src.1);
                        }
                    }
                }
                if let Some(drag) = actions.started {
                    self.drag = Some(drag);
                }
                if ui.input(|i| i.pointer.primary_released()) {
                    if actions.blocked {
                        self.message =
                            "Excluded accepts individual images only. Nothing moved.".into();
                    } else if let (Some(drag), Some(to)) = (self.drag.take(), actions.target) {
                        let depth = b.path.len();
                        match b.place(drag.source, to) {
                            Ok(()) => {
                                self.message.clear();
                                if b.path.len() != depth {
                                    self.group_name = b.group_name().to_owned();
                                }
                            }
                            Err(e) => self.message = format!("Cannot move: {e}"),
                        }
                    }
                }
                if !ui.input(|i| i.pointer.primary_down()) {
                    self.drag = None;
                }
                if let Some(err) = actions.error {
                    self.message = err;
                }
                if actions.navigate {
                    b.selection.clear();
                    self.drag = None;
                    self.group_name = b.group_name().to_owned();
                }
            } else {
                ui.add_space(60.);
                ui.vertical_centered(|ui| {
                    ui.heading("Open an image folder to start sorting");
                    ui.label("Open a folder, then use Subfolders to include nested folders.");
                    ui.label(
                        "Save order writes .image_sorter.json and leaves the images untouched.",
                    );
                });
            }
        });
        if let (Some(dialog), Some(b)) = (&mut self.export, &mut self.board)
            && dialog.show(ui, b, &mut self.message)
        {
            self.export = None;
        }
        if let (Some(dialog), Some(b)) = (&mut self.scan, &mut self.board)
            && dialog.show(ui, b, self.prefs.initial)
        {
            if let Some(message) = self.scan.take().unwrap().finish(b, &mut self.cache) {
                self.message = message;
            }
            ui.ctx().request_repaint();
        }
        self.maintenance(ui);
        self.confirmation(ui);
        self.prefs_dirty |= old != self.prefs;
        if self.prefs_dirty && !ui.input(|i| i.pointer.primary_down()) {
            self.prefs_dirty = false;
            if let Err(e) = self.prefs.save() {
                self.message = format!("Preferences: {e}");
            }
        }
        if !self.dialog_open()
            && let Some(b) = &mut self.board
            && b.order_dirty
            && self.prefs.autosave
        {
            if !old.autosave {
                b.changed();
            }
            if let Some(deadline) = b.deadline {
                let delay = deadline.saturating_duration_since(Instant::now());
                if delay.is_zero() {
                    ui.ctx().request_repaint();
                    self.message = match b.save() {
                        Ok(()) => "Auto-saved".into(),
                        Err(e) => format!("Auto-save failed: {e}"),
                    };
                } else {
                    ui.ctx().request_repaint_after(delay);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, RawInput, Rect, Shape};

    #[test]
    fn locking_workspace_keeps_header_brightness_with_and_without_selection() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("photo.jpg"), []).unwrap();
        let mut board = Board::open(dir.path().into(), Default::default()).unwrap();
        board.save().unwrap();
        let mut editor = Editor {
            board: Some(board),
            ..Default::default()
        };
        let ctx = Context::default();
        let render = |editor: &mut Editor, locked: bool| {
            let output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 720.))),
                    ..Default::default()
                },
                |ui| {
                    if locked {
                        lock_workspace(ui);
                        assert!(!ui.is_enabled());
                    }
                    editor.header(ui, &mut view::Actions::default());
                },
            );
            output
                .shapes
                .into_iter()
                .filter_map(|s| {
                    let Shape::Text(t) = s.shape else { return None };
                    let text = t.galley.text();
                    (matches!(
                        text,
                        "Save order" | "Undo" | "Redo" | "Refresh" | "Open folder" | "0 missing"
                    ) || text.starts_with("Preview "))
                    .then(|| (text.to_owned(), t.pos, t.fallback_color))
                })
                .collect::<Vec<_>>()
        };
        let idle = render(&mut editor, false);
        assert_eq!(idle.len(), 7);
        assert_eq!(idle, render(&mut editor, true));
        editor
            .board
            .as_mut()
            .unwrap()
            .selection
            .replace(Lane::Pending, [0]);
        let selected = render(&mut editor, false);
        assert!(selected.iter().any(|(s, _, _)| s == "Preview 1 selected"));
        assert_eq!(selected, render(&mut editor, true));
    }
}
