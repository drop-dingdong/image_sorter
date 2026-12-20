//! 子目录扫描只读工程快照。预览期间不改动当前窗口、历史或磁盘。
use super::Board;
use crate::project::{ImportSettings, Item, MAX_GROUP_DEPTH, ScanOptions, ScanPlan};
use egui::{ScrollArea, Ui};
use std::thread::JoinHandle;

pub(super) struct Dialog {
    options: ScanOptions,
    job: Option<JoinHandle<Result<ScanPlan, String>>>,
    plan: Option<ScanPlan>,
    error: String,
    refresh: bool,
}

impl Dialog {
    pub fn new(board: &Board, order: ImportSettings, refresh: bool) -> Self {
        let mut options = board.project.scan_options();
        if !refresh && options.depth == 0 {
            options.depth = 1;
        }
        let mut dialog = Self {
            options,
            job: None,
            plan: None,
            error: String::new(),
            refresh,
        };
        dialog.start(board, order);
        dialog
    }

    fn start(&mut self, board: &Board, order: ImportSettings) {
        let project = board.project.clone();
        let root = board.dir.clone();
        let options = self.options;
        self.error.clear();
        self.plan = None;
        match std::thread::Builder::new()
            .name("folder-scan".into())
            .spawn(move || {
                project
                    .plan_scan(&root, order, options)
                    .map_err(|e| e.to_string())
            }) {
            Ok(job) => self.job = Some(job),
            Err(e) => self.error = e.to_string(),
        }
    }

    pub fn show(&mut self, ui: &Ui, board: &Board, order: ImportSettings) -> bool {
        if self.job.as_ref().is_some_and(|job| job.is_finished()) {
            match self
                .job
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Scan stopped".into()))
            {
                Ok(plan) => {
                    let automatic = self.refresh && plan.notices.is_empty();
                    self.plan = Some(plan);
                    if automatic {
                        return true;
                    }
                }
                Err(e) => self.error = e,
            }
            self.refresh = false;
        }
        let dialog = egui::Modal::new("scan-subfolders".into())
            .show(ui.ctx(), |ui| self.contents(ui, board, order));
        if dialog.should_close() {
            self.plan = None;
            return true;
        }
        dialog.inner
    }

    fn contents(&mut self, ui: &mut Ui, board: &Board, order: ImportSettings) -> bool {
        ui.set_width(600.);
        ui.heading(if self.refresh {
            "Refreshing folders…"
        } else {
            "Import subfolders"
        });
        ui.add(egui::Label::new(board.dir.display().to_string()).truncate());
        if !self.refresh {
            let old = self.options;
            ui.add_enabled_ui(self.job.is_none(), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Scan depth");
                    ui.add(egui::Slider::new(&mut self.options.depth, 0..=MAX_GROUP_DEPTH as u8))
                        .on_hover_text("Depth counts folders on disk. A child order can only arrange images found within this depth.");
                    ui.label("0 = current folder only");
                });
                ui.add_enabled_ui(self.options.depth > 0, |ui| {
                    ui.checkbox(&mut self.options.prefer_records, "Use child orders on first import")
                        .on_hover_text("Keep Ordered then Pending in each folder group. Excluded stays excluded. Child records are never written.");
                    ui.checkbox(&mut self.options.skip_exports, "Skip copies listed in export manifests")
                        .on_hover_text("Other images added to an export folder are still imported.");
                });
            });
            if old != self.options {
                self.plan = None;
                self.error.clear();
            }
            ui.label("Depth counts folders on disk, even with child orders. Existing items stay in place.");
            ui.small("Save to reuse these settings on Open and Refresh. Recursive projects require record version 3.");
        }
        ui.separator();
        let height = (ui.ctx().input(|i| i.content_rect().height()) - 310.).clamp(100., 300.);
        ui.allocate_ui(
            egui::vec2(
                ui.available_width(),
                if self.refresh { 28. } else { height },
            ),
            |ui| {
                ui.set_min_height(if self.refresh { 28. } else { height });
                if self.job.is_some() {
                    ui.spinner();
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(70));
                } else if !self.error.is_empty() {
                    ui.colored_label(egui::Color32::DARK_RED, &self.error);
                } else if let Some(plan) = &self.plan {
                    Self::preview(ui, plan, height);
                } else {
                    ui.label("Click Preview to scan with these settings.");
                }
            },
        );
        ui.separator();
        ui.horizontal(|ui| {
            if !self.refresh
                && ui
                    .add_enabled(self.job.is_none(), egui::Button::new("Preview"))
                    .clicked()
            {
                self.start(board, order);
                ui.ctx().request_repaint();
            }
            if ui
                .add_enabled(self.plan.is_some(), egui::Button::new("Apply"))
                .clicked()
            {
                return true;
            }
            if ui.button("Cancel").clicked() {
                self.plan = None;
                return true;
            }
            false
        })
        .inner
    }

    fn preview(ui: &mut Ui, plan: &ScanPlan, height: f32) {
        ui.strong(format!(
            "New images {}   ·   Folder groups {}   ·   Added to Excluded {}   ·   Missing {}",
            plan.changes.added.len(),
            plan.groups.len(),
            plan.excluded.len(),
            plan.changes.missing.len()
        ));
        ui.label(format!(
            "Child records {}   ·   Export manifests {}   ·   Copies {} {}",
            plan.inherited,
            plan.exports.len(),
            if plan.options.skip_exports {
                "skipped"
            } else {
                "included"
            },
            plan.copies
        ));
        let paths = plan.changes.added.len();
        let exports = plan.notices.len();
        let groups = exports + plan.exports.len();
        let files = groups + plan.groups.len();
        ScrollArea::vertical()
            .max_height(height - 46.)
            .min_scrolled_height(40.)
            .show_rows(ui, 20., files + paths, |ui, range| {
                for i in range {
                    let color = if i < exports {
                        egui::Color32::DARK_RED
                    } else {
                        ui.visuals().text_color()
                    };
                    let text = if i < exports {
                        plan.notices[i].clone()
                    } else if i < groups {
                        format!("Export   {}", plan.exports[i - exports])
                    } else if i < files {
                        let Item::Group(g) = &plan.groups[i - groups] else {
                            continue;
                        };
                        format!("Group   {}   ·   {}", g.name, g.children.len())
                    } else {
                        let kind = if i - files >= paths - plan.excluded.len() {
                            "Excluded"
                        } else {
                            "Pending"
                        };
                        format!("{kind}   {}", plan.changes.added[i - files])
                    };
                    ui.add(egui::Label::new(egui::RichText::new(&text).color(color)).truncate())
                        .on_hover_text(&text);
                }
            });
    }

    pub fn finish(self, board: &mut Board) -> Option<String> {
        let plan = self.plan?;
        let message = format!(
            "{} · {} new · {} missing · Copies skipped {}",
            if self.refresh {
                "Refresh complete"
            } else {
                "Scan applied"
            },
            plan.changes.added.len(),
            plan.changes.missing.len(),
            if plan.options.skip_exports {
                plan.copies
            } else {
                0
            }
        );
        board.apply_scan(plan);
        Some(message)
    }
}
