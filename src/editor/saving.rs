//! 前后台共用会话自己的保存基线和倒计时。一次失败不阻断其他工程。
use super::{Board, Editor};
use egui::{Color32, ScrollArea, Ui};
use std::time::Instant;

#[derive(Default)]
pub(super) struct SaveReport {
    pub saved: Vec<String>,
    pub failed: Vec<String>,
}

impl SaveReport {
    fn save(&mut self, board: &mut Board) {
        match board.save() {
            Ok(()) => self.saved.push(board.name().to_owned()),
            Err(e) => self.failed.push(format!("{} · {e}", board.name())),
        }
    }

    pub fn show(&self, ui: &mut Ui) {
        ui.heading("Save results");
        let height = (ui.ctx().input(|i| i.content_rect().height()) - 200.).clamp(120., 340.);
        ScrollArea::vertical().max_height(height).show(ui, |ui| {
            if !self.failed.is_empty() {
                ui.strong("Failed · auto-save paused");
                for error in &self.failed {
                    ui.colored_label(Color32::DARK_RED, error);
                }
                ui.label("Your edits are still open. Check the files, then retry with Save order or Save all. To keep a separate copy, use Duplicate project.");
            }
            if !self.saved.is_empty() {
                ui.strong("Saved");
                for name in &self.saved {
                    ui.label(name);
                }
            }
        });
    }

    pub fn summary(&self) -> String {
        let mut lines = Vec::new();
        if !self.failed.is_empty() {
            lines.push(format!("Save failed: {}", self.failed.join("\n")));
        }
        if !self.saved.is_empty() {
            lines.push(format!("Saved: {}", self.saved.join(", ")));
        }
        lines.join("\n")
    }
}

impl Editor {
    pub(super) fn boards_mut(&mut self) -> impl Iterator<Item = &mut Board> {
        self.board
            .iter_mut()
            .chain(self.background.iter_mut().rev())
    }

    // 包含只改设置的工程。未编辑的空目录仍由用户通过 Save order 主动创建记录。
    pub(super) fn save_all(&mut self) -> SaveReport {
        let mut report = SaveReport::default();
        for board in self.boards_mut().filter(|b| b.has_changes()) {
            report.save(board);
        }
        report
    }

    pub(super) fn save_errors(&self) -> SaveReport {
        SaveReport {
            saved: Vec::new(),
            failed: self
                .boards()
                .filter_map(|b| {
                    b.save_error
                        .as_ref()
                        .map(|error| format!("{} · {error}", b.name()))
                })
                .collect(),
        }
    }

    pub(super) fn reset_autosave(&mut self, now: Instant) {
        let enabled = self.prefs.autosave;
        for board in self.boards_mut() {
            if enabled {
                board.schedule_save(now);
            } else {
                board.deadline = None;
            }
        }
    }

    pub(super) fn autosave(&mut self, ctx: &egui::Context, now: Instant) {
        // 保存确认、打开与恢复期间不能写入用户可能决定放弃的排列。
        if !self.prefs.autosave || self.dialog_open() {
            return;
        }
        let mut report = SaveReport::default();
        for board in self.boards_mut() {
            if let Some(deadline) = board.deadline {
                if deadline <= now {
                    report.save(board);
                } else {
                    ctx.request_repaint_after(deadline - now);
                }
            }
        }
        if !report.failed.is_empty() || !report.saved.is_empty() {
            ctx.request_repaint();
            self.message = if report.failed.is_empty() {
                format!("Auto-saved: {}", report.saved.join(", "))
            } else {
                format!("Auto-save paused: {}", report.failed.join("\n"))
            };
        }
    }
}
