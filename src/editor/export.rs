use super::Board;
use crate::project::export::Plan;
use egui::{ScrollArea, Ui};
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::thread::JoinHandle;

struct Job {
    worker: JoinHandle<std::io::Result<()>>,
    done: Arc<AtomicUsize>,
    total: usize,
}

pub(super) struct Dialog {
    pattern: String,
    target: String,
    preview: Option<Plan>,
    job: Option<Job>,
    message: String,
}

impl Dialog {
    pub fn new(board: &Board) -> Self {
        Self {
            pattern: board
                .project
                .export_pattern
                .clone()
                .unwrap_or_else(|| "a2b3".into()),
            target: board.dir.join("export").display().to_string(),
            preview: None,
            job: None,
            message: String::new(),
        }
    }

    fn start(&mut self, plan: Plan) {
        let total = plan.entries().len();
        let done = Arc::new(AtomicUsize::new(0));
        let counter = done.clone();
        match std::thread::Builder::new()
            .name("image-export".into())
            .spawn(move || plan.execute(|n| counter.store(n, Ordering::Relaxed)))
        {
            Ok(worker) => {
                self.job = Some(Job {
                    worker,
                    done,
                    total,
                })
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    pub fn show(&mut self, ui: &Ui, b: &mut Board, status: &mut String) -> bool {
        if self
            .job
            .as_ref()
            .is_some_and(|job| job.worker.is_finished())
        {
            let job = self.job.take().unwrap();
            match job
                .worker
                .join()
                .unwrap_or_else(|_| Err(std::io::Error::other("Export worker stopped")))
            {
                Ok(()) => {
                    *status = format!("Exported {} images to {}", job.total, self.target);
                    if b.project.export_pattern.as_ref() != Some(&self.pattern) {
                        b.project.export_pattern = Some(self.pattern.clone());
                        b.changed();
                    }
                    return true;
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
        if let Some(job) = &self.job {
            let n = job.done.load(Ordering::Relaxed);
            ui.add(
                egui::ProgressBar::new(n as f32 / job.total as f32)
                    .text(format!("{n} / {}", job.total)),
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(80));
            return false;
        }
        ui.add_space(8.);
        let pattern_changed = ui
            .horizontal(|ui| {
                ui.label("Pattern");
                let r = ui.text_edit_singleline(&mut self.pattern);
                ui.label("a2b3 starts at aa000");
                r.changed()
            })
            .inner;
        ui.label("New destination folder (parent must exist)");
        let target_changed = ui
            .add(egui::TextEdit::singleline(&mut self.target).desired_width(f32::INFINITY))
            .changed();
        if pattern_changed || target_changed {
            self.preview = None;
            self.message.clear();
        }
        ui.horizontal(|ui| {
            if ui.button("Preview").clicked() {
                self.message.clear();
                self.preview =
                    match Plan::new(&b.project, &b.dir, Path::new(&self.target), &self.pattern) {
                        Ok(plan) => Some(plan),
                        Err(e) => {
                            self.message = e.to_string();
                            None
                        }
                    };
            }
            if ui
                .add_enabled(self.preview.is_some(), egui::Button::new("Export copies"))
                .clicked()
                && let Some(plan) = self.preview.take()
            {
                self.start(plan);
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
        if !self.message.is_empty() {
            ui.colored_label(egui::Color32::DARK_RED, &self.message);
        }
        if let Some(plan) = &self.preview {
            ui.separator();
            ui.strong(format!(
                "{} images   ·   Original → Exported",
                plan.entries().len()
            ));
            ScrollArea::both().max_height(380.).show_rows(
                ui,
                20.,
                plan.entries().len(),
                |ui, range| {
                    for entry in &plan.entries()[range] {
                        ui.horizontal(|ui| {
                            ui.monospace(format!("{}  →  {}", entry.source, entry.output));
                            if b.missing.contains(&entry.source) {
                                ui.colored_label(egui::Color32::DARK_RED, "Missing");
                            }
                        });
                    }
                },
            );
        }
        close
    }
}
