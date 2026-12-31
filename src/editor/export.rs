use super::Board;
use crate::project::export::{Layout, Options, Plan, available_target};
use egui::{ScrollArea, Ui};
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread::JoinHandle;

fn image_count(n: usize) -> String {
    if n == 1 {
        "1 image".into()
    } else {
        format!("{n} images")
    }
}

struct Job {
    worker: JoinHandle<std::io::Result<()>>,
    done: Arc<AtomicUsize>,
    total: usize,
    cancel: Arc<AtomicBool>,
}

pub(super) struct Dialog {
    pattern: String,
    target: String,
    options: Options,
    preview: Option<Arc<Plan>>,
    missing: usize,
    sources: usize,
    job: Option<Job>,
    message: String,
}

impl Dialog {
    pub fn new(board: &Board) -> Self {
        Self {
            pattern: board.pattern().into(),
            target: board.dir.join("export").display().to_string(),
            options: Options::default(),
            preview: None,
            missing: 0,
            sources: 0,
            job: None,
            message: String::new(),
        }
    }

    fn start(&mut self, plan: Arc<Plan>) {
        let total = plan.entries().len();
        let done = Arc::new(AtomicUsize::new(0));
        let counter = done.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = cancel.clone();
        match std::thread::Builder::new()
            .name("image-export".into())
            .spawn(move || {
                plan.execute_cancellable(
                    |n| counter.store(n, Ordering::Relaxed),
                    || signal.load(Ordering::Relaxed),
                )
            }) {
            Ok(worker) => {
                self.job = Some(Job {
                    worker,
                    done,
                    total,
                    cancel,
                })
            }
            Err(e) => {
                self.preview = None;
                self.message = e.to_string();
            }
        }
    }

    pub fn show(&mut self, ui: &Ui, b: &mut Board, status: &mut String) -> bool {
        if self
            .job
            .as_ref()
            .is_some_and(|job| job.worker.is_finished())
        {
            let job = self.job.take().unwrap();
            self.preview = None;
            match job
                .worker
                .join()
                .unwrap_or_else(|_| Err(std::io::Error::other("Export worker stopped")))
            {
                Ok(()) => {
                    *status = format!("Exported {} to {}", image_count(job.total), self.target);
                    b.remember_pattern(&self.pattern);
                    if b.pattern_changed() {
                        status.push_str(&super::help::shortcut(" · Ctrl+S saves the new pattern."));
                    }
                    return true;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::Interrupted
                        && job.cancel.load(Ordering::Relaxed) =>
                {
                    self.message = "Export cancelled. No copies published.".into();
                }
                Err(e) => self.message = format!("Export failed: {e}"),
            }
        }
        let modal = egui::Modal::new("export".into()).show(ui.ctx(), |ui| self.contents(ui, b));
        self.job.is_none() && (modal.inner || modal.should_close())
    }

    fn contents(&mut self, ui: &mut Ui, b: &Board) -> bool {
        let mut close = false;
        ui.set_width(680.);
        ui.heading("Export ordered images");
        ui.label(
            "Uses the current order, including unsaved edits. Pending and Excluded are skipped.",
        );
        ui.label("Files are copied as-is, even if a preview cannot be decoded.");
        // 与导出线程共享只读清单，复制时保持预览列表和窗口高度不变。
        ui.add_enabled_ui(self.job.is_none(), |ui| self.settings(ui));
        ui.horizontal(|ui| {
            if let Some(job) = &self.job {
                let n = job.done.load(Ordering::Relaxed);
                ui.add(
                    egui::ProgressBar::new(n as f32 / job.total as f32)
                        .desired_width(ui.available_width() - 130.)
                        .text(format!("{n} / {}", job.total)),
                );
                if job.cancel.load(Ordering::Relaxed) {
                    ui.label("Cancelling…");
                } else if ui.button("Cancel export").clicked() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(80));
                return;
            }
            if ui.button("Preview").clicked() {
                self.message.clear();
                self.preview = match Plan::with_options(
                    &b.project,
                    &b.dir,
                    Path::new(&self.target),
                    &self.pattern,
                    self.options,
                ) {
                    Ok(plan) => {
                        self.sources = plan
                            .entries()
                            .iter()
                            .map(|entry| entry.source.as_str())
                            .collect::<std::collections::HashSet<_>>()
                            .len();
                        self.missing = plan
                            .entries()
                            .iter()
                            .filter(|e| b.missing.contains(&e.source))
                            .count();
                        Some(Arc::new(plan))
                    }
                    Err(e) => {
                        self.message = e.to_string();
                        None
                    }
                };
            }
            if ui
                .add_enabled(self.preview.is_some(), egui::Button::new("Export copies"))
                .clicked()
                && let Some(plan) = self.preview.clone()
            {
                self.start(plan);
                ui.ctx().request_repaint();
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
        // 即使修改选项后预览已失效，也保留同样的标题和列表空间。
        ui.separator();
        let height = (ui.ctx().input(|i| i.content_rect().height()) - 354.).clamp(80., 380.);
        if let Some(plan) = &self.preview {
            let summary = format!(
                "{} + export manifest{}",
                if self.sources < plan.entries().len() {
                    format!(
                        "Sources · {}    Copies · {}",
                        self.sources,
                        plan.entries().len()
                    )
                } else {
                    image_count(plan.entries().len())
                },
                if self.options.write_record {
                    " + order record"
                } else {
                    ""
                }
            );
            if self.missing > 0 {
                let warning = format!("{} missing in Ordered   ·   {summary}", self.missing);
                ui.add(egui::Label::new(egui::RichText::new(warning).strong().color(egui::Color32::DARK_RED)).truncate())
                    .on_hover_text("The last scan found missing sources. Restore them or use the missing button in the main window. Export checks again before copying.");
            } else {
                ui.strong(format!("{summary}   ·   Current file → Relative path"));
            }
            ScrollArea::both()
                .auto_shrink(false)
                .min_scrolled_height(height)
                .max_height(height)
                .show_rows(ui, 20., plan.entries().len(), |ui, range| {
                    for entry in &plan.entries()[range] {
                        ui.horizontal(|ui| {
                            ui.monospace(format!("{}  →  {}", entry.source, entry.output));
                            if b.missing.contains(&entry.source) {
                                ui.colored_label(egui::Color32::DARK_RED, "Missing");
                            }
                        });
                    }
                });
        } else {
            ui.strong("Export preview");
            ScrollArea::vertical()
                .id_salt("export-notice")
                .auto_shrink(false)
                .min_scrolled_height(height)
                .max_height(height)
                .show(ui, |ui| {
                    if self.message.is_empty() {
                        ui.label("Click Preview to check the destination and file names.");
                    } else {
                        ui.colored_label(egui::Color32::DARK_RED, &self.message);
                    }
                });
        }
        close
    }

    fn settings(&mut self, ui: &mut Ui) {
        ui.add_space(8.);
        let previous = self.options;
        ui.horizontal(|ui| {
            ui.label("Layout");
            ui.selectable_value(&mut self.options.layout, Layout::Flat, "Flat");
            ui.selectable_value(&mut self.options.layout, Layout::Folders, "Folders")
                .on_hover_text("Create a numbered folder for each group. Restart numbering inside each folder.");
            ui.separator();
            ui.checkbox(&mut self.options.keep_name, "Keep original name")
                .on_hover_text("Use the original name from a previous export manifest when available, e.g. aa000_IMG_1.JPG.");
            ui.checkbox(&mut self.options.write_record, "Include order record")
                .on_hover_text("Save the groups and order in the destination so it can be opened as a project.");
        });
        if !self.options.keep_name {
            self.options.search_above_root = false;
        }
        ui.add_enabled(
            self.options.keep_name,
            egui::Checkbox::new(&mut self.options.search_above_root, "Search for export manifests above the working folder"),
        )
        .on_hover_text("Allow looking up original names outside this project, up to 32 levels from each image folder.")
        .on_disabled_hover_text("Enable Keep original name to use this option.");
        let pattern_changed = ui
            .horizontal(|ui| {
                ui.label("Pattern");
                let r = ui.text_edit_singleline(&mut self.pattern);
                ui.label("a2b3 starts at aa000");
                r.changed()
            })
            .inner;
        ui.small("To remember a pattern, export successfully and then save the source project.");
        ui.label("New destination folder · Parent must exist. Even an empty folder is reserved.");
        let (target_changed, suggest) = ui
            .horizontal(|ui| {
                let changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.target)
                            .desired_width(ui.available_width() - 130.),
                    )
                    .changed();
                (changed, ui.button("Find free name").clicked())
            })
            .inner;
        if pattern_changed || target_changed || previous != self.options || suggest {
            self.preview = None;
            self.message.clear();
        }
        if suggest {
            match available_target(Path::new(&self.target)) {
                Ok(path) => self.target = path.display().to_string(),
                Err(e) => self.message = e.to_string(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Panel::{Ordered, Pending};
    use std::time::{Duration, Instant};

    #[test]
    fn pattern_is_remembered_after_export_and_persisted_by_project_save() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("1.png"), b"image").unwrap();
        let open = || Board::open(dir.path().into(), Default::default()).unwrap();
        let mut board = open();
        board
            .project
            .move_item(Pending, 0, Ordered(&[]), 0)
            .unwrap();
        board.save().unwrap();
        let mut dialog = Dialog::new(&board);
        dialog.pattern = "a1b2".into();
        let plan = Plan::new(
            &board.project,
            &board.dir,
            Path::new(&dialog.target),
            &dialog.pattern,
        )
        .unwrap();
        assert_eq!(plan.entries()[0].output, "a00.png");
        assert_eq!(Dialog::new(&board).pattern, "a2b3");
        dialog.preview = Some(Arc::new(plan));
        let ctx = egui::Context::default();
        let geometry = |dialog: &mut Dialog| {
            let mut size = egui::Vec2::ZERO;
            let output = ctx.run_ui(Default::default(), |ui| {
                assert!(!dialog.contents(ui, &board));
                size = ui.min_size();
            });
            let shows_output = output.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("a00.png")),
            );
            assert_eq!(shows_output, dialog.preview.is_some());
            size
        };
        let before = geometry(&mut dialog);
        dialog.missing = 1;
        assert_eq!(geometry(&mut dialog), before);
        dialog.missing = 0;
        let plan = dialog.preview.take().unwrap();
        assert_eq!(geometry(&mut dialog), before);
        dialog.message = "This destination already exists. ".repeat(120);
        assert_eq!(geometry(&mut dialog), before);
        dialog.message.clear();
        dialog.preview = Some(plan.clone());
        dialog.start(plan);
        assert_eq!(geometry(&mut dialog), before);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !dialog.job.as_ref().unwrap().worker.is_finished() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut status = String::new();
        let _ = egui::Context::default().run_ui(Default::default(), |ui| {
            assert!(dialog.show(ui, &mut board, &mut status));
        });
        assert!(status.starts_with("Exported 1 image to "));
        assert!(board.pattern_changed() && !board.order_dirty && board.deadline.is_none());
        assert_eq!(Dialog::new(&board).pattern, "a1b2");
        assert_eq!(Dialog::new(&open()).pattern, "a2b3");
        board.save().unwrap();
        assert_eq!(Dialog::new(&open()).pattern, "a1b2");
    }
}
