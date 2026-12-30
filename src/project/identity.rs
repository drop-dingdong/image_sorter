//! 工程身份属于图片根目录。显示名、工程类型和来源都不参与文件定位。
use std::num::NonZeroU128;
use std::path::{Path, PathBuf};

/// 同一图片根目录内的稳定标识。移动整个目录时保留该值。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectId {
    Default,
    Named(NonZeroU128),
}

pub(super) const STORE: &str = ".image_sorter";
pub(super) const PROJECTS: &str = "projects";

impl ProjectId {
    pub(crate) fn parse_named(text: &str) -> Option<Self> {
        if text.len() != 32 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        NonZeroU128::new(u128::from_str_radix(text, 16).ok()?).map(Self::Named)
    }

    /// 仅计算记录位置。命名工程的读写还需核验存储目录及记录中的身份。
    pub fn record_path(self, image_root: &Path) -> PathBuf {
        match self {
            Self::Default => image_root.join(super::RECORD),
            Self::Named(id) => image_root
                .join(STORE)
                .join(PROJECTS)
                .join(format!("{id:032x}.json")),
        }
    }
}

/// 相册只有一个成员来源。公共资源入口没有自己的排序记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlbumSource {
    Directory,
    Root(ProjectId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectKind {
    Root,
    Album(AlbumSource),
}

impl ProjectKind {
    /// 相册刷新只核对已有成员。
    pub fn discovers_images(self) -> bool {
        matches!(self, Self::Root)
    }

    /// 单份记录能判断的约束。来源工程是否存在、是否为根工程需在同目录内核对。
    pub fn valid_for(self, id: ProjectId) -> bool {
        match self {
            Self::Root => true,
            Self::Album(source) => id != ProjectId::Default && source != AlbumSource::Root(id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(id: u128) -> ProjectId {
        ProjectId::Named(NonZeroU128::new(id).unwrap())
    }

    #[test]
    fn only_roots_discover_images_and_the_directory_is_distinct_from_default() {
        let album = named(1);
        assert!(ProjectKind::Root.valid_for(ProjectId::Default));
        assert!(ProjectKind::Root.valid_for(named(2)));
        assert!(ProjectKind::Root.discovers_images());
        for source in [
            AlbumSource::Directory,
            AlbumSource::Root(ProjectId::Default),
            AlbumSource::Root(named(2)),
        ] {
            let kind = ProjectKind::Album(source);
            assert!(kind.valid_for(album));
            assert!(!kind.valid_for(ProjectId::Default));
            assert!(!kind.discovers_images());
        }
        assert!(!ProjectKind::Album(AlbumSource::Root(album)).valid_for(album));
    }

    #[test]
    fn record_identity_survives_relocation_without_creating_storage() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let moved = root.join("moved");
        let a = named(10);
        let relative = Path::new(".image_sorter/projects/0000000000000000000000000000000a.json");
        assert_eq!(a.record_path(root), root.join(relative));
        assert_eq!(a.record_path(&moved), moved.join(relative));
        assert_ne!(a.record_path(root), named(11).record_path(root));
        assert_eq!(
            ProjectId::Default.record_path(root),
            root.join(".image_sorter.json")
        );
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
    }
}
