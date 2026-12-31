//! 向一个相册提交一批独立资源。预览只读，确认后才将未打开的相册加入工作区。
use super::{
    Action, AlbumSource, Board, Button, Color32, Editor, Manage, NamedProject, Project,
    ProjectInfo, ProjectKind, ProjectList, ScrollArea, SessionId, Ui, identity,
};
use crate::project::{ResourceId, ScanProgress, regular_source};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Picker {
    source: AlbumSource,
    paths: Arc<[String]>,
    targets: Arc<[ProjectInfo]>,
    recoverable: usize,
}

impl Picker {
    fn new(source: AlbumSource, paths: Vec<String>, list: &ProjectList) -> Self {
        let eligible = |p: &&ProjectInfo| p.kind == ProjectKind::Album(source);
        Self {
            source,
            paths: paths.into(),
            targets: list.projects.iter().filter(eligible).cloned().collect(),
            recoverable: list.recoverable.iter().filter(eligible).count(),
        }
    }

    pub(super) fn from_root(board: &Board) -> Manage {
        match Project::member_paths(&board.album_items(None)) {
            Ok(paths) => Self::discover(board.dir.clone(), AlbumSource::Root(board.id()), paths),
            Err(e) => Manage::Failed(e.to_string()),
        }
    }

    pub(super) fn from_directory(dir: PathBuf, paths: Vec<String>) -> Manage {
        Self::discover(dir, AlbumSource::Directory, paths)
    }

    fn discover(dir: PathBuf, source: AlbumSource, paths: Vec<String>) -> Manage {
        Manage::work(move |_| {
            let list = ProjectList::discover(&dir).map_err(|e| e.to_string())?;
            Ok(Action::Manage(Manage::Albums(Self::new(
                source, paths, &list,
            ))))
        })
    }

    pub(super) fn show(&self, ui: &mut Ui, editor: &Editor) -> Option<Action> {
        ui.heading("Choose an album");
        let label = match self.source {
            AlbumSource::Directory => "Directory images",
            AlbumSource::Root(_) => editor.board.as_ref()?.name(),
        };
        ui.add(egui::Label::new(format!("{} selected · {label}", self.paths.len())).truncate());
        if self.targets.is_empty() {
            ui.label("No available albums for this source. Create an album or use Change source in an existing album.");
        } else {
            ui.label(
                "Only albums linked to this source are listed. Review the selection before adding.",
            );
        }
        if self.recoverable > 0 {
            ui.label(format!(
                "{} more require recovery in Projects first.",
                self.recoverable
            ));
        }
        let mut action = None;
        ScrollArea::vertical().max_height(240.).show(ui, |ui| {
            for info in self.targets.iter() {
                let id = identity(info.id);
                ui.horizontal(|ui| {
                    let button = Button::new(format!("To · {}", info.name)).truncate();
                    if ui
                        .add_sized([ui.available_width() - 160., 25.], button)
                        .on_hover_text(format!("{}\n{id}", info.name))
                        .clicked()
                    {
                        action = Some(Action::Manage(self.preview(editor, info.clone())));
                    }
                    let state = match editor.boards().find(|b| b.id() == info.id) {
                        Some(b) if b.has_changes() => "Unsaved",
                        Some(_) => "Open",
                        None => "Closed",
                    };
                    ui.label(format!("{state} · {id:.8}"));
                });
            }
        });
        action
    }

    fn preview(&self, editor: &Editor, info: ProjectInfo) -> Manage {
        let picker = self.clone();
        let dir = editor.board.as_ref().unwrap().dir.clone();
        let order = editor.prefs.initial;
        let open = editor
            .boards()
            .find(|b| b.id() == info.id)
            .map(|b| (b.session, b.kind(), b.project.clone()));
        Manage::work(move |progress| {
            let (session, before, staged) = match open {
                Some((session, kind, project)) if kind == info.kind => (session, project, None),
                Some(_) => {
                    return Err("The open album has a different source. Reopen it first.".into());
                }
                None => {
                    let named = NamedProject::open(&dir, info.id).map_err(|e| e.to_string())?;
                    if named.info() != &info {
                        return Err("Album changed. Choose the album again.".into());
                    }
                    let board =
                        Board::from_named(named, order, progress).map_err(|e| e.to_string())?;
                    (board.session, board.project.clone(), Some(Box::new(board)))
                }
            };
            let batch = Batch::prepare(&dir, &before, info.kind, &picker.paths, progress)?;
            let review = Review {
                picker,
                info,
                session,
                staged,
                before,
                batch,
            };
            Ok(Action::Manage(Manage::Review(Box::new(review))))
        })
    }
}

struct Batch {
    additions: Vec<String>,
    existing: Vec<String>,
    repeated: Vec<String>,
    missing: HashSet<String>,
    next: Option<Project>,
    upgrade: Option<u32>,
}

impl Batch {
    fn prepare(
        dir: &std::path::Path,
        before: &Project,
        kind: ProjectKind,
        paths: &[String],
        progress: &ScanProgress,
    ) -> Result<Self, String> {
        // 与查找及预览共用位置编号，覆盖两个面板中的嵌套组以及 Excluded。
        let references = before.references(dir).map_err(|e| e.to_string())?;
        let mut additions = Vec::new();
        let mut existing = Vec::new();
        let mut repeated = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            progress.check().map_err(|e| e.to_string())?;
            if !seen.insert(path) {
                repeated.push(path.clone());
                continue;
            }
            let positions = references.positions(ResourceId {
                image_root: dir,
                relative_path: path,
            });
            if !positions.is_empty() {
                let locations = positions
                    .iter()
                    .map(|pos| {
                        format!(
                            "{:?} {}",
                            pos.lane,
                            crate::editor::board::position(pos.indices())
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                existing.push(format!("{locations} · {path}"));
            } else {
                additions.push(path.clone());
            }
        }
        let (next, upgrade) = if additions.is_empty() {
            (None, None)
        } else {
            let (project, version) = before
                .with_members(kind, &additions)
                .map_err(|e| e.to_string())?;
            (Some(project), version)
        };
        let mut missing = HashSet::new();
        for path in &additions {
            progress.check().map_err(|e| e.to_string())?;
            if regular_source(dir, path).is_err() {
                missing.insert(path.clone());
            }
        }
        Ok(Self {
            additions,
            existing,
            repeated,
            missing,
            next,
            upgrade,
        })
    }
}

pub(super) struct Review {
    picker: Picker,
    info: ProjectInfo,
    session: SessionId,
    staged: Option<Box<Board>>,
    before: Project,
    batch: Batch,
}

impl Review {
    pub(super) fn show(&self, ui: &mut Ui) -> Option<Action> {
        let batch = &self.batch;
        ui.heading("Review images");
        ui.add(egui::Label::new(format!("Album · {}", self.info.name)).truncate())
            .on_hover_text(identity(self.info.id));
        let existing = batch.existing.len();
        let new = batch.additions.len();
        ui.strong(format!(
            "New · {new}    Already in album · {existing}    Missing among new · {}",
            batch.missing.len()
        ));
        let repeated = batch.repeated.len();
        if repeated > 0 {
            ui.strong(format!(
                "Repeated in selection · {repeated}. Add each new image once."
            ));
        }
        if existing > 0 {
            ui.label("Existing members keep all their positions.");
        }
        ScrollArea::vertical()
            .id_salt("album-review")
            .max_height(160.)
            .show_rows(
                ui,
                ui.text_style_height(&egui::TextStyle::Body),
                existing + repeated + new,
                |ui, rows| {
                    for i in rows {
                        let (text, color) = if i < existing {
                            (
                                format!("Existing · {}", batch.existing[i]),
                                ui.visuals().strong_text_color(),
                            )
                        } else if i < existing + repeated {
                            (
                                format!("Repeated · {}", batch.repeated[i - existing]),
                                ui.visuals().strong_text_color(),
                            )
                        } else {
                            let path = &batch.additions[i - existing - repeated];
                            if batch.missing.contains(path) {
                                (format!("Add missing · {path}"), Color32::DARK_RED)
                            } else {
                                (format!("Add · {path}"), ui.visuals().text_color())
                            }
                        };
                        ui.add(
                            egui::Label::new(egui::RichText::new(&text).color(color)).truncate(),
                        )
                        .on_hover_text(text);
                    }
                },
            );
        if let Some(v) = batch.upgrade {
            ui.label(format!(
                "Saving or auto-saving will use order format v{v}. Older builds may not open it."
            ));
        }
        if new > 0 {
            ui.label("Append to Pending without groups. The album will become active. Undo there to restore the previous order.");
        }
        ui.horizontal(|ui| {
            let label = if existing == 0 && repeated == 0 {
                "Add to Pending"
            } else {
                "Add new only"
            };
            if ui.add_enabled(new > 0, Button::new(label)).clicked() {
                return Some(Action::AddToAlbum);
            }
            if ui.button("Choose another album").clicked() {
                return Some(Action::Manage(Manage::Albums(self.picker.clone())));
            }
            None
        })
        .inner
    }

    pub(super) fn apply(&mut self, editor: &mut Editor) -> Result<(), String> {
        let next = self.batch.next.as_ref().ok_or("No new images selected.")?;
        let source = self.picker.source;
        let current = editor.board.as_ref().ok_or("Open a folder first.")?;
        if let AlbumSource::Root(id) = source
            && (current.id() != id || current.kind() != ProjectKind::Root)
        {
            return Err("The source changed. Review the selection again.".into());
        }
        let apply = |target: &mut Board| {
            if target.session != self.session || target.id() != self.info.id {
                return Err("Album session changed. Review the selection again.".to_string());
            }
            target
                .append_members(source, &self.before, next, &self.batch.missing)
                .map_err(|e| e.to_string())
        };
        // 先完成所有可能失败的检查。成功后只移动已有会话或接管预览时加载的工作区。
        if let Some(target) = self.staged.as_mut() {
            if editor.open_projects().any(|id| id == self.info.id) {
                return Err("Album opened during preview. Review the selection again.".into());
            }
            apply(target)?;
            editor.activate(*self.staged.take().unwrap());
        } else if current.id() == self.info.id {
            apply(editor.board.as_mut().unwrap())?;
        } else {
            let index = editor
                .background
                .iter()
                .position(|b| b.id() == self.info.id)
                .ok_or("Album was closed. Review the selection again.")?;
            apply(&mut editor.background[index])?;
            let target = editor.background.remove(index);
            editor.activate(target);
        }
        editor.message = format!(
            "Added {} to Pending · {} already in album. Undo to restore.",
            self.batch.additions.len(),
            self.batch.existing.len()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_review_reports_each_existing_reference_including_staged_groups() {
        let temp = tempfile::tempdir().unwrap();
        let project: Project = crate::project::Project::from_json(br#"{
            "version":5,
            "ordered":[{"type":"image","file":"a.jpg"},{"type":"group","name":"G","children":[{"type":"image","file":"a.jpg"}]}],
            "pending":[{"type":"group","name":"G","children":[{"type":"image","file":"a.jpg"}]}],
            "excluded":["x.png"]
        }"#).unwrap();
        let batch = Batch::prepare(
            temp.path(),
            &project,
            ProjectKind::Album(AlbumSource::Directory),
            &["a.jpg".into(), "x.png".into(), "a.jpg".into()],
            &Default::default(),
        )
        .unwrap();
        assert_eq!(
            batch.existing,
            [
                "Ordered #1, Ordered #2.1, Pending #1.1 · a.jpg",
                "Excluded #1 · x.png"
            ]
        );
        assert_eq!(batch.repeated, ["a.jpg"]);
        assert!(batch.next.is_none() && batch.additions.is_empty());
    }
}
