//! 目录浏览和来源预览均使用只读快照。确认时仅写入目标相册的来源。
use super::directory::{Browser, scan_directory};
use super::transfer::{Picker, Review};
use super::{
    Action, AlbumSource, Button, Editor, ProjectId, ProjectKind, ProjectList, ScanJob, ScrollArea,
    Ui, identity,
};
use crate::editor::Board;
use crate::project::ScanProgress;

const DIRECTORY: &str = "Directory images (Unassigned)";

pub(super) enum Manage {
    Working(ScanJob<Action>),
    Failed(String),
    Directory(Browser),
    Albums(Picker),
    Review(Box<Review>),
    ChooseSource(Vec<(AlbumSource, String)>),
    Preview {
        source: AlbumSource,
        label: String,
        uncovered: Vec<String>,
    },
    Reset {
        include_excluded: bool,
    },
    Remove(Vec<(ProjectId, String)>),
}

fn root_label(name: &str, id: ProjectId) -> String {
    if id == ProjectId::Default {
        return "Default".into();
    }
    format!("{name} · {:.8}", identity(id))
}

pub(super) struct Sources<'a>(std::collections::HashMap<ProjectId, &'a str>);

impl<'a> Sources<'a> {
    pub(super) fn new(list: &'a ProjectList) -> Self {
        Self(
            list.projects
                .iter()
                .filter(|p| p.kind == ProjectKind::Root)
                .map(|p| (p.id, p.name.as_str()))
                .collect(),
        )
    }

    pub(super) fn label(&self, source: AlbumSource) -> String {
        match source {
            AlbumSource::Directory => DIRECTORY.to_owned(),
            AlbumSource::Root(id) => self
                .0
                .get(&id)
                .map(|name| root_label(name, id))
                .unwrap_or_else(|| format!("Unavailable · {:.8}", identity(id))),
        }
    }
}

impl Manage {
    pub(super) fn work(
        f: impl FnOnce(&ScanProgress) -> Result<Action, String> + Send + 'static,
    ) -> Self {
        match ScanJob::spawn(f) {
            Ok(job) => Self::Working(job),
            Err(e) => Self::Failed(e.to_string()),
        }
    }

    pub(super) fn buttons(
        ui: &mut Ui,
        editor: &Editor,
        list: &ProjectList,
        sources: &Sources<'_>,
    ) -> Option<Self> {
        let board = editor.board.as_ref()?;
        let mut next = None;
        let mut label = format!("Current · {}", board.name());
        ui.horizontal(|ui| {
            if ui.button("Directory images").clicked() {
                let dir = board.dir.clone();
                let order = editor.prefs.initial;
                next = Some(Self::work(move |progress| {
                    let plan = scan_directory(&dir, order, progress)?;
                    Ok(Action::Manage(Self::Directory(Browser::new(plan))))
                }));
            }
            if board.kind() == ProjectKind::Root
                && ui
                    .add_enabled(board.selection.len() > 0, Button::new("Add to album"))
                    .on_disabled_hover_text("Select images or groups in this root first.")
                    .clicked()
            {
                next = Some(Picker::from_root(board, list));
            }
            if let ProjectKind::Album(current) = board.kind() {
                let source = sources.label(current);
                label.push_str(&format!("    Source · {source}"));
                if ui.button("Change source").clicked() {
                    let mut options = vec![(AlbumSource::Directory, DIRECTORY.to_owned())];
                    options.extend(
                        list.projects
                            .iter()
                            .filter(|p| p.kind == ProjectKind::Root)
                            .map(|p| {
                                (
                                    AlbumSource::Root(p.id),
                                    format!("Root · {}", root_label(&p.name, p.id)),
                                )
                            }),
                    );
                    options.retain(|(source, _)| *source != current);
                    next = Some(Self::ChooseSource(options));
                }
            }
            if ui.button("Reset order").clicked() {
                next = Some(Self::Reset {
                    include_excluded: false,
                });
            }
            if board.id() != ProjectId::Default && ui.button("Remove project").clicked() {
                let linked = list
                    .projects
                    .iter()
                    .chain(&list.recoverable)
                    .filter(|p| p.kind == ProjectKind::Album(AlbumSource::Root(board.id())))
                    .map(|p| (p.id, p.name.clone()))
                    .collect();
                next = Some(Self::Remove(linked));
            }
        });
        ui.add(egui::Label::new(&label).truncate())
            .on_hover_text(label);
        next
    }

    fn preview(editor: &Editor, source: AlbumSource, label: String) -> Self {
        let board = editor.board.as_ref().unwrap();
        let album = board.project.clone();
        let dir = board.dir.clone();
        let order = editor.prefs.initial;
        let open = editor
            .boards()
            .find(|b| source == AlbumSource::Root(b.id()))
            .map(|b| b.project.clone());
        Self::work(move |progress| {
            let members = album.files().map_err(|e| e.to_string())?;
            let uncovered = match source {
                AlbumSource::Directory => {
                    let paths = scan_directory(&dir, order, progress)?.changes.added;
                    let known: std::collections::HashSet<_> =
                        paths.iter().map(String::as_str).collect();
                    members
                        .into_iter()
                        .filter(|p| !known.contains(p))
                        .map(str::to_owned)
                        .collect()
                }
                AlbumSource::Root(id) => {
                    let project = match open {
                        Some(p) => p,
                        None => {
                            match id {
                                ProjectId::Default => Board::read(dir, order, progress),
                                _ => Board::read_named(dir, id, order, progress),
                            }
                            .map_err(|e| e.to_string())?
                            .project
                        }
                    };
                    let known = project.files().map_err(|e| e.to_string())?;
                    members.difference(&known).map(|&s| s.to_owned()).collect()
                }
            };
            Ok(Action::Manage(Self::Preview {
                source,
                label,
                uncovered,
            }))
        })
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        editor: &mut Editor,
        name: &mut String,
    ) -> Option<Action> {
        let board = editor.board.as_ref()?;
        let mut action = None;
        match self {
            Self::Working(job) => {
                ui.heading("Preparing project…");
                job.status(ui);
            }
            Self::Failed(error) => {
                ui.heading("Could not prepare project");
                ui.colored_label(egui::Color32::DARK_RED, error.as_str());
            }
            Self::Directory(browser) => return browser.show(ui, editor, name),
            Self::Albums(picker) => return picker.show(ui, editor),
            Self::Review(review) => return review.show(ui),
            Self::ChooseSource(options) => {
                ui.heading("Choose a new source");
                ui.add(egui::Label::new(format!("Album · {}", board.name())).truncate());
                ScrollArea::vertical().max_height(245.).show(ui, |ui| {
                    for (source, label) in options {
                        if ui
                            .add(Button::new(label.as_str()).truncate())
                            .on_hover_text(label.as_str())
                            .clicked()
                        {
                            action = Some(Action::Manage(Self::preview(
                                editor,
                                *source,
                                label.clone(),
                            )));
                        }
                    }
                });
            }
            Self::Preview {
                source,
                label,
                uncovered,
            } => {
                ui.heading("Change album source?");
                let title = format!("{} → {label}", board.name());
                ui.add(egui::Label::new(&title).truncate())
                    .on_hover_text(title);
                ui.strong(format!("Not covered by new source · {}", uncovered.len()));
                ScrollArea::vertical().max_height(165.).show_rows(
                    ui,
                    ui.text_style_height(&egui::TextStyle::Body),
                    uncovered.len(),
                    |ui, range| {
                        for path in &uncovered[range] {
                            ui.add(egui::Label::new(path).truncate())
                                .on_hover_text(path);
                        }
                    },
                );
                ui.label("All members stay in this album. Only the source is saved. Unsaved edits and undo history stay in this tab.");
                if ui.button("Save source").clicked() {
                    action = Some(Action::ChangeSource(*source));
                }
            }
            Self::Reset { include_excluded } => {
                ui.heading("Reset order?");
                ui.add(egui::Label::new(board.name()).truncate());
                ui.label("Dissolve all groups and return Ordered and Pending images to Pending in Import order. Settings and album sources stay unchanged. You can undo this in one step.");
                ui.add_enabled(
                    !board.project.excluded().is_empty(),
                    egui::Checkbox::new(
                        include_excluded,
                        format!("Include Excluded ({})", board.project.excluded().len()),
                    ),
                );
                if ui.button("Reset").clicked() {
                    let mut project = board.project.clone();
                    let dir = board.dir.clone();
                    let order = editor.prefs.initial;
                    let include = *include_excluded;
                    action = Some(Action::Manage(Self::work(move |progress| {
                        project
                            .reset_order(&dir, order, include, progress)
                            .map_err(|e| e.to_string())?;
                        Ok(Action::Reset(project))
                    })));
                }
            }
            Self::Remove(linked) => {
                ui.heading("Remove project?");
                ui.add(egui::Label::new(board.name()).truncate())
                    .on_hover_text(identity(board.id()));
                if !linked.is_empty() {
                    ui.label("Open each album and use Projects → Change source to choose another root or Directory images. Then return here.");
                    ScrollArea::vertical().max_height(195.).show(ui, |ui| {
                        for (id, label) in linked {
                            if ui
                                .add(Button::new(label.as_str()).truncate())
                                .on_hover_text(identity(*id))
                                .clicked()
                            {
                                action = Some(Action::Open(*id));
                            }
                        }
                    });
                } else if board.has_changes() {
                    ui.label("Save this project before removing it, or close and discard your changes first.");
                } else {
                    ui.label("Close this tab and move its record and backup out of the project list. Original images and exports stay untouched. Restoring requires moving the records back manually.");
                    if ui.button("Confirm removal").clicked() {
                        action = Some(Action::RemoveProject);
                    }
                }
            }
        }
        action
    }
}
