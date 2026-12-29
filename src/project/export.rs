//! 只读排序快照。预览和复制共享同一份计划，避免在导出时修改工程。
use super::{FileStamp, Item, Project, regular_source, source::open_regular};
use crate::idx_name::IndexName;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

pub const MARKER: &str = ".image_sorter_export.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    #[default]
    Flat,
    Folders,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub layout: Layout,
    pub keep_name: bool,
    /// 仅在保留原名时生效。默认不读取工作目录上方的导出清单。
    pub search_above_root: bool,
    pub write_record: bool,
}

#[derive(Debug)]
pub struct Entry {
    pub source: String,
    pub output: String,
    original_name: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Manifest {
    version: u32,
    layout: Layout,
    files: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    original_names: BTreeMap<String, String>,
}

impl Manifest {
    fn new(layout: Layout, entries: &[Entry]) -> Self {
        let original_names: BTreeMap<_, _> = entries
            .iter()
            .filter_map(|e| {
                e.original_name
                    .as_ref()
                    .map(|name| (e.output.clone(), name.clone()))
            })
            .collect();
        Self {
            version: if original_names.is_empty() { 1 } else { 2 },
            layout,
            files: entries.iter().map(|e| e.output.clone()).collect(),
            original_names,
        }
    }
}

fn read_manifest(dir: &Path) -> io::Result<Option<Manifest>> {
    let path = dir.join(MARKER);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_file() => return Err(invalid("Expected a regular export manifest")),
        _ => (),
    }
    let manifest: Manifest = serde_json::from_reader(io::BufReader::new(open_regular(&path)?))?;
    if !matches!(manifest.version, 1 | 2)
        || manifest
            .files
            .iter()
            .any(|file| !super::scan::valid_image_path(file))
    {
        return Err(invalid("Invalid or unsupported export manifest"));
    }
    Ok(Some(manifest))
}

pub(super) fn listed_files(dir: &Path) -> io::Result<Option<Vec<String>>> {
    Ok(read_manifest(dir)?.map(|m| m.files))
}

// 只为本次导出的图片查找原名。不同子目录共享同一份清单，只解析一次。
fn source_names(
    root: &Path,
    ordered: &[Item],
    search_above_root: bool,
) -> BTreeMap<String, String> {
    fn by_folder<'a>(items: &'a [Item], folders: &mut BTreeMap<&'a str, Vec<&'a str>>) {
        for item in items {
            match item {
                Item::Image { file } => {
                    let parent = file.rsplit_once('/').map_or("", |(dir, _)| dir);
                    folders.entry(parent).or_default().push(file);
                }
                Item::Group(g) => by_folder(&g.children, folders),
            }
        }
    }

    let mut names = BTreeMap::new();
    let Ok(root) = root.canonicalize() else {
        return names;
    };
    let mut cache = BTreeMap::new();
    let mut folders = BTreeMap::new();
    by_folder(ordered, &mut folders);
    for (parent, files) in folders {
        let mut dir = root.clone();
        if !parent.is_empty()
            && !parent.split('/').all(|part| {
                #[cfg(windows)]
                if !super::source::windows_component(part) {
                    return false;
                }
                dir.push(part);
                fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir())
            })
        {
            continue;
        }
        for ancestor in dir.ancestors().take(super::MAX_GROUP_DEPTH + 1) {
            if !search_above_root && !ancestor.starts_with(&root) {
                break;
            }
            let cached = cache.entry(ancestor.to_owned()).or_insert_with(|| {
                read_manifest(ancestor).map(|manifest| {
                    manifest.map(|mut m| {
                        let mut matched = BTreeMap::new();
                        if m.version == 2 {
                            for path in m.files {
                                if let Some(name) = m.original_names.remove(&path)
                                    && validate_component(&name).is_ok()
                                    && super::scan::supported(Path::new(&name))
                                    && path.strip_suffix(&name).is_some_and(|p| p.ends_with('_'))
                                {
                                    matched.insert(ancestor.join(path), name);
                                }
                            }
                        }
                        (m.layout, matched)
                    })
                })
            });
            match cached {
                Ok(None) => continue,
                Ok(Some((layout, matched))) if ancestor == dir || *layout == Layout::Folders => {
                    for &file in &files {
                        if let Some(original) = matched.get(&root.join(file)) {
                            names.insert(file.to_owned(), original.clone());
                        }
                    }
                }
                _ => (),
            }
            break;
        }
    }
    names
}

#[derive(Debug)]
pub struct Plan {
    root: PathBuf,
    target: PathBuf,
    entries: Vec<Entry>,
    layout: Layout,
    record: Option<Project>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, message.into())
}

fn check_target(path: &Path) -> io::Result<()> {
    if path.file_name().is_none() {
        return Err(invalid("Enter a new folder name"));
    }
    #[cfg(windows)]
    if !path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(super::source::windows_component)
    {
        return Err(invalid("Invalid Windows destination folder name"));
    }
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::Error::new(
            ErrorKind::AlreadyExists,
            format!("Destination already exists: {}", path.display()),
        )),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn parent_of(target: &Path) -> &Path {
    target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// 只建议空闲名称，不预先创建或占用目标。最终发布时仍验证目标。
pub fn available_target(target: &Path) -> io::Result<PathBuf> {
    let Some(name) = target.file_name().and_then(|n| n.to_str()) else {
        return Err(invalid("Enter a new folder name"));
    };
    if !parent_of(target).is_dir() {
        return Err(invalid("Destination parent folder does not exist"));
    }
    let mut candidate = target.to_owned();
    for suffix in 1u64.. {
        match check_target(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                candidate = target.with_file_name(format!("{name}_{suffix}"));
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

fn validate_component(name: &str) -> io::Result<()> {
    if name.len() > 255 {
        return Err(invalid(format!("Name exceeds 255 bytes: {name}")));
    }
    if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || matches!(name.trim(), "." | ".." | "")
        || name.ends_with(['.', ' '])
    {
        return Err(invalid(format!("Invalid export name: {name:?}")));
    }
    Ok(())
}

fn collect(
    items: &[Item],
    start: &IndexName,
    prefix: &str,
    options: Options,
    originals: &BTreeMap<String, String>,
    entries: &mut Vec<Entry>,
) -> io::Result<()> {
    let mut names = start.clone();
    for item in items {
        let index = names.next().ok_or_else(|| {
            invalid(format!(
                "Not enough names for {} items in {prefix:?}",
                items.len()
            ))
        })?;
        match item {
            Item::Image { file } => {
                let basename = file.rsplit('/').next().unwrap();
                let original_name = options.keep_name.then(|| {
                    originals
                        .get(file)
                        .map(String::as_str)
                        .unwrap_or(basename)
                        .to_owned()
                });
                let output = if let Some(name) = &original_name {
                    format!("{prefix}{index}_{name}")
                } else {
                    let ext = file.rsplit_once('.').ok_or_else(|| invalid(file))?.1;
                    format!("{prefix}{index}.{ext}")
                };
                validate_component(output.rsplit('/').next().unwrap())?;
                entries.push(Entry {
                    source: file.clone(),
                    output,
                    original_name,
                });
            }
            Item::Group(g) => {
                validate_component(&g.name)?;
                let sep = match options.layout {
                    Layout::Flat => '_',
                    Layout::Folders => '/',
                };
                let next = format!("{prefix}{index}_{}{sep}", g.name);
                let component = next.trim_end_matches('/').rsplit('/').next().unwrap();
                validate_component(component)?;
                collect(&g.children, start, &next, options, originals, entries)?;
            }
        }
    }
    Ok(())
}

// 仅复制 Ordered 的结构，按相同的深度优先顺序使用副本文件名。
fn output_record(project: &Project, pattern: &str, entries: &[Entry], layout: Layout) -> Project {
    fn rename(items: &mut [Item], entries: &mut std::slice::Iter<'_, Entry>) {
        for item in items {
            match item {
                Item::Image { file } => {
                    let entry = entries.next().expect("one export entry per ordered image");
                    debug_assert_eq!(*file, entry.source);
                    file.clone_from(&entry.output);
                }
                Item::Group(g) => rename(&mut g.children, entries),
            }
        }
    }
    let mut ordered = project.ordered().to_vec();
    rename(&mut ordered, &mut entries.iter());
    let mut record = Project {
        ordered: ordered.into(),
        export_pattern: Some(pattern.to_owned()),
        ..Project::default()
    };
    if layout == Layout::Folders {
        let depth = entries
            .iter()
            .map(|e| e.output.matches('/').count())
            .max()
            .unwrap_or(0);
        record.recursion = Some(super::ScanOptions {
            depth: depth.max(1) as u8,
            ..Default::default()
        });
    }
    record.version =
        record.record_version(entries.iter().any(|e| super::scan::extended(&e.output)));
    record
}

fn write_json(path: &Path, data: &impl serde::Serialize) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(&serde_json::to_vec_pretty(data)?)?;
    file.sync_all()
}

impl Plan {
    pub fn new(project: &Project, root: &Path, target: &Path, pattern: &str) -> io::Result<Self> {
        Self::with_options(project, root, target, pattern, Options::default())
    }

    pub fn with_options(
        project: &Project,
        root: &Path,
        target: &Path,
        pattern: &str,
        options: Options,
    ) -> io::Result<Self> {
        project.files().map_err(|e| invalid(e.to_string()))?;
        let names = IndexName::new(pattern)
            .ok_or_else(|| invalid("Invalid pattern or capacity overflow. Try a2b3."))?;
        let mut entries = Vec::new();
        let originals = if options.keep_name {
            source_names(root, project.ordered(), options.search_above_root)
        } else {
            BTreeMap::new()
        };
        collect(
            project.ordered(),
            &names,
            "",
            options,
            &originals,
            &mut entries,
        )?;
        if entries.is_empty() {
            return Err(invalid("Move images to Ordered first"));
        }
        let mut seen = HashSet::new();
        #[cfg(target_os = "linux")]
        let absolute = std::path::absolute(target)?;
        for entry in &entries {
            #[cfg(target_os = "linux")]
            if absolute.join(&entry.output).as_os_str().len() >= 4096 {
                return Err(invalid(format!(
                    "Output path is too long: {}",
                    entry.output
                )));
            }
            if !seen.insert(&entry.output) {
                return Err(invalid(format!("Duplicate output: {}", entry.output)));
            }
        }
        check_target(target)?;
        let parent = parent_of(target);
        if !parent.is_dir() {
            return Err(invalid("Destination parent folder does not exist"));
        }
        let record = options
            .write_record
            .then(|| output_record(project, pattern, &entries, options.layout));
        if let Some(record) = &record {
            record.files().map_err(|e| invalid(e.to_string()))?;
        }
        Ok(Self {
            record,
            layout: options.layout,
            root: root.into(),
            target: target.into(),
            entries,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// 仅在全部复制成功后发布目录。回调接收已完成文件数。
    pub fn execute(&self, progress: impl FnMut(usize)) -> io::Result<()> {
        self.execute_cancellable(progress, || false)
    }

    pub fn execute_cancellable(
        &self,
        mut progress: impl FnMut(usize),
        cancelled: impl Fn() -> bool,
    ) -> io::Result<()> {
        let check_cancel = || {
            if cancelled() {
                Err(io::Error::new(ErrorKind::Interrupted, "Export cancelled"))
            } else {
                Ok(())
            }
        };
        check_target(&self.target)?;
        // 在后台建立本次执行的基线，预览阶段不逐个打开图片。
        let mut stamps = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            check_cancel()?;
            let meta = regular_source(&self.root, &entry.source)
                .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", entry.source)))?;
            stamps.push(FileStamp::new(&meta));
        }
        let parent = parent_of(&self.target);
        let stage = tempfile::Builder::new()
            .prefix(".image-sorter-")
            .tempdir_in(parent)?;
        let mut buffer = vec![0u8; 256 * 1024];
        for (i, (entry, stamp)) in self.entries.iter().zip(&stamps).enumerate() {
            check_cancel()?;
            let source = self.root.join(&entry.source);
            let mut copy = || -> io::Result<()> {
                stamp.check(&regular_source(&self.root, &entry.source)?)?;
                let mut input = open_regular(&source)?;
                let meta = input.metadata()?;
                stamp.check(&meta)?;
                let size = meta.len();
                let path = stage.path().join(&entry.output);
                if self.layout == Layout::Folders {
                    fs::create_dir_all(path.parent().unwrap())?;
                }
                let mut output = File::create_new(path)?;
                let mut copied = 0;
                loop {
                    check_cancel()?;
                    let n = match input.read(&mut buffer) {
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        result => result?,
                    };
                    if n == 0 {
                        break;
                    }
                    output.write_all(&buffer[..n])?;
                    copied += n as u64;
                }
                if copied != size {
                    return Err(io::Error::other("File size changed during copy"));
                }
                stamp.check(&input.metadata()?)?;
                output.sync_all()
            };
            copy().map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", entry.source)))?;
            progress(i + 1);
        }
        check_cancel()?;
        let manifest = Manifest::new(self.layout, &self.entries);
        write_json(&stage.path().join(MARKER), &manifest)?;
        if let Some(record) = &self.record {
            write_json(&super::ProjectId::Default.record_path(stage.path()), record)?;
        }
        // 即使某张图片已经复制完成，之后也可能被移动或替换。发布前按路径复核。
        for (entry, stamp) in self.entries.iter().zip(&stamps) {
            check_cancel()?;
            regular_source(&self.root, &entry.source)
                .and_then(|meta| stamp.check(&meta))
                .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", entry.source)))?;
        }
        check_cancel()?;
        publish_directory(stage.path(), &self.target)?;
        let _ = stage.keep();
        Ok(())
    }
}

// 暂存目录和目标同级。即使检查后有其他程序抢先创建了空目录，也不能替换。
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn publish_directory(stage: &Path, target: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, stage, CWD, target, RenameFlags::NOREPLACE)?;
    Ok(())
}

#[cfg(windows)]
pub(super) fn publish_directory(stage: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    // canonicalize 返回带扩展前缀的绝对路径，支持长路径。目标尚不存在，只解析父目录。
    fn wide(path: &Path) -> io::Result<Vec<u16>> {
        let mut units: Vec<_> = path.as_os_str().encode_wide().collect();
        if units.contains(&0) {
            return Err(invalid("NUL in directory path"));
        }
        units.push(0);
        Ok(units)
    }
    let parent = parent_of(target).canonicalize()?;
    let child = |path: &Path| {
        let name = path
            .file_name()
            .ok_or_else(|| invalid("Missing folder name"))?;
        wide(&parent.join(name))
    };
    let from = child(stage)?;
    let to = child(target)?;
    // SAFETY: 两个缓冲区均为有效且以 NUL 结尾的宽字符串，调用结束前保持存活。
    // flags = 0 不允许覆盖现有目标或跨卷复制。
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(super) fn publish_directory(stage: &Path, target: &Path) -> io::Result<()> {
    check_target(target)?;
    fs::rename(stage, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Panel::{Excluded, Ordered, Pending};

    fn fixture() -> (tempfile::TempDir, Project, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.JPG", "b.png", "c.jpg", "d.png"] {
            fs::write(dir.path().join(name), name).unwrap();
        }
        let (mut project, _) = Project::open(dir.path()).unwrap();
        project.move_item(Pending, 1, Ordered(&[]), 0).unwrap();
        project.move_item(Pending, 0, Ordered(&[]), 1).unwrap();
        project.move_item(Pending, 1, Excluded, 0).unwrap();
        let target = dir.path().join("export");
        (dir, project, target)
    }

    #[test]
    fn nested_preview_matches_copies_and_preserves_originals() {
        let (dir, mut p, out) = fixture();
        p.group(&[], 1..2, "子".into()).unwrap();
        p.group(&[], 1..2, "Trip".into()).unwrap();
        let before = p.clone();
        let plan = Plan::new(&p, dir.path(), &out, "a1b1").unwrap();
        assert_eq!(plan.entries()[0].output, "a0.png");
        assert_eq!(plan.entries()[1].output, "a1_Trip_a0_子_a0.JPG");
        let mut completed = vec![];
        plan.execute(|n| completed.push(n)).unwrap();
        assert_eq!(completed, [1, 2]);
        assert_eq!(fs::read_dir(&out).unwrap().count(), 3);
        assert!(out.join(MARKER).is_file());
        for entry in plan.entries() {
            assert_eq!(
                fs::read(out.join(&entry.output)).unwrap(),
                entry.source.as_bytes()
            );
            assert_eq!(
                fs::read(dir.path().join(&entry.source)).unwrap(),
                entry.source.as_bytes()
            );
        }
        assert_eq!(before, p);
    }

    #[test]
    fn folders_restart_numbers_and_manifest_lists_only_relative_copies() {
        let (dir, mut p, out) = fixture();
        p.group(&[], 1..2, "子".into()).unwrap();
        p.group(&[], 1..2, "Trip".into()).unwrap();
        let options = Options {
            layout: Layout::Folders,
            keep_name: true,
            ..Options::default()
        };
        let plan = Plan::with_options(&p, dir.path(), &out, "a1b1", options).unwrap();
        assert!(!out.exists());
        let paths = ["a0_b.png", "a1_Trip/a0_子/a0_a.JPG"];
        plan.execute(|_| {}).unwrap();
        for (entry, path) in plan.entries().iter().zip(paths) {
            assert_eq!(entry.output, path);
            assert_eq!(fs::read(out.join(path)).unwrap(), entry.source.as_bytes());
        }
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join(MARKER)).unwrap()).unwrap();
        assert_eq!(
            manifest,
            serde_json::json!({"version":2,"layout":"folders","files":paths,
                "original_names":{"a0_b.png":"b.png","a1_Trip/a0_子/a0_a.JPG":"a.JPG"}})
        );
        assert!(!out.join(super::super::RECORD).exists());
        let child = out.join("a1_Trip/a0_子");
        let (mut child_project, _) = Project::open(&child).unwrap();
        child_project
            .move_item(Pending, 0, Ordered(&[]), 0)
            .unwrap();
        let preview = |options| {
            let plan =
                Plan::with_options(&child_project, &child, &child.join("out"), "a1b2", options)
                    .unwrap();
            plan.entries()[0].output.clone()
        };
        assert_eq!(preview(options), "a00_a0_a.JPG");
        let search = Options {
            search_above_root: true,
            ..options
        };
        assert_eq!(preview(search), "a00_a.JPG");
        assert_eq!(
            preview(Options {
                keep_name: false,
                ..search
            }),
            "a00.JPG"
        );
        // 工作目录内更近的清单优先，遇到损坏或不匹配的清单也不能继续往上找。
        fs::write(child.join(MARKER), b"{").unwrap();
        assert_eq!(preview(search), "a00_a0_a.JPG");
        fs::write(
            child.join(MARKER),
            r#"{"version":1,"layout":"flat","files":["a0_a.JPG"]}"#,
        )
        .unwrap();
        assert_eq!(preview(search), "a00_a0_a.JPG");
    }

    #[test]
    fn reexport_preserves_genuine_prefixes_and_replaces_only_exported_names() {
        let dir = tempfile::tempdir().unwrap();
        let original = "aa000_旅行_2024.JPG";
        fs::write(dir.path().join(original), b"image").unwrap();
        let (mut project, _) = Project::open(dir.path()).unwrap();
        project.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
        project.group(&[], 0..1, "Trip".into()).unwrap();
        let options = Options {
            keep_name: true,
            write_record: true,
            ..Options::default()
        };
        let mut root = dir.path().to_owned();
        for (i, pattern, index) in [(1, "a1b1", "a0"), (2, "a0b2", "00"), (3, "a1b2", "a00")] {
            let out = dir.path().join(format!("copy_{i}"));
            let plan = Plan::with_options(&project, &root, &out, pattern, options).unwrap();
            let expected = format!("{index}_Trip_{index}_{original}");
            assert_eq!(plan.entries()[0].output, expected);
            plan.execute(|_| {}).unwrap();
            assert_eq!(fs::read(out.join(&expected)).unwrap(), b"image");
            let manifest: Manifest =
                serde_json::from_slice(&fs::read(out.join(MARKER)).unwrap()).unwrap();
            assert_eq!(manifest.original_names[&expected], original);
            (project, _) = Project::open(&out).unwrap();
            root = out;
        }
        let out = dir.path().join("anonymous");
        Plan::new(&project, &root, &out, "a1b1")
            .unwrap()
            .execute(|_| {})
            .unwrap();
        let data = fs::read_to_string(out.join(MARKER)).unwrap();
        assert!(!data.contains("original_names") && !data.contains(original));
        let manifest: Manifest = serde_json::from_str(&data).unwrap();
        assert_eq!(manifest.version, 1);
        assert_eq!(manifest.files, ["a0_Trip_a0.JPG"]);
    }

    #[test]
    fn absent_legacy_or_untrusted_manifest_does_not_strip_prefixes() {
        let dir = tempfile::tempdir().unwrap();
        let file = "aa000_001.png";
        fs::write(dir.path().join(file), b"image").unwrap();
        let (mut project, _) = Project::open(dir.path()).unwrap();
        project.move_item(Pending, 0, Ordered(&[]), 0).unwrap();
        let out = dir.path().join("export");
        let options = Options {
            keep_name: true,
            ..Options::default()
        };
        let preview = || Plan::with_options(&project, dir.path(), &out, "a1b1", options).unwrap();
        let expected = format!("a0_{file}");
        assert_eq!(preview().entries()[0].output, expected);
        let marker = dir.path().join(MARKER);
        fs::write(&marker, "{").unwrap();
        assert_eq!(preview().entries()[0].output, expected);
        for (version, listed, name) in [
            (1, file, "001.png"),
            (99, file, "001.png"),
            (2, "other.png", "001.png"),
            (2, file, "../001.png"),
            (2, file, "other.png"),
            (2, file, "01.png"),
        ] {
            let data = serde_json::json!({"version":version,"layout":"flat","files":[listed],
                "original_names":{(file):name}});
            fs::write(&marker, data.to_string()).unwrap();
            assert_eq!(preview().entries()[0].output, expected);
        }
    }

    #[test]
    fn flat_record_reopens_with_groups_and_no_pending_or_excluded() {
        let (dir, mut p, out) = fixture();
        p.group(&[], 0..2, "Trip".into()).unwrap();
        let before = p.clone();
        let options = Options {
            write_record: true,
            ..Options::default()
        };
        let plan = Plan::with_options(&p, dir.path(), &out, "a1b1", options).unwrap();
        plan.execute(|_| {}).unwrap();
        let (reopened, changes) = Project::open(&out).unwrap();
        assert_eq!(changes, crate::project::Changes::default());
        assert_eq!(reopened.export_pattern.as_deref(), Some("a1b1"));
        assert!(reopened.pending().is_empty() && reopened.excluded().is_empty());
        let [Item::Group(g)] = reopened.ordered() else {
            panic!("expected exported group");
        };
        assert_eq!(g.name, "Trip");
        assert_eq!(
            g.children,
            ["a0_Trip_a0.png", "a0_Trip_a1.JPG"].map(|file| Item::Image { file: file.into() })
        );
        assert_eq!(p, before);
    }

    #[test]
    fn folders_check_each_component_and_reopen_nested_record() {
        let (dir, mut p, out) = fixture();
        let mut options = Options {
            layout: Layout::Folders,
            ..Options::default()
        };
        p.group(&[], 0..2, "组".repeat(50)).unwrap();
        p.group(&[], 0..1, "x".repeat(150)).unwrap();
        assert!(Plan::new(&p, dir.path(), &out, "a1b1").is_err());
        assert!(Plan::with_options(&p, dir.path(), &out, "a1b1", options).is_ok());
        options.write_record = true;
        let record_out = dir.path().join("folders");
        let plan = Plan::with_options(&p, dir.path(), &record_out, "a1b1", options).unwrap();
        plan.execute(|_| {}).unwrap();
        let (loaded, changes) = Project::open(&record_out).unwrap();
        assert_eq!(loaded.scan_options().depth, 2);
        assert_eq!(changes, crate::project::Changes::default());
        assert_eq!(loaded.files().unwrap().len(), 2);
        options.write_record = false;
        for name in ["../other", "x/y", "x\\y", "x:", "x."] {
            p.rename_group(&[0], name.into()).unwrap();
            assert!(Plan::with_options(&p, dir.path(), &out, "a1b1", options).is_err());
        }
    }

    #[test]
    fn free_name_skips_empty_directory_file_and_dangling_link() {
        let (dir, p, out) = fixture();
        assert_eq!(available_target(&out).unwrap(), out);
        fs::create_dir(&out).unwrap();
        fs::write(out.with_file_name("export_1"), []).unwrap();
        assert!(Plan::new(&p, dir.path(), &out, "a1b1").is_err());
        let next = out.with_file_name("export_2");
        assert_eq!(available_target(&out).unwrap(), next);
        assert!(!next.exists());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("missing", &next).unwrap();
            assert_eq!(
                available_target(&out).unwrap(),
                out.with_file_name("export_3")
            );
            assert!(Plan::new(&p, dir.path(), &next, "a1b1").is_err());
        }
    }

    #[test]
    fn cancellation_cleans_staging_even_after_the_last_copy() {
        let (dir, mut p, out) = fixture();
        p.group(&[], 0..2, "Trip".into()).unwrap();
        let options = Options {
            layout: Layout::Folders,
            ..Options::default()
        };
        let plan = Plan::with_options(&p, dir.path(), &out, "a1b1", options).unwrap();
        for stop in 0..=2 {
            let count = std::cell::Cell::new(0);
            let err = plan
                .execute_cancellable(|n| count.set(n), || count.get() == stop)
                .unwrap_err();
            assert_eq!(err.kind(), ErrorKind::Interrupted);
            assert_eq!(count.get(), stop);
            assert!(!out.exists());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
        }
        plan.execute(|_| {}).unwrap();
        assert!(out.join(MARKER).exists());
    }

    #[test]
    fn failed_second_copy_rolls_back_and_can_retry() {
        let (dir, p, out) = fixture();
        let plan = Plan::new(&p, dir.path(), &out, "a0b2").unwrap();
        let second = dir.path().join("a.JPG");
        let hidden = dir.path().join("hidden");
        let err = plan
            .execute(|n| {
                if n == 1 {
                    fs::rename(&second, &hidden).unwrap()
                }
            })
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert!(!out.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
        assert!(
            plan.execute(|_| panic!("missing source should stop before copy"))
                .is_err()
        );
        fs::rename(hidden, second).unwrap();
        plan.execute(|_| {}).unwrap();
    }

    #[test]
    fn source_replaced_during_export_aborts_even_if_already_copied() {
        for changed in [0, 1] {
            let (dir, p, out) = fixture();
            let plan = Plan::new(&p, dir.path(), &out, "a1b1").unwrap();
            let file = dir.path().join(&plan.entries()[changed].source);
            let error = plan
                .execute(|done| {
                    if done == 1 {
                        let replacement = dir.path().join("replacement");
                        fs::write(&replacement, b"other").unwrap();
                        let time =
                            std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
                        File::options()
                            .write(true)
                            .open(&replacement)
                            .unwrap()
                            .set_modified(time)
                            .unwrap();
                        assert_eq!(
                            fs::metadata(&replacement).unwrap().len(),
                            fs::metadata(&file).unwrap().len()
                        );
                        fs::rename(replacement, &file).unwrap();
                    }
                })
                .unwrap_err();
            assert!(error.to_string().contains(&plan.entries()[changed].source));
            assert!(!out.exists());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
        }
    }

    #[cfg(windows)]
    #[test]
    fn rejects_windows_aliases_before_export() {
        let root = tempfile::tempdir().unwrap();
        for name in ["NUL", "con.txt", "folder.", "album ", "folder:part"] {
            let path = root.path().join(name);
            assert_eq!(
                check_target(&path).unwrap_err().kind(),
                ErrorKind::InvalidInput
            );
            assert!(available_target(&path).is_err());
        }
    }

    #[test]
    fn publish_itself_refuses_an_existing_empty_directory() {
        let dir = tempfile::tempdir().unwrap();
        let stage = dir.path().join("stage");
        let target = dir.path().join("已有目录");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("photo.png"), b"new").unwrap();
        fs::create_dir(&target).unwrap();
        assert!(publish_directory(&stage, &target).is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        assert!(stage.join("photo.png").exists());
    }

    #[test]
    fn destination_created_during_copy_is_preserved() {
        let (dir, p, out) = fixture();
        let plan = Plan::new(&p, dir.path(), &out, "a1b0").unwrap();
        assert!(
            plan.execute(|n| if n == 1 {
                fs::create_dir(&out).unwrap()
            })
            .is_err()
        );
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
        assert!(Plan::new(&p, dir.path(), &out, "a1b0").is_err());
    }

    #[test]
    fn rejects_bad_names_overflow_and_empty_order() {
        let (dir, mut p, out) = fixture();
        for pattern in ["a0b0", "a1b10", "a4294967295b1", "a6b2", "bad"] {
            assert!(Plan::new(&p, dir.path(), &out, pattern).is_err());
        }
        assert!(Plan::new(&Project::default(), dir.path(), &out, "a1b1").is_err());
        p.group(&[], 0..2, "../x".into()).unwrap();
        assert!(Plan::new(&p, dir.path(), &out, "a1b1").is_err());
        p.rename_group(&[0], "组".repeat(90)).unwrap();
        assert!(Plan::new(&p, dir.path(), &out, "a1b1").is_err());
        assert!(!out.exists());
    }

    #[test]
    fn checks_capacity_in_nested_groups() {
        let (dir, mut p, out) = fixture();
        for i in 0..9 {
            fs::write(dir.path().join(format!("{i}.png")), []).unwrap();
        }
        p.refresh(dir.path()).unwrap();
        for i in 2..11 {
            p.move_item(Pending, 0, Ordered(&[]), i).unwrap();
        }
        p.group(&[], 0..11, "11".into()).unwrap();
        assert!(Plan::new(&p, dir.path(), &out, "a0b1").is_err());
        assert_eq!(
            Plan::new(&p, dir.path(), &out, "a0b2")
                .unwrap()
                .entries()
                .len(),
            11
        );
    }
}
