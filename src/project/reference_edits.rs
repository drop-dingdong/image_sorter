//! 复制和移除以同层的卡片下标为单位。只改变出现位置，不增减资源成员。
use super::{Error, Item, Panel, Project, Result, children, prune};
use std::ops::Range;
use std::sync::Arc;

impl Project {
    /// 按原顺序复制选中的卡片和完整子树，插在最后一个选中项之后，返回新卡片范围。
    /// 操作成功后保存将使用版本 5。调用方需在首次升级前提示用户。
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
        next.version = 5;
        next.files()?;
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
