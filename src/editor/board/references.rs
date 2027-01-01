//! 右键与拖入排除区均按当前层的真实下标编辑。每次用户操作只经过一次 Board::edit。
use super::{Board, Error, Lane, Source, Tile};
use crate::project::{ExclusionScope, Item};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::editor) enum ReferenceEdit {
    Duplicate,
    Remove,
    KeepClicked,
}

impl Board {
    pub(in crate::editor) fn resolve_exclusion(
        &mut self,
        source: Source,
        at: usize,
        scope: ExclusionScope,
    ) -> Result<(), Error> {
        let indices = self.selection.items_for(source);
        let (next, inserted) =
            self.project
                .resolve_exclusion(source.0.panel(&self.path), &indices, at, scope)?;
        let selected = self.selection.contains(source);
        self.edit(|b| {
            b.selection.clear();
            b.focus = None;
            b.reveal = false;
            if scope == ExclusionScope::AllPositions {
                // Pending 的操作也可能清空 Ordered 的当前组或前面的同名兄弟组。
                if !b.path.is_empty() {
                    let removed = next.excluded()[inserted.clone()].iter().cloned().collect();
                    b.remap_after_removal(&removed);
                }
            } else if source.0 == Lane::Ordered && indices.len() == b.current().len() {
                b.path.truncate(b.surviving_parent_depth());
            }
            b.project = next;
            if selected && !inserted.is_empty() {
                b.selection.replace(Lane::Excluded, inserted);
            }
            Ok(())
        })
    }

    pub(in crate::editor) fn same_image_selection(&self, source: Source) -> bool {
        let Tile::File(file) = self.tile(source) else {
            return false;
        };
        self.selection.contains(source)
            && self.selection.len() > 1
            && self
                .selection
                .indices()
                .all(|i| matches!(self.tile(Source(source.0,i)),Tile::File(f) if f == file))
    }

    pub(in crate::editor) fn can_remove_references(&self, source: Source) -> bool {
        fn count<'a>(items: &'a [Item], counts: &mut HashMap<&'a str, usize>) {
            for item in items {
                match item {
                    Item::Image { file } => *counts.entry(file).or_default() += 1,
                    Item::Group(g) => count(&g.children, counts),
                }
            }
        }
        let mut selected = HashMap::new();
        for index in self.selection.items_for(source) {
            match self.tile(Source(source.0, index)) {
                Tile::File(file) => *selected.entry(file).or_default() += 1,
                Tile::Folder(group) => count(&group.children, &mut selected),
            }
        }
        selected
            .into_iter()
            .all(|(file, n)| self.reference_count(file) > n)
    }

    pub(in crate::editor) fn edit_references(
        &mut self,
        source: Source,
        edit: ReferenceEdit,
    ) -> Result<(), Error> {
        let Source(lane, clicked) = source;
        let mut indices = self.selection.items_for(source);
        if edit == ReferenceEdit::KeepClicked {
            if !self.same_image_selection(source) {
                return Err(Error::Position);
            }
            indices.retain(|&i| i != clicked);
        }
        self.edit(|b| {
            let panel = lane.panel(&b.path);
            if edit == ReferenceEdit::Duplicate {
                let copies = b.project.duplicate_references(panel, &indices)?;
                b.focus = Some(Source(lane, copies.start));
                b.selection.replace(lane, copies);
            } else {
                let count = b.len(lane);
                let fallback =
                    (lane == Lane::Ordered && !b.path.is_empty() && count == indices.len())
                        .then(|| b.surviving_parent_depth());
                b.project.remove_references(panel, &indices)?;
                if let Some(depth) = fallback {
                    b.path.truncate(depth);
                }
                if edit == ReferenceEdit::KeepClicked {
                    let kept = clicked - indices.partition_point(|&i| i < clicked);
                    b.selection.replace(lane, [kept]);
                    b.focus = Some(Source(lane, kept));
                } else {
                    let mut removed = indices.into_iter().peekable();
                    let mut next = 0;
                    let map: Vec<_> = (0..count)
                        .map(|i| {
                            if removed.next_if_eq(&i).is_some() {
                                None
                            } else {
                                next += 1;
                                Some(next - 1)
                            }
                        })
                        .collect();
                    b.selection.remap(lane, &map);
                    if let Some(Source(l, i)) = b.focus
                        && l == lane
                    {
                        b.focus = map[i].map(|index| Source(l, index));
                    }
                }
            }
            b.reveal = b.focus.is_some();
            Ok(())
        })
    }
}
