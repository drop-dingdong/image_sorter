use super::{Changes, Project, Result};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub const RECORD: &str = ".image_sorter.json";

pub(crate) fn previous(dir: &Path) -> Result<Option<Vec<u8>>> {
    let path = dir.join(RECORD);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => Ok(Some(fs::read(path)?)),
        Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidInput, "工程记录必须是普通文件").into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn replace(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(name)).map_err(|e| e.error)?;
    Ok(())
}

impl Project {
    pub fn from_json(data: &[u8]) -> Result<Self> {
        let project: Self = serde_json::from_slice(data)?;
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
            replace(dir, ".image_sorter.json.bak", &old)?;
        }
        replace(dir, RECORD, &data)?;
        Ok(data)
    }
}

// 版本 1 的 pending 是文件名数组。版本 2 使用与 ordered 一致的项目格式。
pub(super) mod pending {
    use crate::project::Item;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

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

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Item>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Files(Vec<String>),
            Items(Vec<Item>),
        }
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Files(files) => files.into_iter().map(|file| Item::Image { file }).collect(),
            Stored::Items(items) => items,
        })
    }
}
