mod header;
use header::check_header;
pub(super) mod named;

use super::{Changes, Error, ImportSettings, MAX_VERSION, Project, ProjectId, Result, SortBy};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub const RECORD: &str = ".image_sorter.json";
#[cfg(test)]
pub(super) const BACKUP: &str = ".image_sorter.json.bak";

/// 一次打开、保存和恢复使用同一份记录。只有默认工程可直接读写版本 1–5。
#[derive(Clone)]
pub(crate) struct RecordTarget {
    main: PathBuf,
}

impl RecordTarget {
    pub fn default_in(image_root: &Path) -> Self {
        Self {
            main: ProjectId::Default.record_path(image_root),
        }
    }

    fn directory(&self) -> &Path {
        self.main.parent().expect("record path has a file name")
    }

    fn backup(&self) -> PathBuf {
        self.main.with_added_extension("bak")
    }

    pub fn previous(&self) -> Result<Option<Vec<u8>>> {
        read_record(&self.main)
    }
}

fn read_record(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            let mut bytes = Vec::new();
            super::source::open_regular(path)?.read_to_end(&mut bytes)?;
            Ok(Some(bytes))
        }
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} must be a regular file.", path.display()),
        )
        .into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn staged_record(dir: &Path, data: &[u8]) -> Result<NamedTempFile> {
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

// 同一目录的保存和恢复共用短期建议锁。锁住目录，避免替换主记录时失去互斥。
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn lock_directory(dir: &Path) -> io::Result<fs::File> {
    let directory = fs::File::open(dir)?;
    match directory.try_lock() {
        Ok(()) => (),
        Err(fs::TryLockError::WouldBlock) => {
            return Err(io::Error::other(
                "Another save or recovery is in progress. Try again.",
            ));
        }
        // 不支持建议锁的文件系统仍有下面的内容复核及首次写入保护。
        Err(fs::TryLockError::Error(e)) if e.kind() == io::ErrorKind::Unsupported => (),
        Err(fs::TryLockError::Error(e)) => return Err(e),
    }
    Ok(directory)
}

fn verify(path: &Path, expected: Option<&[u8]>) -> Result<()> {
    if read_record(path)?.as_deref() != expected {
        return Err(io::Error::other(format!(
            "{} changed on disk. Reopen before saving.",
            path.display()
        ))
        .into());
    }
    Ok(())
}

// 临时文件已写完并同步。首次写入时即使检查后出现了同名文件也不能覆盖。
fn publish(path: &Path, temp: NamedTempFile, prior: Option<&[u8]>) -> Result<()> {
    if prior.is_some() {
        verify(path, prior)?;
        temp.persist(path).map_err(|e| e.error)?;
    } else {
        temp.persist_noclobber(path).map_err(|e| e.error)?;
    }
    Ok(())
}

/// 仅用于主记录缺失或损坏时的显式恢复。保留提示时看到的两个文件，确认后重新核对。
pub(crate) struct Recovery {
    pub dir: PathBuf,
    pub target: RecordTarget,
    original: Option<Vec<u8>>,
    backup: Vec<u8>,
}

impl Recovery {
    pub fn find(dir: PathBuf) -> Result<Option<Self>> {
        let target = RecordTarget::default_in(&dir);
        let original = target.previous()?;
        if let Some(data) = &original {
            match Project::from_json(data) {
                Ok(_) => return Ok(None),
                Err(Error::Version(v)) if v > MAX_VERSION => return Ok(None),
                Err(_) => check_header(ProjectId::Default, data)?,
            }
        }
        let Some(backup) = read_record(&target.backup())? else {
            return Ok(None);
        };
        Project::from_json(&backup)?;
        Ok(Some(Self {
            dir,
            target,
            original,
            backup,
        }))
    }

    pub fn missing(&self) -> bool {
        self.original.is_none()
    }

    pub fn data(&self) -> &[u8] {
        &self.backup
    }

    pub fn restore(&self) -> Result<Option<PathBuf>> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let _lock = lock_directory(self.target.directory())?;
        self.restore_locked()
    }

    // 默认和命名记录分别取得对应的写锁，再按提示时的原始字节复核并恢复。
    fn restore_locked(&self) -> Result<Option<PathBuf>> {
        let dir = self.target.directory();
        let main = &self.target.main;
        let backup = self.target.backup();
        verify(main, self.original.as_deref())?;
        verify(&backup, Some(&self.backup))?;
        let temp = staged_record(dir, &self.backup)?;
        let preserved = if let Some(bytes) = &self.original {
            let mut prefix = main.file_name().unwrap().to_os_string();
            prefix.push(".damaged-");
            let mut file = tempfile::Builder::new().prefix(&prefix).tempfile_in(dir)?;
            file.write_all(bytes)?;
            file.as_file().sync_all()?;
            Some(file.keep().map_err(|e| e.error)?.1)
        } else {
            None
        };
        verify(&backup, Some(&self.backup))?;
        publish(main, temp, self.original.as_deref())?;
        Ok(preserved)
    }
}

impl Project {
    pub fn from_json(data: &[u8]) -> Result<Self> {
        let project: Self = match serde_json::from_slice(data) {
            Ok(project) => project,
            Err(error) => {
                check_header(ProjectId::Default, data)?;
                return Err(error.into());
            }
        };
        project.files()?;
        Ok(project)
    }

    /// 首次打开时所有图片都进入待排序区，不自动写入文件。
    pub fn open(dir: &Path) -> Result<(Self, Changes)> {
        let mut project = Self::load(dir)?;
        let changes = project.refresh(dir)?;
        Ok((project, changes))
    }

    pub(crate) fn load(dir: &Path) -> Result<Self> {
        match RecordTarget::default_in(dir).previous()? {
            Some(data) => Self::from_json(&data),
            None => Ok(Self::default()),
        }
    }

    /// 先校验旧记录，再备份、替换。调用方负责避免并发编辑同一目录。
    pub fn save(&self, dir: &Path) -> Result<()> {
        RecordTarget::default_in(dir).write(self, None).map(|_| ())
    }
}

impl RecordTarget {
    /// expected 为打开或上次保存时的记录。Some(None) 表示当时还没有记录。
    pub fn write(&self, project: &Project, expected: Option<Option<&[u8]>>) -> Result<Vec<u8>> {
        project.files()?;
        let data = serde_json::to_vec_pretty(project)?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let _lock = lock_directory(self.directory())?;
        let prior = self.previous()?;
        if expected.is_some_and(|bytes| bytes != prior.as_deref()) {
            return Err(io::Error::other("Record changed on disk. Reopen before saving.").into());
        }
        if let Some(old) = prior.as_deref() {
            Project::from_json(old)?;
            if old == data {
                return Ok(data);
            }
        }
        self.replace(&data, prior.as_deref(), |bytes| {
            match check_header(ProjectId::Default, bytes) {
                Err(Error::Version(version)) => Err(io::Error::other(format!(
                    "{} requires version {version}. Move it to a safe location before saving.",
                    self.backup().display()
                ))
                .into()),
                result => result,
            }
        })?;
        Ok(data)
    }

    // 调用方已锁定保存目录并核对主记录。备份按各自的封装格式检查。
    fn replace(
        &self,
        data: &[u8],
        prior: Option<&[u8]>,
        check_backup: impl FnOnce(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let dir = self.directory();
        // 先准备主记录。空间不足等错误不应提前轮换备份。
        let temp = staged_record(dir, data)?;
        if let Some(old) = prior {
            let backup_path = self.backup();
            let backup = read_record(&backup_path)?;
            if let Some(bytes) = &backup {
                check_backup(bytes)?;
            }
            if backup.as_deref() != Some(old) {
                let staged_backup = staged_record(dir, old)?;
                verify(&self.main, Some(old))?;
                publish(&backup_path, staged_backup, backup.as_deref())?;
            }
        }
        publish(&self.main, temp, prior)
    }
}

// 只对工程记录严格校验导入字段，独立的用户偏好文件仍允许其他版本新增选项。
#[derive(serde::Deserialize)]
#[serde(
    remote = "ImportSettings",
    default = "ImportSettings::default",
    deny_unknown_fields
)]
pub(super) struct RecordImport {
    by: SortBy,
    descending: bool,
    prepend: bool,
}

// 版本 1 的 pending 是文件名数组。版本 2 使用与 ordered 一致的项目格式。
pub(super) mod pending {
    use crate::project::Item;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::sync::Arc;

    pub fn serialize<S: Serializer>(items: &[Item], serializer: S) -> Result<S::Ok, S::Error> {
        if items.iter().any(|i| matches!(i, Item::Group(_))) {
            items.serialize(serializer)
        } else {
            serializer.collect_seq(items.iter().map(|i| match i {
                Item::Image { file } => file,
                Item::Group(_) => unreachable!(),
            }))
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Arc<Vec<Item>>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Files(Vec<String>),
            Items(Vec<Item>),
        }
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Files(files) => files.into_iter().map(|file| Item::Image { file }).collect(),
            Stored::Items(items) => items,
        }
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_creation_or_modification_wins_over_staged_writes() {
        for slot in [RECORD, BACKUP] {
            for prior in [None, Some(b"original".as_slice())] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                let path = root.join(slot);
                if let Some(bytes) = prior {
                    fs::write(&path, bytes).unwrap();
                }
                let staged = staged_record(root, b"staged").unwrap();
                fs::write(&path, b"external").unwrap();
                assert!(publish(&path, staged, prior).is_err());
                assert_eq!(fs::read(path).unwrap(), b"external");
                assert_eq!(fs::read_dir(root).unwrap().count(), 1);
            }
        }
    }
}
