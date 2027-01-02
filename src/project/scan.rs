//! 一次扫描先生成只读导入计划。确认后把同一批新增内容合并到当前工程和历史快照。
use super::{
    Error, Group, ImportSettings, Item, MAX_GROUP_DEPTH, Project, ProjectKind, Result, export,
    regular_source, storage,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::{fs, io, path::Path};

/// 扫描线程只写入计数，调用方可以随时请求取消。计数包含已知图片和导出副本。
#[derive(Default)]
pub(crate) struct ScanProgress {
    cancelled: AtomicBool,
    folders: AtomicUsize,
    images: AtomicUsize,
}

impl ScanProgress {
    pub fn counts(&self) -> (usize, usize) {
        (
            self.folders.load(Ordering::Relaxed),
            self.images.load(Ordering::Relaxed),
        )
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn check(&self) -> io::Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Scan cancelled"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub added: Vec<String>,
    pub missing: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScanOptions {
    /// 仅限制新图片的发现范围。0 表示只扫描当前层。
    pub depth: u8,
    pub prefer_records: bool,
    pub skip_exports: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            depth: 0,
            prefer_records: true,
            skip_exports: true,
        }
    }
}

impl ScanOptions {
    pub(super) fn validate(self) -> Result<()> {
        if self.depth as usize > MAX_GROUP_DEPTH {
            return Err(Error::Group);
        }
        Ok(())
    }
}

// 记录新增扩展名时要提高工程版本，旧版程序不认识这些路径。
fn extended_extension(ext: &str) -> bool {
    ["webp", "gif", "bmp", "tif", "tiff"]
        .iter()
        .any(|e| ext.eq_ignore_ascii_case(e))
}

pub(super) fn extended(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, ext)| extended_extension(ext))
}

pub(super) fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["jpg", "jpeg", "png"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
                || extended_extension(ext)
        })
}

pub(super) fn valid_image_path(file: &str) -> bool {
    !file.contains(['\\', '\0'])
        && supported(Path::new(file))
        && file.split('/').all(|s| {
            !matches!(s, "" | "." | "..")
                && !matches!(s.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', ..])
        })
        && file.matches('/').count() <= MAX_GROUP_DEPTH
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ScanPlan {
    pub options: ScanOptions,
    pub changes: Changes,
    pub groups: Vec<Item>,
    pub singles: Vec<Item>,
    pub excluded: Vec<String>,
    pub notices: Vec<String>,
    pub exports: Vec<String>,
    pub copies: usize,
    pub inherited: usize,
    prepend: bool,
    pub(super) extended: bool,
}

pub(crate) type Insertions = [(usize, usize); 2];

impl ScanPlan {
    fn check_missing(
        &mut self,
        dir: &Path,
        known: &BTreeSet<&str>,
        progress: &ScanProgress,
        mut checked: impl FnMut(&str, Option<&fs::Metadata>),
    ) -> Result<()> {
        for file in known {
            progress.check()?;
            let metadata = regular_source(dir, file).ok();
            checked(file, metadata.as_ref());
            if metadata.is_none() {
                self.changes.missing.push(file.to_string());
            }
        }
        Ok(())
    }

    pub(crate) fn warn_on_upgrade(&mut self, project: &Project) {
        if self.extended && project.version < 4 {
            self.notices.insert(
                0,
                "New image formats require v4. Saving or auto-saving prevents opening in older builds.".into(),
            );
        }
    }

    pub(super) fn positions(&self, prefix: usize, len: usize) -> Insertions {
        let group_at = if self.prepend { 0 } else { prefix };
        let single_at = if self.prepend { prefix } else { len } + self.groups.len();
        [
            (group_at, self.groups.len()),
            (single_at, self.singles.len()),
        ]
    }

    pub fn apply(&self, project: &mut Project) -> Insertions {
        let prefix = project
            .pending
            .iter()
            .take_while(|i| matches!(i, Item::Group(_)))
            .count();
        let positions = self.positions(prefix, project.pending.len());
        for ((at, count), items) in positions.into_iter().zip([&self.groups, &self.singles]) {
            if count > 0 {
                Arc::make_mut(&mut project.pending).splice(at..at, items.iter().cloned());
            }
        }
        if !self.excluded.is_empty() {
            Arc::make_mut(&mut project.excluded).extend_from_slice(&self.excluded);
        }
        if self.options.depth > 0 || project.recursion.is_some() {
            project.recursion = Some(self.options);
        }
        if project.version < 5 {
            project.version = project.record_version(self.extended || project.version == 4);
        }
        positions
    }
}

#[derive(Default)]
struct Folder {
    folders: BTreeMap<String, Folder>,
    files: Vec<String>,
}

struct Scan<'a> {
    progress: &'a ScanProgress,
    root: &'a Path,
    order: ImportSettings,
    plan: ScanPlan,
    known: BTreeSet<&'a str>,
    seen_dirs: HashSet<String>,
    remaining: BTreeSet<String>,
    copies: HashSet<String>,
}

fn remember_dirs(dirs: &mut HashSet<String>, file: &str) {
    for (i, _) in file.match_indices('/') {
        dirs.insert(file[..i].to_owned());
    }
}

impl Scan<'_> {
    fn walk(&mut self, prefix: &str, depth: u8) -> Result<()> {
        self.progress.check()?;
        let dir = self.root.join(prefix);
        self.progress.folders.fetch_add(1, Ordering::Relaxed);
        if depth > 0 {
            match export::listed_files(&dir) {
                Ok(Some(files)) => {
                    self.plan.exports.push(prefix.to_owned());
                    self.copies
                        .extend(files.into_iter().map(|file| format!("{prefix}{file}")));
                }
                Ok(None) => (),
                Err(e) => self.plan.notices.push(format!(
                    "{prefix} · Cannot verify export list. Files will be included. {e}"
                )),
            }
        }
        for entry in fs::read_dir(&dir)? {
            self.progress.check()?;
            let entry = entry?;
            let ty = entry.file_type()?;
            let recurse = ty.is_dir() && depth < self.plan.options.depth;
            let image = ty.is_file() && supported(&entry.path());
            if !recurse && !image {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|s| Error::File(s.to_string_lossy().into()))?;
            let file = format!("{prefix}{name}");
            if recurse {
                // 忽略尚未发布的 tempfile 导出暂存目录。
                let staging = name
                    .strip_prefix(".image-sorter-")
                    .is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_alphanumeric()));
                if !staging && !storage::named::skip_directory(&dir, &name)? {
                    self.walk(&format!("{file}/"), depth + 1)?;
                }
            } else {
                self.progress.images.fetch_add(1, Ordering::Relaxed);
                if self.known.remove(file.as_str()) {
                    continue;
                }
                if !valid_image_path(&file) {
                    return Err(Error::File(file));
                }
                if self.copies.contains(&file) {
                    self.plan.copies += 1;
                    if self.plan.options.skip_exports {
                        continue;
                    }
                }
                self.remaining.insert(file);
            }
        }
        Ok(())
    }

    fn take_file(&mut self, prefix: &str, file: &str) -> Option<String> {
        let path = format!("{prefix}{file}");
        if !self.remaining.remove(&path) {
            return None;
        }
        remember_dirs(&mut self.seen_dirs, &path);
        Some(path)
    }

    fn inherit(
        &mut self,
        items: Vec<Item>,
        prefix: &str,
        depth: usize,
        flat: &mut usize,
    ) -> Result<Vec<Item>> {
        let mut result = Vec::new();
        for item in items {
            self.progress.check()?;
            match item {
                Item::Image { file } => {
                    if let Some(file) = self.take_file(prefix, &file) {
                        result.push(Item::Image { file });
                    }
                }
                Item::Group(mut group) => {
                    group.children = self.inherit(group.children, prefix, depth + 1, flat)?;
                    if !group.children.is_empty() {
                        if depth >= MAX_GROUP_DEPTH {
                            *flat += 1;
                            result.extend(group.children);
                        } else {
                            result.push(Item::Group(group));
                        }
                    }
                }
            }
        }
        Ok(result)
    }

    fn folder(&mut self, folder: Folder, prefix: &str, depth: usize) -> Result<Vec<Item>> {
        self.progress.check()?;
        let mut seeded = Vec::new();
        let dir = self.root.join(prefix);
        if self.plan.options.prefer_records
            && !self.seen_dirs.contains(prefix.trim_end_matches('/'))
        {
            match storage::RecordTarget::default_in(&dir)
                .previous()
                .and_then(|data| data.map(|d| Project::from_json(&d)).transpose())
            {
                Ok(Some(child)) => {
                    if child.has_repeated_references() {
                        self.plan.notices.push(format!("{prefix} · This child uses repeated references. Only the first position of each new image will be imported."));
                    }
                    self.plan.inherited += 1;
                    let mut ordered = Arc::unwrap_or_clone(child.ordered);
                    ordered.extend(Arc::unwrap_or_clone(child.pending));
                    let mut flat = 0;
                    seeded = self.inherit(ordered, prefix, depth, &mut flat)?;
                    if flat > 0 {
                        self.plan.notices.push(format!("{prefix} · Groups beyond level {MAX_GROUP_DEPTH} to flatten in order: {flat}"));
                    }
                    for file in &*child.excluded {
                        if let Some(file) = self.take_file(prefix, file) {
                            self.plan.excluded.push(file);
                        }
                    }
                    // 子目录归档属于子工程。继承时保留排除意图，避免父工程隐式启用 v6。
                    let start = self.plan.excluded.len();
                    for file in &*child.archived {
                        if let Some(file) = self.take_file(prefix, file) {
                            self.plan.excluded.push(file);
                        }
                    }
                    let inherited = self.plan.excluded.len() - start;
                    if inherited > 0 {
                        self.plan.notices.push(format!(
                            "{prefix} · Archived images to import into Excluded: {inherited}"
                        ));
                    }
                }
                Ok(None) => (),
                Err(e) => self
                    .plan
                    .notices
                    .push(format!("{prefix} · Child order ignored. {e}")),
            }
        }
        let mut fresh = self.groups(folder.folders, prefix, depth)?;
        fresh.extend(self.singles(folder.files)?);
        if self.order.prepend {
            fresh.extend(seeded);
            Ok(fresh)
        } else {
            seeded.extend(fresh);
            Ok(seeded)
        }
    }

    fn groups(
        &mut self,
        mut folders: BTreeMap<String, Folder>,
        prefix: &str,
        depth: usize,
    ) -> Result<Vec<Item>> {
        let mut names: Vec<_> = folders.keys().cloned().collect();
        ImportSettings {
            descending: self.order.descending,
            ..Default::default()
        }
        .sort(self.root, &mut names);
        let mut groups = Vec::new();
        for name in names {
            let path = format!("{prefix}{name}");
            let existing = depth == 0 && self.seen_dirs.contains(&path);
            let children = self.folder(
                folders.remove(&name).unwrap(),
                &format!("{path}/"),
                depth + 1,
            )?;
            if children.is_empty() {
                continue;
            }
            let name = if existing {
                format!("{name}_new")
            } else {
                name
            };
            if name.trim().is_empty() {
                return Err(Error::File(path));
            }
            groups.push(Item::Group(Group { name, children }));
        }
        Ok(groups)
    }

    fn singles(&mut self, mut files: Vec<String>) -> Result<Vec<Item>> {
        self.progress.check()?;
        files.retain(|file| self.remaining.remove(file));
        self.order
            .sort_with_progress(self.root, &mut files, self.progress)?;
        Ok(files.into_iter().map(|file| Item::Image { file }).collect())
    }
}

impl Project {
    pub fn scan_options(&self) -> ScanOptions {
        self.recursion.unwrap_or_default()
    }

    pub fn refresh(&mut self, dir: &Path) -> Result<Changes> {
        self.refresh_with(dir, self.import_settings)
    }

    pub fn refresh_with(&mut self, dir: &Path, order: ImportSettings) -> Result<Changes> {
        self.refresh_with_options(dir, order, self.scan_options())
    }

    pub fn refresh_with_options(
        &mut self,
        dir: &Path,
        order: ImportSettings,
        options: ScanOptions,
    ) -> Result<Changes> {
        let plan = self.plan_scan(dir, order, options)?;
        plan.apply(self);
        Ok(plan.changes)
    }

    pub(crate) fn plan_scan(
        &self,
        dir: &Path,
        order: ImportSettings,
        options: ScanOptions,
    ) -> Result<ScanPlan> {
        self.plan_scan_with_progress(dir, order, options, &ScanProgress::default())
    }

    /// 编辑器按工程类型决定是否发现目录中的新图片。相册仅核对已有成员。
    pub(crate) fn plan_for_kind(
        &self,
        kind: ProjectKind,
        dir: &Path,
        order: ImportSettings,
        options: ScanOptions,
        progress: &ScanProgress,
        mut album_member: impl FnMut(&str, Option<&fs::Metadata>),
    ) -> Result<ScanPlan> {
        if kind.discovers_images() {
            return self.plan_scan_with_progress(dir, order, options, progress);
        }
        progress.check()?;
        let mut plan = ScanPlan {
            options: self.scan_options(),
            ..ScanPlan::default()
        };
        plan.check_missing(dir, &self.files()?, progress, |file, metadata| {
            progress.images.fetch_add(1, Ordering::Relaxed);
            album_member(file, metadata);
        })?;
        Ok(plan)
    }

    pub(crate) fn plan_scan_with_progress(
        &self,
        dir: &Path,
        order: ImportSettings,
        options: ScanOptions,
        progress: &ScanProgress,
    ) -> Result<ScanPlan> {
        progress.check()?;
        options.validate()?;
        let known = self.files()?;
        let mut seen_dirs = HashSet::new();
        for file in &known {
            remember_dirs(&mut seen_dirs, file);
        }
        let mut scan = Scan {
            progress,
            root: dir,
            order,
            known,
            seen_dirs,
            plan: ScanPlan {
                options,
                prepend: order.prepend,
                ..ScanPlan::default()
            },
            remaining: BTreeSet::new(),
            copies: HashSet::new(),
        };
        scan.walk("", 0)?;
        scan.plan.exports.sort();
        scan.plan
            .check_missing(dir, &scan.known, progress, |_, _| {})?;
        let mut root = Folder::default();
        for file in &scan.remaining {
            progress.check()?;
            let mut folder = &mut root;
            let mut parts = file.split('/').peekable();
            while let Some(part) = parts.next() {
                if parts.peek().is_some() {
                    folder = folder.folders.entry(part.to_owned()).or_default();
                }
            }
            folder.files.push(file.clone());
        }
        scan.plan.groups = scan.groups(root.folders, "", 0)?;
        // 之前的新增组可能仍在 Pending，同名批次使用可区分的后缀。
        let mut used: HashSet<_> = self
            .pending
            .iter()
            .filter_map(|item| match item {
                Item::Group(g) => Some(g.name.clone()),
                _ => None,
            })
            .collect();
        for item in &mut scan.plan.groups {
            if let Item::Group(g) = item
                && !used.insert(g.name.clone())
            {
                let base = g.name.clone();
                let mut suffix = 2;
                loop {
                    g.name = format!("{base}_{suffix}");
                    if used.insert(g.name.clone()) {
                        break;
                    }
                    suffix += 1;
                }
            }
        }
        scan.plan.singles = scan.singles(root.files)?;
        progress.check()?;
        fn append(items: &[Item], out: &mut Vec<String>) {
            for item in items {
                match item {
                    Item::Image { file } => out.push(file.clone()),
                    Item::Group(g) => append(&g.children, out),
                }
            }
        }
        let mut plan = scan.plan;
        append(&plan.groups, &mut plan.changes.added);
        append(&plan.singles, &mut plan.changes.added);
        plan.changes.added.extend_from_slice(&plan.excluded);
        plan.extended = plan.changes.added.iter().any(|file| extended(file));
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_stops_scans_and_progress_includes_filtered_and_known_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("known.jpg"), []).unwrap();
        let (p, _) = Project::open(root).unwrap();
        fs::create_dir(root.join("export")).unwrap();
        fs::write(root.join("export/x.jpg"), []).unwrap();
        fs::write(root.join("export/y.jpg"), []).unwrap();
        fs::write(
            root.join("export").join(export::MARKER),
            br#"{"version":1,"layout":"flat","files":["x.jpg"]}"#,
        )
        .unwrap();
        let progress = ScanProgress::default();
        let options = ScanOptions {
            depth: 1,
            ..Default::default()
        };
        let plan = p
            .plan_scan_with_progress(root, Default::default(), options, &progress)
            .unwrap();
        assert_eq!(progress.counts(), (2, 3));
        assert_eq!(plan.changes.added, ["export/y.jpg"]);
        progress.cancel();
        let result = p.plan_scan_with_progress(root, Default::default(), options, &progress);
        assert!(matches!(result, Err(Error::Io(e)) if e.kind() == io::ErrorKind::Interrupted));
        assert_eq!(progress.counts(), (2, 3));
        assert!(!root.join(super::super::RECORD).exists());
    }
}
