//! 只读排序快照。预览和复制共享同一份计划，避免在导出时修改工程。
use super::{Item, Project};
use crate::idx_name::IndexName;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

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

fn collect(
    items: &[Item],
    start: &IndexName,
    prefix: &str,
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
                let ext = file.rsplit_once('.').ok_or_else(|| invalid(file))?.1;
                let output = format!("{prefix}{index}.{ext}");
                if output.len() > 255 {
                    return Err(invalid(format!("Output name exceeds 255 bytes: {file}")));
                }
                entries.push(Entry {
                    source: file.clone(),
                    output,
                });
            }
            Item::Group(g) => {
                if g.name
                    .contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
                    || g.name.chars().any(char::is_control)
                    || matches!(g.name.trim(), "." | "..")
                {
                    return Err(invalid(format!("Invalid group name: {:?}", g.name)));
                }
                let next = format!("{prefix}{index}_{}_", g.name);
                if next.len() > 255 {
                    return Err(invalid("Group prefix exceeds 255 bytes"));
                }
                collect(&g.children, start, &next, entries)?;
            }
        }
    }
    Ok(())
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
        project.files().map_err(|e| invalid(e.to_string()))?;
        let names = IndexName::new(pattern)
            .ok_or_else(|| invalid("Invalid pattern or capacity overflow. Try a2b3."))?;
        let mut entries = Vec::new();
        collect(project.ordered(), &names, "", &mut entries)?;
        if entries.is_empty() {
            return Err(invalid("Move images to Ordered first"));
        }
        let mut seen = HashSet::new();
        for entry in &entries {
            if !seen.insert(&entry.output) {
                return Err(invalid(format!("Duplicate output: {}", entry.output)));
            }
        }
        check_target(target)?;
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if !parent.is_dir() {
            return Err(invalid("Destination parent folder does not exist"));
        }
        Ok(Self {
            root: root.into(),
            target: target.into(),
            entries,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// 仅在全部复制成功后发布目录。回调接收已完成文件数。
    pub fn execute(&self, mut progress: impl FnMut(usize)) -> io::Result<()> {
        check_target(&self.target)?;
        // 在后台检查全部源文件，避免已知缺失时仍复制大量数据。
        for entry in &self.entries {
            check_source(&self.root.join(&entry.source))?;
        }
        let parent = self
            .target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let stage = tempfile::Builder::new()
            .prefix(".image-sorter-")
            .tempdir_in(parent)?;
        for (i, entry) in self.entries.iter().enumerate() {
            let source = self.root.join(&entry.source);
            let copy = || -> io::Result<()> {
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
                let mut output = File::create_new(stage.path().join(&entry.output))?;
                if io::copy(&mut input, &mut output)? != size {
                    return Err(io::Error::other("File size changed during copy"));
                }
                output.sync_all()
            };
            copy().map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", entry.source)))?;
            progress(i + 1);
        }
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
        assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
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
