//! 把拖放、成组和重排命令转换成一次编辑，同时更新选择、焦点和分组路径。
use super::{AlbumEdit, Board, Lane, Record, Source, Target};
use crate::editor::selection::Selection;
use crate::project::{AlbumSource, Error, ImportSettings, Item, Panel, Project, ProjectKind};
use std::collections::HashSet;

impl Board {
    pub(in crate::editor) fn change_archive(
        &mut self,
        indices: &[usize],
        restore: bool,
    ) -> Result<(), Error> {
        self.edit(|b| {
            let start = b.project.excluded().len();
            if restore {
                b.project.restore_archived(indices)?;
                b.reveal_unfiltered();
                b.selection
                    .replace(Lane::Excluded, start..b.project.excluded().len());
                b.focus = Some(Source(Lane::Excluded, start));
                b.reveal = true;
            } else {
                b.project.archive_excluded(indices)?;
                // 已知归档下标严格递增，直接调整原下标，不复制整批路径。
                let adjusted = |i| indices.binary_search(&i).err().map(|removed| i - removed);
                if b.selection.lane() == Some(Lane::Excluded) {
                    let mapping: Vec<_> = (0..start).map(adjusted).collect();
                    b.selection.remap(Lane::Excluded, &mapping);
                }
                if let Some(Source(Lane::Excluded, i)) = b.focus {
                    b.focus = adjusted(i).map(|idx| Source(Lane::Excluded, idx));
                }
            }
            Ok(())
        })
    }

    pub fn ungroup(&mut self) -> Result<(), Error> {
        self.edit(|b| {
            let (&i, parent) = b.path.split_last().ok_or(Error::Position)?;
            b.project.ungroup(parent, i)?;
            b.path.pop();
            b.selection.clear();
            b.focus = Some(Source(Lane::Ordered, i));
            b.reveal = true;
            Ok(())
        })
    }

    pub(in crate::editor) fn ungroup_card(&mut self, index: usize) -> Result<(), Error> {
        self.edit(|b| {
            let Some(Item::Group(group)) = b.current().get(index) else {
                return Err(Error::Position);
            };
            let count = group.children.len();
            b.project.ungroup(&b.path, index)?;
            b.selection.replace(Lane::Ordered, index..index + count);
            b.focus = Some(Source(Lane::Ordered, index));
            b.reveal = true;
            Ok(())
        })
    }

    pub(in crate::editor) fn sort_pending(&mut self, order: ImportSettings) -> Result<(), Error> {
        self.edit(|b| {
            b.project.sort_pending(&b.dir, order);
            if b.selection.lane() == Some(Lane::Pending) {
                b.selection.clear();
            }
            b.focus = None;
            Ok(())
        })
    }

    fn next_group_name(&self) -> String {
        let used: HashSet<_> = self
            .current()
            .iter()
            .filter_map(|item| match item {
                Item::Group(g) => Some(g.name.as_str()),
                _ => None,
            })
            .collect();
        (1..)
            .map(|i| format!("Group_{i}"))
            .find(|name| !used.contains(name.as_str()))
            .unwrap()
    }

    pub fn group_at(&mut self, i: usize) -> Result<(), Error> {
        self.edit(|b| {
            let indices = b.selection.items_for(Source(Lane::Ordered, i));
            b.project
                .group_items(&b.path, &indices, b.next_group_name())?;
            b.selection.replace(Lane::Ordered, [indices[0]]);
            b.focus = Some(Source(Lane::Ordered, indices[0]));
            b.reveal = true;
            Ok(())
        })
    }

    pub fn ungroup_pending(&mut self, index: usize) -> Result<(), Error> {
        self.edit(|b| {
            let Some(Item::Group(g)) = b.project.pending().get(index) else {
                return Err(Error::Position);
            };
            let count = g.children.len();
            b.project.ungroup_pending(index)?;
            b.selection.replace(Lane::Pending, index..index + count);
            b.focus = Some(Source(Lane::Pending, index));
            b.reveal = true;
            Ok(())
        })
    }

    pub fn place(&mut self, source: Source, target: Target) -> Result<(), Error> {
        self.edit(|b| b.apply_move(source, target))
    }

    // 转出最后一项前先找有其他子项的最近祖先。删除后，同一索引可能已是相邻组。
    pub(super) fn surviving_parent_depth(&self) -> usize {
        let mut items = self.project.ordered();
        let mut depth = 0;
        for (level, &i) in self.path.iter().enumerate() {
            if items.len() > 1 {
                depth = level;
            }
            let Item::Group(g) = &items[i] else {
                unreachable!("invalid group path")
            };
            items = &g.children;
        }
        depth
    }

    fn apply_move(&mut self, source: Source, target: Target) -> Result<(), Error> {
        let Source(lane, _) = source;
        let selected = self.selection.contains(source);
        let indices = self.selection.items_for(source);
        let count = indices.len();
        let empties_group =
            lane == Lane::Ordered && !self.path.is_empty() && count == self.current().len();
        let from = lane.panel(&self.path);
        let mut focus = None;
        let mut selection = Selection::default();

        // 拖到选中项（包括拖动源）按该占位收拢，不能把选中项同时当作成组目标。
        let target = match target {
            Target::Center(j) if lane == Lane::Ordered && indices.binary_search(&j).is_ok() => {
                Target::Gap(lane, j)
            }
            other => other,
        };
        match target {
            Target::Gap(to, slot) => {
                let mut at = slot;
                if lane == to {
                    at -= indices.partition_point(|&i| i < slot);
                    if at == indices[0] && indices[count - 1] == at + count - 1 {
                        return Ok(());
                    }
                }
                let fallback =
                    (empties_group && to != Lane::Ordered).then(|| self.surviving_parent_depth());
                self.project
                    .move_items(from, &indices, to.panel(&self.path), at)?;
                if let Some(depth) = fallback {
                    self.path.truncate(depth);
                }
                if selected {
                    selection.replace(to, at..at + count);
                }
            }
            Target::Center(j) => {
                let at = if lane == Lane::Ordered {
                    j - indices.partition_point(|&i| i < j)
                } else {
                    j
                };
                match self.current().get(j).ok_or(Error::Position)? {
                    Item::Group(g) => {
                        let mut child = self.path.clone();
                        child.push(j);
                        self.project.move_items(
                            from,
                            &indices,
                            Panel::Ordered(&child),
                            g.children.len(),
                        )?;
                    }
                    Item::Image { .. } => {
                        self.project.group_with_image(
                            from,
                            &indices,
                            &self.path,
                            at,
                            self.next_group_name(),
                        )?;
                        if selected {
                            selection.replace(Lane::Ordered, [at]);
                        }
                    }
                }
                focus = Some(Source(Lane::Ordered, at));
            }
            Target::Parent => {
                let (&group, parent) = self.path.split_last().ok_or(Error::Position)?;
                self.project
                    .move_items(from, &indices, Panel::Ordered(parent), group + 1)?;
                // 空组删除后，刚移出的项目从该组原来的位置开始。
                if empties_group {
                    focus = Some(Source(Lane::Ordered, group));
                    self.path.pop();
                    if selected {
                        selection.replace(Lane::Ordered, group..group + count);
                    }
                }
            }
        }
        self.selection = selection;
        self.focus = focus;
        self.reveal = focus.is_some();
        Ok(())
    }
}

impl Board {
    // 右键选中项时使用整个选择，未选中时只使用指针下的卡片。
    pub(in crate::editor) fn album_items(&self, source: Option<Source>) -> Vec<Item> {
        let (lane, indices) = match source {
            Some(src) => (src.0, self.selection.items_for(src)),
            None => {
                let Some(lane) = self.selection.lane() else {
                    return Vec::new();
                };
                (lane, self.selection.indices().collect())
            }
        };
        indices
            .into_iter()
            .map(|index| match self.tile(Source(lane, index)) {
                super::Tile::File(path) => Item::Image {
                    file: path.to_owned(),
                },
                super::Tile::Folder(group) => Item::Group(group.clone()),
            })
            .collect()
    }

    pub(in crate::editor) fn append_members(
        &mut self,
        source: AlbumSource,
        before: &Project,
        next: &Project,
        missing: &HashSet<String>,
    ) -> Result<(), Error> {
        let Record::Named(record) = &self.record else {
            return Err(Error::Position);
        };
        if self.kind() != ProjectKind::Album(source)
            || self.project != *before
            || next.pending().len() <= before.pending().len()
        {
            return Err(Error::Position);
        }
        record.verify_current()?;
        let start = before.pending().len();
        self.edit(|b| {
            b.project = next.clone();
            b.missing.extend(missing.iter().cloned());
            b.selection
                .replace(Lane::Pending, start..next.pending().len());
            b.focus = Some(Source(Lane::Pending, start));
            b.reveal = true;
            Ok(())
        })?;
        self.undo
            .back_mut()
            .expect("nonempty member addition")
            .album_edit = AlbumEdit::Added;
        Ok(())
    }

    pub(in crate::editor) fn remove_members(
        &mut self,
        paths: HashSet<String>,
    ) -> Result<(), Error> {
        let next = self.project.without_members(self.kind(), &paths)?;
        let missing = self.missing.intersection(&paths).cloned().collect();
        self.edit(|b| {
            b.remap_after_removal(&paths);
            b.project = next;
            b.missing.retain(|f| !paths.contains(f));
            Ok(())
        })?;
        let snapshot = self.undo.back_mut().expect("nonempty member removal");
        snapshot.album_edit = AlbumEdit::Removed;
        snapshot.missing = missing;
        Ok(())
    }
}
