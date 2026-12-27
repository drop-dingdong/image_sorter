use super::{Changes, Error, ImportSettings, MAX_VERSION, Project, Result, SortBy};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub const RECORD: &str = ".image_sorter.json";
pub(super) const BACKUP: &str = ".image_sorter.json.bak";

pub(crate) fn previous(dir: &Path) -> Result<Option<Vec<u8>>> {
    read_record(dir, RECORD)
}

fn read_record(dir: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    let path = dir.join(name);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => {
            let mut bytes = Vec::new();
            super::source::open_regular(&path)?.read_to_end(&mut bytes)?;
            Ok(Some(bytes))
        }
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} must be a regular file."),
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

fn verify(dir: &Path, name: &str, expected: Option<&[u8]>) -> Result<()> {
    if read_record(dir, name)?.as_deref() != expected {
        return Err(
            io::Error::other(format!("{name} changed on disk. Reopen before saving.")).into(),
        );
    }
    Ok(())
}

// 临时文件已写完并同步。首次写入时即使检查后出现了同名文件也不能覆盖。
fn publish(dir: &Path, name: &str, temp: NamedTempFile, prior: Option<&[u8]>) -> Result<()> {
    if prior.is_some() {
        verify(dir, name, prior)?;
        temp.persist(dir.join(name)).map_err(|e| e.error)?;
    } else {
        temp.persist_noclobber(dir.join(name))
            .map_err(|e| e.error)?;
    }
    Ok(())
}

// 即使新版工程的其他字段不再兼容，也能识别版本号。
fn newer_version(data: &[u8]) -> Option<u64> {
    #[derive(serde::Deserialize)]
    struct Header {
        version: u64,
    }
    let version = serde_json::from_slice::<Header>(data).ok()?.version;
    (version > MAX_VERSION).then_some(version)
}

/// 仅用于主记录缺失或损坏时的显式恢复。保留提示时看到的两个文件，确认后重新核对。
pub(crate) struct Recovery {
    pub dir: PathBuf,
    original: Option<Vec<u8>>,
    backup: Vec<u8>,
}

impl Recovery {
    pub fn find(dir: PathBuf) -> Result<Option<Self>> {
        let original = previous(&dir)?;
        if let Some(data) = &original {
            match Project::from_json(data) {
                Ok(_) => return Ok(None),
                Err(Error::Version(v)) if v > MAX_VERSION => return Ok(None),
                Err(_) => (),
            }
        }
        let Some(backup) = read_record(&dir, BACKUP)? else {
            return Ok(None);
        };
        Project::from_json(&backup)?;
        Ok(Some(Self {
            dir,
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
        let _lock = lock_directory(&self.dir)?;
        verify(&self.dir, RECORD, self.original.as_deref())?;
        verify(&self.dir, BACKUP, Some(&self.backup))?;
        let temp = staged_record(&self.dir, &self.backup)?;
        let preserved = if let Some(bytes) = &self.original {
            let mut file = tempfile::Builder::new()
                .prefix(".image_sorter.json.damaged-")
                .tempfile_in(&self.dir)?;
            file.write_all(bytes)?;
            file.as_file().sync_all()?;
            Some(file.keep().map_err(|e| e.error)?.1)
        } else {
            None
        };
        verify(&self.dir, BACKUP, Some(&self.backup))?;
        publish(&self.dir, RECORD, temp, self.original.as_deref())?;
        Ok(preserved)
    }
}

impl Project {
    pub fn from_json(data: &[u8]) -> Result<Self> {
        let project: Self = serde_json::from_slice(data)
            .map_err(|error| newer_version(data).map_or(Error::Json(error), Error::Version))?;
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
        match previous(dir)? {
            Some(data) => Self::from_json(&data),
            None => Ok(Self::default()),
        }
    }

    /// 先校验旧记录，再备份、替换。调用方负责避免并发编辑同一目录。
    pub fn save(&self, dir: &Path) -> Result<()> {
        self.write_record(dir, None).map(|_| ())
    }

    /// expected 为打开或上次保存时的记录。Some(None) 表示当时还没有记录。
    pub(crate) fn write_record(
        &self,
        dir: &Path,
        expected: Option<Option<&[u8]>>,
    ) -> Result<Vec<u8>> {
        self.files()?;
        let data = serde_json::to_vec_pretty(self)?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let _lock = lock_directory(dir)?;
        let prior = previous(dir)?;
        if expected.is_some_and(|bytes| bytes != prior.as_deref()) {
            return Err(io::Error::other("Record changed on disk. Reopen before saving.").into());
        }
        if let Some(old) = prior.as_deref() {
            Self::from_json(old)?;
            if old == data {
                return Ok(data);
            }
        }
        // 先准备主记录。空间不足等错误不应提前轮换备份。
        let temp = staged_record(dir, &data)?;
        if let Some(old) = prior.as_deref() {
            let backup = read_record(dir, BACKUP)?;
            if let Some(version) = backup.as_deref().and_then(newer_version) {
                return Err(io::Error::other(format!(
                    "{BACKUP} requires version {version}. Move it to a safe location before saving."
                ))
                .into());
            }
            if backup.as_deref() != Some(old) {
                let staged_backup = staged_record(dir, old)?;
                verify(dir, RECORD, Some(old))?;
                publish(dir, BACKUP, staged_backup, backup.as_deref())?;
            }
        }
        publish(dir, RECORD, temp, prior.as_deref())?;
        Ok(data)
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
                assert!(publish(root, slot, staged, prior).is_err());
                assert_eq!(fs::read(path).unwrap(), b"external");
                assert_eq!(fs::read_dir(root).unwrap().count(), 1);
            }
        }
    }
}
