//! 归档保留工程成员关系。只有显式恢复才能把已归档的路径放回面板。
use super::{Project, Result, extract};
use serde::{Deserialize, Deserializer, de::Error as _};
use std::sync::Arc;

pub(super) fn read_paths<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Arc<Vec<String>>, D::Error> {
    let paths = Vec::<String>::deserialize(d)?;
    if paths.is_empty() {
        return Err(D::Error::custom("Omit archived when the archive is empty"));
    }
    Ok(Arc::new(paths))
}

impl Project {
    /// 按归档顺序返回当前工程中隐藏的路径，包含文件已缺失的成员。
    pub fn archived(&self) -> &[String] {
        &self.archived
    }

    /// 将严格递增的 Excluded 下标对应的图片追加到归档末尾。
    pub fn archive_excluded(&mut self, indices: &[usize]) -> Result<()> {
        self.move_archive(indices, false)
    }

    /// 按归档中的原顺序追加到 Excluded 末尾，保留其余记录的相对次序。
    pub fn restore_archived(&mut self, indices: &[usize]) -> Result<()> {
        self.move_archive(indices, true)
    }

    fn move_archive(&mut self, indices: &[usize], restore: bool) -> Result<()> {
        let mut next = self.clone();
        let (from, to) = if restore {
            (&mut next.archived, &mut next.excluded)
        } else {
            (&mut next.excluded, &mut next.archived)
        };
        let files = extract(Arc::make_mut(from), indices)?;
        Arc::make_mut(to).extend(files);
        next.version = next.inspect_paths(true)?.1;
        *self = next;
        Ok(())
    }
}
