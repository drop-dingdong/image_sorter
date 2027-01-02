//! 工作区状态、扫描合并、保存基线和编辑历史。
mod commands;
mod references;
pub(super) use references::ReferenceEdit;
#[cfg(test)]
mod tests;

use super::{selection::Selection, sessions::SessionId};
pub use crate::project::Lane;
use crate::project::history::{Order, Paths};
use crate::project::{
    AlbumSource, Error, Group, ImportSettings, Insertions, Item, NamedProject, NamedRecord, Panel,
    Project, ProjectId, ProjectKind, Repair, ScanOptions, ScanPlan, ScanProgress,
    storage::RecordTarget,
};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(PartialEq, Eq)]
enum AlbumEdit {
    Other,
    Removed,
    Added,
}

// 每步保存一份紧凑排列，导航端点不随之后的浏览变化。
struct Snapshot {
    order: Order,
    before: Location,
    after: Location,
    // 仅记录该步使之暂时离开工程的缺失路径。显式成员操作在文件恢复后仍可重做。
    missing: HashSet<String>,
    album_edit: AlbumEdit,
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
            Self::Archived => unreachable!("archive is managed outside the workspace"),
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

enum Record {
    Default {
        target: RecordTarget,
        saved: Option<Vec<u8>>,
    },
    Named(NamedRecord),
}

impl Record {
    fn kind(&self) -> ProjectKind {
        match self {
            Self::Default { .. } => ProjectKind::Root,
            Self::Named(record) => record.info().kind,
        }
    }

    fn exists(&self) -> bool {
        !matches!(self, Self::Default { saved: None, .. })
    }
}

pub struct Board {
    pub(super) session: SessionId,
    /// 图片根目录，供扫描、预览及导出解析相对路径。
    pub dir: PathBuf,
    record: Record,
    pub project: Project,
    pub path: Vec<usize>,
    pub missing: HashSet<String>,
    pub order_dirty: bool,
    pub new_files: HashSet<String>,
    pub(super) status: super::status::Status,
    pub(super) album_view: Option<Box<super::projects::album_view::AlbumView>>,
    pub(super) pending_insertions: Option<Insertions>,
    pub focus: Option<Source>,
    pub selection: Selection,
    pub reveal: bool,
    paths: Paths,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    // 保存时的排列加上之后导入的图片，与历史快照使用相同的插入规则。
    baseline: Project,
    // 清理也可能恰好撤掉所有未保存的新增图片。用真实保存状态判断 Unsaved。
    saved_order: Project,
    imported: usize,
    check_baseline: bool,
    pub deadline: Option<Instant>,
    // 保存失败后保留原因。继续编辑、切换标签或重新开启自动保存均不能解除暂停。
    pub(super) save_error: Option<String>,
    pub saved_scan: ScanOptions,
    pub notices: Vec<String>,
}

impl Board {
    pub(super) fn id(&self) -> ProjectId {
        match &self.record {
            Record::Default { .. } => ProjectId::Default,
            Record::Named(record) => record.info().id,
        }
    }

    pub(super) fn name(&self) -> &str {
        match &self.record {
            Record::Default { .. } => "Default",
            Record::Named(record) => &record.info().name,
        }
    }

    pub(super) fn kind(&self) -> ProjectKind {
        self.record.kind()
    }

    pub(super) fn read_named(
        dir: PathBuf,
        id: ProjectId,
        order: ImportSettings,
        progress: &ScanProgress,
    ) -> Result<Self, Error> {
        progress.check()?;
        Self::from_named(NamedProject::open(&dir, id)?, order, progress)
    }

    pub(super) fn from_named(
        named: NamedProject,
        order: ImportSettings,
        progress: &ScanProgress,
    ) -> Result<Self, Error> {
        let dir = named.image_root().to_owned();
        let (record, project) = named.into_parts();
        Self::from_loaded(dir, Record::Named(record), project, order, progress)
    }

    pub(super) fn rename_project(&mut self, name: &str) -> Result<(), Error> {
        match &mut self.record {
            Record::Named(record) => record.rename(name),
            Record::Default { .. } => {
                Err(std::io::Error::other("Default cannot be renamed.").into())
            }
        }
    }

    pub(super) fn change_source(&mut self, source: AlbumSource) -> Result<(), Error> {
        let Record::Named(record) = &mut self.record else {
            return Err(Error::Position);
        };
        record.change_source(source)
    }

    pub(super) fn removal_record(&self) -> Result<&NamedRecord, Error> {
        let Record::Named(record) = &self.record else {
            return Err(Error::Position);
        };
        if self.has_changes() {
            return Err(std::io::Error::other("Save changes before removing this project.").into());
        }
        Ok(record)
    }

    pub(super) fn apply_reset(&mut self, project: Project) -> Result<bool, Error> {
        if self.project.same_order(&project) {
            return Ok(false);
        }
        self.edit(|b| {
            b.project = project;
            b.path.clear();
            b.selection.clear();
            b.focus = None;
            b.reveal = false;
            b.pending_insertions = None;
            Ok(())
        })?;
        Ok(true)
    }

    /// 创建和派生使用刚写入的精确快照，不在首次激活时再次扫描。
    pub(super) fn created(named: NamedProject, missing: HashSet<String>) -> Self {
        let dir = named.image_root().to_owned();
        let (record, project) = named.into_parts();
        let mut board = Self::snapshot(dir, Record::Named(record), project);
        board.missing = missing;
        board
    }

    #[cfg(test)]
    pub fn open(dir: PathBuf, order: ImportSettings) -> Result<Self, Error> {
        Self::read(dir, order, &ScanProgress::default())
    }

    pub(super) fn read(
        dir: PathBuf,
        order: ImportSettings,
        progress: &ScanProgress,
    ) -> Result<Self, Error> {
        let record = RecordTarget::default_in(&dir);
        let saved = record.previous()?;
        Self::from_record(dir, record, order, saved, progress)
    }

    pub(super) fn from_record(
        dir: PathBuf,
        record: RecordTarget,
        order: ImportSettings,
        saved: Option<Vec<u8>>,
        progress: &ScanProgress,
    ) -> Result<Self, Error> {
        progress.check()?;
        let project = match &saved {
            Some(data) => Project::from_json(data)?,
            None => Project::default(),
        };
        Self::from_loaded(
            dir,
            Record::Default {
                target: record,
                saved,
            },
            project,
            order,
            progress,
        )
    }

    fn from_loaded(
        dir: PathBuf,
        record: Record,
        project: Project,
        order: ImportSettings,
        progress: &ScanProgress,
    ) -> Result<Self, Error> {
        let mut plan = project.plan_for_kind(
            record.kind(),
            &dir,
            order,
            project.scan_options(),
            progress,
            |_, _| {},
        )?;
        if record.exists() {
            plan.warn_on_upgrade(&project);
        }
        let mut board = Self::snapshot(dir, record, project);
        let first = plan
            .apply(&mut board.project)
            .into_iter()
            .find(|&(_, n)| n > 0)
            .map(|(i, _)| Source(Lane::Pending, i));
        board.baseline = board.project.clone();
        board.notices = plan.notices;
        board.missing = plan.changes.missing.into_iter().collect();
        board.imported = plan.changes.added.len();
        board.new_files = plan.changes.added.into_iter().collect();
        board.reveal = board.has_record() && first.is_some();
        board.focus = first.filter(|_| board.reveal);
        if board.imported > 0 {
            board.changed();
        }
        Ok(board)
    }

    fn snapshot(dir: PathBuf, record: Record, project: Project) -> Self {
        Self {
            session: SessionId::new(),
            dir,
            record,
            saved_scan: project.scan_options(),
            notices: vec![],
            saved_order: project.clone(),
            baseline: project.clone(),
            project,
            path: vec![],
            selection: Selection::default(),
            missing: HashSet::new(),
            order_dirty: false,
            imported: 0,
            check_baseline: false,
            new_files: HashSet::new(),
            status: Default::default(),
            album_view: None,
            pending_insertions: None,
            focus: None,
            reveal: false,
            paths: Paths::default(),
            undo: VecDeque::new(),
            redo: vec![],
            deadline: None,
            save_error: None,
        }
    }

    #[cfg(test)]
    pub fn refresh(&mut self, order: ImportSettings) -> Result<(), Error> {
        let plan = self.project.plan_for_kind(
            self.kind(),
            &self.dir,
            order,
            self.project.scan_options(),
            &ScanProgress::default(),
            |_, _| {},
        )?;
        self.apply_scan(plan, true);
        Ok(())
    }

    // 返回值表示文件恢复是否使一段重做历史失效。
    pub(super) fn apply_scan(&mut self, mut plan: ScanPlan, refresh: bool) -> bool {
        self.status.invalidate();
        if let Some(view) = &mut self.album_view {
            view.reload();
        }
        if !refresh && self.selection.len() == 0 {
            self.status.show_selection = false;
        }
        // 撤销清理后文件已恢复，不再允许重做把真实文件从记录中移除。
        let missing: HashSet<_> = std::mem::take(&mut plan.changes.missing)
            .into_iter()
            .collect();
        let conflict = self.redo.iter().rposition(|s| {
            s.album_edit == AlbumEdit::Other && s.missing.iter().any(|f| !missing.contains(f))
        });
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
                .missing
                .iter()
                .any(|f| returned.contains(f.as_str()))
            {
                // 撤销到清理前，已恢复的文件沿用原位置，不重复导入，也不再标缺失。
                let next = filtered.as_ref().unwrap_or(plan).without(&snapshot.missing);
                added = self.paths.additions(&next);
                filtered = Some(next);
                snapshot.missing.retain(|f| !returned.contains(f.as_str()));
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
        let result = match &mut self.record {
            Record::Default { target, saved } => target
                .write(&self.project, Some(saved.as_deref()))
                .map(|bytes| *saved = Some(bytes)),
            Record::Named(record) => record.write(&self.project),
        };
        self.save_error = result.as_ref().err().map(ToString::to_string);
        result?;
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
        self.schedule_save(Instant::now());
    }

    pub(super) fn schedule_save(&mut self, now: Instant) {
        self.deadline =
            (self.order_dirty && self.save_error.is_none()).then(|| now + Duration::from_secs(3));
    }

    pub(super) fn has_record(&self) -> bool {
        self.record.exists()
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
            if let Some(view) = &mut self.album_view {
                view.clear_groups();
            }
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
                missing: HashSet::new(),
                album_edit: AlbumEdit::Other,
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
        if let Some(view) = &mut self.album_view {
            view.clear_groups();
        }
        let kind = self.kind();
        target.order.swap(&mut self.project, &mut self.paths, kind);
        // 移出和撤销追加都使成员消失。记住最近一次刷新后的缺失状态，只在成员回来时恢复。
        let losing_members = match target.album_edit {
            AlbumEdit::Added => !redo,
            AlbumEdit::Removed | AlbumEdit::Other => redo,
        };
        if losing_members {
            if target.album_edit != AlbumEdit::Other {
                target.missing.clear();
                if !self.missing.is_empty() {
                    let members = self.project.files().expect("valid album history");
                    target.missing.extend(
                        self.missing
                            .iter()
                            .filter(|f| !members.contains(f.as_str()))
                            .cloned(),
                    );
                }
            }
            if !target.missing.is_empty() {
                self.check_baseline = true;
                self.missing.retain(|f| !target.missing.contains(f));
            }
        } else {
            self.missing.extend(target.missing.iter().cloned());
        }
        if redo {
            self.undo.push_back(target);
        } else {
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
        self.undo.back_mut().unwrap().missing = missing;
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
                        Lane::Archived => unreachable!(),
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
            Lane::Archived => self.project.archived().len(),
        }
    }

    pub fn tile(&self, Source(lane, i): Source) -> Tile<'_> {
        let item = match lane {
            Lane::Ordered => &self.current()[i],
            Lane::Pending => &self.project.pending()[i],
            Lane::Excluded => return Tile::File(&self.project.excluded()[i]),
            Lane::Archived => return Tile::File(&self.project.archived()[i]),
        };
        match item {
            Item::Image { file } => Tile::File(file),
            Item::Group(g) => Tile::Folder(g),
        }
    }

    // 查找和维护都使用从面板根部出发的真实下标，避免同名组或同名文件混淆。
    pub(super) fn locate(&mut self, lane: Lane, parent: &[usize], index: usize) {
        self.reveal_unfiltered();
        let card = match lane {
            Lane::Ordered => {
                self.path = parent.to_vec();
                index
            }
            Lane::Pending => parent.first().copied().unwrap_or(index),
            Lane::Excluded | Lane::Archived => index,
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
