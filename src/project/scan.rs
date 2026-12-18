use super::{Error, Item, Project, Result};
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub added: Vec<String>,
    /// 本次扫描仍然缺失的全部文件，包括待排序和已排除的文件。
    pub missing: Vec<String>,
}

pub(super) fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["jpg", "jpeg", "png"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
        })
}

impl Project {
    /// 仅扫描当前目录的普通文件，不打开图片或递归扫描导出目录。
    pub fn refresh(&mut self, dir: &Path) -> Result<Changes> {
        self.refresh_with(dir, self.import_settings)
    }

    /// 编辑器显式传入本次的全局导入偏好，旧工程里的历史设置不参与决策。
    pub fn refresh_with(&mut self, dir: &Path, order: super::ImportSettings) -> Result<Changes> {
        let known = self.files()?;
        let mut disk = BTreeSet::new();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if !supported(&entry.path()) || !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|name| Error::File(name.to_string_lossy().into()))?;
            if name.contains('\\') {
                return Err(Error::File(name));
            }
            disk.insert(name);
        }
        let mut changes = Changes {
            added: disk
                .iter()
                .filter(|name| !known.contains(name.as_str()))
                .cloned()
                .collect(),
            missing: known
                .into_iter()
                .filter(|name| !disk.contains(*name))
                .map(String::from)
                .collect(),
        };
        order.sort(dir, &mut changes.added);
        self.add_pending(&changes.added, order.prepend);
        Ok(changes)
    }

    pub(crate) fn pending_prefix(&self) -> usize {
        self.pending
            .iter()
            .take_while(|item| matches!(item, Item::Group(_)))
            .count()
    }

    pub(crate) fn add_pending(&mut self, files: &[String], prepend: bool) -> usize {
        let at = if prepend {
            self.pending_prefix()
        } else {
            self.pending.len()
        };
        if !files.is_empty() {
            self.pending.splice(
                at..at,
                files.iter().cloned().map(|file| Item::Image { file }),
            );
        }
        at
    }
}
