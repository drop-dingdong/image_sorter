//! 切换工程和关闭窗口共用保存流程。替代工程准备好后才释放当前工程。
use super::{Board, Editor, board::OrderChange, scan_job::ScanJob, sessions::SessionId};
use crate::project::{
    Error, ImportSettings, MAX_VERSION, NamedRecovery, ProjectId, ProjectList, ScanProgress,
    storage::Recovery,
};
use egui::{Color32, Ui};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone)]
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
    Recover(Arc<Backup>),
    Opening {
        dir: PathBuf,
        job: ScanJob<OpenResult>,
        recovery: Option<Arc<Backup>>,
    },
    Review(Box<Prepared>),
    Choose(Alternatives),
}

struct Prepared {
    board: Board,
    recovery: Option<Arc<Backup>>,
    warning: Option<String>,
}

enum OpenResult {
    Ready(Box<Prepared>),
    Backup(Backup),
    Choose(Alternatives, String),
}

// 打开目录时，某一份记录损坏不能挡住其余工程。选择前不替换现有工作区。
struct Alternatives {
    dir: PathBuf,
    list: ProjectList,
}

impl Alternatives {
    fn discover(dir: &std::path::Path, skip: ProjectId) -> Option<Self> {
        let mut list = ProjectList::discover(dir).ok()?;
        list.projects.retain(|p| p.id != skip);
        list.recoverable.retain(|p| p.id != skip);
        (!list.projects.is_empty() || !list.recoverable.is_empty()).then(|| Self {
            dir: dir.into(),
            list,
        })
    }

    fn show(&self, ui: &mut Ui) -> Option<Choice> {
        ui.separator();
        ui.strong("Open another project");
        let mut choice = None;
        egui::ScrollArea::vertical()
            .max_height(155.)
            .show(ui, |ui| {
                for (items, recover) in
                    [(&self.list.projects, false), (&self.list.recoverable, true)]
                {
                    for info in items {
                        if super::projects::Dialog::row(ui, None, info, recover) {
                            choice = Some(Choice::Pick(info.id));
                        }
                    }
                }
            });
        choice
    }
}

enum Backup {
    Default(Recovery, Option<Alternatives>),
    Named(NamedRecovery),
}

impl Backup {
    fn root(&self) -> PathBuf {
        match self {
            Self::Default(r, _) => r.dir.clone(),
            Self::Named(r) => r.root().to_owned(),
        }
    }

    fn restore(&self) -> Result<Option<PathBuf>, Error> {
        match self {
            Self::Default(r, _) => r.restore(),
            Self::Named(r) => r.restore(),
        }
    }
}

enum Mode {
    Open,
    Named(ProjectId),
    Folder(Option<ProjectId>),
    StartFresh,
    Restore(Arc<Backup>),
}

// 后台只读取记录和扫描图片。确认接收结果之前不能改动备份或当前工程。
fn prepare(
    dir: PathBuf,
    order: ImportSettings,
    mode: Mode,
    progress: &ScanProgress,
) -> Result<OpenResult, String> {
    let mut warning = None;
    let mut recovery = None;
    let result = match mode {
        Mode::Restore(r) => {
            let board = match r.as_ref() {
                Backup::Default(r, _) => Board::from_record(
                    dir,
                    r.target.clone(),
                    order,
                    Some(r.data().to_vec()),
                    progress,
                ),
                Backup::Named(r) => r
                    .preview()
                    .and_then(|p| Board::from_named(p, order, progress)),
            };
            recovery = Some(r);
            board
        }
        Mode::Folder(last) => {
            if let Some(id) = last {
                match prepare(dir.clone(), order, Mode::Named(id), progress) {
                    Ok(opened) => return Ok(opened),
                    Err(message) => {
                        progress.check().map_err(|e| e.to_string())?;
                        if id.record_path(&dir).try_exists().unwrap_or(true)
                            && let Some(other) = Alternatives::discover(&dir, id)
                        {
                            return Ok(OpenResult::Choose(other, message));
                        }
                        warning = Some(format!(
                            "Last project unavailable. Opened Default. {message}"
                        ));
                    }
                }
            }
            return match prepare(dir.clone(), order, Mode::Open, progress) {
                Ok(OpenResult::Ready(mut ready)) => {
                    if warning.is_some() {
                        ready.warning = warning;
                    }
                    Ok(OpenResult::Ready(ready))
                }
                Err(message) => {
                    progress.check().map_err(|e| e.to_string())?;
                    Alternatives::discover(&dir, ProjectId::Default)
                        .map(|other| OpenResult::Choose(other, message.clone()))
                        .ok_or(message)
                }
                other => other,
            };
        }
        Mode::Named(id) => {
            let result = Board::read_named(dir.clone(), id, order, progress);
            if result.is_err() {
                progress.check().map_err(|e| e.to_string())?;
                match NamedRecovery::find(&dir, id) {
                    Ok(Some(r)) => return Ok(OpenResult::Backup(Backup::Named(r))),
                    Err(e) => return Err(format!("Open failed: {e}")),
                    Ok(None) => (),
                }
            }
            result
        }
        Mode::StartFresh => Board::read(dir, order, progress),
        Mode::Open => {
            let result = Board::read(dir.clone(), order, progress);
            progress.check().map_err(|e| e.to_string())?;
            if !result.as_ref().is_ok_and(|b| b.has_record()) {
                match Recovery::find(dir) {
                    Ok(Some(r)) => {
                        let other = Alternatives::discover(&r.dir, ProjectId::Default);
                        return Ok(OpenResult::Backup(Backup::Default(r, other)));
                    }
                    Err(e) if result.is_ok() => {
                        warning = Some(format!("No order record. Could not read the backup. {e}"))
                    }
                    Err(e) => return Err(format!("Cannot open the order record or backup. {e}")),
                    Ok(None) => (),
                }
            }
            result
        }
    };
    let board = result.map_err(|error| match error {
        Error::Version(v) if v > MAX_VERSION => format!(
            "Project version {v} requires a newer Image Sorter. This build supports up to version {MAX_VERSION}. The record and backup were left untouched."
        ),
        e => format!("Open failed: {e}"),
    })?;
    Ok(OpenResult::Ready(Box::new(Prepared {
        board,
        recovery,
        warning,
    })))
}

pub(super) struct Dialog {
    // 同目录追加工程时绑定发起会话，贯穿扫描、备份提示和确认。
    parent: Option<SessionId>,
    prompt: Prompt,
    error: Option<String>,
}

enum Choice {
    Save,
    Discard,
    Restore,
    Accept,
    StartFresh,
    DefaultProject,
    Pick(ProjectId),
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
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        for line in details {
                            ui.label(line);
                        }
                    });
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
            Prompt::Opening { dir, job, .. } => {
                ui.heading("Opening folder…");
                ui.add(egui::Label::new(dir.display().to_string()).truncate());
                job.status(ui);
                if ui.button("Cancel").clicked() {
                    choice = Some(Choice::Cancel);
                }
            }
            Prompt::Review(prepared) => {
                let board = &prepared.board;
                ui.heading("Review import");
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
            Prompt::Choose(other) => {
                ui.heading("Unable to open the saved project");
                ui.add(egui::Label::new(other.dir.display().to_string()).truncate());
                choice = other.show(ui);
                if ui.button("Cancel").clicked() {
                    choice = Some(Choice::Cancel);
                }
            }
            Prompt::Recover(recovery) => {
                ui.heading("Restore the backup?");
                ui.add(egui::Label::new(recovery.root().display().to_string()).truncate());
                match recovery.as_ref() {
                    Backup::Default(r, _) => {
                        ui.label(if r.missing() {
                            "The order record is missing. Restore .image_sorter.json.bak or open the folder without its saved order."
                        } else {
                            "The order record is damaged. Restoring .image_sorter.json.bak keeps a separate copy of the damaged file."
                        });
                    }
                    Backup::Named(r) => {
                        ui.add(
                            egui::Label::new(egui::RichText::new(&r.info().name).strong())
                                .truncate(),
                        )
                        .on_hover_text(&r.info().name);
                        ui.label(if r.missing() {
                            "This project's record is missing. Restore its last backup?"
                        } else {
                            "This project's record is damaged. Restoring its backup keeps a separate copy of the damaged file."
                        });
                    }
                }
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if ui.button("Restore and open").clicked() {
                        choice = Some(Choice::Restore);
                    }
                    if matches!(recovery.as_ref(), Backup::Default(r, _) if r.missing())
                        && ui.button("Open without backup").clicked()
                    {
                        choice = Some(Choice::StartFresh);
                    }
                    if self.parent.is_none()
                        && matches!(recovery.as_ref(), Backup::Named(_))
                        && ui.button("Open Default").clicked()
                    {
                        choice = Some(Choice::DefaultProject);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Cancel);
                    }
                });
                if self.parent.is_none()
                    && let Backup::Default(_, Some(other)) = recovery.as_ref()
                {
                    choice = choice.or_else(|| other.show(ui));
                }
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
        let changed: Vec<_> = self.boards().filter(|b| b.has_changes()).collect();
        if !changed.is_empty() {
            let mut lines = Vec::new();
            for board in &changed {
                let mut summary = details(board);
                if !self.background.is_empty() || board.id() != ProjectId::Default {
                    summary[0] = format!(
                        "{} · {}",
                        board.name(),
                        board.id().record_path(&board.dir).display()
                    );
                }
                lines.extend(summary);
            }
            self.confirm = Some(Dialog {
                parent: None,
                prompt: Prompt::Save {
                    next,
                    settings_only: changed.iter().all(|b| !b.order_dirty),
                    scan_changed: changed.iter().any(|b| b.scan_changed()),
                    details: lines,
                },
                error: None,
            });
        } else if let Next::Open(dir) = next {
            self.open(dir);
        }
    }

    fn open(&mut self, dir: PathBuf) {
        let mode = Mode::Folder(self.prefs.last_project(&dir));
        if let Err(message) = self.start_open(dir, mode, None) {
            self.message = message;
        }
    }

    pub(super) fn start_project_open(&mut self, id: ProjectId) -> Result<(), String> {
        let active = self.board.as_ref().ok_or("Open a folder first.")?;
        let mode = match id {
            ProjectId::Default => Mode::Open,
            _ => Mode::Named(id),
        };
        self.start_open(active.dir.clone(), mode, Some(active.session))
    }

    fn start_open(
        &mut self,
        dir: PathBuf,
        mode: Mode,
        parent: Option<SessionId>,
    ) -> Result<(), String> {
        let recovery = match &mode {
            Mode::Restore(r) => Some(r.clone()),
            _ => None,
        };
        let order = self.prefs.initial;
        let root = dir.clone();
        let job = ScanJob::spawn(move |progress| prepare(root, order, mode, progress))
            .map_err(|e| e.to_string())?;
        self.confirm = Some(Dialog {
            parent,
            prompt: Prompt::Opening { dir, job, recovery },
            error: None,
        });
        Ok(())
    }

    fn open_failed(
        &mut self,
        parent: Option<SessionId>,
        recovery: Option<Arc<Backup>>,
        message: String,
    ) {
        if let Some(r) = recovery {
            self.confirm = Some(Dialog {
                parent,
                prompt: Prompt::Recover(r),
                error: Some(format!("Restore failed. {message}")),
            });
        } else {
            self.message = message;
        }
    }

    fn poll_open(&mut self) -> bool {
        let Some(Dialog {
            parent,
            prompt: Prompt::Opening { job, recovery, .. },
            ..
        }) = &self.confirm
        else {
            return false;
        };
        let parent = *parent;
        if !self.still_current(parent) {
            self.confirm = None;
            return true;
        }
        let Some(result) = job.poll() else {
            return false;
        };
        let recovery = recovery.clone();
        self.confirm = None;
        match result {
            Err(message) => self.open_failed(parent, recovery, message),
            Ok(OpenResult::Choose(other, error)) => {
                self.confirm = Some(Dialog {
                    parent,
                    prompt: Prompt::Choose(other),
                    error: Some(error),
                });
            }
            Ok(OpenResult::Backup(r)) => {
                self.confirm = Some(Dialog {
                    parent,
                    prompt: Prompt::Recover(Arc::new(r)),
                    error: None,
                })
            }
            Ok(OpenResult::Ready(ready)) if !ready.board.notices.is_empty() => {
                self.confirm = Some(Dialog {
                    parent,
                    prompt: Prompt::Review(ready),
                    error: None,
                });
            }
            Ok(OpenResult::Ready(ready)) => self.accept_open(parent, *ready),
        }
        true
    }

    fn still_current(&self, parent: Option<SessionId>) -> bool {
        parent.is_none_or(|id| self.board.as_ref().is_some_and(|b| b.session == id))
    }

    fn accept_open(&mut self, parent: Option<SessionId>, ready: Prepared) {
        let Prepared {
            mut board,
            recovery,
            mut warning,
        } = ready;
        if let Some(r) = recovery {
            // 仅在用户未取消、扫描及警告确认完成后执行原有的冲突检查与原子替换。
            match r.restore() {
                Ok(Some(path)) => {
                    warning = Some(format!(
                        "Backup restored. Damaged file kept at {}",
                        path.display()
                    ))
                }
                Ok(None) => warning = Some("Backup restored".into()),
                Err(e) => {
                    self.open_failed(parent, Some(r), e.to_string());
                    return;
                }
            }
        }
        if board.order_dirty {
            board.changed();
        }
        if parent.is_some() {
            self.activate(board);
        } else {
            self.install(board);
        }
        if let Some(message) = warning {
            self.message = message;
        }
    }

    // 只有成功保存或明确放弃修改才允许退出。
    fn resolve(&mut self, choice: Choice) -> bool {
        let Some(dialog) = self.confirm.take() else {
            return false;
        };
        let parent = dialog.parent;
        if !self.still_current(parent) {
            return false;
        }
        match (&dialog.prompt, choice) {
            (Prompt::Opening { .. }, Choice::Cancel) => {
                self.restore_directory();
                self.message = "Open cancelled".into();
            }
            (_, Choice::Cancel) => self.restore_directory(),
            (Prompt::Review(_), Choice::Accept) => {
                if let Prompt::Review(ready) = dialog.prompt {
                    self.accept_open(parent, *ready);
                }
            }
            (Prompt::Save { next, .. }, action @ (Choice::Save | Choice::Discard)) => {
                if matches!(action, Choice::Save) {
                    let mut failures = Vec::new();
                    for b in self
                        .board
                        .iter_mut()
                        .chain(self.background.iter_mut().rev())
                    {
                        if b.has_changes()
                            && let Err(e) = b.save()
                        {
                            failures.push(format!("{} · {e}", b.name()));
                        }
                    }
                    if !failures.is_empty() {
                        // 已成功的工程不再显示为待保存，重试只处理仍有修改的工程。
                        self.request(next.clone());
                        if let Some(retry) = &mut self.confirm {
                            retry.error = Some(format!("Save failed. {}", failures.join("\n")));
                        }
                        return false;
                    }
                }
                match next {
                    Next::Open(dir) => self.open(dir.clone()),
                    Next::Close => {
                        self.board = None;
                        self.background.clear();
                        return true;
                    }
                }
            }
            (prompt, Choice::Pick(id)) if parent.is_none() => {
                let dir = match prompt {
                    Prompt::Choose(other) => other.dir.clone(),
                    Prompt::Recover(r) => r.root(),
                    _ => return false,
                };
                let mode = if id == ProjectId::Default {
                    Mode::Open
                } else {
                    Mode::Named(id)
                };
                if let Err(e) = self.start_open(dir, mode, None) {
                    self.message = e;
                }
            }
            (Prompt::Recover(r), Choice::Restore) => {
                if let Err(e) = self.start_open(r.root(), Mode::Restore(r.clone()), parent) {
                    self.open_failed(parent, Some(r.clone()), e);
                }
            }
            (Prompt::Recover(r), Choice::DefaultProject) if parent.is_none() => {
                if let Err(e) = self.start_open(r.root(), Mode::Open, None) {
                    self.open_failed(parent, Some(r.clone()), e);
                }
            }
            (Prompt::Recover(r), Choice::StartFresh) if matches!(r.as_ref(), Backup::Default(d, _) if d.missing()) => {
                if let Err(e) = self.start_open(r.root(), Mode::StartFresh, parent) {
                    self.open_failed(parent, Some(r.clone()), e);
                }
            }
            _ => self.confirm = Some(dialog),
        }
        false
    }

    pub(super) fn confirmation(&mut self, ui: &Ui) {
        if let Some(dialog) = &self.confirm
            && let Prompt::Opening { job, .. } = &dialog.prompt
        {
            // 取消和扫描完成落在同一帧时，优先处理取消，尤其是恢复备份时。
            if ui.input(|i| i.key_pressed(egui::Key::Escape))
                || (!job.waiting(ui) && matches!(dialog.show(ui), Some(Choice::Cancel)))
            {
                self.resolve(Choice::Cancel);
                ui.ctx().request_repaint();
            } else if self.poll_open() {
                ui.ctx().request_repaint();
            }
            return;
        }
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

    pub(super) fn wait_for_open(editor: &mut Editor) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while matches!(
            editor.confirm.as_ref().map(|d| &d.prompt),
            Some(Prompt::Opening { .. })
        ) {
            if editor.poll_open() {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "folder scan timeout");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    pub(super) fn fixture() -> (TempDir, Editor) {
        let dir = tempdir().unwrap();
        for file in ["a.jpg", "b.jpg", "c.jpg"] {
            fs::write(dir.path().join(file), []).unwrap();
        }
        let mut editor = Editor::default();
        editor.open(dir.path().into());
        wait_for_open(&mut editor);
        (dir, editor)
    }

    #[test]
    fn cancelling_after_discard_keeps_current_edits_history_and_selection() {
        let (current, mut editor) = fixture();
        let target = tempdir().unwrap();
        fs::write(target.path().join("new.png"), []).unwrap();
        let b = editor.board.as_mut().unwrap();
        b.save().unwrap();
        b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
        b.selection.replace(Ordered, [0]);
        let edited = b.project.clone();
        editor.request(Next::Open(target.path().into()));
        editor.resolve(Choice::Discard);
        assert!(matches!(
            editor.confirm.as_ref().unwrap().prompt,
            Prompt::Opening { .. }
        ));
        editor.resolve(Choice::Cancel);
        assert!(!editor.poll_open());
        let b = editor.board.as_ref().unwrap();
        assert_eq!(b.dir, current.path());
        assert_eq!(b.project, edited);
        assert!(b.order_dirty && b.can_step(false) && b.selection.contains(Source(Ordered, 0)));
        assert!(!target.path().join(RECORD).exists());
        let other = tempdir().unwrap();
        editor.request(Next::Open(other.path().into()));
        editor.resolve(Choice::Discard);
        wait_for_open(&mut editor);
        assert_eq!(editor.board.unwrap().dir, other.path());
    }

    #[test]
    fn cancelled_recovery_does_not_replace_the_record_even_after_scan() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut project = Project::default();
        project
            .refresh_with_options(
                root,
                Default::default(),
                crate::project::ScanOptions {
                    depth: 1,
                    ..Default::default()
                },
            )
            .unwrap();
        fs::write(
            root.join(".image_sorter.json.bak"),
            serde_json::to_vec(&project).unwrap(),
        )
        .unwrap();
        fs::write(root.join(RECORD), b"damaged").unwrap();
        fs::create_dir(root.join("child")).unwrap();
        fs::write(root.join("child/a.jpg"), []).unwrap();
        fs::write(root.join("child").join(RECORD), b"bad child").unwrap();
        let mut editor = Editor::default();
        editor.open(root.into());
        wait_for_open(&mut editor);
        editor.resolve(Choice::Restore);
        wait_for_open(&mut editor);
        assert!(matches!(
            editor.confirm.as_ref().unwrap().prompt,
            Prompt::Review(_)
        ));
        assert_eq!(fs::read(root.join(RECORD)).unwrap(), b"damaged");
        editor.resolve(Choice::Cancel);
        assert!(editor.board.is_none());
        assert_eq!(fs::read(root.join(RECORD)).unwrap(), b"damaged");
        assert_eq!(fs::read_dir(root).unwrap().count(), 3);
    }

    #[test]
    #[ignore = "creates 10000 temporary image paths for a real directory scan"]
    fn large_recursive_open_and_refresh() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        for n in 0..100 {
            let folder = root.join(format!("album{n}"));
            fs::create_dir(&folder).unwrap();
            for i in 0..100 {
                fs::write(folder.join(format!("{i}.png")), []).unwrap();
            }
        }
        let mut project = Project::default();
        let progress = ScanProgress::default();
        let start = std::time::Instant::now();
        let plan = project
            .plan_scan_with_progress(
                root,
                Default::default(),
                crate::project::ScanOptions {
                    depth: 1,
                    ..Default::default()
                },
                &progress,
            )
            .unwrap();
        assert_eq!(progress.counts(), (101, 10000));
        assert_eq!(plan.changes.added.len(), 10000);
        plan.apply(&mut project);
        eprintln!("Initial scan and import: {:?}", start.elapsed());
        project.save(root).unwrap();
        let mut editor = Editor::default();
        let start = std::time::Instant::now();
        editor.open(root.into());
        assert!(editor.board.is_none());
        wait_for_open(&mut editor);
        eprintln!("Reopen saved project: {:?}", start.elapsed());
        let b = editor.board.as_mut().unwrap();
        assert_eq!(b.project, project);
        assert!(b.new_files.is_empty() && b.missing.is_empty());
        fs::rename(root.join("album9/4.png"), root.join("album2/new.png")).unwrap();
        let start = std::time::Instant::now();
        b.refresh(Default::default()).unwrap();
        eprintln!("Refresh after rename: {:?}", start.elapsed());
        assert!(b.new_files.contains("album2/new.png"));
        assert!(b.missing.contains("album9/4.png"));
        assert_eq!(b.project.pending().len(), 101);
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
            wait_for_open(&mut editor);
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
            wait_for_open(&mut editor);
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
        wait_for_open(&mut editor);
        assert!(matches!(
            editor.confirm.as_ref().unwrap().prompt,
            Prompt::Review(_)
        ));
        editor.resolve(Choice::Cancel);
        assert_eq!(editor.board.as_ref().unwrap().dir, old.path());
        editor.open(new.path().into());
        wait_for_open(&mut editor);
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
        wait_for_open(&mut editor);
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
        wait_for_open(&mut editor);
        assert!(editor.confirm.is_some());
        editor.resolve(Choice::Cancel);
        assert_eq!(fs::read(&record).unwrap(), b"damaged");
        editor.request(Next::Open(dir.path().into()));
        wait_for_open(&mut editor);
        fs::write(&backup, b"changed").unwrap();
        editor.resolve(Choice::Restore);
        wait_for_open(&mut editor);
        assert!(editor.confirm.as_ref().unwrap().error.is_some());
        assert_eq!(fs::read(&record).unwrap(), b"damaged");
        fs::write(&backup, &saved).unwrap();
        editor.resolve(Choice::Restore);
        wait_for_open(&mut editor);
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
        wait_for_open(&mut editor);
        editor.resolve(Choice::StartFresh);
        wait_for_open(&mut editor);
        assert!(editor.board.as_ref().unwrap().current().is_empty());
        assert!(!record.exists());
        editor.open(dir.path().into());
        wait_for_open(&mut editor);
        fs::write(&record, b"other").unwrap();
        editor.resolve(Choice::Restore);
        wait_for_open(&mut editor);
        assert!(editor.confirm.as_ref().unwrap().error.is_some());
        assert_eq!(fs::read(&record).unwrap(), b"other");
        editor.resolve(Choice::Cancel);
        fs::remove_file(&record).unwrap();
        editor.open(dir.path().into());
        wait_for_open(&mut editor);
        editor.resolve(Choice::Restore);
        wait_for_open(&mut editor);
        assert_eq!(editor.board.as_ref().unwrap().current().len(), 1);
        assert_eq!(fs::read(&record).unwrap(), fs::read(&backup).unwrap());
        fs::write(&record, br#"{"version":99,"future":true}"#).unwrap();
        editor.open(dir.path().into());
        wait_for_open(&mut editor);
        assert!(editor.confirm.is_none());
        assert!(editor.message.contains("version 99 requires a newer"));
        assert_eq!(
            fs::read(record).unwrap(),
            br#"{"version":99,"future":true}"#
        );
    }

    #[test]
    fn opening_an_old_record_with_new_formats_requires_review_before_auto_save() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut b = Board::open(root.into(), Default::default()).unwrap();
        b.save().unwrap();
        let old = std::fs::read(root.join(crate::project::RECORD)).unwrap();
        std::fs::write(root.join("new.webp"), []).unwrap();
        let mut editor = Editor::default();
        editor.open(root.into());
        wait_for_open(&mut editor);
        assert!(matches!(
            editor.confirm.as_ref().unwrap().prompt,
            Prompt::Review(_)
        ));
        editor.resolve(Choice::Cancel);
        assert!(editor.board.is_none());
        assert_eq!(
            std::fs::read(root.join(crate::project::RECORD)).unwrap(),
            old
        );
        editor.open(root.into());
        wait_for_open(&mut editor);
        editor.resolve(Choice::Accept);
        editor.board.as_mut().unwrap().save().unwrap();
        assert!(
            Board::open(root.into(), Default::default())
                .unwrap()
                .notices
                .is_empty()
        );
    }
}

#[cfg(test)]
mod session_tests;
