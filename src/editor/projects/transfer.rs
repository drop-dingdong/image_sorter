//! 向一个相册添加图片或复制所选排列。预览只读，确认后才将未打开的相册加入工作区。
use super::{
    Action, AlbumSource, Board, Button, Color32, Editor, Manage, NamedProject, Project,
    ProjectInfo, ProjectKind, ProjectList, ScrollArea, SessionId, Ui, identity,
};
mod batch;
mod review;
use crate::project::Item;
use batch::{Batch, Plan};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Add,
    Copy,
}

impl Mode {
    pub const ALL: [Self; 2] = [Self::Add, Self::Copy];
    pub fn label(self) -> &'static str {
        match self {
            Self::Add => "Add to album",
            Self::Copy => "Copy arrangement",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Add => "Add each selected image once, without groups.",
            Self::Copy => {
                "Copy selected cards to Pending, including groups and repeated positions."
            }
        }
    }
}

#[derive(Clone)]
pub(super) struct Picker {
    source: AlbumSource,
    mode: Mode,
    items: Arc<[Item]>,
    targets: Arc<[ProjectInfo]>,
    recoverable: usize,
}

impl Picker {
    pub(super) fn direct(
        editor: &Editor,
        board: &Board,
        mode: Mode,
        target: ProjectInfo,
    ) -> Manage {
        Self {
            source: AlbumSource::Root(board.id()),
            mode,
            items: board.album_items(None).into(),
            targets: Arc::default(),
            recoverable: 0,
        }
        .preview(editor, target)
    }

    pub(super) fn from_root(board: &Board, mode: Mode) -> Manage {
        Self::discover(
            board.dir.clone(),
            AlbumSource::Root(board.id()),
            board.album_items(None),
            mode,
        )
    }

    pub(super) fn from_directory(dir: PathBuf, paths: Vec<String>, mode: Mode) -> Manage {
        let items = paths.into_iter().map(|file| Item::Image { file }).collect();
        Self::discover(dir, AlbumSource::Directory, items, mode)
    }

    fn discover(dir: PathBuf, source: AlbumSource, items: Vec<Item>, mode: Mode) -> Manage {
        Manage::work(move |_| {
            let list = ProjectList::discover(&dir).map_err(|e| e.to_string())?;
            let eligible = |p: &&ProjectInfo| p.kind == ProjectKind::Album(source);
            Ok(Action::Manage(Manage::Albums(Self {
                source,
                mode,
                items: items.into(),
                targets: list.projects.iter().filter(eligible).cloned().collect(),
                recoverable: list.recoverable.iter().filter(eligible).count(),
            })))
        })
    }

    pub(super) fn show(&self, ui: &mut Ui, editor: &Editor) -> Option<Action> {
        ui.heading("Choose an album");
        let label = match self.source {
            AlbumSource::Directory => "Directory images",
            AlbumSource::Root(_) => editor.board.as_ref()?.name(),
        };
        ui.add(
            egui::Label::new(format!(
                "{} · {} cards · {label}",
                self.mode.label(),
                self.items.len()
            ))
            .truncate(),
        );
        if self.targets.is_empty() {
            ui.label("No available albums for this source. Create an album or use Change source in an existing album.");
        } else {
            ui.label(
                "Only albums linked to this source are listed. Review the selection before confirming.",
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
        let switch =
            (editor.active_project() != Some(info.id)).then_some(!editor.stay_after_transfer);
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
            let batch = Batch::prepare(&dir, &before, &picker, progress)?;
            let plan = Ok(batch.plan(&before, info.kind, &picker)?);
            let review = Review {
                picker,
                info,
                session,
                staged,
                before,
                batch,
                plan,
                preview: false,
                switch,
            };
            Ok(Action::Manage(Manage::Review(Box::new(review))))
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
    plan: Result<Plan, String>,
    preview: bool,
    switch: Option<bool>,
}

impl Review {
    pub(super) fn apply(&mut self, editor: &mut Editor) -> Result<(), String> {
        let plan = self.plan.as_ref().map_err(Clone::clone)?;
        let next = plan.next.as_ref().ok_or("No images selected.")?;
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
                .append_members(source, &self.before, next, &plan.missing)
                .map_err(|e| e.to_string())
        };
        // 先完成所有可能失败的检查。成功后只移动已有会话或接管预览时加载的工作区。
        let stay = self.switch == Some(false);
        if let Some(target) = self.staged.as_mut() {
            if editor.open_projects().any(|id| id == self.info.id) {
                return Err("Album opened during preview. Review the selection again.".into());
            }
            apply(target)?;
            let target = *self.staged.take().unwrap();
            if stay {
                editor.background.push(target);
            } else {
                editor.activate(target);
            }
        } else if current.id() == self.info.id {
            apply(editor.board.as_mut().unwrap())?;
        } else {
            let index = editor
                .background
                .iter()
                .position(|b| b.id() == self.info.id)
                .ok_or("Album was closed. Review the selection again.")?;
            apply(&mut editor.background[index])?;
            if !stay {
                let target = editor.background.remove(index);
                editor.activate(target);
            }
        }
        if self.switch.is_some() {
            editor.stay_after_transfer = stay;
        }
        if stay {
            if let Some(view) = editor.board.as_mut().and_then(|b| b.album_view.as_mut())
                && view.matches(self.info.id)
            {
                view.reload();
            }
            editor.message = format!(
                "+{} · {} · Added to Pending. Undo in the album tab.",
                plan.positions, self.info.name
            );
            return Ok(());
        }
        editor.message = format!(
            "Pending positions added · {}    Images · {}    Restored · {}",
            plan.positions, plan.images, plan.restored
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
        let picker = Picker {
            source: AlbumSource::Directory,
            mode: Mode::Add,
            items: ["a.jpg", "x.png", "a.jpg"]
                .map(|file| Item::Image { file: file.into() })
                .into(),
            targets: Arc::default(),
            recoverable: 0,
        };
        let batch = Batch::prepare(temp.path(), &project, &picker, &Default::default()).unwrap();
        assert_eq!(
            batch.entries["a.jpg"].locations(),
            "Ordered #1, Ordered #2.1, Pending #1.1"
        );
        assert_eq!(batch.entries["x.png"].locations(), "Excluded #1");
        assert_eq!(batch.entries["a.jpg"].source, [0, 2]);
        assert!(
            batch
                .plan(&project, ProjectKind::Album(picker.source), &picker)
                .unwrap()
                .next
                .is_none()
        );
    }
}
