use super::{Changes, Error, MAX_VERSION, Project, Result};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub const RECORD: &str = ".image_sorter.json";
const BACKUP: &str = ".image_sorter.json.bak";

pub(crate) fn previous(dir: &Path) -> Result<Option<Vec<u8>>> {
    read_record(dir, RECORD)
}

fn read_record(dir: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    let path = dir.join(name);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => Ok(Some(fs::read(path)?)),
        Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidInput, "工程记录必须是普通文件").into()),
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

fn replace(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    staged_record(dir, data)?
        .persist(dir.join(name))
        .map_err(|e| e.error)?;
    Ok(())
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
        if previous(&self.dir)? != self.original
            || read_record(&self.dir, BACKUP)?.as_ref() != Some(&self.backup)
        {
            return Err(io::Error::other("Record or backup changed. Reopen the folder.").into());
        }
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
        let temp = staged_record(&self.dir, &self.backup)?;
        // 缺失记录仅允许新建。替换损坏记录前再核对一次，避免保存副本期间的变更。
        if self.missing() {
            temp.persist_noclobber(self.dir.join(RECORD))
                .map_err(|e| e.error)?;
        } else {
            if previous(&self.dir)? != self.original {
                return Err(io::Error::other("Record changed. Reopen the folder.").into());
            }
            temp.persist(self.dir.join(RECORD)).map_err(|e| e.error)?;
        }
        Ok(preserved)
    }
}

impl Project {
    pub fn from_json(data: &[u8]) -> Result<Self> {
        let project: Self = serde_json::from_slice(data).map_err(|error| {
            // 新版工程可能包含当前程序无法反序列化的字段，仍需保护原记录。
            #[derive(serde::Deserialize)]
            struct Header {
                version: u64,
            }
            match serde_json::from_slice::<Header>(data) {
                Ok(h) if h.version > MAX_VERSION => Error::Version(h.version),
                _ => Error::Json(error),
            }
        })?;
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
        let prior = previous(dir)?;
        if expected.is_some_and(|bytes| bytes != prior.as_deref()) {
            return Err(io::Error::other("Record changed on disk. Reopen before saving.").into());
        }
        if let Some(old) = prior {
            Self::from_json(&old)?;
            if old == data {
                return Ok(data);
            }
            replace(dir, BACKUP, &old)?;
        }
        replace(dir, RECORD, &data)?;
        Ok(data)
    }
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
