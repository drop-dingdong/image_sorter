//! 只读的资源与位置视图。索引借用一次排列快照，不缓存到工程或撤销栈。
//! 磁盘版本和路径唯一性仍由 Project::files 严格校验。
use super::{Error, Item, Project, Result, scan};
use indexmap::IndexMap;
use std::{path::Path, sync::Arc};

/// 桌面资源由同一图片根目录和区分大小写的相对路径识别。调用方传入工作区使用的根目录。
/// 不解析符号链接，不检查文件是否存在，不使用工程 ID、显示名或文件内容。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ResourceId<'a> {
    pub image_root: &'a Path,
    pub relative_path: &'a str,
}

/// 图片所在面板。暂存组内的图片仍属于 Pending。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Lane {
    Ordered,
    Pending,
    Excluded,
    /// 独立归档清单中的位置，不是可拖放的面板。
    Archived,
}

/// 单张图片在一次排列快照中的位置。组路径和末级下标都从 0 开始。
/// 编辑可能改变相同下标的含义，不能作为持久身份使用。
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ImagePosition {
    pub lane: Lane,
    pub parent: Arc<[usize]>,
    pub index: usize,
}

impl ImagePosition {
    pub fn indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.parent.iter().copied().chain([self.index])
    }
}

/// 同目录内每个资源的全部出现位置。资源按首次出现顺序排列，位置按面板显示顺序排列。
pub struct ReferenceIndex<'a> {
    image_root: &'a Path,
    by_path: IndexMap<&'a str, Vec<ImagePosition>>,
    occurrences: usize,
}

impl<'a> ReferenceIndex<'a> {
    /// 在内存中检查候选排列，允许 Ordered 和 Pending 重复使用同一资源。
    /// Excluded 中每个资源只能出现一次，且不能与前两个面板共用。
    /// 不读取图片，也不改变工程文件的格式或校验规则。
    pub fn from_panels(
        image_root: &'a Path,
        ordered: &'a [Item],
        pending: &'a [Item],
        excluded: &'a [String],
    ) -> Result<Self> {
        Self::build(image_root, ordered, pending, excluded, &[])
    }

    fn build(
        image_root: &'a Path,
        ordered: &'a [Item],
        pending: &'a [Item],
        excluded: &'a [String],
        archived: &'a [String],
    ) -> Result<Self> {
        let mut index = Self {
            image_root,
            by_path: IndexMap::new(),
            occurrences: 0,
        };
        visit_panels(ordered, pending, excluded, archived, |file, position, _| {
            if !scan::valid_image_path(file) {
                return Err(Error::File(file.into()));
            }
            let positions = index
                .by_path
                .entry(file)
                .or_insert_with(|| Vec::with_capacity(1));
            if matches!(position.lane, Lane::Excluded | Lane::Archived) && !positions.is_empty() {
                return Err(Error::Duplicate(file.into()));
            }
            positions.push(position);
            index.occurrences += 1;
            Ok(())
        })?;
        Ok(index)
    }

    /// 独立资源数，含排除、归档和文件已缺失的资源。
    pub fn resource_count(&self) -> usize {
        self.by_path.len()
    }

    /// 图片出现的总次数，不计组容器。
    pub fn occurrence_count(&self) -> usize {
        self.occurrences
    }

    pub fn resources(&self) -> impl Iterator<Item = ResourceId<'a>> + '_ {
        self.by_path.keys().map(|&relative_path| ResourceId {
            image_root: self.image_root,
            relative_path,
        })
    }

    /// 其他图片根目录中的同名文件在此排列内没有位置。
    pub fn positions(&self, resource: ResourceId<'_>) -> &[ImagePosition] {
        if resource.image_root != self.image_root {
            return &[];
        }
        self.by_path
            .get(resource.relative_path)
            .map_or(&[], Vec::as_slice)
    }
}

impl Project {
    /// 按需构建只读索引。根目录应与打开工程时使用的图片根目录一致。
    pub fn references<'a>(&'a self, image_root: &'a Path) -> Result<ReferenceIndex<'a>> {
        ReferenceIndex::build(
            image_root,
            self.ordered(),
            self.pending(),
            self.excluded(),
            self.archived(),
        )
    }

    /// 按位置解析当前排列中的路径。越界、指向组或在 Excluded / Archived 中嵌套均返回 None。
    pub fn file_at(&self, position: &ImagePosition) -> Option<&str> {
        self.file_in(position.lane, &position.parent, position.index)
    }

    pub(crate) fn file_in(&self, lane: Lane, parent: &[usize], index: usize) -> Option<&str> {
        let mut items = match lane {
            Lane::Ordered => self.ordered(),
            Lane::Pending => self.pending(),
            Lane::Excluded if parent.is_empty() => {
                return self.excluded().get(index).map(String::as_str);
            }
            Lane::Archived if parent.is_empty() => {
                return self.archived().get(index).map(String::as_str);
            }
            Lane::Excluded | Lane::Archived => return None,
        };
        for &i in parent {
            let Item::Group(group) = items.get(i)? else {
                return None;
            };
            items = &group.children;
        }
        match items.get(index)? {
            Item::Image { file } => Some(file),
            Item::Group(_) => None,
        }
    }

    // 相册覆盖和引用查询需包含归档，普通面板的查找和维护仅遍历三面板。
    pub(crate) fn visit_members<'a>(
        &'a self,
        visit: impl FnMut(&'a str, ImagePosition, &[&'a str]) -> Result<()>,
    ) -> Result<()> {
        visit_panels(
            self.ordered(),
            self.pending(),
            self.excluded(),
            self.archived(),
            visit,
        )
    }

    pub(crate) fn visit_images<'a>(
        &'a self,
        lane: Option<Lane>,
        visit: impl FnMut(&'a str, ImagePosition, &[&'a str]) -> Result<()>,
    ) -> Result<()> {
        match lane {
            None => visit_panels(self.ordered(), self.pending(), self.excluded(), &[], visit),
            Some(Lane::Ordered) => visit_panels(self.ordered(), &[], &[], &[], visit),
            Some(Lane::Pending) => visit_panels(&[], self.pending(), &[], &[], visit),
            Some(Lane::Excluded) => visit_panels(&[], &[], self.excluded(), &[], visit),
            Some(Lane::Archived) => visit_panels(&[], &[], &[], self.archived(), visit),
        }
    }
}

fn visit_panels<'a>(
    ordered: &'a [Item],
    pending: &'a [Item],
    excluded: &'a [String],
    archived: &'a [String],
    mut visit: impl FnMut(&'a str, ImagePosition, &[&'a str]) -> Result<()>,
) -> Result<()> {
    fn walk<'a>(
        items: &'a [Item],
        lane: Lane,
        parent: &Arc<[usize]>,
        names: &mut Vec<&'a str>,
        visit: &mut impl FnMut(&'a str, ImagePosition, &[&'a str]) -> Result<()>,
    ) -> Result<()> {
        for (index, item) in items.iter().enumerate() {
            match item {
                Item::Image { file } => visit(
                    file,
                    ImagePosition {
                        lane,
                        parent: parent.clone(),
                        index,
                    },
                    names,
                )?,
                Item::Group(group) => {
                    group.validate_at_depth(parent.len())?;
                    let path = parent.iter().copied().chain([index]).collect();
                    names.push(&group.name);
                    walk(&group.children, lane, &path, names, visit)?;
                    names.pop();
                }
            }
        }
        Ok(())
    }

    let root = Arc::default();
    let mut names = Vec::new();
    walk(ordered, Lane::Ordered, &root, &mut names, &mut visit)?;
    walk(pending, Lane::Pending, &root, &mut names, &mut visit)?;
    for (lane, files) in [(Lane::Excluded, excluded), (Lane::Archived, archived)] {
        for (index, file) in files.iter().enumerate() {
            visit(
                file,
                ImagePosition {
                    lane,
                    parent: root.clone(),
                    index,
                },
                &[],
            )?;
        }
    }
    Ok(())
}
