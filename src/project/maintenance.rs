//! 缺失记录维护只生成新的工程快照。磁盘检查和整棵树的校验都在后台完成。
use super::{Error, Item, Project, Result, ScanProgress, regular_source, scan};
use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct Repair {
    pub project: Project,
    pub missing: HashSet<String>,
    pub replacement: Option<String>,
}

fn rewrite(items: &mut Vec<Item>, missing: &HashSet<String>, replacement: Option<&str>) {
    items.retain_mut(|item| match item {
        Item::Group(g) => {
            rewrite(&mut g.children, missing, replacement);
            !g.children.is_empty()
        }
        Item::Image { file } => {
            if Some(file.as_str()) == replacement {
                return false;
            }
            if missing.contains(file) {
                let Some(new) = replacement else { return false };
                *file = new.to_owned();
            }
            true
        }
    });
}

impl Project {
    pub(crate) fn repair(
        mut self,
        root: &Path,
        missing: HashSet<String>,
        replacement: Option<String>,
        progress: &ScanProgress,
    ) -> Result<Repair> {
        progress.check()?;
        if missing.is_empty() || replacement.is_some() && missing.len() != 1 {
            return Err(Error::Position);
        }
        // 工作目录离线、权限错误、符号链接都不能当作确认删除的依据。
        if !root.is_dir() {
            return Err(io::Error::other("Working folder unavailable").into());
        }
        let all = self.files()?;
        for file in &missing {
            progress.check()?;
            if !all.contains(file.as_str()) {
                return Err(Error::File(file.clone()));
            }
            match regular_source(root, file) {
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                Ok(_) => {
                    return Err(io::Error::other(format!("{file} is back. Refresh first.")).into());
                }
                Err(e) => return Err(io::Error::other(format!("Cannot verify {file}: {e}")).into()),
            }
        }
        if let Some(new) = &replacement {
            let mut donor = false;
            let mut occurrences = 0;
            self.visit_images(None, |file, position, _| {
                if file == new {
                    occurrences += 1;
                    donor |= position.lane == super::Lane::Pending;
                }
                Ok(())
            })?;
            if occurrences > 1 {
                return Err(
                    io::Error::other("Choose a Pending image with only one reference.").into(),
                );
            }
            if !donor || missing.contains(new) {
                return Err(Error::File(new.clone()));
            }
            regular_source(root, new)
                .map_err(|e| io::Error::other(format!("Cannot use {new}: {e}. Refresh first.")))?;
        }
        let extended = all
            .iter()
            .any(|&f| !missing.contains(f) && scan::extended(f));
        self.rewrite_records(&missing, replacement.as_deref(), extended)?;
        progress.check()?;
        Ok(Repair {
            project: self,
            missing,
            replacement,
        })
    }

    // 排除、移出相册与缺失修复共用跨组清理逻辑，保留非空分组。
    pub(super) fn rewrite_active(
        &mut self,
        removed: &HashSet<String>,
        replacement: Option<&str>,
    ) -> Result<()> {
        let mut pending = false;
        Self::visit(self.pending(), 0, &mut |file| {
            pending |= removed.contains(file) || Some(file) == replacement;
            Ok(())
        })?;
        let mut ordered = false;
        Self::visit(self.ordered(), 0, &mut |file| {
            ordered |= removed.contains(file);
            Ok(())
        })?;
        if ordered {
            rewrite(Arc::make_mut(&mut self.ordered), removed, replacement);
        }
        if pending {
            rewrite(Arc::make_mut(&mut self.pending), removed, replacement);
        }
        Ok(())
    }

    // 路径重写只修改工程。由调用方分别检查缺失修复和相册移出的前提。
    pub(super) fn rewrite_records(
        &mut self,
        removed: &HashSet<String>,
        replacement: Option<&str>,
        extended: bool,
    ) -> Result<()> {
        self.rewrite_active(removed, replacement)?;
        if self.excluded.iter().any(|f| removed.contains(f)) {
            Arc::make_mut(&mut self.excluded).retain_mut(|file| {
                if !removed.contains(file) {
                    return true;
                }
                let Some(new) = replacement else {
                    return false;
                };
                *file = new.to_owned();
                true
            });
        }
        if self.archived.iter().any(|f| removed.contains(f)) {
            return Err(Error::Position);
        }
        if self.version >= 5 {
            self.version = self.inspect_paths(true)?.1;
        } else {
            self.version = self.record_version(extended);
            self.files()?;
        }
        Ok(())
    }
}

impl super::ScanPlan {
    // 某一步之后移除的记录又在磁盘出现。较早的快照已有原位置，只补入其它新图。
    pub(crate) fn without(&self, known: &HashSet<String>) -> Self {
        let mut plan = self.clone();
        plan.changes.added.retain(|f| !known.contains(f));
        rewrite(&mut plan.groups, known, None);
        rewrite(&mut plan.singles, known, None);
        plan.excluded.retain(|f| !known.contains(f));
        plan.extended = plan.changes.added.iter().any(|f| scan::extended(f));
        plan
    }
}
