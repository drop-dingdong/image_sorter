//! 工程窗口只维护选择和导航。图片顺序及分组始终从 Project 读取。
mod board;
mod view;
use crate::dir::{InputState, RectHintInput};
use board::{Board, Lane, Source, Target, Tile};
use egui::{Key, Modifiers, Ui, vec2};
use std::path::PathBuf;

#[derive(Default)]
pub struct Editor {
    directory: String,
    board: Option<Board>,
    message: String,
    confirm: Option<Confirm>,
    drag: Option<Source>,
    group_name: String,
}

enum Confirm {
    Open(PathBuf),
    Close,
}

impl Editor {
    fn open(&mut self, dir: PathBuf, ui: &Ui) {
        match Board::open(dir) {
            Ok(b) => {
                self.message = format!("Opened  ·  {} pending", b.project.pending().len());
                self.board = Some(b);
                self.drag = None;
                ui.ctx().forget_all_images();
            }
            Err(e) => self.message = format!("Open failed: {e}"),
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        let dirty = self.board.as_ref().is_some_and(|b| b.dirty);
        if dirty && ui.ctx().input(|i| i.viewport().close_requested()) {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Confirm::Close);
        }
        ui.horizontal(|ui| {
            ui.heading("Image Sorter");
            ui.add_space(12.);
            let rect = ui.allocate_space(vec2(490., 32.)).1;
            let mut input = InputState::Active;
            RectHintInput::new_with_specifal_font_size(
                &mut self.directory,
                &mut input,
                "project-dir",
                18.,
                rect,
            )
            .show_with_action(ui, None);
            if ui.button("Open folder").clicked() {
                let dir = PathBuf::from(&self.directory);
                if dirty {
                    self.confirm = Some(Confirm::Open(dir));
                } else {
                    self.open(dir, ui);
                }
            }
            if let Some(b) = &mut self.board {
                if ui.button("Refresh  F5").clicked()
                    || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5))
                {
                    match b.project.refresh(&b.dir) {
                        Ok(changes) => {
                            b.dirty |= !changes.added.is_empty();
                            self.message = format!(
                                "{} new  ·  {} missing",
                                changes.added.len(),
                                changes.missing.len()
                            );
                            b.missing = changes.missing.into_iter().collect();
                            ui.ctx().forget_all_images();
                        }
                        Err(e) => self.message = format!("Refresh failed: {e}"),
                    }
                }
                if ui.button("Save order  Ctrl+S").clicked()
                    || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S))
                {
                    match b.project.save(&b.dir) {
                        Ok(()) => {
                            self.message = "Saved .image_sorter.json".into();
                            b.dirty = false;
                        }
                        Err(e) => self.message = format!("Save failed: {e}"),
                    }
                }
                if b.dirty {
                    ui.strong("Unsaved");
                }
            }
        });
        ui.horizontal(|ui| {
            if let Some(b) = &self.board {
                ui.label(format!(
                    "{}    |    {} missing",
                    b.dir.display(),
                    b.missing.len()
                ));
            }
            ui.strong(&self.message);
        });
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
                        Some(Confirm::Open(dir)) => self.open(dir, ui),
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
        ui.painter()
            .rect_filled(ui.max_rect(), 0., egui::Color32::from_rgb(248, 249, 252));
        egui::Frame::new().inner_margin(16).show(ui, |ui| {
            self.header(ui);
            ui.separator();
            if let Some(b) = &mut self.board {
                let mut actions = view::Actions::default();
                view::workspace(ui, b, &mut self.group_name, &mut actions, self.drag);
                if let Some(src) = actions.clicked {
                    match b.tile(src) {
                        Tile::File(name) => b.preview = Some(name.into()),
                        Tile::Folder(g) => {
                            self.group_name = g.name.clone();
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
        self.confirmation(ui);
    }
}
