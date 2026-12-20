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
pub use scan::{Changes, ScanOptions};
pub(crate) use scan::{Insertions, ScanPlan, ScanProgress, regular_source};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ops::Range;
pub use storage::RECORD;
pub(crate) const MAX_VERSION: u64 = 4;
pub const MAX_GROUP_DEPTH: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("不支持工程版本 {0}")]
    Version(u64),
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
    #[serde(with = "storage::pending")]
    pending: Vec<Item>,
    excluded: Vec<String>,
    #[serde(default, skip_serializing_if = "ImportSettings::is_default")]
    pub import_settings: ImportSettings,
    pub export_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recursion: Option<ScanOptions>,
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
            recursion: None,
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
    pub fn pending(&self) -> &[Item] {
        &self.pending
    }
    pub fn excluded(&self) -> &[String] {
        &self.excluded
    }

    // 旧程序遇到版本 4 会提示升级，避免把新格式当作记录损坏并建议恢复旧备份。
    fn record_version(&self, extended: bool) -> u32 {
        if extended {
            4
        } else if self.recursion.is_some() {
            3
        } else if self.pending.iter().any(|i| matches!(i, Item::Group(_))) {
            2
        } else {
            1
        }
    }

    fn files(&self) -> Result<BTreeSet<&str>> {
        fn collect<'a>(items: &'a [Item], depth: usize, files: &mut Vec<&'a str>) -> Result<()> {
            for item in items {
                match item {
                    Item::Image { file } => files.push(file),
                    Item::Group(group) => {
                        if depth >= MAX_GROUP_DEPTH
                            || group.name.trim().is_empty()
                            || group.children.is_empty()
                        {
                            return Err(Error::Group);
                        }
                        collect(&group.children, depth + 1, files)?;
                    }
                }
            }
            Ok(())
        }
        if self.version != self.record_version(self.version == 4) {
            return Err(Error::Version(self.version.into()));
        }
        self.scan_options().validate()?;
        let mut files = vec![];
        collect(&self.ordered, 0, &mut files)?;
        collect(&self.pending, 0, &mut files)?;
        let mut unique = BTreeSet::new();
        let mut extended = false;
        for file in files
            .into_iter()
            .chain(self.excluded.iter().map(String::as_str))
        {
            if (self.recursion.is_none() && file.contains('/')) || !scan::valid_image_path(file) {
                return Err(Error::File(file.into()));
            }
            extended |= scan::extended(file);
            if !unique.insert(file) {
                return Err(Error::Duplicate(file.into()));
            }
        }
        if extended != (self.version == 4) {
            return Err(Error::Version(self.version.into()));
        }
        Ok(unique)
    }

    // 在副本上完成整次编辑，路径越界、循环嵌套等错误不影响原工程。
    fn edit(&mut self, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let mut next = self.clone();
        change(&mut next)?;
        prune(&mut next.ordered);
        next.version = next.record_version(self.version == 4);
        next.files()?;
        *self = next;
        Ok(())
    }

    // 每个来源列表只遍历一次，避免逐项 remove 引起的反复搬移及下标漂移。
    fn take_items(&mut self, from: Panel, indices: &[usize]) -> Result<Vec<Item>> {
        fn extract<T>(list: &mut Vec<T>, indices: &[usize]) -> Result<Vec<T>> {
            if indices.is_empty()
                || indices[indices.len() - 1] >= list.len()
                || indices.windows(2).any(|w| w[0] >= w[1])
            {
                return Err(Error::Position);
            }
            let mut selected = indices.iter().copied().peekable();
            let mut i = 0;
            Ok(list
                .extract_if(.., |_| {
                    let take = selected.next_if_eq(&i).is_some();
                    i += 1;
                    take
                })
                .collect())
        }
        let files = match from {
            Panel::Ordered(path) => return extract(children(&mut self.ordered, path)?, indices),
            Panel::Pending => return extract(&mut self.pending, indices),
            Panel::Excluded => &mut self.excluded,
        };
        Ok(extract(files, indices)?
            .into_iter()
            .map(|file| Item::Image { file })
            .collect())
    }

    /// 两条组路径均按移动前的树指定。目标下标为移除源项后的插入位置。
    pub fn move_item(&mut self, from: Panel, index: usize, to: Panel, at: usize) -> Result<()> {
        self.move_items(from, &[index], to, at)
    }

    /// 按来源列表的顺序整体移动，indices 必须严格递增。非法目标会取消整次操作。
    pub fn move_items(
        &mut self,
        from: Panel,
        indices: &[usize],
        to: Panel,
        at: usize,
    ) -> Result<()> {
        self.edit(|p| {
            let moved = p.take_items(from, indices)?;
            let list = match to {
                Panel::Ordered(path) => {
                    let mut path = path.to_vec();
                    if let Panel::Ordered(parent) = from
                        && path.starts_with(parent)
                        && let Some(branch) = path.get_mut(parent.len())
                    {
                        // 目标不能是被移动的组或其后代。
                        match indices.binary_search(branch) {
                            Ok(_) => return Err(Error::Position),
                            Err(before) => *branch -= before,
                        }
                    }
                    children(&mut p.ordered, &path)?
                }
                Panel::Pending => &mut p.pending,
                Panel::Excluded => {
                    if at > p.excluded.len() {
                        return Err(Error::Position);
                    }
                    let files = moved
                        .into_iter()
                        .map(|item| match item {
                            Item::Image { file } => Ok(file),
                            Item::Group(_) => Err(Error::Position),
                        })
                        .collect::<Result<Vec<_>>>()?;
                    p.excluded.splice(at..at, files);
                    return Ok(());
                }
            };
            if at > list.len() {
                return Err(Error::Position);
            }
            list.splice(at..at, moved);
            Ok(())
        })
    }

    /// 将同一层中不连续的项目放入一个组，新组占用首个被选项目的位置。
    pub fn group_items(&mut self, parent: &[usize], indices: &[usize], name: String) -> Result<()> {
        self.edit(|p| {
            let items = p.take_items(Panel::Ordered(parent), indices)?;
            children(&mut p.ordered, parent)?.insert(
                indices[0],
                Item::Group(Group {
                    name,
                    children: items,
                }),
            );
            Ok(())
        })
    }

    /// 将同层或其他面板的项目拖到某张图片上。目标图片排在组内第一位。
    pub(crate) fn group_with_image(
        &mut self,
        from: Panel,
        indices: &[usize],
        parent: &[usize],
        at: usize,
        name: String,
    ) -> Result<()> {
        self.edit(|p| {
            if matches!(from, Panel::Ordered(path) if path != parent) {
                return Err(Error::Position);
            }
            let mut moved = p.take_items(from, indices)?;
            let target = children(&mut p.ordered, parent)?;
            if !matches!(target.get(at), Some(Item::Image { .. })) {
                return Err(Error::Position);
            }
            moved.insert(0, target.remove(at));
            target.insert(
                at,
                Item::Group(Group {
                    name,
                    children: moved,
                }),
            );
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
        self.edit(|p| Self::expand_group(children(&mut p.ordered, parent)?, index))
    }

    /// 在原位解开暂存组的一层，保留其子组。
    pub fn ungroup_pending(&mut self, index: usize) -> Result<()> {
        self.edit(|p| Self::expand_group(&mut p.pending, index))
    }

    fn expand_group(items: &mut Vec<Item>, index: usize) -> Result<()> {
        if index >= items.len() {
            return Err(Error::Position);
        }
        let Item::Group(group) = items.remove(index) else {
            return Err(Error::Position);
        };
        items.splice(index..index, group.children);
        Ok(())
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
