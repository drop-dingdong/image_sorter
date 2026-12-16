use crate::project::{Error, Group, ImportSettings, Item, Panel, Project, storage};
use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

struct Snapshot {
    project: Project,
    path: Vec<usize>,
}

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lane {
    Ordered,
    Pending,
    Excluded,
}

impl Lane {
    fn panel(self, path: &[usize]) -> Panel<'_> {
        match self {
            Self::Ordered => Panel::Ordered(path),
            Self::Pending => Panel::Pending,
            Self::Excluded => Panel::Excluded,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Source(pub Lane, pub usize);

#[derive(Clone, Copy)]
pub enum Target {
    Gap(Lane, usize),
    Center(usize),
    Parent,
}

pub enum Tile<'a> {
    File(&'a str),
    Folder(&'a Group),
}

pub struct Board {
    pub dir: PathBuf,
    pub project: Project,
    pub path: Vec<usize>,
    pub missing: HashSet<String>,
    pub dirty: bool,
    pub new_files: HashSet<String>,
    pub focus: Option<Source>,
    pub reveal: bool,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    saved: Option<Vec<u8>>,
    pub deadline: Option<Instant>,
}

impl Board {
    pub fn open(
        dir: PathBuf,
        defaults: ImportSettings,
        override_import: bool,
    ) -> Result<Self, Error> {
        let saved = storage::previous(&dir)?;
        let mut project = match &saved {
            Some(data) => Project::from_json(data)?,
            None => {
                let mut p = Project::default();
                p.import_settings = defaults;
                p
            }
        };
        let overridden = override_import && project.import_settings != defaults;
        if overridden {
            project.import_settings = defaults;
        }
        let changes = project.refresh(&dir)?;
        let dirty = overridden || !changes.added.is_empty();
        let reveal = saved.is_some() && !changes.added.is_empty();
        let first = if project.import_settings.prepend {
            0
        } else {
            project.pending().len() - changes.added.len()
        };
        Ok(Self {
            dir,
            project,
            path: vec![],
            missing: changes.missing.into_iter().collect(),
            dirty,
            new_files: changes.added.into_iter().collect(),
            focus: reveal.then_some(Source(Lane::Pending, first)),
            reveal,
            undo: VecDeque::new(),
            redo: vec![],
            saved,
            deadline: dirty.then(|| Instant::now() + Duration::from_secs(3)),
        })
    }

    pub fn refresh(&mut self) -> Result<(), Error> {
        let changes = self.project.refresh(&self.dir)?;
        self.missing = changes.missing.into_iter().collect();
        self.new_files = changes.added.iter().cloned().collect();
        if !self.new_files.is_empty() {
            // 同步本批新增项，撤销编辑时不能丢失刷新后导入的图片。
            for snapshot in self.undo.iter_mut().chain(&mut self.redo) {
                snapshot
                    .project
                    .add_pending(&changes.added, self.project.import_settings.prepend);
            }
            self.focus = None;
            self.changed();
        }
        Ok(())
    }

    pub fn save(&mut self) -> Result<(), Error> {
        self.deadline = None;
        self.saved = Some(
            self.project
                .write_record(&self.dir, Some(self.saved.as_deref()))?,
        );
        self.dirty = false;
        Ok(())
    }

    pub fn changed(&mut self) {
        self.dirty = true;
        self.deadline = Some(Instant::now() + Duration::from_secs(3));
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            project: self.project.clone(),
            path: self.path.clone(),
        }
    }

    pub fn edit(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let before = self.snapshot();
        operation(self)?;
        if self.project != before.project {
            if self.undo.len() >= 40 {
                self.undo.pop_front();
            }
            self.undo.push_back(before);
            self.redo.clear();
            self.focus = None;
            self.changed();
        }
        Ok(())
    }

    pub fn can_step(&self, redo: bool) -> bool {
        if redo {
            !self.redo.is_empty()
        } else {
            !self.undo.is_empty()
        }
    }

    pub fn step(&mut self, redo: bool) {
        let Some(mut target) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        }) else {
            return;
        };
        if redo {
            self.undo.push_back(self.snapshot());
        } else {
            self.redo.push(self.snapshot());
        }
        target.project.import_settings = self.project.import_settings;
        target.project.export_pattern = self.project.export_pattern.clone();
        self.project = target.project;
        self.path = target.path;
        self.focus = None;
        self.changed();
        self.dirty = serde_json::to_vec_pretty(&self.project).ok() != self.saved;
    }

    pub fn current(&self) -> &[Item] {
        let mut items = self.project.ordered();
        for &i in &self.path {
            let Item::Group(group) = &items[i] else {
                unreachable!("invalid group path")
            };
            items = &group.children;
        }
        items
    }

    pub fn len(&self, lane: Lane) -> usize {
        match lane {
            Lane::Ordered => self.current().len(),
            Lane::Pending => self.project.pending().len(),
            Lane::Excluded => self.project.excluded().len(),
        }
    }

    pub fn tile(&self, Source(lane, i): Source) -> Tile<'_> {
        match lane {
            Lane::Ordered => match &self.current()[i] {
                Item::Image { file } => Tile::File(file),
                Item::Group(g) => Tile::Folder(g),
            },
            Lane::Pending => Tile::File(&self.project.pending()[i]),
            Lane::Excluded => Tile::File(&self.project.excluded()[i]),
        }
    }

    pub fn place(&mut self, source: Source, target: Target) -> Result<(), Error> {
        self.edit(|b| b.apply_move(source, target))
    }

    fn apply_move(&mut self, Source(lane, i): Source, target: Target) -> Result<(), Error> {
        let last = self.current().len() == 1;
        let from = lane.panel(&self.path);
        let ordered = Panel::Ordered(&self.path);
        match target {
            Target::Gap(to, slot) => {
                let at = slot - usize::from(lane == to && i < slot);
                if lane == to && i == at {
                    return Ok(());
                }
                self.project.move_item(from, i, to.panel(&self.path), at)?;
            }
            Target::Center(j) => {
                if lane == Lane::Ordered && i == j {
                    return Ok(());
                }
                match &self.current()[j] {
                    Item::Group(g) => {
                        let mut child = self.path.clone();
                        child.push(j);
                        self.project.move_item(
                            from,
                            i,
                            Panel::Ordered(&child),
                            g.children.len(),
                        )?;
                    }
                    Item::Image { .. } => {
                        // 将拖入项排到目标之后。只有合并成功时才提交这两步编辑。
                        let mut next = self.project.clone();
                        let first = j - usize::from(lane == Lane::Ordered && i < j);
                        next.move_item(from, i, ordered, first + 1)?;
                        next.group(&self.path, first..first + 2, format!("Group {}", j + 1))?;
                        self.project = next;
                    }
                }
            }
            Target::Parent => {
                let (&group, parent) = self.path.split_last().ok_or(Error::Position)?;
                self.project
                    .move_item(from, i, Panel::Ordered(parent), group + 1)?;
                self.path.pop();
            }
        }
        // 移走最后一个子项可能连带删除多层空组，不能沿用旧下标。
        if last
            && lane == Lane::Ordered
            && matches!(target, Target::Gap(Lane::Pending | Lane::Excluded, _))
        {
            self.path.clear();
        }
        Ok(())
    }
}

impl Board {
    pub fn group_name(&self) -> &str {
        let mut items = self.project.ordered();
        let mut name = "";
        for &i in &self.path {
            let Item::Group(g) = &items[i] else { break };
            name = &g.name;
            items = &g.children;
        }
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Lane::*;
    use Target::*;

    fn fixture() -> (tempfile::TempDir, Board) {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let board = Board::open(dir.path().into(), Default::default(), false).unwrap();
        (dir, board)
    }

    #[test]
    fn drag_save_and_reopen_with_new_and_missing_files() {
        let (dir, mut b) = fixture();
        b.place(Source(Pending, 1), Gap(Ordered, 0)).unwrap();
        b.place(Source(Pending, 0), Center(0)).unwrap();
        b.place(Source(Pending, 0), Center(0)).unwrap();
        b.place(Source(Pending, 0), Gap(Excluded, 0)).unwrap();
        b.project.save(&b.dir).unwrap();
        std::fs::rename(dir.path().join("b.jpg"), dir.path().join("new.jpg")).unwrap();
        let mut reopened = Board::open(b.dir.clone(), Default::default(), false).unwrap();
        assert_eq!(reopened.project.ordered(), b.project.ordered());
        assert_eq!(reopened.project.excluded(), ["d.jpg"]);
        assert_eq!(reopened.project.pending(), ["new.jpg"]);
        assert!(reopened.missing.contains("b.jpg"));
        reopened.path.push(0);
        assert!(matches!(
            reopened.tile(Source(Ordered, 0)),
            Tile::File("b.jpg")
        ));
        reopened.place(Source(Ordered, 0), Parent).unwrap();
        assert!(reopened.path.is_empty());
        assert!(matches!(
            reopened.tile(Source(Ordered, 1)),
            Tile::File("b.jpg")
        ));
    }

    #[test]
    fn reorder_and_group_forward_then_remove_last_child() {
        let (_dir, mut b) = fixture();
        for i in 0..4 {
            b.place(Source(Pending, 0), Gap(Ordered, i)).unwrap();
        }
        b.place(Source(Ordered, 0), Gap(Ordered, 3)).unwrap();
        assert!(matches!(b.tile(Source(Ordered, 2)), Tile::File("a.jpg")));
        b.place(Source(Ordered, 0), Center(1)).unwrap();
        b.path.push(0);
        assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("c.jpg")));
        assert!(matches!(b.tile(Source(Ordered, 1)), Tile::File("b.jpg")));
        for _ in 0..2 {
            b.place(Source(Ordered, 0), Gap(Pending, 0)).unwrap();
        }
        assert!(b.path.is_empty());
        assert_eq!(b.project.pending(), ["b.jpg", "c.jpg"]);
        assert_eq!(b.current().len(), 2);
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;
    use std::fs;

    #[test]
    fn refresh_preserves_history_and_new_files() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["x2.jpg", "x10.jpg"] {
            fs::write(dir.path().join(name), []).unwrap();
        }
        let mut b = Board::open(dir.path().into(), Default::default(), false).unwrap();
        b.save().unwrap();
        b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
            .unwrap();
        b.step(false);
        assert!(!b.dirty);
        b.step(true);
        assert_eq!(b.current().len(), 1);
        fs::write(dir.path().join("new.png"), []).unwrap();
        b.refresh().unwrap();
        b.step(false);
        assert_eq!(b.project.pending(), ["x2.jpg", "x10.jpg", "new.png"]);
        b.step(true);
        assert_eq!(b.project.pending(), ["x10.jpg", "new.png"]);
        b.step(false);
        b.edit(|b| {
            b.project.sort_pending(&b.dir, Default::default());
            Ok(())
        })
        .unwrap();
        assert!(!b.can_step(true));
        b.step(false);
        assert_eq!(b.project.pending(), ["x2.jpg", "x10.jpg", "new.png"]);
    }

    #[test]
    fn external_change_blocks_save_and_preserves_disk() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.png"), []).unwrap();
        let mut b = Board::open(dir.path().into(), Default::default(), false).unwrap();
        b.save().unwrap();
        b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
            .unwrap();
        Project::default().save(dir.path()).unwrap();
        assert!(b.save().is_err());
        assert!(b.dirty);
        assert!(b.deadline.is_none());
        assert_eq!(Project::load(dir.path()).unwrap(), Project::default());
    }

    #[test]
    fn override_saved_order_once() {
        let dir = tempfile::tempdir().unwrap();
        Project::default().save(dir.path()).unwrap();
        for name in ["x2.jpg", "x10.jpg"] {
            fs::write(dir.path().join(name), []).unwrap();
        }
        let settings = ImportSettings {
            descending: true,
            ..Default::default()
        };
        let normal = Board::open(dir.path().into(), settings, false).unwrap();
        let custom = Board::open(dir.path().into(), settings, true).unwrap();
        assert_eq!(normal.project.pending(), ["x2.jpg", "x10.jpg"]);
        assert_eq!(custom.project.pending(), ["x10.jpg", "x2.jpg"]);
    }
}
