//! 相册成员由三个面板中的路径共同定义。未纳入的图片没有占位记录。
use super::{Error, Item, Project, ProjectKind, Result, ScanOptions, scan};
use std::collections::HashSet;
use std::sync::Arc;

impl Project {
    /// 按卡片顺序展开，包含嵌套组。相册初始排列和移出预览使用同一份顺序。
    pub(crate) fn member_paths(items: &[Item]) -> Result<Vec<String>> {
        let mut paths = Vec::new();
        Self::visit(items, 0, &mut |path| {
            paths.push(path.to_owned());
            Ok(())
        })?;
        Ok(paths)
    }

    /// 新相册不继承来源的排序、扫描或导出设置。子目录路径需要保留版本 3 的路径语义。
    pub(crate) fn album(items: Vec<Item>, keep_groups: bool) -> Result<Self> {
        let paths = Self::member_paths(&items)?;
        let nested = paths.iter().any(|f| f.contains('/'));
        let extended = paths.iter().any(|f| scan::extended(f));
        let pending = if keep_groups {
            items
        } else {
            paths.into_iter().map(|file| Item::Image { file }).collect()
        };
        let mut project = Self {
            pending: Arc::new(pending),
            recursion: nested.then(ScanOptions::default),
            ..Self::default()
        };
        project.version = project.record_version(extended);
        project.files()?;
        Ok(project)
    }

    /// 显式移出不要求文件缺失。先校验全部路径，返回可一次性应用的快照。
    pub(crate) fn without_members(
        &self,
        kind: ProjectKind,
        removed: &HashSet<String>,
    ) -> Result<Self> {
        if !matches!(kind, ProjectKind::Album(_)) || removed.is_empty() {
            return Err(Error::Position);
        }
        let all = self.files()?;
        if let Some(path) = removed.iter().find(|f| !all.contains(f.as_str())) {
            return Err(Error::File(path.clone()));
        }
        let extended = all
            .iter()
            .any(|&f| !removed.contains(f) && scan::extended(f));
        let mut next = self.clone();
        next.rewrite_records(removed, None, extended)?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{AlbumSource, Group, Panel, ProjectId};

    const ALBUM: ProjectKind = ProjectKind::Album(AlbumSource::Root(ProjectId::Default));

    fn image(file: &str) -> Item {
        Item::Image { file: file.into() }
    }

    fn grouped(items: Vec<Item>) -> Item {
        Item::Group(Group {
            name: "Set".into(),
            children: items,
        })
    }

    fn roundtrip(project: &Project, version: u32) {
        assert_eq!(project.version, version);
        let bytes = serde_json::to_vec(project).unwrap();
        assert_eq!(Project::from_json(&bytes).unwrap(), *project);
    }

    #[test]
    fn album_paths_keep_card_order_and_use_existing_record_versions() {
        let selection = vec![
            image("z.jpg"),
            grouped(vec![image("c.jpg"), grouped(vec![image("a.png")])]),
        ];
        let flat = Project::album(selection.clone(), false).unwrap();
        assert_eq!(
            flat.pending(),
            [image("z.jpg"), image("c.jpg"), image("a.png")]
        );
        roundtrip(&flat, 1);
        let kept = Project::album(selection.clone(), true).unwrap();
        assert_eq!(kept.pending(), selection);
        roundtrip(&kept, 2);
        let nested = Project::album(vec![image("dir/a.jpg")], false).unwrap();
        assert_eq!(nested.scan_options().depth, 0);
        roundtrip(&nested, 3);
        let extended = Project::album(vec![image("photo.webp")], false).unwrap();
        roundtrip(&extended, 4);
        roundtrip(&Project::album(vec![], true).unwrap(), 1);
        assert!(Project::album(vec![image("a.jpg"), image("a.jpg")], true).is_err());
        assert!(Project::album(vec![image("../a.jpg")], false).is_err());
    }

    #[test]
    fn album_removal_is_atomic_and_prunes_only_empty_groups() {
        let mut p = Project::album(
            vec![
                grouped(vec![image("a.png"), grouped(vec![image("b.gif")])]),
                grouped(vec![image("c.jpg")]),
                image("d.jpg"),
            ],
            true,
        )
        .unwrap();
        p.move_item(Panel::Pending, 0, Panel::Ordered(&[]), 0)
            .unwrap();
        p.move_item(Panel::Pending, 1, Panel::Excluded, 0).unwrap();
        let before = p.clone();
        let removed = HashSet::from(["b.gif".into(), "c.jpg".into(), "d.jpg".into()]);
        assert!(p.without_members(ProjectKind::Root, &removed).is_err());
        assert!(
            p.without_members(ALBUM, &HashSet::from(["a.png".into(), "other.jpg".into()]))
                .is_err()
        );
        assert!(p.without_members(ALBUM, &HashSet::new()).is_err());
        assert_eq!(before, p);
        let after = p.without_members(ALBUM, &removed).unwrap();
        assert_eq!(after.ordered(), [grouped(vec![image("a.png")])]);
        assert!(after.pending().is_empty() && after.excluded().is_empty());
        roundtrip(&after, 1);
        assert_eq!(before, p);
    }
}
