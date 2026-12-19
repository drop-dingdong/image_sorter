//! 切换工程和关闭窗口共用保存流程。替代工程准备好后才释放当前工程。
use super::{Board, Editor, board::OrderChange};
use crate::project::{Error, MAX_VERSION, storage::Recovery};
use egui::{Color32, Ui};
use std::path::PathBuf;

pub(super) enum Next {
    Open(PathBuf),
    Close,
}

enum Prompt {
    Save {
        next: Next,
        settings_only: bool,
        scan_changed: bool,
        details: Vec<String>,
    },
    Recover(Recovery),
    Review(Box<Board>),
}

pub(super) struct Dialog {
    prompt: Prompt,
    error: Option<String>,
}

enum Choice {
    Save,
    Discard,
    Restore,
    Accept,
    StartFresh,
    Cancel,
}

fn details(b: &Board) -> Vec<String> {
    let changes = b.unsaved();
    let mut lines = vec![b.dir.display().to_string()];
    let target = if b.has_record() {
        "saved order"
    } else {
        "initial order"
    };
    match changes.order {
        OrderChange::Unchanged => (),
        OrderChange::Unreachable => lines.push(format!(
            "The {target} is no longer in undo or redo history."
        )),
        OrderChange::Undo(n) | OrderChange::Redo(n) => {
            let action = if matches!(changes.order, OrderChange::Undo(_)) {
                "Undo"
            } else {
                "Redo"
            };
            let unit = if n == 1 { "step" } else { "steps" };
            lines.push(format!("{action} {n} {unit} to return to the {target}."));
        }
    }
    if changes.imported != 0 {
        let noun = if changes.imported == 1 {
            "image"
        } else {
            "images"
        };
        lines.push(format!(
            "{} new {noun} added to this project. Undo keeps imported images.",
            changes.imported
        ));
    }
    if b.scan_changed() {
        let new = b.project.scan_options();
        lines.push(format!(
            "Subfolders · depth {} → {} · child orders {} · skip copies {}",
            b.saved_scan.depth, new.depth, new.prefer_records, new.skip_exports
        ));
    }
    if changes.pattern {
        lines.push(format!(
            "Export naming pattern   {} → {}",
            b.saved_pattern(),
            b.pattern()
        ));
    }
    lines
}

impl Dialog {
    fn show(&self, ui: &Ui) -> Option<Choice> {
        let modal =
            egui::Modal::new("project-confirmation".into()).show(ui.ctx(), |ui| self.contents(ui));
        if modal.should_close() {
            Some(Choice::Cancel)
        } else {
            modal.inner
        }
    }

    fn contents(&self, ui: &mut Ui) -> Option<Choice> {
        ui.set_width(420.);
        let mut choice = None;
        match &self.prompt {
            Prompt::Save {
                next,
                settings_only,
                scan_changed,
                details,
            } => {
                let opening = matches!(next, Next::Open(_));
                ui.heading(if *settings_only {
                    if *scan_changed {
                        "Save changed project settings?"
                    } else {
                        "Save changed export settings?"
                    }
                } else if opening {
                    "Save before opening the folder?"
                } else {
                    "Save before closing?"
                });
                for line in details {
                    ui.label(line);
                }
                if *settings_only {
                    ui.label("The order is unchanged. Discard leaves image files untouched.");
                } else {
                    ui.label("Discarding changes leaves the original image files untouched.");
                }
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    let save = if opening {
                        "Save and open"
                    } else {
                        "Save and exit"
                    };
                    if ui.button(save).clicked() {
                        choice = Some(Choice::Save);
                    }
                    if ui.button("Discard").clicked() {
                        choice = Some(Choice::Discard);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Cancel);
                    }
                });
            }
            Prompt::Review(board) => {
                ui.heading("Review subfolder import");
                ui.label(board.dir.display().to_string());
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        for notice in &board.notices {
                            ui.label(notice);
                        }
                    });
                ui.horizontal(|ui| {
                    if ui.button("Open folder").clicked() {
                        choice = Some(Choice::Accept);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Cancel);
                    }
                });
            }
            Prompt::Recover(recovery) => {
                ui.heading("Restore the backup?");
                ui.label(recovery.dir.display().to_string());
                ui.label(if recovery.missing() {
                    "The order record is missing. Restore .image_sorter.json.bak or open the folder without its saved order."
                } else {
                    "The order record is damaged. Restoring .image_sorter.json.bak keeps a separate copy of the damaged file."
                });
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if ui.button("Restore and open").clicked() {
                        choice = Some(Choice::Restore);
                    }
                    if recovery.missing() && ui.button("Open without backup").clicked() {
                        choice = Some(Choice::StartFresh);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Cancel);
                    }
                });
            }
        }
        if let Some(error) = &self.error {
            ui.colored_label(Color32::DARK_RED, error);
        }
        choice
    }
}

impl Editor {
    pub(super) fn request(&mut self, next: Next) {
        if let Some(board) = self.board.as_ref().filter(|b| b.has_changes()) {
            self.confirm = Some(Dialog {
                prompt: Prompt::Save {
                    next,
                    settings_only: !board.order_dirty,
                    scan_changed: board.scan_changed(),
                    details: details(board),
                },
                error: None,
            });
        } else if let Next::Open(dir) = next {
            self.open(dir);
        }
    }

    fn install(&mut self, b: Board) {
        self.message = format!("{} new", b.new_files.len());
        self.board = Some(b);
        self.drag = None;
        self.viewer = None;
        self.group_name.clear();
        self.cache.clear();
    }

    fn open(&mut self, dir: PathBuf) {
        let result = Board::open(dir.clone(), self.prefs.initial);
        if !result.as_ref().is_ok_and(|b| b.has_record()) {
            match Recovery::find(dir) {
                Ok(Some(r)) => {
                    self.confirm = Some(Dialog {
                        prompt: Prompt::Recover(r),
                        error: None,
                    });
                    return;
                }
                Err(e) => {
                    if let Ok(board) = result {
                        self.install(board);
                        self.message = format!("No order record. Could not read the backup. {e}");
                    } else {
                        self.message = format!("Cannot open the order record or backup. {e}");
                    }
                    return;
                }
                Ok(None) => (),
            }
        }
        self.finish_open(result);
    }

    fn finish_open(&mut self, result: Result<Board, Error>) {
        match result {
            Ok(b) if !b.notices.is_empty() => {
                self.confirm = Some(Dialog {
                    prompt: Prompt::Review(Box::new(b)),
                    error: None,
                });
            }
            Ok(b) => self.install(b),
            Err(Error::Version(v)) if v > MAX_VERSION => {
                self.message = format!(
                    "Project version {v} requires a newer Image Sorter. This build supports up to version {MAX_VERSION}. The record and backup were left untouched."
                );
            }
            Err(e) => self.message = format!("Open failed: {e}"),
        }
    }

    fn recover(&mut self, recovery: &Recovery) -> Result<(), Error> {
        // 在写入前完成扫描。恢复时再次验证原始记录和备份，避免覆盖提示期间的外部修改。
        let board = Board::from_record(
            recovery.dir.clone(),
            self.prefs.initial,
            Some(recovery.data().to_vec()),
        )?;
        let preserved = recovery.restore()?;
        self.install(board);
        self.message = match preserved {
            Some(path) => format!("Backup restored. Damaged file kept at {}", path.display()),
            None => "Backup restored".into(),
        };
        Ok(())
    }

    // 只有成功保存或明确放弃修改才允许退出。
    fn resolve(&mut self, choice: Choice) -> bool {
        let Some(mut dialog) = self.confirm.take() else {
            return false;
        };
        match (&dialog.prompt, choice) {
            (_, Choice::Cancel) => (),
            (Prompt::Review(_), Choice::Accept) => {
                if let Prompt::Review(board) = dialog.prompt {
                    self.install(*board);
                }
            }
            (Prompt::Save { next, .. }, action @ (Choice::Save | Choice::Discard)) => {
                if matches!(action, Choice::Save) {
                    let Some(b) = self.board.as_mut() else {
                        return false;
                    };
                    if let Err(e) = b.save() {
                        dialog.error = Some(format!("Save failed. {e}"));
                        self.confirm = Some(dialog);
                        return false;
                    }
                }
                match next {
                    Next::Open(dir) => self.open(dir.clone()),
                    Next::Close => {
                        self.board = None;
                        return true;
                    }
                }
            }
            (Prompt::Recover(r), Choice::Restore) => {
                if let Err(e) = self.recover(r) {
                    dialog.error = Some(format!("Restore failed. {e}"));
                    self.confirm = Some(dialog);
                }
            }
            (Prompt::Recover(r), Choice::StartFresh) if r.missing() => {
                self.finish_open(Board::open(r.dir.clone(), self.prefs.initial));
            }
            _ => self.confirm = Some(dialog),
        }
        false
    }

    pub(super) fn confirmation(&mut self, ui: &Ui) {
        if let Some(choice) = self.confirm.as_ref().and_then(|dialog| dialog.show(ui)) {
            if self.resolve(choice) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Lane::*, Source, Target::Gap};
    use crate::project::{Project, RECORD};
    use std::fs;
    use tempfile::{TempDir, tempdir};

    fn fixture() -> (TempDir, Editor) {
        let dir = tempdir().unwrap();
        for file in ["a.jpg", "b.jpg", "c.jpg"] {
            fs::write(dir.path().join(file), []).unwrap();
        }
        let mut editor = Editor::default();
        editor.open(dir.path().into());
        (dir, editor)
    }

    #[test]
    fn history_distance_respects_save_undo_redo_and_branching() {
        let (_dir, mut editor) = fixture();
        let b = editor.board.as_mut().unwrap();
        assert_eq!(b.unsaved().imported, 3);
        assert_eq!(b.unsaved().order, OrderChange::Unchanged);
        b.save().unwrap();
        b.selection.replace(Pending, [0, 2]);
        b.place(Source(Pending, 2), Gap(Ordered, 0)).unwrap();
        b.place(Source(Pending, 0), Gap(Excluded, 0)).unwrap();
        assert_eq!(b.unsaved().order, OrderChange::Undo(2));
        b.step(false);
        assert_eq!(b.unsaved().order, OrderChange::Undo(1));
        b.save().unwrap();
        b.step(false);
        assert_eq!(b.unsaved().order, OrderChange::Redo(1));
        b.step(true);
        assert!(!b.order_dirty);
        b.step(false);
        b.place(Source(Pending, 1), Gap(Ordered, 0)).unwrap();
        assert_eq!(b.unsaved().order, OrderChange::Unreachable);
    }

    #[test]
    fn evicted_history_has_no_guessed_count() {
        let (_dir, mut editor) = fixture();
        let b = editor.board.as_mut().unwrap();
        b.save().unwrap();
        b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
        b.group_at(0).unwrap();
        for i in 0..39 {
            b.edit(|b| b.project.rename_group(&[0], format!("g{i}")))
                .unwrap();
        }
        assert_eq!(b.unsaved().order, OrderChange::Unreachable);
    }

    #[test]
    fn refresh_counts_persist_across_scans_and_are_separate_from_pattern_and_steps() {
        let (dir, mut editor) = fixture();
        let b = editor.board.as_mut().unwrap();
        b.save().unwrap();
        b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
        for name in ["x.png", "y.png"] {
            fs::write(dir.path().join(name), []).unwrap();
            b.refresh(crate::project::ImportSettings {
                prepend: true,
                ..Default::default()
            })
            .unwrap();
        }
        b.refresh(Default::default()).unwrap();
        assert!(b.new_files.is_empty());
        b.remember_pattern("a1b2");
        let status = b.unsaved();
        assert!(status.pattern);
        assert_eq!(status.imported, 2);
        assert_eq!(status.order, OrderChange::Undo(1));
        b.step(false);
        assert_eq!(b.unsaved().order, OrderChange::Unchanged);
        assert!(b.order_dirty);
        b.save().unwrap();
        assert_eq!(b.unsaved().imported, 0);
        assert!(!b.unsaved().pattern);
        b.step(true);
        assert_eq!(b.unsaved().order, OrderChange::Undo(1));
    }

    #[test]
    fn settings_alone_prompt_on_exit_and_switch_without_rescheduling_autosave() {
        for close in [true, false] {
            let (dir, mut editor) = fixture();
            let next = tempdir().unwrap();
            let b = editor.board.as_mut().unwrap();
            b.save().unwrap();
            assert!(!b.can_save());
            b.remember_pattern("a2b3");
            assert!(!b.has_changes());
            b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
            let timer = b.deadline;
            b.remember_pattern("a1b2");
            assert!(timer.is_some() && b.deadline == timer);
            assert!(b.order_dirty && b.pattern_changed());
            b.step(false);
            assert!(!b.order_dirty && b.pattern_changed() && b.can_save());
            assert!(b.deadline.is_none() && b.can_step(true));
            b.step(true);
            assert!(b.order_dirty && b.pattern_changed());
            b.step(false);
            let request = || {
                if close {
                    Next::Close
                } else {
                    Next::Open(next.path().into())
                }
            };
            editor.request(request());
            let Prompt::Save {
                settings_only,
                scan_changed,
                details,
                ..
            } = &editor.confirm.as_ref().unwrap().prompt
            else {
                panic!()
            };
            assert!(*settings_only && !*scan_changed);
            assert_eq!(details.len(), 2);
            assert!(details[1].contains("a2b3 → a1b2"));
            editor.resolve(Choice::Cancel);
            assert!(editor.board.as_ref().unwrap().has_changes());
            editor.request(request());
            assert_eq!(editor.resolve(Choice::Save), close);
            assert_eq!(
                Project::load(dir.path()).unwrap().export_pattern.as_deref(),
                Some("a1b2")
            );
        }
    }

    #[test]
    fn returning_to_default_or_discarding_settings_preserves_saved_record() {
        let (dir, mut editor) = fixture();
        let b = editor.board.as_mut().unwrap();
        b.save().unwrap();
        b.remember_pattern("a1b2");
        b.remember_pattern("a2b3");
        assert!(!b.has_changes() && !b.can_save());
        assert!(b.project.export_pattern.is_none());
        b.remember_pattern("a1b2");
        editor.request(Next::Close);
        assert!(editor.resolve(Choice::Discard));
        assert!(Project::load(dir.path()).unwrap().export_pattern.is_none());
    }

    #[test]
    fn conflict_keeps_current_order_for_close_and_switch_until_retry() {
        for close in [true, false] {
            let (dir, mut editor) = fixture();
            let next = tempdir().unwrap();
            let record = dir.path().join(RECORD);
            let b = editor.board.as_mut().unwrap();
            b.save().unwrap();
            let original = fs::read(&record).unwrap();
            b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
            let edited = b.project.clone();
            editor.request(if close {
                Next::Close
            } else {
                Next::Open(next.path().into())
            });
            fs::write(&record, b"changed").unwrap();
            assert!(!editor.resolve(Choice::Save));
            assert!(editor.confirm.as_ref().unwrap().error.is_some());
            let b = editor.board.as_ref().unwrap();
            assert!(b.order_dirty && b.can_step(false));
            assert_eq!(b.project, edited);
            assert_eq!(fs::read(&record).unwrap(), b"changed");
            fs::write(&record, original).unwrap();
            assert_eq!(editor.resolve(Choice::Save), close);
            assert_eq!(Project::load(dir.path()).unwrap(), edited);
            assert_eq!(editor.board.is_none(), close);
            if !close {
                assert_eq!(editor.board.unwrap().dir, next.path());
            }
        }
    }

    #[test]
    fn child_warnings_allow_cancelling_before_replacing_the_current_project() {
        let (old, mut editor) = fixture();
        let new = tempdir().unwrap();
        let mut p = Project::default();
        p.refresh_with_options(
            new.path(),
            Default::default(),
            crate::project::ScanOptions {
                depth: 1,
                ..Default::default()
            },
        )
        .unwrap();
        p.save(new.path()).unwrap();
        let child = new.path().join("child");
        fs::create_dir(&child).unwrap();
        fs::write(child.join("a.png"), []).unwrap();
        fs::write(child.join(RECORD), b"{bad").unwrap();
        editor.open(new.path().into());
        assert!(matches!(
            editor.confirm.as_ref().unwrap().prompt,
            Prompt::Review(_)
        ));
        editor.resolve(Choice::Cancel);
        assert_eq!(editor.board.as_ref().unwrap().dir, old.path());
        editor.open(new.path().into());
        editor.resolve(Choice::Accept);
        assert_eq!(editor.board.as_ref().unwrap().dir, new.path());
        assert_eq!(editor.board.as_ref().unwrap().project.pending().len(), 1);
        assert_eq!(fs::read(child.join(RECORD)).unwrap(), b"{bad");
    }

    #[test]
    fn cancel_and_failed_open_preserve_the_editor_and_discard_does_not_save() {
        let (dir, mut editor) = fixture();
        editor.request(Next::Close);
        assert!(!editor.resolve(Choice::Cancel));
        assert!(editor.board.as_ref().unwrap().order_dirty);
        editor.request(Next::Open(dir.path().join("not-present")));
        assert!(!editor.resolve(Choice::Discard));
        assert_eq!(editor.board.as_ref().unwrap().dir, dir.path());
        editor.request(Next::Close);
        assert!(editor.resolve(Choice::Discard));
        assert!(!dir.path().join(RECORD).exists());
    }

    #[test]
    fn recovery_is_explicit_preserves_damaged_record_and_rechecks_backup() {
        let (dir, mut editor) = fixture();
        let b = editor.board.as_mut().unwrap();
        b.save().unwrap();
        let record = dir.path().join(RECORD);
        let backup = dir.path().join(".image_sorter.json.bak");
        let saved = fs::read(&record).unwrap();
        fs::write(&backup, &saved).unwrap();
        fs::write(&record, b"damaged").unwrap();
        editor.request(Next::Open(dir.path().into()));
        assert!(editor.confirm.is_some());
        editor.resolve(Choice::Cancel);
        assert_eq!(fs::read(&record).unwrap(), b"damaged");
        editor.request(Next::Open(dir.path().into()));
        fs::write(&backup, b"changed").unwrap();
        editor.resolve(Choice::Restore);
        assert!(editor.confirm.as_ref().unwrap().error.is_some());
        assert_eq!(fs::read(&record).unwrap(), b"damaged");
        fs::write(&backup, &saved).unwrap();
        editor.resolve(Choice::Restore);
        assert!(editor.confirm.is_none());
        assert_eq!(fs::read(&record).unwrap(), saved);
        assert_eq!(fs::read(&backup).unwrap(), saved);
        let damaged = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .find(|f| {
                f.file_name()
                    .to_string_lossy()
                    .starts_with(".image_sorter.json.damaged-")
            })
            .unwrap();
        assert_eq!(fs::read(damaged.path()).unwrap(), b"damaged");
        editor.board.as_mut().unwrap().save().unwrap();
    }

    #[test]
    fn missing_record_can_be_restored_or_opened_fresh_and_newer_records_are_protected() {
        let (dir, mut editor) = fixture();
        let record = dir.path().join(RECORD);
        let backup = dir.path().join(".image_sorter.json.bak");
        let b = editor.board.as_mut().unwrap();
        b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
        fs::write(&backup, serde_json::to_vec(&b.project).unwrap()).unwrap();
        editor.open(dir.path().into());
        editor.resolve(Choice::StartFresh);
        assert!(editor.board.as_ref().unwrap().current().is_empty());
        assert!(!record.exists());
        editor.open(dir.path().into());
        fs::write(&record, b"other").unwrap();
        editor.resolve(Choice::Restore);
        assert!(editor.confirm.as_ref().unwrap().error.is_some());
        assert_eq!(fs::read(&record).unwrap(), b"other");
        editor.resolve(Choice::Cancel);
        fs::remove_file(&record).unwrap();
        editor.open(dir.path().into());
        editor.resolve(Choice::Restore);
        assert_eq!(editor.board.as_ref().unwrap().current().len(), 1);
        assert_eq!(fs::read(&record).unwrap(), fs::read(&backup).unwrap());
        fs::write(&record, br#"{"version":99,"future":true}"#).unwrap();
        editor.open(dir.path().into());
        assert!(editor.confirm.is_none());
        assert!(editor.message.contains("version 99 requires a newer"));
        assert_eq!(
            fs::read(record).unwrap(),
            br#"{"version":99,"future":true}"#
        );
    }
}
