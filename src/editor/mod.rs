//! 工程窗口只维护选择和导航。图片顺序及分组始终从 Project 读取。
mod board;
mod cache;
mod export;
mod preferences;
mod view;
mod viewer;
use crate::dir::{InputState, RectHintInput};

use board::{Board, Lane, Source, Target, Tile};
use egui::{Key, Modifiers, Ui, vec2};
use preferences::{Preferences, sort_controls};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Default)]
pub struct Editor {
    directory: String,
    board: Option<Board>,
    message: String,
    confirm: Option<Confirm>,
    export: Option<export::Dialog>,
    drag: Option<Source>,
    group_name: String,
    cache: cache::Cache,
    prefs: Preferences,
    prefs_dirty: bool,
    override_import: bool,
    viewer: Option<viewer::Viewer>,
}

enum Confirm {
    Open(PathBuf),
    Close,
}

impl Editor {
    pub fn new() -> Self {
        Self {
            prefs: Preferences::load(),
            ..Default::default()
        }
    }

    fn open(&mut self, dir: PathBuf) {
        match Board::open(dir, self.prefs.initial, self.override_import) {
            Ok(b) => {
                self.message = format!("{} new", b.new_files.len());
                self.override_import = false;

                self.board = Some(b);
                self.drag = None;
                self.group_name.clear();
                self.cache.clear();
            }
            Err(e) => self.message = format!("Open failed: {e}"),
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        let shortcut = self.confirm.is_none() && self.export.is_none() && self.drag.is_none();
        let mut open = false;
        ui.horizontal(|ui| {
            ui.heading("Image Sorter");
            let width = (ui.available_width() - 420.).clamp(170., 620.);
            let rect = ui.allocate_space(vec2(width, 30.)).1;
            RectHintInput::new_with_specifal_font_size(
                &mut self.directory,
                &mut InputState::Active,
                "project-dir",
                17.,
                rect,
            )
            .show_with_action(ui, None);
            open = ui.button("Open folder").clicked();
            if let Some(b) = &mut self.board {
                if ui.button("Refresh").on_hover_text("F5").clicked()
                    || shortcut && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5))
                {
                    match b.refresh() {
                        Ok(()) => {
                            self.message = format!("{} new", b.new_files.len());
                            self.cache.clear();
                            if !b.new_files.is_empty() {
                                let index = if b.project.import_settings.prepend {
                                    0
                                } else {
                                    b.project.pending().len() - b.new_files.len()
                                };
                                b.focus = Some(Source(Lane::Pending, index));
                                b.reveal = true;
                            }
                        }
                        Err(e) => self.message = format!("Refresh failed: {e}"),
                    }
                }
                if ui.button("Save order").on_hover_text("Ctrl+S").clicked()
                    || shortcut && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S))
                {
                    self.message = match b.save() {
                        Ok(()) => "Saved".into(),
                        Err(e) => format!("Save failed: {e}"),
                    };
                }
                if ui.button("Export").on_hover_text("Ctrl+E").clicked()
                    || shortcut && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::E))
                {
                    self.export = Some(export::Dialog::new(b));
                    self.drag = None;
                }
            }
            self.prefs.menu(ui);
        });
        if open {
            let dir = PathBuf::from(&self.directory);
            if self.board.as_ref().is_some_and(|b| b.dirty) {
                self.confirm = Some(Confirm::Open(dir));
            } else {
                self.open(dir);
            }
        }
        ui.horizontal_wrapped(|ui| self.controls(ui, shortcut));
        ui.horizontal(|ui| {
            if let Some(b) = &self.board {
                ui.label(egui::RichText::new(format!("{} missing", b.missing.len())).strong());
                ui.add(egui::Label::new(b.dir.display().to_string()).truncate())
                    .on_hover_text(b.dir.display().to_string());
            }
            ui.strong(&self.message);
        });
    }

    fn controls(&mut self, ui: &mut Ui, shortcut: bool) {
        ui.strong("Import");
        let current = self
            .board
            .as_ref()
            .filter(|b| b.dir == std::path::Path::new(&self.directory));
        let editing_open = current.is_some();
        let mut order = current.map_or(self.prefs.initial, |b| b.project.import_settings);
        let before = order;
        sort_controls(ui, &mut order);
        ui.checkbox(&mut order.prepend, "New first");
        if !editing_open {
            self.prefs.initial = order;
            if order != before {
                self.override_import = true;
            }
            ui.checkbox(&mut self.override_import, "Override saved import")
                .on_hover_text("Apply to new files on the next open.");
        }
        if let Some(b) = &mut self.board {
            if editing_open && before != order {
                b.project.import_settings = order;
                b.changed();
                self.message = "Applies to new files only".into();
            }
            ui.separator();
            if let Some(order) = preferences::pending_menu(ui) {
                let result = b.edit(|b| {
                    b.project.sort_pending(&b.dir, order);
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
                if ui
                    .add_enabled(b.can_step(redo), egui::Button::new(label))
                    .clicked()
                    || key && b.can_step(redo)
                {
                    b.step(redo);
                    self.group_name = b.group_name().into();
                    self.message = label.into();
                }
            }
            if b.dirty {
                ui.strong("Unsaved");
            }
        }
    }

    fn confirmation(&mut self, ui: &Ui) {
        if self.confirm.is_none() {
            return;
        }
        let result = egui::Modal::new("discard".into()).show(ui.ctx(), |ui| {
            ui.heading("Discard unsaved order?");
            ui.label("Cancel to save the current project first.");
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.confirm = None;
                }
                if ui.button("Discard").clicked() {
                    match self.confirm.take() {
                        Some(Confirm::Open(dir)) => self.open(dir),
                        Some(Confirm::Close) => {
                            self.board = None;
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        None => (),
                    }
                }
            });
        });
        if result.should_close() {
            self.confirm = None;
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
                && (self.export.is_some() || self.board.as_ref().is_some_and(|b| b.dirty))
            {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if self.export.is_none() {
                    self.confirm = Some(Confirm::Close);
                }
            }
            if self.export.is_some() || self.confirm.is_some() {
                self.drag = None;
                ui.disable();
            }
            self.cache.receive(ui.ctx());
            if let (Some(b), Some(viewer)) = (&mut self.board, &mut self.viewer) {
                if viewer.show(ui, b, &mut self.cache) {
                    b.focus = Some(viewer.focus());
                    b.reveal = true;
                    self.viewer = None;
                }
                return;
            }
            self.header(ui);
            ui.separator();
            if let Some(b) = &mut self.board {
                let mut actions = view::Actions::default();
                view::workspace(
                    ui,
                    b,
                    &mut self.group_name,
                    &mut actions,
                    self.drag,
                    &mut self.prefs,
                    &mut self.cache,
                );
                if let Some(src) = actions.clicked {
                    match b.tile(src) {
                        Tile::File(_) => self.viewer = Some(viewer::Viewer::new(b, src)),
                        Tile::Folder(g) => {
                            self.group_name = g.name.clone();
                            b.focus = None;
                            b.path.push(src.1);
                        }
                    }
                }
                if let Some(src) = actions.started {
                    self.drag = Some(src);
                }
                if ui.input(|i| i.pointer.any_released()) {
                    if let (Some(from), Some(to)) = (self.drag.take(), actions.target) {
                        match b.place(from, to) {
                            Ok(()) => {
                                self.message.clear();
                                if matches!(to, Target::Parent) {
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
                    self.drag = None;
                    self.group_name = b.group_name().to_owned();
                }
            } else {
                ui.add_space(60.);
                ui.vertical_centered(|ui| {
                    ui.heading("Open an image folder to start sorting");
                    ui.label("Enter a folder path above. New files appear in Pending.");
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
        self.confirmation(ui);
        self.prefs_dirty |= old != self.prefs;
        if self.prefs_dirty && !ui.input(|i| i.pointer.primary_down()) {
            self.prefs_dirty = false;
            if let Err(e) = self.prefs.save() {
                self.message = format!("Preferences: {e}");
            }
        }
        if let Some(b) = &mut self.board
            && b.dirty
            && self.prefs.autosave
            && self.confirm.is_none()
            && self.export.is_none()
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
