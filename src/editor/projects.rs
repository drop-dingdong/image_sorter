//! 同目录的工程列表、标签和命名操作。后台任务只读取目录，确认后再写入记录。
pub(super) mod album_view;
mod archive;
mod directory;
mod exclusion;
mod ownership;
mod removal;
mod tabs;
mod transfer;
mod tree;
use super::{Board, Editor, saving::SaveReport, scan_job::ScanJob, sessions::SessionId};
use crate::project::{
    AlbumSource, Item, NamedProject, Project, ProjectId, ProjectInfo, ProjectKind, ProjectList,
};
use egui::{Button, Color32, Key, ScrollArea, Ui};
use ownership::Manage;

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    New,
    Album,
    Duplicate,
    Rename,
}

impl Operation {
    fn title(self) -> &'static str {
        match self {
            Self::Album => "New album",
            Self::New => "New root project",
            Self::Duplicate => "Duplicate project",
            Self::Rename => "Rename project",
        }
    }
}

enum Page {
    Loading(ScanJob<ProjectList>),
    List(ProjectList),
    Manage(Manage),
    Name(Operation),
    Scanning(ScanJob<Project>),
    RemoveMembers,
    Duplicate(super::Source),
    Exclusion(exclusion::Review),
    Archive(archive::Archive),
    ChooseReferences(album_view::Chooser),
    Close(ProjectId),
    Saves(SaveReport),
}

pub(super) struct Dialog {
    owner: SessionId,
    page: Page,
    name: String,
    focus: bool,
    error: String,
    members: Vec<String>,
    extra_positions: usize,
    keep_groups: Option<bool>,
}

enum Action {
    Open(ProjectId),
    Manage(Manage),
    DirectoryAlbum(Vec<String>),
    AddToAlbum,
    ShowReferences(ProjectInfo),
    ChangeSource(AlbumSource),
    Reset(Project),
    RemoveProject,
    Name(Operation),
    Submit(Operation),
    Create(Project),
    RemoveMembers,
    Duplicate(super::Source),
    ResolveExclusion(crate::project::ExclusionScope),
    ApplyArchive,
    SaveClose(ProjectId),
    Discard(ProjectId),
    Cancel,
}

fn identity(id: ProjectId) -> String {
    match id {
        ProjectId::Default => "Default".into(),
        ProjectId::Named(value) => format!("{value:032x}"),
    }
}

fn kind(kind: ProjectKind) -> &'static str {
    match kind {
        ProjectKind::Root => "Root",
        ProjectKind::Album(_) => "Album",
    }
}

impl Dialog {
    fn new(owner: SessionId, page: Page) -> Self {
        Self {
            owner,
            page,
            name: String::new(),
            focus: false,
            error: String::new(),
            members: Vec::new(),
            extra_positions: 0,
            keep_groups: None,
        }
    }

    fn new_album(board: &Board) -> Self {
        let items = board.album_items(None);
        let mut dialog = Self::new(board.session, Page::Name(Operation::Album));
        match Project::member_paths(&items) {
            Ok(paths) => {
                let count = paths.len();
                dialog.members = paths
                    .into_iter()
                    .collect::<indexmap::IndexSet<_>>()
                    .into_iter()
                    .collect();
                dialog.extra_positions = count - dialog.members.len();
                if dialog.extra_positions > 0 || items.iter().any(|i| matches!(i, Item::Group(_))) {
                    dialog.keep_groups = Some(false);
                }
                dialog.focus = true;
            }
            Err(error) => dialog.page = Page::Manage(Manage::Failed(error.to_string())),
        }
        dialog
    }

    pub(super) fn duplicate(board: &Board, source: super::Source) -> Self {
        Self::new(board.session, Page::Duplicate(source))
    }

    pub(super) fn remove_members(board: &Board, source: super::Source) -> Self {
        let mut dialog = Self::new(board.session, Page::RemoveMembers);
        dialog.members = Project::member_paths(&board.album_items(Some(source)))
            .expect("valid album selection")
            .into_iter()
            .collect::<indexmap::IndexSet<_>>()
            .into_iter()
            .collect();
        dialog.extra_positions = dialog
            .members
            .iter()
            .map(|path| board.reference_count(path) - 1)
            .sum();
        dialog
    }

    fn member_list(ui: &mut Ui, board: &Board, members: &[String]) {
        let rows = members.len();
        ui.strong(format!("Images · {rows}"));
        let height = ui.text_style_height(&egui::TextStyle::Body);
        ScrollArea::vertical()
            .max_height(122.)
            .show_rows(ui, height, rows, |ui, range| {
                for path in &members[range] {
                    let text = if board.missing.contains(path) {
                        egui::RichText::new(format!("Missing · {path}")).color(Color32::DARK_RED)
                    } else {
                        egui::RichText::new(path)
                    };
                    ui.add(egui::Label::new(text).truncate())
                        .on_hover_text(path);
                }
            });
    }

    pub(super) fn row(
        ui: &mut Ui,
        editor: Option<&Editor>,
        info: &ProjectInfo,
        recover: bool,
    ) -> bool {
        let open = editor.is_some_and(|e| e.open_projects().any(|id| id == info.id));
        let id = identity(info.id);
        let status = if editor.and_then(Editor::active_project) == Some(info.id) {
            "Active"
        } else if open {
            "Switch"
        } else if recover {
            "Restore…"
        } else {
            "Open"
        };
        ui.horizontal(|ui| {
            let width = ui.available_width() - 208.;
            let name = egui::RichText::new(&info.name);
            let name = if info.kind == ProjectKind::Root {
                name.strong()
            } else {
                name
            };
            let clicked = ui
                .allocate_ui_with_layout(
                    egui::vec2(width.max(40.), 25.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(width.max(40.));
                        ui.add(Button::selectable(status == "Active", name).truncate())
                            .on_hover_text(format!("{}\n{id}", info.name))
                            .clicked()
                    },
                )
                .inner;
            ui.add_sized(
                [128., 25.],
                egui::Label::new(format!("{} · {:.8}", kind(info.kind), id)),
            )
            .on_hover_text(&id);
            ui.add_sized([64., 25.], Button::new(status)).clicked() || clicked
        })
        .inner
    }

    fn list(ui: &mut Ui, editor: &Editor, list: &ProjectList) -> Option<Action> {
        let board = editor.board.as_ref()?;
        let mut action = None;
        ui.horizontal(|ui| {
            ui.heading("Projects");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Directory images").clicked() {
                    action = Some(Action::Manage(Manage::directory(editor)));
                }
                if ui.button(Operation::New.title()).clicked() {
                    action = Some(Action::Name(Operation::New));
                }
            });
        });
        let path = board.dir.display().to_string();
        ui.add(egui::Label::new(&path).truncate())
            .on_hover_text(path);
        ui.separator();
        if let Some(id) = tree::show(ui, editor, list) {
            action = Some(Action::Open(id));
        }
        ui.separator();
        let label = format!(
            "Current {} · {}",
            kind(board.kind()).to_lowercase(),
            board.name()
        );
        ui.add(egui::Label::new(egui::RichText::new(label).strong()).truncate())
            .on_hover_text(format!("{}\n{}", board.name(), identity(board.id())));
        ui.horizontal(|ui| {
            for op in [Operation::Duplicate, Operation::Rename] {
                let enabled = op != Operation::Rename || board.id() != ProjectId::Default;
                if ui
                    .add_enabled(enabled, Button::new(op.title()))
                    .on_disabled_hover_text("Default keeps its original name.")
                    .clicked()
                {
                    action = Some(Action::Name(op));
                }
            }
            if let Some(page) = Manage::buttons(ui, board, list) {
                action = Some(Action::Manage(page));
            }
        });
        action
    }

    fn show(&mut self, ui: &Ui, editor: &mut Editor) -> Option<Action> {
        let modal = egui::Modal::new("projects".into()).show(ui.ctx(), |ui| {
            ui.set_width(if matches!(self.page, Page::List(_)) { 540. } else { 490. });
            let mut action = None;
            match &mut self.page {
                Page::Archive(archive) => action = archive.show(ui, editor),
                Page::Manage(page) => action = page.show(ui, editor, &mut self.name),
                Page::Loading(_) => { ui.heading("Loading projects…"); ui.spinner(); }
                Page::List(list) => action = Self::list(ui, editor, list),
                Page::Name(op) => {
                    ui.heading(op.title());
                    let source = editor.board.as_ref().unwrap();
                    ui.add(egui::Label::new(format!("Current project · {}", source.name())).truncate());
                    ui.label(match op {
                        Operation::Album if self.members.is_empty() => "Create an empty album linked to this root. Refresh checks members only.",
                        Operation::Album => "Start with the selected images in Pending. Refresh checks members only.",
                        Operation::New => "Scan this folder using Import settings. All images start in Pending.",
                        Operation::Duplicate => "Copy the current arrangement, including unsaved edits. The original stays open.",
                        Operation::Rename => "Only the name will be saved. Edits to the arrangement stay in this tab.",
                    });
                    if *op == Operation::Album && !self.members.is_empty() {
                        Self::member_list(ui, source, &self.members);
                        if self.extra_positions > 0 {
                            ui.strong(format!("Repeated positions · {}. The default adds each image once.", self.extra_positions));
                        }
                        if let Some(keep) = &mut self.keep_groups {
                            if self.extra_positions > 0 {
                                ui.checkbox(keep, "Keep groups and repeated positions");
                                if *keep {
                                    ui.strong("Creates a v5 album. Older builds cannot open it.");
                                }
                            } else {
                                ui.checkbox(keep, "Keep groups");
                            }
                        }
                        if self.members.iter().any(|path| source.missing.contains(path)) {
                            ui.colored_label(Color32::DARK_RED, "Missing images will be included as missing records.");
                        }
                    }
                    ui.add_space(6.);
                    let input = ui.add(egui::TextEdit::singleline(&mut self.name)
                        .desired_width(f32::INFINITY).hint_text("Project name"));
                    if self.focus {
                        input.request_focus();
                        self.focus = false;
                    }
                    let submit = if *op == Operation::Rename { "Rename" } else { "Create" };
                    if !self.name.trim().is_empty() && input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        action = Some(Action::Submit(*op));
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!self.name.trim().is_empty(), Button::new(submit)).clicked() {
                            action = Some(Action::Submit(*op));
                        }
                        if ui.button("Cancel").clicked() { action = Some(Action::Cancel); }
                    });
                }
                Page::Scanning(job) => {
                    ui.heading("Scanning for new root project…");
                    job.status(ui);
                }
                Page::Saves(report) => {
                    report.show(ui);
                    if ui.button("Done").clicked() { action = Some(Action::Cancel); }
                }
                Page::ChooseReferences(chooser) => {
                    action = chooser.show(ui, editor).map(Action::ShowReferences);
                }
                Page::Exclusion(review) => {
                    action = review.show(ui, editor.board.as_ref().unwrap());
                }
                Page::Duplicate(source) => {
                    let board = editor.board.as_ref().unwrap();
                    ui.heading("Duplicate references?");
                    let n = board.selection.items_for(*source).len();
                    ui.add(egui::Label::new(format!("{} · Cards to duplicate · {n}", board.name())).truncate());
                    ui.label("Insert a copy of each card after the last selected card. Groups keep their structure. No image files are copied.");
                    ui.strong("Saving or auto-saving this arrangement will use order format v5.");
                    ui.label("Older versions cannot open v5. The previous saved record becomes the rotating backup. Keep a separate copy if you need it later.");
                    if ui.button("Duplicate references").clicked() { action = Some(Action::Duplicate(*source)); }
                }
                Page::RemoveMembers => {
                    let board = editor.board.as_ref().unwrap();
                    ui.heading("Remove from album?");
                    ui.add(egui::Label::new(board.name()).truncate()).on_hover_text(board.name());
                    Self::member_list(ui, board, &self.members);
                    if self.extra_positions > 0 {
                        ui.strong(format!("All {} positions of these images will be removed, including any outside the selection.", self.members.len() + self.extra_positions));
                    }
                    ui.label("These images will leave this album. Refresh will not add them back. Originals and other projects stay unchanged.");
                    ui.horizontal(|ui| {
                        if ui.button("Remove").clicked() { action = Some(Action::RemoveMembers); }
                        if ui.button("Cancel").clicked() { action = Some(Action::Cancel); }
                    });
                }
                Page::Close(id) => {
                    let board = editor.boards().find(|b| b.id() == *id).unwrap();
                    ui.heading("Save before closing this tab?");
                    ui.add(egui::Label::new(board.name()).truncate()).on_hover_text(board.name());
                    ui.label("Discard only affects unsaved changes in this tab.");
                    ui.horizontal(|ui| {
                        if ui.button("Save and close").clicked() { action = Some(Action::SaveClose(*id)); }
                        if ui.button("Discard").clicked() { action = Some(Action::Discard(*id)); }
                        if ui.button("Cancel").clicked() { action = Some(Action::Cancel); }
                    });
                }
            }
            if !self.error.is_empty() {
                ui.colored_label(Color32::DARK_RED, &self.error);
            }
            if !matches!(self.page, Page::Name(_) | Page::Close(_) | Page::Saves(_) | Page::RemoveMembers) && ui.button("Cancel").clicked() {
                action = Some(Action::Cancel);
            }
            action
        });
        if modal.should_close() || ui.input(|i| i.key_pressed(Key::Escape)) {
            return Some(Action::Cancel);
        }
        if modal.inner.is_some() {
            return modal.inner;
        }
        // 同一帧内取消优先于扫描完成。写入只发生在接收扫描结果之后。
        match &self.page {
            Page::Manage(Manage::Working(job)) => match job.poll() {
                Some(Ok(action)) => return Some(action),
                Some(Err(e)) => {
                    self.page = Page::Manage(Manage::Failed(e));
                }
                None => (),
            },
            Page::Loading(job) => match job.poll() {
                Some(Ok(list)) => self.page = Page::List(list),
                Some(Err(e)) => {
                    self.error = e;
                    self.page = Page::List(ProjectList {
                        projects: vec![],
                        recoverable: vec![],
                        issues: vec![],
                    });
                }
                None => (),
            },
            Page::Scanning(job) => match job.poll() {
                Some(Ok(project)) => return Some(Action::Create(project)),
                Some(Err(e)) => {
                    self.error = e;
                    self.page = Page::Name(Operation::New);
                }
                None => (),
            },
            _ => return None,
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(20));
        None
    }
}

impl Editor {
    pub(super) fn project_bar(&mut self, ui: &mut Ui) {
        let Some(active) = &self.board else { return };
        let session = active.session;
        let mut tab_action = None;
        let mut browse = false;
        let mut save_all = false;
        let mut show_errors = false;
        let mut dialog = None;
        let popup = egui::Popup::is_any_open(ui.ctx());
        ui.add_enabled_ui(self.drag.is_none(), |ui| {
            // Refresh 可在本帧的工具栏中刚刚启动。沿用工作区锁，避免再次禁用导致亮度变化。
            if ui.is_enabled() && self.dialog_open() {
                super::lock_workspace(ui);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                browse = ui
                    .button("Projects")
                    .on_hover_text("Manage projects, album sources and directory images.")
                    .clicked();
                ui.add_enabled_ui(active.kind() == ProjectKind::Root, |ui| {
                    ui.menu_button("Album ▼", |ui| {
                        if ui.button("Show album references").clicked() {
                            dialog = Some(Dialog::choose_references(self));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("New album").clicked() {
                            dialog = Some(Dialog::new_album(active));
                            ui.close();
                        }
                        for mode in transfer::Mode::ALL {
                            if ui
                                .add_enabled(active.selection.len() > 0, Button::new(mode.label()))
                                .on_disabled_hover_text(
                                    "Select images or groups in this root first.",
                                )
                                .on_hover_text(mode.hint())
                                .clicked()
                            {
                                dialog = Some(Dialog::new(
                                    session,
                                    Page::Manage(transfer::Picker::from_root(active, mode)),
                                ));
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_disabled_hover_text(
                        "Use the linked root or Directory images to add pictures.",
                    );
                });
                if ui
                    .button("Reset order")
                    .on_hover_text("Review a reset of this project's arrangement.")
                    .clicked()
                {
                    dialog = Some(Dialog::new(
                        session,
                        Page::Manage(Manage::Reset {
                            include_excluded: false,
                        }),
                    ));
                }
                if !self.background.is_empty() {
                    save_all =
                        super::header_button(ui, self.boards().any(Board::has_changes), "Save all")
                            .on_hover_text("Save the order and settings of every changed tab.")
                            .on_disabled_hover_text("No unsaved changes.")
                            .clicked();
                }
                let failures = self.boards().filter(|b| b.save_error.is_some()).count();
                if failures > 0 {
                    show_errors = ui
                        .button(
                            egui::RichText::new(format!("Save failed ({failures})"))
                                .color(Color32::DARK_RED),
                        )
                        .on_hover_text("See which projects have auto-save paused and why.")
                        .clicked();
                }
                ui.separator();
                tab_action = tabs::show(ui, self, session);
            });
        });
        if popup && !egui::Popup::is_any_open(ui.ctx()) {
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        }
        if dialog.is_some() {
            self.projects = dialog;
        } else if save_all || show_errors {
            let report = if save_all {
                let report = self.save_all();
                self.message = report.summary();
                report
            } else {
                self.save_errors()
            };
            self.projects = Some(Dialog::new(session, Page::Saves(report)));
        } else if browse {
            let dir = active.dir.clone();
            match ScanJob::spawn(move |_| ProjectList::discover(&dir).map_err(|e| e.to_string())) {
                Ok(job) => self.projects = Some(Dialog::new(session, Page::Loading(job))),
                Err(e) => self.message = e.to_string(),
            }
        } else if let Some(tabs::TabAction::Close(id, dirty)) = tab_action {
            if dirty {
                self.projects = Some(Dialog::new(session, Page::Close(id)));
            } else if let Err(e) = self.close_project(id) {
                self.message = e;
            }
        } else if let Some(tabs::TabAction::Switch(id)) = tab_action
            && let Err(e) = self.open_project(id)
        {
            self.message = e;
        }
    }

    pub(super) fn project_dialog(&mut self, ui: &Ui) {
        let Some(mut dialog) = self.projects.take() else {
            return;
        };
        if self
            .board
            .as_ref()
            .is_none_or(|b| b.session != dialog.owner)
        {
            return;
        }
        let Some(action) = dialog.show(ui, self) else {
            self.projects = Some(dialog);
            return;
        };
        ui.ctx().request_repaint();
        match self.project_action(&mut dialog, action) {
            Ok(true) => return,
            Ok(false) => dialog.error.clear(),
            Err(error) => dialog.error = error,
        }
        self.projects = Some(dialog);
    }

    // true 表示操作完成，可以关闭弹窗。失败时保留输入和原会话。
    fn project_action(&mut self, dialog: &mut Dialog, action: Action) -> Result<bool, String> {
        let board = self.board.as_ref().unwrap();
        if matches!(action, Action::Submit(_) | Action::DirectoryAlbum(_)) {
            let key = dialog.name.trim().to_lowercase();
            if self.boards().any(|b| {
                (!matches!(action, Action::Submit(Operation::Rename)) || b.id() != board.id())
                    && b.name().to_lowercase() == key
            }) {
                return Err("Project name already exists".into());
            }
        }
        match action {
            Action::Cancel => (),
            Action::Open(id) => self.open_project(id)?,
            Action::Manage(page) => {
                dialog.page = Page::Manage(page);
                return Ok(false);
            }
            Action::ShowReferences(info) => {
                self.board.as_mut().unwrap().album_view = Some(album_view::AlbumView::new(info));
            }
            Action::ApplyArchive => {
                let Page::Archive(archive) = &dialog.page else {
                    return Err("Review the archive first.".into());
                };
                archive.apply(self)?;
            }
            Action::AddToAlbum => {
                let Page::Manage(Manage::Review(review)) = &mut dialog.page else {
                    return Err("Review the album first.".into());
                };
                review.apply(self)?;
            }
            Action::ChangeSource(source) => {
                self.board
                    .as_mut()
                    .unwrap()
                    .change_source(source)
                    .map_err(|e| e.to_string())?;
                self.message = "Album source saved. Members unchanged.".into();
            }
            Action::Reset(project) => {
                let changed = self
                    .board
                    .as_mut()
                    .unwrap()
                    .apply_reset(project)
                    .map_err(|e| e.to_string())?;
                self.message = if changed {
                    "Order reset. Undo to restore."
                } else {
                    "Order unchanged."
                }
                .into();
            }
            Action::RemoveProject => {
                let Page::Manage(Manage::Remove(removal)) = &mut dialog.page else {
                    return Err("Review the project first.".into());
                };
                let id = board.id();
                let dest = removal.apply(self)?;
                let board = self.board.as_ref().unwrap();
                self.prefs.remember_project(&board.dir, ProjectId::Default);
                self.remove_session(id);
                self.message = format!("Project removed. Records kept in {}", dest.display());
            }
            Action::DirectoryAlbum(paths) => {
                let items = paths.into_iter().map(|file| Item::Image { file }).collect();
                let project = Project::album(items, true).map_err(|e| e.to_string())?;
                let album = NamedProject::create(
                    &board.dir,
                    &dialog.name,
                    ProjectKind::Album(AlbumSource::Directory),
                    project,
                )
                .map_err(|e| e.to_string())?;
                self.activate(Board::created(album, Default::default()));
            }
            Action::Name(op) => {
                if op == Operation::Rename {
                    dialog.name = board.name().to_owned();
                }
                dialog.page = Page::Name(op);
                dialog.focus = true;
                return Ok(false);
            }
            Action::Submit(Operation::New) => {
                let root = board.dir.clone();
                let order = self.prefs.initial;
                dialog.page = Page::Scanning(
                    ScanJob::spawn(move |progress| {
                        let mut project = Project::default();
                        let plan = project
                            .plan_scan_with_progress(&root, order, project.scan_options(), progress)
                            .map_err(|e| e.to_string())?;
                        plan.apply(&mut project);
                        Ok(project)
                    })
                    .map_err(|e| e.to_string())?,
                );
                return Ok(false);
            }
            Action::Submit(Operation::Album) => {
                let keep_groups = dialog.keep_groups.unwrap_or(false);
                let items = if keep_groups {
                    board.album_items(None)
                } else {
                    dialog
                        .members
                        .iter()
                        .cloned()
                        .map(|file| Item::Image { file })
                        .collect()
                };
                let project = Project::album(items, keep_groups).map_err(|e| e.to_string())?;
                let kind = ProjectKind::Album(AlbumSource::Root(board.id()));
                let album = NamedProject::create(&board.dir, &dialog.name, kind, project)
                    .map_err(|e| e.to_string())?;
                let missing = dialog
                    .members
                    .iter()
                    .filter(|path| board.missing.contains(*path))
                    .cloned()
                    .collect();
                self.activate(Board::created(album, missing));
            }
            Action::ResolveExclusion(scope) => {
                let Page::Exclusion(review) = &dialog.page else {
                    return Err("Review the exclusion first.".into());
                };
                self.board
                    .as_mut()
                    .unwrap()
                    .resolve_exclusion(review.source, review.at, scope)
                    .map_err(|e| e.to_string())?;
                self.message = "Arrangement updated. Undo to restore all positions.".into();
            }
            Action::Duplicate(source) => {
                self.board
                    .as_mut()
                    .unwrap()
                    .edit_references(source, super::ReferenceEdit::Duplicate)
                    .map_err(|e| e.to_string())?;
                self.message = "References duplicated. Undo to restore.".into();
            }
            Action::RemoveMembers => {
                self.board
                    .as_mut()
                    .unwrap()
                    .remove_members(dialog.members.iter().cloned().collect())
                    .map_err(|e| e.to_string())?;
                self.message = format!(
                    "Removed from album · {} images. Undo to restore.",
                    dialog.members.len()
                );
            }
            Action::Submit(Operation::Rename) => {
                self.board
                    .as_mut()
                    .unwrap()
                    .rename_project(&dialog.name)
                    .map_err(|e| e.to_string())?;
                self.message = "Project renamed".into();
            }
            Action::Submit(Operation::Duplicate) => {
                let copy = NamedProject::create(
                    &board.dir,
                    &dialog.name,
                    board.kind(),
                    board.project.clone(),
                )
                .map_err(|e| e.to_string())?;
                self.activate(Board::created(copy, board.missing.clone()));
            }
            Action::Create(project) => {
                dialog.page = Page::Name(Operation::New);
                let new =
                    NamedProject::create(&board.dir, &dialog.name, ProjectKind::Root, project)
                        .map_err(|e| e.to_string())?;
                self.activate(Board::created(new, Default::default()));
            }
            Action::SaveClose(id) => {
                let target = self.boards_mut().find(|b| b.id() == id).unwrap();
                target.save().map_err(|e| format!("Save failed. {e}"))?;
                let name = target.name().to_owned();
                self.remove_session(id);
                self.message = format!("Saved and closed {name}");
            }
            Action::Discard(id) => self.remove_session(id),
        }
        Ok(true)
    }
}
