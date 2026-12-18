//! 只读排序快照。预览和复制共享同一份计划，避免在导出时修改工程。
use super::{Item, Project};
use crate::idx_name::IndexName;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

pub const MARKER: &str = ".image_sorter_export.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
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
    pub write_record: bool,
}

#[derive(Debug)]
pub struct Entry {
    pub source: String,
    pub output: String,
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
                let output = if options.keep_name {
                    format!("{prefix}{index}_{file}")
                } else {
                    let ext = file.rsplit_once('.').ok_or_else(|| invalid(file))?.1;
                    format!("{prefix}{index}.{ext}")
                };
                validate_component(output.rsplit('/').next().unwrap())?;
                entries.push(Entry {
                    source: file.clone(),
                    output,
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
                collect(&g.children, start, &next, options, entries)?;
            }
        }
    }
    Ok(())
}

// 仅复制 Ordered 的结构，按相同的深度优先顺序使用副本文件名。
fn output_record(project: &Project, pattern: &str, entries: &[Entry]) -> Project {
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
    let mut record = Project {
        ordered: project.ordered().to_vec(),
        export_pattern: Some(pattern.to_owned()),
        ..Project::default()
    };
    rename(&mut record.ordered, &mut entries.iter());
    record
}

fn write_json(path: &Path, data: &impl serde::Serialize) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(&serde_json::to_vec_pretty(data)?)?;
    file.sync_all()
}

fn check_source(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(invalid(format!(
            "Expected a regular file: {}",
            path.display()
        )));
    }
    Ok(())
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
        if options.write_record && options.layout != Layout::Flat {
            return Err(invalid(
                "An editable order record currently requires flat export",
            ));
        }
        project.files().map_err(|e| invalid(e.to_string()))?;
        let names = IndexName::new(pattern)
            .ok_or_else(|| invalid("Invalid pattern or capacity overflow. Try a2b3."))?;
        let mut entries = Vec::new();
        collect(project.ordered(), &names, "", options, &mut entries)?;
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
            .then(|| output_record(project, pattern, &entries));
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
        // 在后台检查全部源文件，避免已知缺失时仍复制大量数据。
        for entry in &self.entries {
            check_cancel()?;
            check_source(&self.root.join(&entry.source))?;
        }
        let parent = parent_of(&self.target);
        let stage = tempfile::Builder::new()
            .prefix(".image-sorter-")
            .tempdir_in(parent)?;
        let mut buffer = vec![0u8; 256 * 1024];
        for (i, entry) in self.entries.iter().enumerate() {
            check_cancel()?;
            let source = self.root.join(&entry.source);
            let mut copy = || -> io::Result<()> {
                check_source(&source)?;
                let mut options = File::options();
                options.read(true);
                #[cfg(target_os = "linux")]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
                }
                let mut input = options.open(&source)?;
                let size = input.metadata()?.len();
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
                output.sync_all()
            };
            copy().map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", entry.source)))?;
            progress(i + 1);
        }
        check_cancel()?;
        #[derive(serde::Serialize)]
        struct Manifest<'a> {
            version: u32,
            layout: Layout,
            files: Vec<&'a str>,
        }
        let manifest = Manifest {
            version: 1,
            layout: self.layout,
            files: self.entries.iter().map(|e| e.output.as_str()).collect(),
        };
        write_json(&stage.path().join(MARKER), &manifest)?;
        if let Some(record) = &self.record {
            write_json(&stage.path().join(super::RECORD), record)?;
        }
        check_cancel()?;
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{CWD, RenameFlags, renameat_with};
            renameat_with(CWD, stage.path(), CWD, &self.target, RenameFlags::NOREPLACE)?;
        }
        #[cfg(not(target_os = "linux"))]
        {
            check_target(&self.target)?;
            fs::rename(stage.path(), &self.target)?;
        }
        let _ = stage.keep();
        Ok(())
    }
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
            write_record: false,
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
            serde_json::json!({"version":1,"layout":"folders","files":paths})
        );
        assert!(!out.join(super::super::RECORD).exists());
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
    fn folders_check_each_component_and_reject_unreadable_record_layout() {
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
        assert!(Plan::with_options(&p, dir.path(), &out, "a1b1", options).is_err());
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
