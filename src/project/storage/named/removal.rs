//! 批量转为未分配前检查预览。实际迁出根记录时在写锁内复核已无关联。
use super::{
    AlbumSource, NamedRecord, ProjectInfo, ProjectKind, ProjectList, RecordTarget, Result, decode,
    directory, invalid, read_record,
};
use crate::project::storage::verify;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) fn destination(main: &Path) -> PathBuf {
    main.with_file_name(format!(
        "removed-{}",
        main.file_stem().unwrap().to_string_lossy()
    ))
}

impl NamedRecord {
    pub(crate) fn check_removal(&self, expected: &[ProjectInfo]) -> Result<bool> {
        let target = RecordTarget {
            main: self.info.id.record_path(&self.root),
        };
        if super::occupied(&destination(&target.main))? {
            return Err(invalid(
                "The destination for removed records is already occupied.",
            ));
        }
        if self.info.kind == ProjectKind::Root {
            let list = ProjectList::discover(&self.root)?;
            let linked = ProjectKind::Album(AlbumSource::Root(self.info.id));
            if list.recoverable.iter().any(|p| p.kind == linked) {
                return Err(invalid("Restore linked album backups first."));
            }
            if list
                .projects
                .iter()
                .filter(|p| p.kind == linked)
                .ne(expected)
            {
                return Err(invalid(
                    "Linked albums changed. Reopen Projects and review the list.",
                ));
            }
            let known = list.projects.iter().chain(&list.recoverable);
            let paths: std::collections::HashSet<_> =
                known.map(|p| p.id.record_path(&self.root)).collect();
            if list.issues.iter().any(|issue| !paths.contains(&issue.path)) {
                return Err(invalid(
                    "Cannot verify album sources. Resolve damaged or unsupported records first.",
                ));
            }
        }

        let backup = target.backup();
        let prior = read_record(&backup)?;
        if let Some(bytes) = &prior {
            decode(self.info.id, bytes)?;
        }
        verify(&target.main, Some(&self.saved))?;
        verify(&backup, prior.as_deref())?;
        Ok(prior.is_some())
    }

    pub(crate) fn remove(&self) -> Result<PathBuf> {
        let dir = directory(&self.root, false)?
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        let _lock = super::write_lock(&dir)?;
        let target = RecordTarget {
            main: self.info.id.record_path(&self.root),
        };
        debug_assert_eq!(target.directory(), dir);
        let has_backup = self.check_removal(&[])?;
        let backup = target.backup();
        // 新目录排斥同名文件或链接。先移备份，最后移主记录，中断后仍可手动找回。
        let dest = destination(&target.main);
        fs::create_dir(&dest)?;
        let relocate = |path: &Path| fs::rename(path, dest.join(path.file_name().unwrap()));
        let move_records = || -> Result<()> {
            if has_backup {
                relocate(&backup)?;
            }
            verify(&target.main, Some(&self.saved))?;
            verify(&backup, None)?;
            relocate(&target.main)?;
            Ok(())
        };
        if let Err(error) = move_records() {
            // 只清理空目录，不覆盖并发产生的备份。
            if fs::remove_dir(&dest).is_err() {
                return Err(invalid(format!(
                    "Removal stopped. Check {} for the backup. {error}",
                    dest.display()
                )));
            }
            return Err(error);
        }
        Ok(dest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{NamedProject, Project};

    #[test]
    fn removal_rechecks_links_backups_and_keeps_both_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut parent =
            NamedProject::create(root, "A", ProjectKind::Root, Project::default()).unwrap();
        parent.rename("Parent").unwrap();
        let id = parent.info().id;
        let main = id.record_path(root);
        let backup = main.with_added_extension("bak");
        let p = fs::read(&main).unwrap();
        let b = fs::read(&backup).unwrap();
        let record = parent.into_parts().0;
        let mut album = NamedProject::create(
            root,
            "Child",
            ProjectKind::Album(AlbumSource::Root(id)),
            Project::default(),
        )
        .unwrap();
        assert!(record.remove().is_err());
        album.rename("Album").unwrap();
        let child = album.info().id.record_path(root);
        let original = fs::read(&child).unwrap();
        fs::remove_file(&child).unwrap();
        assert!(record.remove().is_err());
        fs::write(&child, original).unwrap();
        album.change_source(AlbumSource::Directory).unwrap();
        fs::write(&backup, b"broken").unwrap();
        assert!(record.remove().is_err());
        assert_eq!(fs::read(&main).unwrap(), p);
        assert!(!destination(&main).exists());
        fs::write(&backup, &b).unwrap();
        fs::write(&main, b"changed").unwrap();
        assert!(record.remove().is_err());
        assert_eq!(fs::read(&backup).unwrap(), b);
        fs::write(&main, &p).unwrap();
        let dest = record.remove().unwrap();
        assert_eq!(fs::read(dest.join(main.file_name().unwrap())).unwrap(), p);
        assert_eq!(fs::read(dest.join(backup.file_name().unwrap())).unwrap(), b);
        assert!(!main.exists() && !backup.exists());
        let list = ProjectList::discover(root).unwrap();
        assert!(list.recoverable.is_empty() && list.issues.is_empty());
        assert_eq!(list.projects.len(), 2);
        assert_eq!(list.projects[1], *album.info());
    }
}
