//! 复制和移除以同层的卡片下标为单位。只改变出现位置，不增减资源成员。
use super::{Error, Item, Panel, Project, Result, children, prune};
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExclusionScope {
    DraggedOnly,
    AllPositions,
}

impl Project {
    /// 仅在确认后调用。选区外还有引用时可只移除拖入的位置。
    /// 没有剩余引用的图片按拖动前的首次出现顺序各排除一次。
    pub(crate) fn resolve_exclusion(
        &self,
        panel: Panel<'_>,
        indices: &[usize],
        at: usize,
        scope: ExclusionScope,
    ) -> Result<(Self, Range<usize>)> {
        if panel == Panel::Excluded || at > self.excluded.len() {
            return Err(Error::Position);
        }
        let mut next = self.clone();
        let mut paths = indexmap::IndexSet::new();
        for item in next.take_items(panel, indices)? {
            let Item::Image { file } = item else {
                return Err(Error::Position);
            };
            paths.insert(file);
        }
        if matches!(panel, Panel::Ordered(_)) {
            prune(Arc::make_mut(&mut next.ordered));
        }
        match scope {
            ExclusionScope::AllPositions => {
                next.rewrite_active(&paths.iter().cloned().collect(), None)?;
            }
            ExclusionScope::DraggedOnly => {
                let (remaining, _) = next.inspect_paths(true)?;
                paths.retain(|f| !remaining.contains(f.as_str()));
            }
        }
        let inserted = at..at + paths.len();
        if !paths.is_empty() {
            Arc::make_mut(&mut next.excluded).splice(at..at, paths);
        }
        next.version = next.inspect_paths(true)?.1;
        Ok((next, inserted))
    }

    /// 按原顺序复制选中的卡片和完整子树，插在最后一个选中项之后，返回新卡片范围。
    /// 操作成功后保存将使用版本 5，含归档时维持版本 6。调用方需在首次升级前提示用户。
    pub fn duplicate_references(
        &mut self,
        panel: Panel<'_>,
        indices: &[usize],
    ) -> Result<Range<usize>> {
        let mut next = self.clone();
        let items = match panel {
            Panel::Ordered(path) => children(Arc::make_mut(&mut next.ordered), path)?,
            Panel::Pending => Arc::make_mut(&mut next.pending),
            Panel::Excluded => return Err(Error::Position),
        };
        let &last = indices.last().ok_or(Error::Position)?;
        if last >= items.len() || indices.windows(2).any(|w| w[0] >= w[1]) {
            return Err(Error::Position);
        }
        let copies: Vec<Item> = indices.iter().map(|&i| items[i].clone()).collect();
        let start = last + 1;
        items.splice(start..start, copies);
        next.version = next.inspect_paths(true)?.1;
        *self = next;
        Ok(start..start + indices.len())
    }

    /// 原子地移除指定位置。任一资源将失去最后一个位置时拒绝整批操作。
    pub fn remove_references(&mut self, panel: Panel<'_>, indices: &[usize]) -> Result<()> {
        if panel == Panel::Excluded {
            return Err(Error::Position);
        }
        let mut next = self.clone();
        let removed = next.take_items(panel, indices)?;
        if matches!(panel, Panel::Ordered(_)) {
            prune(Arc::make_mut(&mut next.ordered));
        }
        let (remaining, version) = next.inspect_paths(true)?;
        Self::visit(&removed, 0, &mut |file| {
            if remaining.contains(file) {
                Ok(())
            } else {
                Err(Error::LastReference)
            }
        })?;
        next.version = version;
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmed_exclusion_checks_the_whole_batch_and_preserves_format_requirements() {
        let p = Project::from_json(include_bytes!("../../docs/examples/project-v5.json")).unwrap();
        for scope in [ExclusionScope::DraggedOnly, ExclusionScope::AllPositions] {
            for (panel, indices, at) in [
                (Panel::Ordered(&[]), &[0, 1][..], 0),
                (Panel::Ordered(&[1]), &[0], 2),
                (Panel::Pending, &[0, 0], 0),
                (Panel::Pending, &[1, 0], 0),
                (Panel::Pending, &[0, 2], 0),
                (Panel::Pending, &[], 0),
                (Panel::Excluded, &[0], 0),
            ] {
                assert!(matches!(
                    p.resolve_exclusion(panel, indices, at, scope),
                    Err(Error::Position)
                ));
            }
            let (next, inserted) = p
                .resolve_exclusion(Panel::Pending, &[0, 1], 0, scope)
                .unwrap();
            assert_eq!(next.pending().len(), 0);
            if scope == ExclusionScope::DraggedOnly {
                assert_eq!(inserted, 0..1);
                assert_eq!(next.excluded(), ["new.webp", "skip.jpg"]);
                assert_eq!(next.ordered(), p.ordered());
                assert!(next.has_repeated_references());
            } else {
                assert_eq!(inserted, 0..2);
                assert_eq!(next.excluded(), ["cover.jpg", "new.webp", "skip.jpg"]);
                assert!(next.ordered().is_empty());
                assert_eq!(next.version, 4);
            }
            assert_eq!(
                Project::from_json(&serde_json::to_vec(&next).unwrap()).unwrap(),
                next
            );
        }
    }
}
