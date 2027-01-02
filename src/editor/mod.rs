//! 工程窗口只维护选择和导航。图片顺序及分组始终从 Project 读取。
mod address;
mod board;
mod cache;
mod cards;
mod confirmation;
mod decode;
mod export;
mod fonts;
mod groups;
mod help;
#[cfg(test)]
mod interaction_tests;
mod maintenance;
mod preferences;
mod projects;
mod saving;
mod scan_job;
mod scroll;
mod search;
mod selection;
mod sessions;
mod status;
mod subfolders;
#[cfg(target_os = "linux")]
mod system_thumbnails;
mod toolbar;
mod view;
mod viewer;

use board::{Board, Lane, ReferenceEdit, Source, Target, Tile};
use confirmation::Next;
use egui::{Key, Modifiers, Ui};
use preferences::Preferences;
use std::time::Instant;

#[derive(Default)]
pub struct Editor {
    directory: String,
    address: address::Address,
    board: Option<Board>,
    background: Vec<Board>,
    projects: Option<projects::Dialog>,
    stay_after_transfer: bool,
    message: String,
    confirm: Option<confirmation::Dialog>,
    export: Option<export::Dialog>,
    scan: Option<subfolders::Dialog>,
    maintenance: Option<maintenance::Dialog>,
    drag: Option<view::Drag>,
    rename: Option<groups::Rename>,
    help: Option<help::Page>,
    entered_by_click: bool,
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
            || self.projects.is_some()
            || self.export.is_some()
            || self.scan.is_some()
            || self.maintenance.is_some()
            || self.rename.is_some()
            || self.help.is_some()
    }

    fn restore_directory(&mut self) {
        if let Some(b) = &self.board {
            self.directory = b.dir.display().to_string();
        }
        self.address.reset();
    }

    fn show(&mut self, ui: &mut Ui) {
        // 地址编辑包括只聚焦但没有改动的情况。Project 的三个面板共享 Arc，
        // 不复制图片列表；浏览、选择和导入偏好变化都不丢弃草稿。
        let before = self
            .board
            .as_ref()
            .filter(|b| self.address.editing || b.dir.as_os_str() != self.directory.as_str())
            .map(|b| b.project.clone());
        ui.painter()
            .rect_filled(ui.max_rect(), 0., egui::Color32::from_rgb(248, 249, 252));
        // 状态栏和大图信息区已有内边距，底部不重复留白。
        let margin = egui::Margin {
            bottom: 0,
            ..egui::Margin::same(16)
        };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            if ui.ctx().input(|i| i.viewport().close_requested())
                && (self.dialog_open() || self.boards().any(Board::has_changes))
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
            self.status_bar(ui);
            self.project_bar(ui);
            if ui.is_enabled() && (self.search.is_some() || self.dialog_open()) {
                lock_workspace(ui);
            }
            ui.separator();
            if let Some(b) = &mut self.board {
                view::workspace(
                    ui,
                    b,
                    &mut actions,
                    self.drag,
                    &mut self.prefs,
                    &mut self.cache,
                );
                // 组卡片第一次单击就会换层，双击的第二次释放不能再打开同一位置的子项。
                if ui.input(|i| i.pointer.primary_released())
                    && std::mem::take(&mut self.entered_by_click)
                    && ui.input(|i| {
                        i.pointer
                            .button_double_clicked(egui::PointerButton::Primary)
                            || i.pointer
                                .button_triple_clicked(egui::PointerButton::Primary)
                    })
                {
                    actions.clicked = None;
                }
                if let Some((source, edit)) = actions.reference {
                    if edit == ReferenceEdit::Duplicate
                        && b.project.archived().is_empty()
                        && !b.project.has_repeated_references()
                    {
                        self.projects = Some(projects::Dialog::duplicate(b, source));
                    } else {
                        self.message = match b.edit_references(source, edit) {
                            Ok(()) if edit == ReferenceEdit::Duplicate => {
                                "References duplicated. Undo to restore.".into()
                            }
                            Ok(()) => "References removed. Undo to restore.".into(),
                            Err(e) => e.to_string(),
                        };
                    }
                    ui.ctx().request_repaint();
                } else if let Some(indices) = actions.archive {
                    self.projects = Some(projects::Dialog::archive(b, indices));
                    ui.ctx().request_repaint();
                } else if let Some(source) = actions.remove_members {
                    self.projects = Some(projects::Dialog::remove_members(b, source));
                    ui.ctx().request_repaint();
                } else if let Some(command) = actions.group {
                    self.rename = command.apply(b, &mut self.message);
                    ui.ctx().request_repaint();
                } else if let Some(order) = actions.sort {
                    self.message = match b.sort_pending(order) {
                        Ok(()) => "Pending sorted".into(),
                        Err(e) => e.to_string(),
                    };
                } else if let Some(index) = actions.split_pending {
                    self.message = match b.ungroup_pending(index) {
                        Ok(()) => "Pending group split. Undo restores the group.".into(),
                        Err(e) => e.to_string(),
                    };
                } else if let Some(index) = actions.group_at {
                    self.message = match b.group_at(index) {
                        Ok(()) => "Group created".into(),
                        Err(e) => e.to_string(),
                    };
                } else if actions.preview_selection {
                    self.viewer = viewer::Viewer::selected(b);
                } else if let Some(src) = actions.clicked {
                    match b.tile(src) {
                        Tile::File(_) => self.viewer = Some(viewer::Viewer::opened(b, src, ui)),
                        Tile::Folder(_) if src.0 == Lane::Pending => {
                            b.selection.replace(Lane::Pending, [src.1]);
                            self.message =
                                "Drag to Ordered to edit, or Split to ungroup here.".into();
                        }
                        Tile::Folder(_) => {
                            groups::Command::Enter(src.1).apply(b, &mut self.message);
                            self.entered_by_click = true;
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
                        if let Target::Gap(Lane::Excluded, at) = to
                            && let Some(review) = projects::Dialog::exclusion(b, drag.source, at)
                        {
                            self.projects = Some(review);
                        } else {
                            match b.place(drag.source, to) {
                                Ok(()) => self.message.clear(),
                                Err(e) => self.message = format!("Cannot move: {e}"),
                            }
                        }
                        ui.ctx().request_repaint();
                    }
                }
                if !ui.input(|i| i.pointer.primary_down()) {
                    self.drag = None;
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
        if let Some(page) = &mut self.help
            && (help::show(ui, page) || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)))
        {
            self.help = None;
            ui.ctx().request_repaint();
        }
        if let (Some(rename), Some(b)) = (&mut self.rename, &mut self.board)
            && rename.show(ui, b, &mut self.message)
        {
            self.rename = None;
            ui.ctx().request_repaint();
        }
        self.maintenance(ui);
        self.confirmation(ui);
        self.project_dialog(ui);
        self.autosave(ui.ctx(), Instant::now());
        if let (Some(before), Some(b)) = (before, &self.board)
            && before != b.project
        {
            self.restore_directory();
            ui.ctx().request_repaint();
        }
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let old = self.prefs.clone();
        self.show(ui);
        self.prefs_dirty |= old != self.prefs;
        if self.prefs_dirty && !ui.input(|i| i.pointer.primary_down()) {
            self.prefs_dirty = false;
            if let Err(e) = self.prefs.save() {
                self.message = format!("Preferences: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, RawInput, Rect, Shape, vec2};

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
                    editor.status_bar(ui);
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
                        "Save order" | "Undo" | "Redo" | "Refresh" | "Open" | "Missing 0"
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
        assert!(selected.iter().any(|(s, _, _)| s == "Preview selection"));
        assert_eq!(selected, render(&mut editor, true));
    }
}
