use serde::{Deserialize, Serialize};
use std::{cmp::Ordering, fs, path::Path, time::SystemTime};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    Name,
    Modified,
    Created,
    Size,
    Extension,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportSettings {
    pub by: SortBy,
    pub descending: bool,
    pub prepend: bool,
}

// 按数字串长度和字典序比较，不将长编号转换为整数。
fn natural(mut a: &str, mut b: &str) -> Ordering {
    while !a.is_empty() && !b.is_empty() {
        let x = a.chars().next().unwrap();
        let y = b.chars().next().unwrap();
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let i = a.bytes().take_while(u8::is_ascii_digit).count();
            let j = b.bytes().take_while(u8::is_ascii_digit).count();
            let l = a[..i].trim_start_matches('0');
            let r = b[..j].trim_start_matches('0');
            let cmp = l.len().cmp(&r.len()).then_with(|| l.cmp(r));
            if !cmp.is_eq() {
                return cmp;
            }
            a = &a[i..];
            b = &b[j..];
        } else {
            if x != y {
                return x.cmp(&y);
            }
            a = &a[x.len_utf8()..];
            b = &b[y.len_utf8()..];
        }
    }
    a.len().cmp(&b.len())
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Time(SystemTime),
    Size(u64),
    Extension(String),
}

impl ImportSettings {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn sort(self, dir: &Path, names: &mut [String]) {
        self.sort_with_progress(dir, names, &super::ScanProgress::default())
            .expect("synchronous sort cannot be cancelled");
    }

    pub(super) fn sort_with_progress(
        self,
        dir: &Path,
        names: &mut [String],
        progress: &super::ScanProgress,
    ) -> std::io::Result<()> {
        use SortBy::*;
        let key = |name: &str| -> Option<Key> {
            let path = dir.join(name);
            if self.by == Extension {
                return Some(Key::Extension(
                    path.extension()?.to_str()?.to_ascii_lowercase(),
                ));
            }
            if name.contains('/') {
                super::regular_source(dir, name).ok()?;
            }
            let m = fs::symlink_metadata(path).ok()?;
            if !m.is_file() {
                return None;
            }
            match self.by {
                Modified => m.modified().ok().map(Key::Time),
                Created => m.created().ok().map(Key::Time),
                Size => Some(Key::Size(m.len())),
                _ => None,
            }
        };
        let direction = |cmp: Ordering| if self.descending { cmp.reverse() } else { cmp };
        let by_name = |a: &String, b: &String| {
            natural(a.rsplit('/').next().unwrap(), b.rsplit('/').next().unwrap())
                .then_with(|| a.cmp(b))
        };
        if self.by == Name {
            names.sort_by(|a, b| direction(by_name(a, b)));
            return progress.check();
        }
        // 每个文件仅查询一次元数据。缺少时间等信息的条目始终放在末尾。
        let mut keyed = Vec::with_capacity(names.len());
        for name in names.iter_mut() {
            progress.check()?;
            keyed.push((key(name), std::mem::take(name)));
        }
        progress.check()?;
        keyed.sort_by(|(x, a), (y, b)| match (x, y) {
            (Some(l), Some(r)) => direction(l.cmp(r)).then_with(|| by_name(a, b)),
            (None, None) => by_name(a, b),
            (None, _) => Ordering::Greater,
            (_, None) => Ordering::Less,
        });
        for (name, (_, value)) in names.iter_mut().zip(keyed) {
            *name = value;
        }
        Ok(())
    }
}

impl super::Project {
    pub fn sort_pending(&mut self, dir: &Path, order: ImportSettings) {
        use super::Item;
        // extract_if 保留两类项目各自的相对位置，不递归排序暂存组。
        let pending = std::sync::Arc::make_mut(&mut self.pending);
        let mut files: Vec<_> = pending
            .extract_if(.., |i| matches!(i, Item::Image { .. }))
            .map(|item| match item {
                Item::Image { file } => file,
                Item::Group(_) => unreachable!(),
            })
            .collect();
        order.sort(dir, &mut files);
        pending.extend(files.into_iter().map(|file| Item::Image { file }));
    }
}
