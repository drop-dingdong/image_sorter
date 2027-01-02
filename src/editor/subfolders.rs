//! 子目录扫描只读工程快照。预览期间不改动当前窗口、历史或磁盘。
use super::Board;
use super::cache::{Cache, Validation};
use super::scan_job::ScanJob;
use crate::project::{ImportSettings, Item, MAX_GROUP_DEPTH, ScanOptions, ScanPlan};
use egui::{ScrollArea, Ui};

pub(super) struct Dialog {
    session: super::sessions::SessionId,
    options: ScanOptions,
    job: Option<ScanJob<(ScanPlan, Validation)>>,
    plan: Option<(ScanPlan, Validation)>,
    paths: Validation,
    error: String,
    missing_label: String,
    refresh: bool,
    // 出现升级提示后刷新也会显示预览窗口，保留原始操作类型。
    from_refresh: bool,
}

impl Dialog {
    pub fn new(board: &Board, order: ImportSettings, refresh: bool, cache: &Cache) -> Self {
        let mut options = board.project.scan_options();
        if !refresh && options.depth == 0 {
            options.depth = 1;
        }
        let mut dialog = Self {
            session: board.session,
            options,
            job: None,
            plan: None,
            paths: cache.validation(),
            error: String::new(),
            missing_label: String::new(),
            refresh,
            from_refresh: refresh,
        };
        dialog.start(board, order);
        dialog
    }

    fn start(&mut self, board: &Board, order: ImportSettings) {
        let project = board.project.clone();
        let root = board.dir.clone();
        let kind = board.kind();
        let options = self.options;
        self.error.clear();
        // 同一组选项重新预览时保留上次结果，任务结束前不得应用。
        let mut checked = self.paths.clone();
        match ScanJob::spawn(move |progress| {
            let plan = project
                .plan_for_kind(kind, &root, order, options, progress, |path, meta| {
                    checked.album_member(path, meta)
                })
                .map_err(|e| e.to_string())?;
            if kind.discovers_images() {
                checked.check(&root, progress).map_err(|e| e.to_string())?;
            }
            Ok((plan, checked))
        }) {
            Ok(job) => self.job = Some(job),
            Err(e) => {
                self.plan = None;
                self.error = e.to_string();
            }
        }
    }

    pub fn show(&mut self, ui: &Ui, board: &Board, order: ImportSettings) -> bool {
        if self.session != board.session || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.plan = None;
            return true;
        }
        let waiting = self.job.as_ref().is_some_and(|job| job.waiting(ui));
        if !self.refresh || !waiting {
            let dialog = egui::Modal::new("scan-subfolders".into())
                .show(ui.ctx(), |ui| self.contents(ui, board, order, waiting));
            if dialog.should_close() {
                self.plan = None;
                return true;
            }
            if dialog.inner {
                return true;
            }
        }
        if let Some(result) = self.job.as_ref().and_then(ScanJob::poll) {
            self.job = None;
            match result {
                Ok((mut plan, checked)) => {
                    if board.has_record() {
                        plan.warn_on_upgrade(&board.project);
                    }
                    let automatic = self.refresh && plan.notices.is_empty();
                    let missing = &plan.changes.missing;
                    let positions = if board.project.has_repeated_references() {
                        missing.iter().map(|path| board.reference_count(path)).sum()
                    } else {
                        missing.len()
                    };
                    // 扫描按路径排序。归档项仍检查磁盘，但单独在归档窗口报告。
                    let archived = board
                        .project
                        .archived()
                        .iter()
                        .filter(|file| missing.binary_search(file).is_ok())
                        .count();
                    self.missing_label = super::status::missing_label(
                        missing.len() - archived,
                        positions - archived,
                    );
                    self.plan = Some((plan, checked));
                    if automatic {
                        return true;
                    }
                }
                Err(e) => {
                    self.plan = None;
                    self.error = e;
                }
            }
            self.refresh = false;
            ui.ctx().request_repaint();
        }
        false
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        board: &Board,
        order: ImportSettings,
        waiting: bool,
    ) -> bool {
        ui.set_width(600.);
        let album = !board.kind().discovers_images();
        ui.heading(if album {
            "Checking album members…"
        } else if self.refresh {
            "Refreshing folders…"
        } else {
            "Import subfolders"
        });
        ui.add(egui::Label::new(board.dir.display().to_string()).truncate());
        if !self.refresh && !album {
            let old = self.options;
            let idle = self.job.is_none();
            ui.horizontal(|ui| {
                ui.label("Scan depth");
                if waiting {
                    ui.visuals_mut().disabled_alpha = 1.;
                }
                ui.add_enabled(idle, egui::Slider::new(&mut self.options.depth, 0..=MAX_GROUP_DEPTH as u8))
                    .on_hover_text("Depth counts folders on disk. A child order can only arrange images found within this depth.");
                ui.label("0 = current folder only");
            });
            ui.scope(|ui| {
                if waiting && self.options.depth > 0 {
                    ui.visuals_mut().disabled_alpha = 1.;
                }
                let enabled = idle && self.options.depth > 0;
                ui.add_enabled(enabled, egui::Checkbox::new(&mut self.options.prefer_records, "Use child orders on first import"))
                    .on_hover_text("Keep Ordered then Pending in each folder group. Excluded stays excluded. Child records are never written.");
                ui.add_enabled(enabled, egui::Checkbox::new(&mut self.options.skip_exports, "Skip copies listed in export manifests"))
                    .on_hover_text("Other images added to an export folder are still imported.");
            });
            if old != self.options {
                self.plan = None;
                self.error.clear();
            }
            ui.label("Depth counts folders on disk, even with child orders. Existing items stay in place.");
            ui.small("Save to reuse these settings on Open and Refresh. Recursive projects require record version 3 or later.");
        }
        ui.separator();
        let height = (ui.ctx().input(|i| i.content_rect().height()) - 310.).clamp(100., 300.);
        let height = if self.refresh { 28. } else { height };
        ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
            ui.set_min_height(height);
            if self.refresh
                && let Some(job) = &self.job
            {
                job.status(ui);
            } else if !self.error.is_empty() {
                ui.colored_label(egui::Color32::DARK_RED, &self.error);
            } else if let Some((plan, _)) = &self.plan {
                self.preview(ui, plan, height);
            } else if self.job.is_none() {
                ui.label("Click Preview to scan with these settings.");
            } else if !waiting {
                ui.label("Scanning subfolders…");
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let idle = self.job.is_none();
            // 短任务期间锁定按钮但不闪灰，原本就不可用的 Apply 仍保持灰色。
            let alpha = ui.visuals().disabled_alpha;
            if waiting {
                ui.visuals_mut().disabled_alpha = 1.;
            }
            if !self.refresh
                && ui
                    .add_enabled(
                        idle,
                        egui::Button::new(if album { "Retry" } else { "Preview" }),
                    )
                    .clicked()
            {
                self.start(board, order);
                ui.ctx().request_repaint();
            }
            if waiting && self.plan.is_none() {
                ui.visuals_mut().disabled_alpha = alpha;
            }
            if ui
                .add_enabled(
                    self.job.is_none() && self.plan.is_some(),
                    egui::Button::new("Apply"),
                )
                .clicked()
            {
                return true;
            }
            if ui.button("Cancel").clicked() {
                self.plan = None;
                return true;
            }
            if !self.refresh
                && !idle
                && !waiting
                && let Some(job) = &self.job
            {
                job.status(ui);
            }
            false
        })
        .inner
    }

    fn preview(&self, ui: &mut Ui, plan: &ScanPlan, height: f32) {
        ui.strong(format!(
            "New images {}   ·   Folder groups {}   ·   Added to Excluded {}   ·   {}",
            plan.changes.added.len(),
            plan.groups.len(),
            plan.excluded.len(),
            self.missing_label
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
            .id_salt("subfolder-results")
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

    pub fn finish(self, board: &mut Board, cache: &mut Cache) -> Option<String> {
        if self.session != board.session || self.job.is_some() {
            return None;
        }
        let (plan, checked) = self.plan?;
        let message = if !board.kind().discovers_images() {
            format!("Album members checked · {}", self.missing_label)
        } else {
            format!(
                "{} · {} new · {} · Copies skipped {}",
                if self.refresh {
                    "Refresh complete"
                } else {
                    "Scan applied"
                },
                plan.changes.added.len(),
                self.missing_label,
                if plan.options.skip_exports {
                    plan.copies
                } else {
                    0
                }
            )
        };
        let message = if board.apply_scan(plan, self.from_refresh) {
            format!("{message} · Restored files invalidated conflicting redo steps")
        } else {
            message
        };
        let kept = cache.refresh(checked);
        Some(format!("{message} · Cached previews kept {kept}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Context, RawInput, Rect, Shape, pos2, vec2};

    fn fixture() -> (tempfile::TempDir, Board, Dialog) {
        let dir = tempfile::tempdir().unwrap();
        let board = Board::open(dir.path().into(), Default::default()).unwrap();
        std::fs::create_dir(dir.path().join("child")).unwrap();
        std::fs::write(dir.path().join("child/picture.jpg"), []).unwrap();
        let options = ScanOptions {
            depth: 1,
            ..Default::default()
        };
        let plan = board
            .project
            .plan_scan(dir.path(), Default::default(), options)
            .unwrap();
        let dialog = Dialog {
            session: board.session,
            options,
            plan: Some((plan, Validation::default())),
            paths: Validation::default(),
            job: None,
            refresh: false,
            from_refresh: false,
            error: String::new(),
            missing_label: String::new(),
        };
        (dir, board, dialog)
    }

    #[test]
    fn preview_keeps_settings_and_previous_results_in_place() {
        for height in [540., 740.] {
            let (_dir, board, mut dialog) = fixture();
            let ctx = Context::default();
            let render = |dialog: &mut Dialog, waiting| {
                let output = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., height))),
                        ..Default::default()
                    },
                    |ui| {
                        assert!(!dialog.contents(ui, &board, Default::default(), waiting));
                    },
                );
                let mut labels = Vec::new();
                for shape in output.shapes {
                    match shape.shape {
                        Shape::Text(t) => {
                            labels.push((t.galley.text().to_owned(), t.pos, t.fallback_color.a()));
                        }
                        Shape::Rect(r) => assert_ne!(r.stroke.color, Color32::RED),
                        _ => (),
                    }
                }
                labels
            };
            let original = render(&mut dialog, false);
            assert!(
                original
                    .iter()
                    .any(|(s, _, _)| s.starts_with("New images 1"))
            );
            dialog.start(&board, Default::default());
            assert_eq!(render(&mut dialog, true), original);
            let scanning = render(&mut dialog, false);
            assert!(
                scanning
                    .iter()
                    .any(|(s, _, _)| s.starts_with("Folders scanned"))
            );
            for item in &original {
                if [
                    "Scan depth",
                    "0 = ",
                    "Depth counts",
                    "Save to reuse",
                    "New images",
                    "Pending",
                    "Cancel",
                ]
                .iter()
                .any(|s| item.0.starts_with(s))
                {
                    assert!(scanning.contains(item), "{item:?}");
                }
            }
        }
    }

    #[test]
    fn repeated_preview_replaces_the_result_and_drops_it_on_error() {
        let (dir, board, mut dialog) = fixture();
        let ctx = Context::default();
        let poll = |dialog: &mut Dialog| {
            let start = std::time::Instant::now();
            while dialog.job.is_some() {
                let _ = ctx.run_ui(Default::default(), |ui| {
                    assert!(!dialog.show(ui, &board, Default::default()));
                });
                assert!(start.elapsed() < std::time::Duration::from_secs(5));
                std::thread::yield_now();
            }
        };
        std::fs::write(dir.path().join("child/new.png"), []).unwrap();
        dialog.start(&board, Default::default());
        assert_eq!(dialog.plan.as_ref().unwrap().0.changes.added.len(), 1);
        poll(&mut dialog);
        assert_eq!(dialog.plan.as_ref().unwrap().0.changes.added.len(), 2);
        dialog.job = Some(ScanJob::spawn(|_| Err("Scan failed".into())).unwrap());
        poll(&mut dialog);
        assert!(dialog.plan.is_none());
        assert_eq!(dialog.error, "Scan failed");
        assert!(board.project.pending().is_empty());
    }

    #[test]
    fn a_preview_waiting_for_new_results_cannot_apply_its_old_plan() {
        let (_dir, mut board, mut dialog) = fixture();
        dialog.start(&board, Default::default());
        assert!(dialog.plan.is_some());
        assert!(dialog.finish(&mut board, &mut Cache::default()).is_none());
        assert!(board.project.pending().is_empty() && !board.has_changes());
    }

    #[test]
    fn completed_preview_cannot_modify_a_reopened_session_or_its_cache() {
        let (dir, old, dialog) = fixture();
        let mut reopened = Board::open(dir.path().into(), Default::default()).unwrap();
        assert_eq!(old.id(), reopened.id());
        assert_ne!(old.session, reopened.session);
        assert!(dialog.plan.is_some());
        assert!(
            dialog
                .finish(&mut reopened, &mut Cache::default())
                .is_none()
        );
        assert!(reopened.project.pending().is_empty());
        assert!(!reopened.has_changes());
    }
}
