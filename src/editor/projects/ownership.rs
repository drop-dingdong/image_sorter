//! 目录浏览和来源预览均使用只读快照。确认时仅写入目标相册的来源。
use super::directory::{Browser, scan_directory};
use super::removal::Removal;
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
    Remove(Removal),
}

fn root_label(name: &str, id: ProjectId) -> String {
    if id == ProjectId::Default {
        return "Default".into();
    }
    format!("{name} · {:.8}", identity(id))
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

    pub(super) fn directory(editor: &Editor) -> Self {
        let dir = editor.board.as_ref().unwrap().dir.clone();
        let order = editor.prefs.initial;
        Self::work(move |progress| {
            let plan = scan_directory(&dir, order, progress)?;
            Ok(Action::Manage(Self::Directory(Browser::new(plan))))
        })
    }

    pub(super) fn buttons(ui: &mut Ui, board: &Board, list: &ProjectList) -> Option<Self> {
        let mut next = None;
        if let ProjectKind::Album(current) = board.kind()
            && ui.button("Change source").clicked()
        {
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
        if board.id() != ProjectId::Default {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(egui::RichText::new("Remove project").color(egui::Color32::DARK_RED))
                    .clicked()
                {
                    next = Some(Self::Remove(Removal::new(board, list)));
                }
            });
        }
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
                if !board.project.archived().is_empty() {
                    ui.label("Archived images will stay archived.");
                }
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
            Self::Remove(removal) => return removal.show(ui, board),
        }
        action
    }
}
