//! 选择只属于一个面板。索引对应当前层的显示顺序，与浏览焦点及点选顺序无关。
use super::{Lane, Source};
use std::collections::BTreeSet;

#[derive(Clone, Default)]
pub(super) struct Selection {
    lane: Option<Lane>,
    anchor: Option<usize>,
    indices: BTreeSet<usize>,
}

impl Selection {
    pub fn lane(&self) -> Option<Lane> {
        self.lane
    }

    pub fn len(&self) -> usize {
        self.indices.len()
    }

    pub fn contains(&self, Source(lane, index): Source) -> bool {
        self.lane == Some(lane) && self.indices.contains(&index)
    }

    /// 从未选中卡片开始拖动或打开菜单时，仅操作该卡片。
    pub fn items_for(&self, source: Source) -> Vec<usize> {
        if self.contains(source) {
            self.indices.iter().copied().collect()
        } else {
            vec![source.1]
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn replace(&mut self, lane: Lane, indices: impl IntoIterator<Item = usize>) {
        self.indices = indices.into_iter().collect();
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
            if !additive {
                self.indices.clear();
            }
            self.indices.extend(start.min(index)..=start.max(index));
        } else if additive && self.indices.remove(&index) {
            if self.anchor == Some(index) {
                self.anchor = self.indices.last().copied();
            }
        } else {
            if !additive {
                self.indices.clear();
            }
            self.indices.insert(index);
            self.anchor = Some(index);
        }
    }

    pub fn prepend_pending(&mut self, count: usize) {
        if self.lane == Some(Lane::Pending) {
            self.indices = self.indices.iter().map(|i| i + count).collect();
            self.anchor = self.anchor.map(|i| i + count);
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
        assert_eq!(s.indices, [2, 7].into());
        s.click(Source(Ordered, 4), true, true);
        assert_eq!(s.indices, [2, 3, 4, 7].into());
        s.click(Source(Ordered, 5), true, false);
        assert_eq!(s.indices, [2, 3, 4, 5].into());
        s.click(Source(Ordered, 1), true, false);
        assert_eq!(s.indices, [1, 2].into());
        s.click(Source(Ordered, 2), false, true);
        assert_eq!(s.indices, [1].into());
    }

    #[test]
    fn switching_lanes_resets_selection_and_range_anchor() {
        let mut s = Selection::default();
        s.replace(Ordered, 0..10);
        s.click(Source(Pending, 4), true, true);
        assert_eq!(s.indices, [4].into());
        s.prepend_pending(2);
        s.click(Source(Pending, 8), true, false);
        assert_eq!(s.indices, [6, 7, 8].into());
        s.click(Source(Excluded, 1), false, true);
        assert!(s.contains(Source(Excluded, 1)));
        assert_eq!(s.len(), 1);
    }
}
