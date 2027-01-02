//! 按路径确认冲突，按来源卡片顺序生成一次可撤销的 Pending 追加。
use super::{Mode, Picker, Project, ProjectKind};
use crate::editor::board::position;
use crate::project::{ImagePosition, Item, Lane, ResourceId, ScanProgress, regular_source};
use indexmap::IndexMap;
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Status {
    Archived,
    Excluded,
    Existing,
    New,
}

pub(super) struct Entry {
    pub status: Status,
    pub selected: bool,
    pub missing: bool,
    pub source: Vec<usize>,
    pub target: Vec<ImagePosition>,
}

impl Entry {
    pub fn locations(&self) -> String {
        self.target
            .iter()
            .map(|pos| format!("{:?} {}", pos.lane, position(pos.indices())))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub(super) struct Batch {
    // 插入顺序是资源首次出现的顺序。只调整显示索引，避免按冲突类别重排输出。
    pub entries: IndexMap<String, Entry>,
    pub display: Vec<usize>,
    pub new: usize,
    pub excluded: usize,
    pub archived: usize,
    pub missing_new: usize,
    pub repeated: usize,
}

#[derive(Default)]
pub(super) struct Plan {
    pub next: Option<Project>,
    pub upgrade: Option<u32>,
    pub missing: HashSet<String>,
    pub positions: usize,
    pub restored: usize,
    pub from_archive: usize,
    pub existing: usize,
    pub images: usize,
    pub preview: Vec<String>,
}

impl Batch {
    pub fn prepare(
        dir: &Path,
        before: &Project,
        picker: &Picker,
        progress: &ScanProgress,
    ) -> Result<Self, String> {
        let references = before.references(dir).map_err(|e| e.to_string())?;
        let mut entries = IndexMap::<String, Entry>::new();
        let paths = Project::member_paths(&picker.items).map_err(|e| e.to_string())?;
        let count = paths.len();
        for (index, path) in paths.into_iter().enumerate() {
            progress.check().map_err(|e| e.to_string())?;
            if let Some(entry) = entries.get_mut(&path) {
                entry.source.push(index);
                continue;
            }
            let target = references.positions(ResourceId {
                image_root: dir,
                relative_path: &path,
            });
            let status = match target.first() {
                None => Status::New,
                Some(pos) if pos.lane == Lane::Archived => Status::Archived,
                Some(pos) if pos.lane == Lane::Excluded => Status::Excluded,
                Some(_) => Status::Existing,
            };
            let missing = regular_source(dir, &path).is_err();
            let selected =
                status == Status::New || (status == Status::Existing && picker.mode == Mode::Copy);
            entries.insert(
                path,
                Entry {
                    status,
                    selected,
                    missing,
                    source: vec![index],
                    target: target.to_vec(),
                },
            );
        }
        let mut display: Vec<_> = (0..entries.len()).collect();
        display.sort_by_key(|&i| entries[i].status);
        Ok(Self {
            new: entries.values().filter(|e| e.status == Status::New).count(),
            missing_new: entries
                .values()
                .filter(|e| e.status == Status::New && e.missing)
                .count(),
            archived: entries
                .values()
                .filter(|e| e.status == Status::Archived)
                .count(),
            excluded: entries
                .values()
                .filter(|e| e.status == Status::Excluded)
                .count(),
            repeated: count - entries.len(),
            entries,
            display,
        })
    }

    pub fn plan(
        &self,
        before: &Project,
        kind: ProjectKind,
        picker: &Picker,
    ) -> Result<Plan, String> {
        let mut restore = HashSet::new();
        let mut plan = Plan::default();
        for (path, entry) in &self.entries {
            if !entry.selected {
                continue;
            }
            if entry.missing {
                plan.missing.insert(path.clone());
            }
            match entry.status {
                Status::Archived | Status::Excluded => {
                    plan.from_archive += usize::from(entry.status == Status::Archived);
                    restore.insert(path.clone());
                }
                Status::Existing => plan.existing += 1,
                Status::New => (),
            }
            plan.images += 1;
            plan.positions += if picker.mode == Mode::Add {
                1
            } else {
                entry.source.len()
            };
        }
        if plan.images == 0 {
            return Ok(plan);
        }
        plan.restored = restore.len();
        let result = if picker.mode == Mode::Add {
            let paths: Vec<_> = self
                .entries
                .iter()
                .filter(|(_, e)| e.selected)
                .map(|(p, _)| p.clone())
                .collect();
            if plan.existing == 0 && restore.is_empty() {
                before.with_members(kind, &paths)
            } else {
                before.with_arrangement(
                    kind,
                    paths.into_iter().map(|file| Item::Image { file }).collect(),
                    &restore,
                )
            }
        } else {
            let mut items = picker.items.to_vec();
            retain_selected(&mut items, &self.entries);
            before.with_arrangement(kind, items, &restore)
        };
        let (next, upgrade) = result.map_err(|e| e.to_string())?;
        let start = before.pending().len();
        describe(
            &next.pending()[start..],
            start,
            &mut Vec::new(),
            &mut plan.preview,
        );
        plan.next = Some(next);
        plan.upgrade = upgrade;
        Ok(plan)
    }
}

fn retain_selected(items: &mut Vec<Item>, entries: &IndexMap<String, Entry>) {
    items.retain_mut(|item| match item {
        Item::Image { file } => entries[file.as_str()].selected,
        Item::Group(group) => {
            retain_selected(&mut group.children, entries);
            !group.children.is_empty()
        }
    });
}

fn describe(items: &[Item], start: usize, parents: &mut Vec<usize>, lines: &mut Vec<String>) {
    for (i, item) in items.iter().enumerate() {
        parents.push(start + i);
        let location = position(parents.iter().copied());
        match item {
            Item::Image { file } => lines.push(format!("Pending {location} · {file}")),
            Item::Group(group) => {
                lines.push(format!("Pending {location} · Group · {}", group.name));
                describe(&group.children, 0, parents, lines);
            }
        }
        parents.pop();
    }
}
