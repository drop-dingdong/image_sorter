//! 选择只属于一个面板。索引对应当前层的显示顺序，与浏览焦点及点选顺序无关。
use super::{Lane, Source};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Default)]
pub(super) struct Selection {
    lane: Option<Lane>,
    anchor: Option<usize>,
    // 历史快照共享未修改的选择，避免每步编辑都复制整个集合。
    indices: Arc<BTreeSet<usize>>,
}

impl Selection {
    pub fn lane(&self) -> Option<Lane> {
        self.lane
    }

    pub fn len(&self) -> usize {
        self.indices.len()
    }

    pub fn indices(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.indices.iter().copied()
    }

    pub fn contains(&self, Source(lane, index): Source) -> bool {
        self.lane == Some(lane) && self.indices.contains(&index)
    }

    /// 从未选中卡片开始拖动或打开菜单时，仅操作该卡片。
    pub fn items_for(&self, source: Source) -> Vec<usize> {
        if self.contains(source) {
            self.indices().collect()
        } else {
            vec![source.1]
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn replace(&mut self, lane: Lane, indices: impl IntoIterator<Item = usize>) {
        self.indices = Arc::new(indices.into_iter().collect());
        self.lane = Some(lane);
        self.anchor = self.indices.first().copied();
    }

    pub fn click(&mut self, Source(lane, index): Source, extend: bool, additive: bool) {
        if self.lane != Some(lane) {
            self.replace(lane, [index]);
            return;
        }
        if extend {
            let start = *self.anchor.get_or_insert(index);
            let range = start.min(index)..=start.max(index);
            if additive {
                Arc::make_mut(&mut self.indices).extend(range);
            } else {
                self.indices = Arc::new(range.collect());
            }
        } else if additive {
            let indices = Arc::make_mut(&mut self.indices);
            if indices.insert(index) {
                self.anchor = Some(index);
            } else {
                indices.remove(&index);
                if self.anchor == Some(index) {
                    self.anchor = indices.last().copied();
                }
            }
        } else {
            self.replace(lane, [index]);
        }
    }

    pub fn retain_visible(&mut self, visible: &[usize]) {
        let keep = |index: &usize| visible.binary_search(index).is_ok();
        if self.indices.iter().all(keep) {
            return;
        }
        Arc::make_mut(&mut self.indices).retain(keep);
        self.anchor = self
            .anchor
            .filter(keep)
            .or_else(|| self.indices.first().copied());
    }

    pub fn remap(&mut self, lane: Lane, map: &[Option<usize>]) {
        if self.lane == Some(lane) {
            let anchor = self.anchor.and_then(|i| map[i]);
            self.indices = Arc::new(self.indices().filter_map(|i| map[i]).collect());
            self.anchor = anchor.or_else(|| self.indices.first().copied());
            if self.indices.is_empty() {
                self.clear();
            }
        }
    }

    pub fn insert_pending(&mut self, at: usize, count: usize) {
        if self.lane == Some(Lane::Pending) && self.indices.last().is_some_and(|&i| i >= at) {
            let shift = |i| if i >= at { i + count } else { i };
            self.indices = Arc::new(self.indices.iter().copied().map(shift).collect());
            self.anchor = self.anchor.map(shift);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Lane::*;

    #[test]
    fn toggle_and_ranges_keep_their_anchor_and_follow_display_order() {
        let mut s = Selection::default();
        s.click(Source(Ordered, 7), false, true);
        s.click(Source(Ordered, 2), false, true);
        assert_eq!(*s.indices, [2, 7].into());
        s.click(Source(Ordered, 4), true, true);
        assert_eq!(*s.indices, [2, 3, 4, 7].into());
        s.click(Source(Ordered, 5), true, false);
        assert_eq!(*s.indices, [2, 3, 4, 5].into());
        s.click(Source(Ordered, 1), true, false);
        assert_eq!(*s.indices, [1, 2].into());
        s.click(Source(Ordered, 2), false, true);
        assert_eq!(*s.indices, [1].into());
    }

    #[test]
    fn large_selection_snapshots_share_storage_until_a_change() {
        let mut s = Selection::default();
        s.replace(Pending, 0..10_000);
        let snapshot = s.clone();
        assert!(Arc::ptr_eq(&s.indices, &snapshot.indices));
        s.click(Source(Pending, 500), false, true);
        assert!(!s.contains(Source(Pending, 500)));
        assert!(snapshot.contains(Source(Pending, 500)));
        s.insert_pending(0, 3);
        assert!(!s.contains(Source(Pending, 503)));
        assert!(snapshot.contains(Source(Pending, 0)));
    }

    #[test]
    fn switching_lanes_resets_selection_and_range_anchor() {
        let mut s = Selection::default();
        s.replace(Ordered, 0..10);
        s.click(Source(Pending, 4), true, true);
        assert_eq!(*s.indices, [4].into());
        s.insert_pending(0, 2);
        s.click(Source(Pending, 8), true, false);
        assert_eq!(*s.indices, [6, 7, 8].into());
        s.click(Source(Excluded, 1), false, true);
        assert!(s.contains(Source(Excluded, 1)));
        assert_eq!(s.len(), 1);
    }
}
