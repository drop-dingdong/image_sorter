use super::selection::Selection;
use crate::project::history::{Order, Paths};
use crate::project::{
    Error, Group, ImportSettings, Insertions, Item, Panel, Project, Repair, ScanOptions, ScanPlan,
    ScanProgress, storage,
};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

// 每步保存一份紧凑排列，导航端点不随之后的浏览变化。
struct Snapshot {
    order: Order,
    before: Location,
    after: Location,
    removed: HashSet<String>,
}

struct Location {
    selection: Selection,
    path: Vec<usize>,
    focus: Option<Source>,
}

impl Location {
    fn insert_pending(&mut self, insertions: Insertions) {
        for (at, count) in insertions {
            if count > 0 {
                self.selection.insert_pending(at, count);
            }
        }
        shift_pending_focus(&mut self.focus, insertions);
    }
}

fn shift_pending_focus(focus: &mut Option<Source>, insertions: Insertions) {
    if let Some(Source(Lane::Pending, i)) = focus {
        for (at, count) in insertions {
            if *i >= at {
                *i += count;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lane {
    Ordered,
    Pending,
    Excluded,
}

// 数字路径只描述当前排列。界面位置从 1 开始，分组和单图各占一项。
pub(super) fn position(indices: impl IntoIterator<Item = usize>) -> String {
    use std::fmt::Write;
    let mut label = String::new();
    for index in indices {
        let separator = if label.is_empty() { '#' } else { '.' };
        write!(label, "{separator}{}", index + 1).unwrap();
    }
    label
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

#[derive(Debug, PartialEq, Eq)]
pub(super) enum OrderChange {
    Unchanged,
    Undo(usize),
    Redo(usize),
    Unreachable,
}

pub(super) struct Unsaved {
    pub order: OrderChange,
    pub imported: usize,
    pub pattern: bool,
}

const DEFAULT_PATTERN: &str = "a2b3";

pub struct Board {
    pub dir: PathBuf,
    pub project: Project,
    pub path: Vec<usize>,
    pub missing: HashSet<String>,
    pub order_dirty: bool,
    pub new_files: HashSet<String>,
    pub(super) status: super::status::Status,
    pub(super) pending_insertions: Option<Insertions>,
    pub focus: Option<Source>,
    pub selection: Selection,
    pub reveal: bool,
    paths: Paths,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    saved: Option<Vec<u8>>,
    // 保存时的排列加上之后导入的图片，与历史快照使用相同的插入规则。
    baseline: Project,
    // 清理也可能恰好撤掉所有未保存的新增图片。用真实保存状态判断 Unsaved。
    saved_order: Project,
    imported: usize,
    check_baseline: bool,
    pub deadline: Option<Instant>,
    pub saved_scan: ScanOptions,
    pub notices: Vec<String>,
}

impl Board {
    #[cfg(test)]
    pub fn open(dir: PathBuf, order: ImportSettings) -> Result<Self, Error> {
        Self::read(dir, order, &ScanProgress::default())
    }

    pub(super) fn read(
        dir: PathBuf,
        order: ImportSettings,
        progress: &ScanProgress,
    ) -> Result<Self, Error> {
        let saved = storage::previous(&dir)?;
        Self::from_record(dir, order, saved, progress)
    }

    pub(super) fn from_record(
        dir: PathBuf,
        order: ImportSettings,
        saved: Option<Vec<u8>>,
        progress: &ScanProgress,
    ) -> Result<Self, Error> {
        progress.check()?;
        let mut project = match &saved {
            Some(data) => Project::from_json(data)?,
            None => Project::default(),
        };
        let saved_scan = project.scan_options();
        let saved_order = project.clone();
        let mut plan = project.plan_scan_with_progress(&dir, order, saved_scan, progress)?;
        if saved.is_some() {
            plan.warn_on_upgrade(&project);
        }
        let first = plan
            .apply(&mut project)
            .into_iter()
            .find(|&(_, n)| n > 0)
            .map(|(i, _)| Source(Lane::Pending, i));
        let changes = plan.changes;
        let order_dirty = !changes.added.is_empty();
        let reveal = saved.is_some() && first.is_some();
        Ok(Self {
            dir,
            saved_scan,
            notices: plan.notices,
            baseline: project.clone(),
            project,
            path: vec![],
            selection: Selection::default(),
            missing: changes.missing.into_iter().collect(),
            order_dirty,
            saved_order,
            imported: changes.added.len(),
            check_baseline: false,
            new_files: changes.added.into_iter().collect(),
            status: Default::default(),
            pending_insertions: None,
            focus: first.filter(|_| reveal),
            reveal,
            paths: Paths::default(),
            undo: VecDeque::new(),
            redo: vec![],
            saved,
            deadline: order_dirty.then(|| Instant::now() + Duration::from_secs(3)),
        })
    }

    #[cfg(test)]
    pub fn refresh(&mut self, order: ImportSettings) -> Result<(), Error> {
        let plan = self
            .project
            .plan_scan(&self.dir, order, self.project.scan_options())?;
        self.apply_scan(plan, true);
        Ok(())
    }

    // 返回值表示文件恢复是否使一段重做历史失效。
    pub(super) fn apply_scan(&mut self, mut plan: ScanPlan, refresh: bool) -> bool {
        self.status.invalidate();
        if !refresh && self.selection.len() == 0 {
            self.status.show_selection = false;
        }
        // 撤销清理后文件已恢复，不再允许重做把真实文件从记录中移除。
        let missing: HashSet<_> = std::mem::take(&mut plan.changes.missing)
            .into_iter()
            .collect();
        let conflict = self
            .redo
            .iter()
            .rposition(|s| s.removed.iter().any(|f| !missing.contains(f)));
        if let Some(i) = conflict {
            self.redo.drain(..=i);
        }
        if plan.changes.added.is_empty() && self.project.scan_options() == plan.options {
            self.new_files.clear();
            self.missing = missing;
            self.notices = plan.notices;
            return conflict.is_some();
        }
        let positions = plan.apply(&mut self.project);
        let already_saved = if self.check_baseline && !plan.changes.added.is_empty() {
            let base = self.baseline.files().expect("valid baseline");
            plan.changes
                .added
                .iter()
                .filter(|f| base.contains(f.as_str()))
                .cloned()
                .collect()
        } else {
            HashSet::new()
        };
        self.imported += plan.changes.added.len() - already_saved.len();
        if already_saved.is_empty() {
            plan.apply(&mut self.baseline);
        } else {
            plan.without(&already_saved).apply(&mut self.baseline);
        }
        for (at, count) in positions {
            if count > 0 {
                self.selection.insert_pending(at, count);
            }
        }
        if !plan.changes.added.is_empty() && (!self.undo.is_empty() || !self.redo.is_empty()) {
            self.extend_history(&plan, positions);
        }
        if let Some((i, _)) = positions.into_iter().find(|&(_, n)| n > 0) {
            if refresh {
                // 普通刷新保留正在浏览的卡片，New first 会改变它的下标。
                self.pending_insertions = Some(positions);
                shift_pending_focus(&mut self.focus, positions);
            } else {
                self.focus = Some(Source(Lane::Pending, i));
                self.reveal = true;
            }
        }
        self.missing = missing;
        self.new_files = plan.changes.added.into_iter().collect();
        self.notices = plan.notices;
        if !self.new_files.is_empty() {
            self.changed();
        }
        conflict.is_some()
    }

    fn extend_history(&mut self, plan: &ScanPlan, positions: Insertions) {
        // 新路径只登记一次，每个历史状态的插入位置仍取决于各自的前导暂存组。
        let mut added = self.paths.additions(plan);
        let mut after = positions;
        let mut filtered: Option<ScanPlan> = None;
        let returned: HashSet<_> = plan.changes.added.iter().map(String::as_str).collect();
        for snapshot in self.undo.iter_mut().rev() {
            if snapshot
                .removed
                .iter()
                .any(|f| returned.contains(f.as_str()))
            {
                // 撤销到清理前，已恢复的文件沿用原位置，不重复导入，也不再标缺失。
                let next = filtered.as_ref().unwrap_or(plan).without(&snapshot.removed);
                added = self.paths.additions(&next);
                filtered = Some(next);
                snapshot.removed.retain(|f| !returned.contains(f.as_str()));
            }
            let before = snapshot
                .order
                .apply(filtered.as_ref().unwrap_or(plan), &mut added);
            snapshot.before.insert_pending(before);
            snapshot.after.insert_pending(after);
            after = before;
        }
        if filtered.is_some() && !self.redo.is_empty() {
            added = self.paths.additions(plan);
        }
        let mut before = positions;
        for snapshot in self.redo.iter_mut().rev() {
            let after = snapshot.order.apply(plan, &mut added);
            snapshot.before.insert_pending(before);
            snapshot.after.insert_pending(after);
            before = after;
        }
    }

    pub fn scan_changed(&self) -> bool {
        self.saved_scan != self.project.scan_options()
    }

    pub fn save(&mut self) -> Result<(), Error> {
        self.deadline = None;
        self.saved = Some(
            self.project
                .write_record(&self.dir, Some(self.saved.as_deref()))?,
        );
        self.baseline = self.project.clone();
        self.saved_scan = self.project.scan_options();
        self.saved_order = self.project.clone();
        self.imported = 0;
        self.check_baseline = false;
        self.order_dirty = false;
        Ok(())
    }

    fn matches_saved_order(&self, project: &Project) -> bool {
        project.same_order(&self.baseline)
    }

    pub(super) fn pattern(&self) -> &str {
        self.project
            .export_pattern
            .as_deref()
            .unwrap_or(DEFAULT_PATTERN)
    }

    pub(super) fn saved_pattern(&self) -> &str {
        self.baseline
            .export_pattern
            .as_deref()
            .unwrap_or(DEFAULT_PATTERN)
    }

    pub(super) fn pattern_changed(&self) -> bool {
        self.pattern() != self.saved_pattern()
    }

    // 导出设置不进入排序历史，也不启动或推迟排序的自动保存。
    pub(super) fn remember_pattern(&mut self, pattern: &str) {
        self.project.export_pattern = if pattern == self.saved_pattern() {
            self.baseline.export_pattern.clone()
        } else {
            Some(pattern.to_owned())
        };
    }

    pub(super) fn has_changes(&self) -> bool {
        self.order_dirty || self.pattern_changed() || self.scan_changed()
    }

    pub(super) fn can_save(&self) -> bool {
        !self.has_record() || self.has_changes()
    }

    pub fn changed(&mut self) {
        self.order_dirty = !self.project.same_order(&self.saved_order);
        self.deadline = self
            .order_dirty
            .then(|| Instant::now() + Duration::from_secs(3));
    }

    pub(super) fn has_record(&self) -> bool {
        self.saved.is_some()
    }

    // 仅在打开确认框时检查历史。导出规则独立于排序撤销，不能直接比较整个工程。
    pub(super) fn unsaved(&self) -> Unsaved {
        let matches = |s: &Snapshot| s.order.matches(&self.baseline, &self.paths);
        let order = if !self.order_dirty || self.matches_saved_order(&self.project) {
            OrderChange::Unchanged
        } else {
            let undo = self.undo.iter().rev().position(matches);
            let redo = self.redo.iter().rev().position(matches);
            match (undo, redo) {
                (Some(u), Some(r)) if r < u => OrderChange::Redo(r + 1),
                (Some(u), _) => OrderChange::Undo(u + 1),
                (_, Some(r)) => OrderChange::Redo(r + 1),
                _ => OrderChange::Unreachable,
            }
        };
        Unsaved {
            order,
            imported: if self.check_baseline && self.imported > 0 {
                let current = self.project.files().expect("valid project");
                self.baseline
                    .files()
                    .expect("valid baseline")
                    .difference(&self.saved_order.files().expect("valid saved project"))
                    .filter(|f| current.contains(**f))
                    .count()
            } else {
                self.imported
            },
            pattern: self.pattern_changed(),
        }
    }

    fn location(&self) -> Location {
        Location {
            selection: self.selection.clone(),
            path: self.path.clone(),
            focus: self.focus,
        }
    }

    pub fn edit(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let before = self.location();
        let project = self.project.clone();
        operation(self)?;
        if self.project != project {
            self.status.invalidate();
            if self.undo.len() >= 40 {
                self.undo.pop_front();
            }
            let order = Order::capture(
                &project,
                &mut self.paths,
                self.undo.back().map(|s| &s.order),
            );
            self.undo.push_back(Snapshot {
                order,
                before,
                after: self.location(),
                removed: HashSet::new(),
            });
            self.redo.clear();
            self.changed();
        }
        Ok(())
    }

    pub fn can_step(&self, redo: bool) -> bool {
        if redo {
            !self.redo.is_empty()
        } else {
            !self.undo.is_empty()
        }
    }

    pub fn step(&mut self, redo: bool) {
        let Some(mut target) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        }) else {
            return;
        };
        let location = if redo { &target.after } else { &target.before };
        self.path.clone_from(&location.path);
        self.focus = location.focus;
        self.selection.clone_from(&location.selection);
        self.reveal = self.focus.is_some();
        self.status.invalidate();
        target.order.swap(&mut self.project, &mut self.paths);
        if redo {
            if !target.removed.is_empty() {
                self.check_baseline = true;
                self.missing.retain(|f| !target.removed.contains(f));
            }
            self.undo.push_back(target);
        } else {
            self.missing.extend(target.removed.iter().cloned());
            self.redo.push(target);
        }
        self.changed();
    }

    pub(super) fn apply_repair(&mut self, repair: Repair) -> Result<(), Error> {
        let Repair {
            project,
            missing,
            replacement,
        } = repair;
        if missing.is_empty() || !missing.is_subset(&self.missing) || project == self.project {
            return Err(Error::Position);
        }
        self.edit(|b| {
            // 关联时，原卡片仍在，只有 Pending 中的来源卡片被取走。
            if let Some(file) = replacement {
                b.remap_after_removal(&HashSet::from([file]));
            } else {
                b.remap_after_removal(&missing);
            }
            b.project = project;
            b.missing.retain(|f| !missing.contains(f));
            Ok(())
        })?;
        self.undo.back_mut().unwrap().removed = missing;
        self.check_baseline = true;
        Ok(())
    }

    // 删除后保留还存在的分组路径、选择和焦点，包括同名分组。空组退到最近的祖先。
    fn remap_after_removal(&mut self, removed: &HashSet<String>) {
        fn keep(item: &Item, removed: &HashSet<String>) -> bool {
            match item {
                Item::Image { file } => !removed.contains(file),
                Item::Group(g) => g.children.iter().any(|i| keep(i, removed)),
            }
        }
        let mut items = self.project.ordered();
        let mut path = Vec::new();
        for &idx in &self.path {
            if !keep(&items[idx], removed) {
                break;
            }
            path.push(items[..idx].iter().filter(|i| keep(i, removed)).count());
            let Item::Group(group) = &items[idx] else {
                unreachable!()
            };
            items = &group.children;
        }
        for lane in [Lane::Ordered, Lane::Pending, Lane::Excluded] {
            if self.selection.lane() != Some(lane) && !self.focus.is_some_and(|s| s.0 == lane) {
                continue;
            }
            let mut next = 0;
            let indices: Vec<_> = (0..self.len(lane))
                .map(|i| {
                    let survives = match lane {
                        Lane::Ordered => path.len() == self.path.len() && keep(&items[i], removed),
                        Lane::Pending => keep(&self.project.pending()[i], removed),
                        Lane::Excluded => !removed.contains(&self.project.excluded()[i]),
                    };
                    survives.then(|| {
                        next += 1;
                        next - 1
                    })
                })
                .collect();
            self.selection.remap(lane, &indices);
            if let Some(Source(l, i)) = self.focus
                && l == lane
            {
                self.focus = indices[i].map(|index| Source(l, index));
            }
        }
        self.path = path;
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

    pub(super) fn ungroup_card(&mut self, index: usize) -> Result<(), Error> {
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

    pub(super) fn sort_pending(&mut self, order: ImportSettings) -> Result<(), Error> {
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
        let item = match lane {
            Lane::Ordered => &self.current()[i],
            Lane::Pending => &self.project.pending()[i],
            Lane::Excluded => return Tile::File(&self.project.excluded()[i]),
        };
        match item {
            Item::Image { file } => Tile::File(file),
            Item::Group(g) => Tile::Folder(g),
        }
    }

    // 查找和维护都使用从面板根部出发的真实下标，避免同名组或同名文件混淆。
    pub(super) fn locate(&mut self, lane: Lane, parent: &[usize], index: usize) {
        let card = match lane {
            Lane::Ordered => {
                self.path = parent.to_vec();
                index
            }
            Lane::Pending => parent.first().copied().unwrap_or(index),
            Lane::Excluded => index,
        };
        self.selection.clear();
        self.focus = Some(Source(lane, card));
        self.reveal = true;
    }

    pub fn can_preview_selection(&self) -> bool {
        self.selection.len() > 0
            && (self.selection.lane() != Some(Lane::Pending)
                || self
                    .selection
                    .indices()
                    .any(|i| matches!(self.project.pending().get(i), Some(Item::Image { .. }))))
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
    fn surviving_parent_depth(&self) -> usize {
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

    pub fn group_names(&self) -> impl Iterator<Item = &str> {
        let mut items = self.project.ordered();
        self.path.iter().map(move |&i| {
            let Item::Group(g) = &items[i] else {
                unreachable!("invalid group path")
            };
            items = &g.children;
            g.name.as_str()
        })
    }

    pub fn group_name(&self) -> &str {
        self.group_names().last().unwrap_or_default()
    }
}

#[cfg(test)]
fn names(items: &[Item]) -> Vec<&str> {
    items
        .iter()
        .map(|item| match item {
            Item::Image { file } => file.as_str(),
            Item::Group(g) => g.name.as_str(),
        })
        .collect()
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
        let board = Board::open(dir.path().into(), Default::default()).unwrap();
        (dir, board)
    }

    fn ordered_fixture() -> (tempfile::TempDir, Board) {
        let (dir, mut b) = fixture();
        b.project
            .move_items(Panel::Pending, &[0, 1, 2, 3], Panel::Ordered(&[]), 0)
            .unwrap();
        b.save().unwrap();
        b.selection.click(Source(Ordered, 3), false, true);
        b.selection.click(Source(Ordered, 1), false, true);
        b.focus = Some(Source(Ordered, 2));
        (dir, b)
    }

    #[test]
    fn drag_preserves_display_order_and_gathers_at_either_selected_slot() {
        for (target, first, expected) in [
            (Gap(Ordered, 0), 0, ["b.jpg", "d.jpg", "a.jpg", "c.jpg"]),
            (Gap(Ordered, 1), 1, ["a.jpg", "b.jpg", "d.jpg", "c.jpg"]),
            (Center(1), 1, ["a.jpg", "b.jpg", "d.jpg", "c.jpg"]),
            (Center(3), 2, ["a.jpg", "c.jpg", "b.jpg", "d.jpg"]),
        ] {
            let (_dir, mut b) = ordered_fixture();
            b.place(Source(Ordered, 3), target).unwrap();
            assert_eq!(names(b.current()), expected);
            assert_eq!(
                b.selection.items_for(Source(Ordered, first)),
                [first, first + 1]
            );
            b.place(Source(Ordered, first), Gap(Ordered, first + 2))
                .unwrap();
            assert_eq!(b.undo.len(), 1);
            b.selection.clear();
            b.step(false);
            assert!(!b.order_dirty && b.focus == Some(Source(Ordered, 2)));
            assert_eq!(b.selection.items_for(Source(Ordered, 3)), [1, 3]);
            b.selection.click(Source(Ordered, 2), true, false);
            assert_eq!(b.selection.items_for(Source(Ordered, 2)), [1, 2]);
            b.step(true);
            assert_eq!(names(b.current()), expected);
            assert_eq!(
                b.selection.items_for(Source(Ordered, first)),
                [first, first + 1]
            );
        }
    }

    #[test]
    fn batch_grouping_obeys_drop_target_and_context_menu() {
        let (_dir, mut b) = ordered_fixture();
        b.place(Source(Ordered, 3), Center(0)).unwrap();
        let [Item::Group(g), Item::Image { file }] = b.current() else {
            panic!()
        };
        assert_eq!(file, "c.jpg");
        assert_eq!(names(&g.children), ["a.jpg", "b.jpg", "d.jpg"]);
        assert!(b.selection.contains(Source(Ordered, 0)));
        b.step(false);
        b.group_at(3).unwrap();
        assert_eq!(names(b.current()), ["a.jpg", "Group_1", "c.jpg"]);
        let Item::Group(g) = &b.current()[1] else {
            panic!()
        };
        assert_eq!(names(&g.children), ["b.jpg", "d.jpg"]);
        assert!(b.selection.contains(Source(Ordered, 1)));
        assert!(!b.can_step(true));
        b.selection.click(Source(Ordered, 0), false, true);
        b.group_at(1).unwrap();
        let Item::Group(g) = &b.current()[0] else {
            panic!()
        };
        assert_eq!(names(&g.children), ["a.jpg", "Group_1"]);
    }

    #[test]
    fn batch_append_targets_group_even_when_its_index_shifts() {
        let (_dir, mut b) = ordered_fixture();
        b.project.group(&[], 2..3, "target".into()).unwrap();
        b.place(Source(Ordered, 3), Center(2)).unwrap();
        let Item::Group(g) = &b.current()[1] else {
            panic!()
        };
        assert_eq!(names(&g.children), ["c.jpg", "b.jpg", "d.jpg"]);
        assert!(b.focus == Some(Source(Ordered, 1)));
        assert_eq!(b.selection.len(), 0);
    }

    #[test]
    fn batch_exclusion_and_prepend_refresh_preserve_both_history_endpoints() {
        let (dir, mut b) = fixture();
        b.selection.replace(Pending, [1, 3]);
        b.place(Source(Pending, 3), Gap(Excluded, 0)).unwrap();
        assert_eq!(b.project.excluded(), ["b.jpg", "d.jpg"]);
        assert_eq!(names(b.project.pending()), ["a.jpg", "c.jpg"]);
        std::fs::write(dir.path().join("e.jpg"), []).unwrap();
        b.refresh(ImportSettings {
            prepend: true,
            ..Default::default()
        })
        .unwrap();
        b.step(false);
        assert_eq!(b.selection.items_for(Source(Pending, 2)), [2, 4]);
        assert_eq!(
            names(b.project.pending()),
            ["e.jpg", "a.jpg", "b.jpg", "c.jpg", "d.jpg"]
        );
        b.step(true);
        assert_eq!(b.selection.items_for(Source(Excluded, 0)), [0, 1]);
        b.place(Source(Excluded, 1), Gap(Ordered, 0)).unwrap();
        assert_eq!(names(b.current()), ["b.jpg", "d.jpg"]);
        b.selection.replace(Pending, [0, 2]);
        b.place(Source(Pending, 0), Center(1)).unwrap();
        let Item::Group(g) = &b.current()[1] else {
            panic!()
        };
        assert_eq!(names(&g.children), ["d.jpg", "e.jpg", "c.jpg"]);
    }

    #[test]
    fn mixed_selection_never_partially_moves_to_excluded() {
        let (_dir, mut b) = ordered_fixture();
        b.project.group(&[], 3..4, "group".into()).unwrap();
        b.save().unwrap();
        assert!(b.place(Source(Ordered, 1), Gap(Excluded, 0)).is_err());
        assert_eq!(b.project, b.baseline);
        assert_eq!(b.selection.items_for(Source(Ordered, 1)), [1, 3]);
        assert!(!b.order_dirty && !b.can_step(false));
        b.place(Source(Ordered, 1), Gap(Pending, 0)).unwrap();
        assert_eq!(names(b.project.pending()), ["b.jpg", "group"]);
        let staged = b.project.clone();
        assert!(b.place(Source(Pending, 0), Gap(Excluded, 0)).is_err());
        assert_eq!(b.project, staged);
        assert_eq!(b.selection.items_for(Source(Pending, 0)), [0, 1]);
    }

    #[test]
    fn staging_the_last_subgroup_prunes_empty_parents_and_undo_restores_the_path() {
        let (_dir, mut b) = ordered_fixture();
        for group in ["inner", "middle", "outer"] {
            b.project.group(&[], 0..2, group.into()).unwrap();
        }
        // 移走 wrapper 中唯一的子组后，仍在包含 d.jpg 的 outer 内。
        b.project.group(&[0], 0..1, "wrapper".into()).unwrap();
        b.path = vec![0, 0];
        b.selection.replace(Ordered, [0]);
        b.place(Source(Ordered, 0), Gap(Pending, 0)).unwrap();
        assert_eq!(b.path, [0]);
        assert_eq!(names(b.current()), ["d.jpg"]);
        assert_eq!(names(b.project.pending()), ["middle"]);
        b.step(false);
        assert_eq!(b.path, [0, 0]);
        assert_eq!(names(b.current()), ["middle"]);
        assert!(b.selection.contains(Source(Ordered, 0)));
    }

    #[test]
    fn staged_split_preserves_subgroups_and_one_step_history() {
        let (_dir, mut b) = ordered_fixture();
        b.project.group(&[], 1..3, "inner".into()).unwrap();
        b.project.group(&[], 0..2, "outer".into()).unwrap();
        b.selection.replace(Ordered, [0]);
        b.place(Source(Ordered, 0), Gap(Pending, 0)).unwrap();
        assert!(!b.can_preview_selection());
        b.save().unwrap();
        b.ungroup_pending(0).unwrap();
        assert_eq!(names(b.project.pending()), ["a.jpg", "inner"]);
        assert_eq!(b.selection.items_for(Source(Pending, 0)), [0, 1]);
        assert!(b.can_preview_selection());
        b.step(false);
        assert!(!b.order_dirty);
        assert_eq!(names(b.project.pending()), ["outer"]);
        assert_eq!(b.selection.len(), 1);
        b.step(true);
        assert_eq!(b.selection.len(), 2);
        b.place(Source(Pending, 1), Center(0)).unwrap();
        let Item::Group(g) = &b.current()[0] else {
            panic!()
        };
        assert_eq!(names(&g.children), ["d.jpg", "a.jpg", "inner"]);
    }

    #[test]
    fn open_and_refresh_insert_new_images_without_regrouping_pending() {
        for sorted in [false, true] {
            for prepend in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                for file in ["fig1.jpg", "fig2.jpg", "fig3.jpg", "inside.jpg"] {
                    std::fs::write(root.join(file), []).unwrap();
                }
                let mut b = Board::open(root.into(), Default::default()).unwrap();
                b.place(Source(Pending, 3), Gap(Ordered, 0)).unwrap();
                b.group_at(0).unwrap();
                b.project.rename_group(&[0], "gp1".into()).unwrap();
                b.place(Source(Ordered, 0), Gap(Pending, 2)).unwrap();
                if sorted {
                    b.project.sort_pending(root, Default::default());
                }
                b.save().unwrap();
                for file in ["fig5.jpg", "fig4.jpg"] {
                    std::fs::write(root.join(file), []).unwrap();
                }
                let order = ImportSettings {
                    prepend,
                    ..Default::default()
                };
                let expected = match (sorted, prepend) {
                    (false, false) => [
                        "fig1.jpg", "fig2.jpg", "gp1", "fig3.jpg", "fig4.jpg", "fig5.jpg",
                    ],
                    (false, true) => [
                        "fig4.jpg", "fig5.jpg", "fig1.jpg", "fig2.jpg", "gp1", "fig3.jpg",
                    ],
                    (true, false) => [
                        "gp1", "fig1.jpg", "fig2.jpg", "fig3.jpg", "fig4.jpg", "fig5.jpg",
                    ],
                    (true, true) => [
                        "gp1", "fig4.jpg", "fig5.jpg", "fig1.jpg", "fig2.jpg", "fig3.jpg",
                    ],
                };
                let reopened = Board::open(root.into(), order).unwrap();
                b.refresh(order).unwrap();
                for board in [&b, &reopened] {
                    assert_eq!(names(board.project.pending()), expected);
                }
                assert!(matches!(
                    reopened.tile(reopened.focus.unwrap()),
                    Tile::File("fig4.jpg")
                ));
                assert!(!b.reveal);
                b.locate_new();
                assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("fig4.jpg")));
            }
        }
    }

    #[test]
    fn new_first_uses_each_history_states_leading_groups() {
        let (dir, mut b) = fixture();
        b.project
            .move_items(Panel::Pending, &[0, 1], Panel::Ordered(&[]), 0)
            .unwrap();
        b.project.group(&[], 0..2, "G".into()).unwrap();
        b.selection.replace(Ordered, [0]);
        b.place(Source(Ordered, 0), Gap(Pending, 0)).unwrap();
        b.selection.replace(Pending, [0, 2]);
        b.focus = Some(Source(Pending, 0));
        b.ungroup_pending(0).unwrap();
        b.step(false);
        std::fs::write(dir.path().join("new.jpg"), []).unwrap();
        b.refresh(ImportSettings {
            prepend: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            names(b.project.pending()),
            ["G", "new.jpg", "c.jpg", "d.jpg"]
        );
        assert!(b.focus == Some(Source(Pending, 0)));
        assert_eq!(b.selection.items_for(Source(Pending, 0)), [0, 3]);
        b.step(true);
        assert_eq!(
            names(b.project.pending()),
            ["new.jpg", "a.jpg", "b.jpg", "c.jpg", "d.jpg"]
        );
        assert_eq!(b.selection.items_for(Source(Pending, 1)), [1, 2]);
        assert!(b.focus == Some(Source(Pending, 1)));
        b.step(false);
        assert!(b.focus == Some(Source(Pending, 0)));
        assert_eq!(b.selection.items_for(Source(Pending, 0)), [0, 3]);
        b.step(false);
        assert_eq!(names(b.project.pending()), ["new.jpg", "c.jpg", "d.jpg"]);
        b.step(true);
        assert_eq!(b.selection.items_for(Source(Pending, 0)), [0]);
        b.save().unwrap();
        std::fs::write(dir.path().join("next.jpg"), []).unwrap();
        let reopened = Board::open(
            dir.path().into(),
            ImportSettings {
                prepend: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            names(reopened.project.pending()),
            ["G", "next.jpg", "new.jpg", "c.jpg", "d.jpg"]
        );
        assert!(reopened.focus == Some(Source(Pending, 1)));
    }

    #[test]
    fn up_moves_batches_after_the_group_and_only_leaves_when_empty() {
        let (_dir, mut b) = ordered_fixture();
        b.project.group(&[], 0..4, "outer".into()).unwrap();
        b.path.push(0);
        b.place(Source(Ordered, 3), Parent).unwrap();
        assert_eq!(names(b.current()), ["a.jpg", "c.jpg"]);
        assert_eq!(names(b.project.ordered()), ["outer", "b.jpg", "d.jpg"]);
        b.selection.replace(Ordered, [0, 1]);
        b.place(Source(Ordered, 0), Parent).unwrap();
        assert!(b.path.is_empty());
        assert_eq!(names(b.current()), ["a.jpg", "c.jpg", "b.jpg", "d.jpg"]);
        assert_eq!(b.selection.items_for(Source(Ordered, 0)), [0, 1]);
        b.step(false);
        assert_eq!(b.path, [0]);
        b.step(false);
        assert_eq!(b.selection.items_for(Source(Ordered, 1)), [1, 3]);
    }

    #[test]
    fn ungroup_history_retains_both_locations_despite_navigation() {
        let (_dir, mut b) = fixture();
        b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
        b.group_at(0).unwrap();
        b.path.push(0);
        b.place(Source(Pending, 0), Gap(Ordered, 1)).unwrap();
        b.place(Source(Pending, 0), Center(1)).unwrap();
        b.path.push(1);
        b.focus = Some(Source(Ordered, 0));
        b.save().unwrap();
        b.ungroup().unwrap();
        assert_eq!(b.path, [0]);
        assert_eq!(b.current().len(), 3);
        assert!(b.focus == Some(Source(Ordered, 1)));

        // 解组后和撤销后都曾浏览其他位置，不能用当前路径覆盖编辑时的路径。
        b.path.clear();
        b.focus = None;
        b.step(false);
        assert!(!b.order_dirty);
        assert_eq!(b.path, [0, 1]);
        assert!(b.focus == Some(Source(Ordered, 0)) && b.reveal);
        assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("b.jpg")));
        b.path.clear();
        b.focus = None;
        b.step(true);
        assert_eq!(b.path, [0]);
        assert!(b.focus == Some(Source(Ordered, 1)) && b.reveal);
        assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("b.jpg")));
    }

    #[test]
    fn self_drop_is_inert_and_explicit_single_groups_have_unique_names() {
        let (_dir, mut b) = fixture();
        for i in 0..2 {
            b.place(Source(Pending, 0), Gap(Ordered, i)).unwrap();
        }
        b.save().unwrap();
        let steps = b.undo.len();
        b.place(Source(Ordered, 0), Center(0)).unwrap();
        assert_eq!(b.undo.len(), steps);
        assert!(!b.order_dirty);
        b.group_at(0).unwrap();
        b.group_at(1).unwrap();
        for i in 0..2 {
            b.path = vec![i];
            assert_eq!(b.group_name(), format!("Group_{}", i + 1));
            assert_eq!(b.current().len(), 1);
        }
    }

    #[test]
    fn inverse_edits_cancel_autosave_even_with_compact_json() {
        let (dir, original) = fixture();
        let record = dir.path().join(crate::project::RECORD);
        let compact = serde_json::to_vec(&original.project).unwrap();
        std::fs::write(&record, &compact).unwrap();
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.place(Source(Pending, 1), Gap(Excluded, 0)).unwrap();
        assert!(b.order_dirty && b.deadline.is_some());
        b.place(Source(Excluded, 0), Gap(Pending, 1)).unwrap();
        assert!(!b.order_dirty && b.deadline.is_none());
        b.step(false);
        assert!(b.order_dirty && b.deadline.is_some());
        b.step(true);
        assert!(!b.order_dirty && b.deadline.is_none());
        assert_eq!(std::fs::read(record).unwrap(), compact);
    }

    #[test]
    fn refresh_of_unsaved_folder_only_sorts_new_files_and_keeps_history() {
        let (dir, mut b) = fixture();
        b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
        let descending = ImportSettings {
            descending: true,
            ..Default::default()
        };
        b.refresh(descending).unwrap();
        assert_eq!(names(b.project.pending()), ["b.jpg", "c.jpg", "d.jpg"]);
        assert!(b.new_files.is_empty());
        for name in ["e.jpg", "f.jpg"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        b.refresh(descending).unwrap();
        assert_eq!(
            names(b.project.pending()),
            ["b.jpg", "c.jpg", "d.jpg", "f.jpg", "e.jpg"]
        );
        assert!(b.focus.is_none() && !b.reveal);
        b.locate_new();
        assert!(b.focus == Some(Source(Pending, 3)) && b.reveal);
        assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("a.jpg")));
        b.step(false);
        assert_eq!(
            names(b.project.pending()),
            ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "f.jpg", "e.jpg"]
        );
        assert!(!dir.path().join(crate::project::RECORD).exists());
    }

    #[test]
    fn selection_survives_prepend_and_undo_without_marking_project_dirty() {
        let (dir, mut b) = fixture();
        b.save().unwrap();
        b.selection.replace(Pending, [0, 2]);
        assert!(!b.order_dirty && b.deadline.is_none() && !b.can_step(false));
        b.place(Source(Pending, 1), Gap(Ordered, 0)).unwrap();
        b.step(false);
        assert!(b.selection.contains(Source(Pending, 2)));
        std::fs::write(dir.path().join("e.jpg"), []).unwrap();
        b.refresh(ImportSettings {
            prepend: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(b.selection.len(), 2);
        assert!(b.selection.contains(Source(Pending, 1)));
        assert!(b.selection.contains(Source(Pending, 3)));
        b.step(true);
        assert_eq!(b.selection.len(), 0);
        b.step(false);
        assert!(b.selection.contains(Source(Pending, 3)));
        assert!(matches!(b.tile(Source(Pending, 3)), Tile::File("c.jpg")));
    }

    #[test]
    fn prepend_refresh_keeps_pending_focus_and_existing_exclusions() {
        let (dir, mut b) = fixture();
        b.place(Source(Pending, 0), Gap(Excluded, 0)).unwrap();
        b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
        b.focus = Some(Source(Pending, 1));
        b.group_at(0).unwrap();
        b.step(false);
        for name in ["x2.jpg", "x10.jpg"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        b.refresh(ImportSettings {
            prepend: true,
            descending: true,
            ..Default::default()
        })
        .unwrap();
        b.step(true);
        assert!(b.focus == Some(Source(Ordered, 0)));
        b.step(false);
        assert_eq!(
            names(b.project.pending()),
            ["x10.jpg", "x2.jpg", "c.jpg", "d.jpg"]
        );
        assert_eq!(b.project.excluded(), ["a.jpg"]);
        assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("d.jpg")));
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
        let mut reopened = Board::open(b.dir.clone(), Default::default()).unwrap();
        assert_eq!(reopened.project.ordered(), b.project.ordered());
        assert_eq!(reopened.project.excluded(), ["d.jpg"]);
        assert_eq!(names(reopened.project.pending()), ["new.jpg"]);
        assert!(reopened.missing.contains("b.jpg"));
        reopened.path.push(0);
        assert!(matches!(
            reopened.tile(Source(Ordered, 0)),
            Tile::File("b.jpg")
        ));
        reopened.place(Source(Ordered, 0), Parent).unwrap();
        assert_eq!(reopened.path, [0]);
        assert_eq!(reopened.current().len(), 2);
        reopened.path.pop();
        assert!(matches!(
            reopened.tile(Source(Ordered, 1)),
            Tile::File("b.jpg")
        ));
    }

    #[test]
    fn move_out_keeps_group_until_last_item_and_history_restores_both_levels() {
        let (_dir, mut b) = fixture();
        b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
        b.place(Source(Pending, 0), Center(0)).unwrap();
        b.group_at(0).unwrap();
        b.path = vec![0, 0];
        b.place(Source(Ordered, 0), Parent).unwrap();
        assert_eq!(b.path, [0, 0]);
        assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("b.jpg")));
        b.place(Source(Ordered, 0), Parent).unwrap();
        assert_eq!(b.path, [0]);
        assert!(b.focus == Some(Source(Ordered, 0)) && b.reveal);
        assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("b.jpg")));
        assert!(matches!(b.tile(Source(Ordered, 1)), Tile::File("a.jpg")));
        b.step(false);
        assert_eq!(b.path, [0, 0]);
        b.step(true);
        assert_eq!(b.path, [0]);
        assert_eq!(b.current().len(), 2);
    }

    #[test]
    fn pruning_uses_surviving_ancestor_even_if_a_sibling_takes_the_vacated_index() {
        for lane in [Pending, Excluded] {
            let (_dir, mut b) = fixture();
            b.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
            b.group_at(0).unwrap();
            b.path.push(0);
            b.group_at(0).unwrap();
            b.group_at(0).unwrap();
            b.place(Source(Pending, 0), Gap(Ordered, 1)).unwrap();
            b.group_at(1).unwrap();
            b.path.extend([0, 0]);
            b.place(Source(Ordered, 0), Gap(lane, 0)).unwrap();
            assert_eq!(b.path, [0]);
            assert!(matches!(b.tile(Source(Ordered, 0)), Tile::Folder(_)));
            assert!(matches!(b.tile(Source(lane, 0)), Tile::File("a.jpg")));
            b.step(false);
            assert_eq!(b.path, [0, 0, 0]);
            assert!(matches!(b.tile(Source(Ordered, 0)), Tile::File("a.jpg")));
        }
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
        assert_eq!(names(b.project.pending()), ["b.jpg", "c.jpg"]);
        assert_eq!(b.current().len(), 2);
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;
    use std::fs;

    #[test]
    fn refresh_preserves_history_and_new_files() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["x2.jpg", "x10.jpg"] {
            fs::write(dir.path().join(name), []).unwrap();
        }
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.save().unwrap();
        b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
            .unwrap();
        b.step(false);
        assert!(!b.order_dirty);
        b.step(true);
        assert_eq!(b.current().len(), 1);
        fs::write(dir.path().join("new.png"), []).unwrap();
        b.refresh(Default::default()).unwrap();
        b.step(false);
        assert_eq!(names(b.project.pending()), ["x2.jpg", "x10.jpg", "new.png"]);
        b.step(true);
        assert_eq!(names(b.project.pending()), ["x10.jpg", "new.png"]);
        b.step(false);
        b.edit(|b| {
            b.project.sort_pending(&b.dir, Default::default());
            Ok(())
        })
        .unwrap();
        assert!(!b.can_step(true));
        b.step(false);
        assert_eq!(names(b.project.pending()), ["x2.jpg", "x10.jpg", "new.png"]);
    }

    #[test]
    fn external_change_blocks_save_and_preserves_disk() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.png"), []).unwrap();
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.save().unwrap();
        b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
            .unwrap();
        Project::default().save(dir.path()).unwrap();
        assert!(b.save().is_err());
        assert!(b.order_dirty);
        assert!(b.deadline.is_none());
        assert_eq!(Project::load(dir.path()).unwrap(), Project::default());
    }

    #[test]
    fn import_choice_survives_discard_and_is_independent_of_old_project_rules() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = Project::default();
        old.import_settings.descending = true;
        old.save(dir.path()).unwrap();
        for name in ["x2.jpg", "x10.jpg"] {
            fs::write(dir.path().join(name), []).unwrap();
        }
        let settings = ImportSettings {
            descending: true,
            ..Default::default()
        };
        let normal = Board::open(dir.path().into(), Default::default()).unwrap();
        let custom = Board::open(dir.path().into(), settings).unwrap();
        assert_eq!(names(normal.project.pending()), ["x2.jpg", "x10.jpg"]);
        assert_eq!(names(custom.project.pending()), ["x10.jpg", "x2.jpg"]);
    }
}

#[cfg(test)]
mod recursive_history {
    use super::*;
    use std::fs;

    #[test]
    fn refresh_shifts_group_and_file_positions_on_both_history_branches() {
        for prepend in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            fs::create_dir(root.join("folder")).unwrap();
            for name in ["a.jpg", "b.jpg", "folder/a.jpg", "folder/b.jpg"] {
                fs::write(root.join(name), []).unwrap();
            }
            let order = ImportSettings {
                prepend,
                ..Default::default()
            };
            let mut board = Board::open(root.into(), order).unwrap();
            let options = ScanOptions {
                depth: 1,
                ..Default::default()
            };
            let plan = board.project.plan_scan(root, order, options).unwrap();
            assert_eq!(board.project.pending().len(), 2);
            board.apply_scan(plan, false);
            assert_eq!(board.project.pending().len(), 3);
            assert_eq!(board.unsaved().imported, 4);
            assert!(board.scan_changed() && !board.can_step(false));
            board.save().unwrap();
            board.selection.replace(Lane::Pending, [0, 2]);
            board.focus = Some(Source(Lane::Pending, 2));
            board
                .place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
                .unwrap();
            board.step(false);
            fs::write(root.join("folder/x.jpg"), []).unwrap();
            fs::write(root.join("c.jpg"), []).unwrap();
            board.refresh(order).unwrap();
            let before = board.project.clone();
            assert_eq!(before.pending().len(), 5);
            assert_eq!(board.unsaved().order, OrderChange::Unchanged);
            let expected = if prepend { [1, 4] } else { [0, 3] };
            assert_eq!(board.selection.indices().collect::<Vec<_>>(), expected);
            board.step(true);
            assert_eq!(board.current().len(), 2);
            assert_eq!(board.project.pending().len(), 3);
            fs::write(root.join("folder/y.jpg"), []).unwrap();
            board.refresh(order).unwrap();
            assert_eq!(board.unsaved().order, OrderChange::Undo(1));
            board.step(false);
            assert_eq!(board.unsaved().order, OrderChange::Unchanged);
            assert_eq!(board.project.pending().len(), 6);
            let expected = if prepend { [2, 5] } else { [0, 4] };
            assert_eq!(board.selection.indices().collect::<Vec<_>>(), expected);
            assert!(board.focus == Some(Source(Lane::Pending, expected[1])));
            assert!(
                board
                    .project
                    .pending()
                    .iter()
                    .any(|i| matches!(i,Item::Group(g) if g.name=="folder_new_2"))
            );
            board.step(true);
            board.save().unwrap();
            let reopened = Board::open(root.into(), order).unwrap();
            assert_eq!(reopened.project, board.project);
            assert!(reopened.new_files.is_empty() && !reopened.has_changes());
        }
    }

    #[test]
    fn depth_only_change_is_a_setting_and_does_not_trigger_autosave() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.save().unwrap();
        let opts = ScanOptions {
            depth: 3,
            ..Default::default()
        };
        let plan = b
            .project
            .plan_scan(dir.path(), Default::default(), opts)
            .unwrap();
        b.apply_scan(plan, false);
        assert!(b.scan_changed() && b.has_changes());
        assert!(!b.order_dirty && b.deadline.is_none() && !b.can_step(false));
        b.save().unwrap();
        assert_eq!(Project::open(dir.path()).unwrap().0.scan_options(), opts);
    }
}

#[test]
#[ignore = "10,000 recorded paths, 40 edits, 40 undos and 40 redos in an isolated test process"]
fn measure_large_history() {
    let dir = tempfile::tempdir().unwrap();
    let files: Vec<_> = (0..10_000)
        .map(|i| format!("test_album_2026_sample_image_{i:05}.jpg"))
        .collect();
    let record = serde_json::json!({"version":1,"ordered":[],"pending":files,"excluded":[]});
    std::fs::write(dir.path().join(crate::project::RECORD), record.to_string()).unwrap();
    drop(record);
    let mut board = Board::open(dir.path().into(), Default::default()).unwrap();
    let started = Instant::now();
    for i in 0..40 {
        board
            .place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, i))
            .unwrap();
    }
    eprintln!("40 edits: {:?}", started.elapsed());
    assert_eq!(board.undo.len(), 40);
    assert_eq!(board.unsaved().order, OrderChange::Undo(40));
    let started = Instant::now();
    for _ in 0..40 {
        board.step(false);
    }
    assert_eq!(board.project, board.baseline);
    assert!(!board.order_dirty);
    for _ in 0..40 {
        board.step(true);
    }
    assert_eq!(board.project.ordered().len(), 40);
    assert_eq!(board.project.pending().len(), 9960);
    eprintln!("40 undos + 40 redos: {:?}", started.elapsed());
}
