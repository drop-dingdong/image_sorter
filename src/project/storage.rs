use super::{Changes, Project, Result};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub const RECORD: &str = ".image_sorter.json";

fn previous(dir: &Path) -> Result<Option<Vec<u8>>> {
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
        let mut project = match previous(dir)? {
            Some(data) => Self::from_json(&data)?,
            None => Self::default(),
        };
        let changes = project.refresh(dir)?;
        Ok((project, changes))
    }

    /// 先校验旧记录，再备份、替换。调用方负责避免并发编辑同一目录。
    pub fn save(&self, dir: &Path) -> Result<()> {
        self.files()?;
        let data = serde_json::to_vec_pretty(self)?;
        if let Some(old) = previous(dir)? {
            Self::from_json(&old)?;
            if old == data {
                return Ok(());
            }
            replace(dir, ".image_sorter.json.bak", &old)?;
        }
        replace(dir, RECORD, &data)
    }
}
