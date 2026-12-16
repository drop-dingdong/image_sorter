//! 图片排序工程。只保存相对文件名和用户的排列，不持有纹理或 GUI 状态。
//!
//! ```
//! use image_sorter::project::{Project, Panel};
//! # let temp = tempfile::tempdir()?;
//! # let dir = temp.path();
//! # std::fs::write(dir.join("first.jpg"), [])?;
//! let (mut project, changes) = Project::open(dir)?;
//! assert_eq!(changes.added, ["first.jpg"]);
//! project.move_item(Panel::Pending, 0, Panel::Ordered(&[]), 0)?;
//! project.save(dir)?;
//! let (reopened, changes) = Project::open(dir)?;
//! assert_eq!(reopened, project);
//! assert!(changes.added.is_empty());
//! # Ok::<(), image_sorter::project::Error>(())
//! ```
pub mod export;
mod scan;
mod sort;
pub use sort::{ImportSettings, SortBy};
pub(crate) mod storage;
pub use scan::Changes;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ops::Range;
pub use storage::RECORD;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("不支持工程版本 {0}")]
    Version(u32),
    #[error("重复的图片记录: {0}")]
    Duplicate(String),
    #[error("无效的图片文件名: {0}")]
    File(String),
    #[error("无效的面板位置或分组操作")]
    Position,
    #[error("组名不能为空，组内须有项目，最多嵌套 32 层")]
    Group,
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Item {
    Image { file: String },
    Group(Group),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub name: String,
    pub children: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    version: u32,
    ordered: Vec<Item>,
    pending: Vec<String>,
    excluded: Vec<String>,
    #[serde(default, skip_serializing_if = "ImportSettings::is_default")]
    pub import_settings: ImportSettings,
    pub export_pattern: Option<String>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            version: 1,
            ordered: vec![],
            pending: vec![],
            excluded: vec![],
            import_settings: ImportSettings::default(),
            export_pattern: None,
        }
    }
}

/// Ordered 中的路径由从根开始的组下标组成，空路径表示顶层。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel<'a> {
    Ordered(&'a [usize]),
    Pending,
    Excluded,
}

fn children<'a>(mut items: &'a mut Vec<Item>, path: &[usize]) -> Result<&'a mut Vec<Item>> {
    for &i in path {
        let Some(Item::Group(group)) = items.get_mut(i) else {
            return Err(Error::Position);
        };
        items = &mut group.children;
    }
    Ok(items)
}

fn prune(items: &mut Vec<Item>) {
    items.retain_mut(|item| match item {
        Item::Image { .. } => true,
        Item::Group(group) => {
            prune(&mut group.children);
            !group.children.is_empty()
        }
    });
}

impl Project {
    pub fn ordered(&self) -> &[Item] {
        &self.ordered
    }
    pub fn pending(&self) -> &[String] {
        &self.pending
    }
    pub fn excluded(&self) -> &[String] {
        &self.excluded
    }

    fn files(&self) -> Result<BTreeSet<&str>> {
        fn collect<'a>(items: &'a [Item], depth: usize, files: &mut Vec<&'a str>) -> Result<()> {
            for item in items {
                match item {
                    Item::Image { file } => files.push(file),
                    Item::Group(group) => {
                        if depth >= 32 || group.name.trim().is_empty() || group.children.is_empty()
                        {
                            return Err(Error::Group);
                        }
                        collect(&group.children, depth + 1, files)?;
                    }
                }
            }
            Ok(())
        }
        if self.version != 1 {
            return Err(Error::Version(self.version));
        }
        let mut files = vec![];
        collect(&self.ordered, 0, &mut files)?;
        let mut unique = BTreeSet::new();
        for file in files.into_iter().chain(
            self.pending
                .iter()
                .chain(&self.excluded)
                .map(String::as_str),
        ) {
            if file.contains(['/', '\\', '\0']) || !scan::supported(std::path::Path::new(file)) {
                return Err(Error::File(file.into()));
            }
            if !unique.insert(file) {
                return Err(Error::Duplicate(file.into()));
            }
        }
        Ok(unique)
    }

    // 在副本上完成整次编辑，路径越界、循环嵌套等错误不影响原工程。
    fn edit(&mut self, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let mut next = self.clone();
        change(&mut next)?;
        prune(&mut next.ordered);
        next.files()?;
        *self = next;
        Ok(())
    }

    fn take(&mut self, from: Panel, index: usize) -> Result<Item> {
        let list = match from {
            Panel::Pending => &mut self.pending,
            Panel::Excluded => &mut self.excluded,
            Panel::Ordered(path) => {
                let items = children(&mut self.ordered, path)?;
                if index >= items.len() {
                    return Err(Error::Position);
                }
                return Ok(items.remove(index));
            }
        };
        if index >= list.len() {
            return Err(Error::Position);
        }
        Ok(Item::Image {
            file: list.remove(index),
        })
    }

    /// 两条组路径均按移动前的树指定。目标下标为移除源项后的插入位置，
    /// 允许等于列表长度。仅已排序区支持整组移动，空组在操作结束时清理。
    pub fn move_item(&mut self, from: Panel, index: usize, to: Panel, at: usize) -> Result<()> {
        self.edit(|p| {
            let item = p.take(from, index)?;
            let list = match to {
                Panel::Ordered(path) => {
                    let mut path = path.to_vec();
                    if let Panel::Ordered(parent) = from
                        && path.starts_with(parent)
                        && let Some(branch) = path.get_mut(parent.len())
                    {
                        match (*branch).cmp(&index) {
                            std::cmp::Ordering::Equal => return Err(Error::Position),
                            std::cmp::Ordering::Greater => *branch -= 1,
                            _ => {}
                        }
                    }
                    let target = children(&mut p.ordered, &path)?;
                    if at > target.len() {
                        return Err(Error::Position);
                    }
                    target.insert(at, item);
                    return Ok(());
                }
                Panel::Pending => &mut p.pending,
                Panel::Excluded => &mut p.excluded,
            };
            let Item::Image { file } = item else {
                return Err(Error::Position);
            };
            if at > list.len() {
                return Err(Error::Position);
            }
            list.insert(at, file);
            Ok(())
        })
    }

    /// 将同一层中连续的项目按原顺序组成一个组。
    pub fn group(&mut self, parent: &[usize], range: Range<usize>, name: String) -> Result<()> {
        self.edit(|p| {
            let items = children(&mut p.ordered, parent)?;
            if range.is_empty() || range.end > items.len() {
                return Err(Error::Position);
            }
            let at = range.start;
            let children = items.drain(range).collect();
            items.insert(at, Item::Group(Group { name, children }));
            Ok(())
        })
    }

    pub fn ungroup(&mut self, parent: &[usize], index: usize) -> Result<()> {
        self.edit(|p| {
            let Item::Group(group) = p.take(Panel::Ordered(parent), index)? else {
                return Err(Error::Position);
            };
            children(&mut p.ordered, parent)?.splice(index..index, group.children);
            Ok(())
        })
    }

    pub fn rename_group(&mut self, path: &[usize], name: String) -> Result<()> {
        let (&index, parent) = path.split_last().ok_or(Error::Position)?;
        self.edit(|p| {
            let Some(Item::Group(group)) = children(&mut p.ordered, parent)?.get_mut(index) else {
                return Err(Error::Position);
            };
            group.name = name;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests;
