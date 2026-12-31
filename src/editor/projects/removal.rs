//! 用户可逐个改来源，也可确认将全部关联相册转为未分配。每个成功写入独立生效。
use super::{
    Action, AlbumSource, Board, Button, Editor, NamedProject, ProjectInfo, ProjectKind,
    ProjectList, ScrollArea, Ui, identity,
};
use std::path::PathBuf;

pub(super) struct Removal {
    albums: Vec<ProjectInfo>,
    needs_restore: bool,
    confirming: bool,
    completed: usize,
}

impl Removal {
    pub(super) fn new(board: &Board, list: &ProjectList) -> Self {
        let linked = ProjectKind::Album(AlbumSource::Root(board.id()));
        Self {
            albums: list
                .projects
                .iter()
                .chain(&list.recoverable)
                .filter(|p| p.kind == linked)
                .cloned()
                .collect(),
            needs_restore: list.recoverable.iter().any(|p| p.kind == linked),
            confirming: false,
            completed: 0,
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, board: &Board) -> Option<Action> {
        ui.heading(if self.confirming {
            "Unassign albums and remove root?"
        } else {
            "Remove project?"
        });
        ui.add(egui::Label::new(board.name()).truncate())
            .on_hover_text(format!("{}\n{}", board.name(), identity(board.id())));
        let mut action = None;
        if !self.albums.is_empty() {
            if self.confirming {
                ui.label("Each source will be saved as Directory images (Unassigned). Members, unsaved edits and undo history stay in each album.");
                ui.label("If a save fails, the root stays. Completed changes remain even if you cancel. Retry continues with the remaining albums.");
                ui.strong(format!(
                    "Unassigned · {} of {}",
                    self.completed,
                    self.albums.len()
                ));
            } else {
                ui.label(format!(
                    "Linked albums · {}. Open an album to change its source individually.",
                    self.albums.len()
                ));
            }
            ScrollArea::vertical().max_height(136.).show(ui, |ui| {
                for (i, info) in self.albums.iter().enumerate() {
                    let tooltip = format!("{}\n{}", info.name, identity(info.id));
                    if self.confirming {
                        let status = if i < self.completed {
                            "Saved"
                        } else {
                            "Pending"
                        };
                        ui.add(egui::Label::new(format!("{status} · {}", info.name)).truncate())
                            .on_hover_text(tooltip);
                    } else if ui
                        .add(Button::new(&info.name).truncate())
                        .on_hover_text(tooltip)
                        .clicked()
                    {
                        action = Some(Action::Open(info.id));
                    }
                }
            });
        }
        if board.has_changes() {
            ui.label(
                "Save this project before removing it, or close and discard your changes first.",
            );
        } else if self.needs_restore {
            ui.label("Restore linked album backups before unassigning all albums.");
        } else if !self.albums.is_empty() && !self.confirming {
            if ui.button("Unassign all…").clicked() {
                self.confirming = true;
            }
        } else {
            ui.label("Close this tab and move its record and backup out of the project list. Original images and exports stay untouched. Restoring requires moving the records back manually.");
            let label = if self.albums.is_empty() {
                "Confirm removal"
            } else if self.completed > 0 {
                "Retry removal"
            } else {
                "Unassign all and remove"
            };
            if ui.button(label).clicked() {
                action = Some(Action::RemoveProject);
            }
        }
        action
    }

    pub(super) fn apply(&mut self, editor: &mut Editor) -> Result<PathBuf, String> {
        let board = editor.board.as_ref().unwrap();
        let kind = ProjectKind::Album(AlbumSource::Root(board.id()));
        let root = board.dir.clone();
        let remaining = &self.albums[self.completed..];
        if editor
            .boards()
            .any(|b| b.kind() == kind && !remaining.iter().any(|p| p.id == b.id()))
        {
            return Err("An open album still uses this root. Check its source first.".into());
        }
        if !remaining.is_empty() {
            if !self.confirming || self.needs_restore {
                return Err("Review linked albums first.".into());
            }
            board
                .removal_record()
                .and_then(|r| r.check_removal(remaining))
                .map_err(|e| e.to_string())?;
            for info in remaining {
                let result = if let Some(album) = editor.boards_mut().find(|b| b.id() == info.id) {
                    if album.kind() != kind || album.name() != info.name {
                        return Err(format!(
                            "Check the open album before retrying: {}",
                            info.name
                        ));
                    }
                    // 写入以该标签的已保存排列为基线，保留其尚未保存的编辑。
                    album.change_source(AlbumSource::Directory)
                } else {
                    let mut album = NamedProject::open(&root, info.id)
                        .map_err(|e| format!("{}: {e}", info.name))?;
                    if album.info() != info {
                        return Err(format!(
                            "Album changed. Review Projects again: {}",
                            info.name
                        ));
                    }
                    album.change_source(AlbumSource::Directory)
                };
                result.map_err(|e| format!("Could not unassign {}: {e}", info.name))?;
                self.completed += 1;
            }
        }
        // 即使全数已转出，存储层仍须在锁内检查是否有新关联。
        editor
            .board
            .as_ref()
            .unwrap()
            .removal_record()
            .and_then(|r| r.remove())
            .map_err(|e| e.to_string())
    }
}
