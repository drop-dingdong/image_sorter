//! 列表与显式恢复采用同样的身份和版本检查。列表只保留摘要，不保留文件快照。
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use super::write_lock;
use super::{ProjectInfo, ProjectList, RecordIssue, decode, directory, invalid, parse};
use crate::project::{
    Error, ProjectId, Result,
    storage::{RecordTarget, Recovery, check_header, read_record},
};
use std::io;
use std::path::{Path, PathBuf};

enum Main {
    Available(ProjectInfo),
    Missing,
    Damaged(Vec<u8>, Error),
}

fn inspect_main(root: &Path, id: ProjectId) -> Result<Main> {
    let Some(bytes) = read_record(&id.record_path(root))? else {
        return Ok(Main::Missing);
    };
    match parse(id, &bytes) {
        Ok((info, _)) => Ok(Main::Available(info)),
        Err(error) => {
            check_header(id, &bytes)?;
            Ok(Main::Damaged(bytes, error))
        }
    }
}

impl ProjectList {
    pub(super) fn inspect(&mut self, root: &Path, id: ProjectId) {
        let path = id.record_path(root);
        let original = match inspect_main(root, id) {
            Ok(Main::Available(info)) => return self.projects.push(info),
            Err(error) => return self.issues.push(RecordIssue { path, error }),
            Ok(Main::Missing) => None,
            Ok(Main::Damaged(bytes, error)) => {
                self.issues.push(RecordIssue {
                    path: path.clone(),
                    error,
                });
                Some(bytes)
            }
        };
        match NamedRecovery::from_backup(root, id, original) {
            Ok(Some(candidate)) => self.recoverable.push(candidate.info),
            Ok(None) => (),
            Err(error) => self.issues.push(RecordIssue {
                path: path.with_added_extension("bak"),
                error,
            }),
        }
    }
}

/// 仅在用户确认后调用 restore。放弃此对象不会写入磁盘。
pub struct NamedRecovery {
    snapshot: Recovery,
    info: ProjectInfo,
}

impl NamedRecovery {
    /// 仅查找指定命名工程。主记录正常或无备份时返回 None，身份或版本不符时报错。
    pub fn find(root: &Path, id: ProjectId) -> Result<Option<Self>> {
        if id == ProjectId::Default {
            return Err(invalid("Expected a named project"));
        }
        if directory(root, false)?.is_none() {
            return Ok(None);
        }
        let original = match inspect_main(root, id)? {
            Main::Available(_) => return Ok(None),
            Main::Missing => None,
            Main::Damaged(bytes, _) => Some(bytes),
        };
        Self::from_backup(root, id, original)
    }

    fn from_backup(root: &Path, id: ProjectId, original: Option<Vec<u8>>) -> Result<Option<Self>> {
        let target = RecordTarget {
            main: id.record_path(root),
        };
        let Some(backup) = read_record(&target.backup())? else {
            return Ok(None);
        };
        let (info, _) = decode(id, &backup)?;
        Ok(Some(Self {
            snapshot: Recovery {
                dir: root.into(),
                target,
                original,
                backup,
            },
            info,
        }))
    }

    pub(crate) fn root(&self) -> &Path {
        &self.snapshot.dir
    }

    // 在确认写回前准备工作区，扫描失败或取消时原文件保持不变。
    pub(crate) fn preview(&self) -> Result<super::NamedProject> {
        let (info, project) = decode(self.info.id, self.snapshot.data())?;
        Ok(super::NamedProject {
            record: super::NamedRecord {
                root: self.snapshot.dir.clone(),
                info,
                saved: self.snapshot.data().to_vec(),
            },
            project,
        })
    }

    /// 待恢复备份中的工程身份、名称和类型。
    pub fn info(&self) -> &ProjectInfo {
        &self.info
    }

    pub fn missing(&self) -> bool {
        self.snapshot.missing()
    }

    /// 保留备份原文。若主记录损坏，返回另存的损坏文件路径。
    pub fn restore(&self) -> Result<Option<PathBuf>> {
        let dir = directory(&self.snapshot.dir, false)?
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        let _lock = write_lock(&dir)?;
        debug_assert_eq!(dir, self.snapshot.target.directory());
        self.snapshot.restore_locked()
    }
}
