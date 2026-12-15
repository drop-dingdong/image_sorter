use crate::project::{Error, Group, Item, Panel, Project};
use std::collections::HashSet;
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
    pub preview: Option<String>,
}

impl Board {
    pub fn open(dir: PathBuf) -> Result<Self, Error> {
        let (project, changes) = Project::open(&dir)?;
        Ok(Self {
            dir,
            project,
            path: vec![],
            missing: changes.missing.into_iter().collect(),
            dirty: !changes.added.is_empty(),
            preview: None,
        })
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

    pub fn place(&mut self, Source(lane, i): Source, target: Target) -> Result<(), Error> {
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
        self.dirty = true;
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
        let board = Board::open(dir.path().into()).unwrap();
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
        let mut reopened = Board::open(b.dir.clone()).unwrap();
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
