//! 命名记录按 ID 定位，列表可从各份记录独立重建。打开记录不触发图片扫描。
mod recovery;
mod removal;
pub use recovery::NamedRecovery;

use super::{RecordTarget, read_record};
use crate::project::{
    AlbumSource, Error, Project, ProjectId, ProjectKind, Result, export,
    identity::{PROJECTS, STORE},
    source::open_regular,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::num::NonZeroU128;
use std::path::{Path, PathBuf};

const MARKER: &str = "format";
const SIGNATURE: &[u8] = b"Image Sorter project storage\n";
pub(super) const FORMAT: u64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectInfo {
    pub id: ProjectId,
    pub name: String,
    pub kind: ProjectKind,
}

#[derive(Debug)]
pub struct RecordIssue {
    pub path: PathBuf,
    pub error: Error,
}

#[derive(Debug)]
pub struct ProjectList {
    /// Default 始终排在首项，外部复制产生的同名工程按 ID 区分。
    pub projects: Vec<ProjectInfo>,
    /// 主记录缺失或损坏，且同一 ID 的备份有效。只能在确认恢复后打开。
    pub recoverable: Vec<ProjectInfo>,
    pub issues: Vec<RecordIssue>,
}

/// 一个已打开的命名工程，保存基线和来源于文件的身份仅由存储层维护。
pub struct NamedProject {
    record: NamedRecord,
    pub project: Project,
}

/// 编辑器接管排列后，记录身份与冲突检测基线仍由存储层持有。
pub(crate) struct NamedRecord {
    root: PathBuf,
    info: ProjectInfo,
    saved: Vec<u8>,
}

pub(super) fn invalid(message: impl Into<String>) -> Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into()).into()
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.trim() != name
        || name.chars().any(char::is_control)
        || name.eq_ignore_ascii_case("Default")
    {
        return Err(invalid("Invalid or reserved project name"));
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    format_version: u64,
    id: String,
    name: String,
    kind: StoredKind,
    project: Project,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum StoredKind {
    Root {},
    Album { source: String },
}

fn encode(info: &ProjectInfo, project: &Project) -> Result<Vec<u8>> {
    let ProjectId::Named(id) = info.id else {
        return Err(invalid("Expected a named project"));
    };
    let kind = match info.kind {
        ProjectKind::Root => StoredKind::Root {},
        ProjectKind::Album(source) => StoredKind::Album {
            source: match source {
                AlbumSource::Directory => "directory".into(),
                AlbumSource::Root(ProjectId::Default) => "default".into(),
                AlbumSource::Root(ProjectId::Named(parent)) => format!("{parent:032x}"),
            },
        },
    };
    Ok(serde_json::to_vec_pretty(&Envelope {
        format_version: FORMAT,
        id: format!("{id:032x}"),
        name: info.name.clone(),
        kind,
        project: project.clone(),
    })?)
}

fn decode(id: ProjectId, bytes: &[u8]) -> Result<(ProjectInfo, Project)> {
    parse(id, bytes).or_else(|error| {
        super::check_header(id, bytes)?;
        Err(error)
    })
}

fn parse(id: ProjectId, bytes: &[u8]) -> Result<(ProjectInfo, Project)> {
    let record: Envelope = serde_json::from_slice(bytes)?;
    if record.format_version != FORMAT {
        return Err(Error::NamedVersion(record.format_version));
    }
    if ProjectId::parse_named(&record.id) != Some(id) {
        return Err(invalid("Project ID does not match the record filename"));
    }
    validate_name(&record.name)?;
    let kind = match record.kind {
        StoredKind::Root {} => ProjectKind::Root,
        StoredKind::Album { source } => ProjectKind::Album(match source.as_str() {
            "directory" => AlbumSource::Directory,
            "default" => AlbumSource::Root(ProjectId::Default),
            s => AlbumSource::Root(
                ProjectId::parse_named(s).ok_or_else(|| invalid("Invalid album source"))?,
            ),
        }),
    };
    if !kind.valid_for(id) {
        return Err(invalid("An album cannot own itself"));
    }
    record.project.files()?;
    Ok((
        ProjectInfo {
            id,
            name: record.name,
            kind,
        },
        record.project,
    ))
}

// 两层目录都必须是实体目录。Windows 的目录联接也可能指向存储之外。
fn real_directory(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    meta.is_dir()
}

fn marked(store: &Path) -> io::Result<bool> {
    let path = store.join(MARKER);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() == SIGNATURE.len() as u64 => {
            let mut bytes = [0; SIGNATURE.len()];
            open_regular(&path)?.read_exact(&mut bytes)?;
            Ok(bytes == SIGNATURE)
        }
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub(crate) fn skip_directory(parent: &Path, name: &str) -> io::Result<bool> {
    if !name.eq_ignore_ascii_case(STORE) {
        return Ok(false);
    }
    let path = parent.join(name);
    Ok(!real_directory(&fs::symlink_metadata(&path)?) || marked(&path)?)
}

// 首次创建时整目录无覆盖发布。即使是空目录，也不能替用户认领。
fn directory(root: &Path, create: bool) -> Result<Option<PathBuf>> {
    if !real_directory(&fs::symlink_metadata(root)?) {
        return Err(invalid("Expected an image directory"));
    }
    let store = root.join(STORE);
    match fs::symlink_metadata(&store) {
        Ok(meta) if real_directory(&meta) && marked(&store)? => {}
        Ok(_) => {
            return Err(invalid(format!(
                "Storage path occupied: {}",
                store.display()
            )));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !create {
                return Ok(None);
            }
            let stage = tempfile::Builder::new()
                .prefix(".image-sorter-")
                .tempdir_in(root)?;
            fs::create_dir(stage.path().join(PROJECTS))?;
            let mut file = fs::File::create_new(stage.path().join(MARKER))?;
            file.write_all(SIGNATURE)?;
            file.sync_all()?;
            drop(file);
            export::publish_directory(stage.path(), &store)?;
            let _ = stage.keep();
        }
        Err(e) => return Err(e.into()),
    }
    let records = store.join(PROJECTS);
    if !real_directory(&fs::symlink_metadata(&records)?) {
        return Err(invalid("Invalid project storage directory"));
    }
    Ok(Some(records))
}

impl ProjectList {
    fn check_source(&self, kind: ProjectKind) -> Result<()> {
        if let ProjectKind::Album(AlbumSource::Root(id)) = kind
            && !self
                .projects
                .iter()
                .any(|entry| entry.id == id && entry.kind == ProjectKind::Root)
        {
            return Err(invalid("An album must belong to a root project"));
        }
        Ok(())
    }

    fn check_name(&self, name: &str, except: Option<ProjectId>) -> Result<()> {
        let key = name.to_lowercase();
        if self
            .projects
            .iter()
            .chain(&self.recoverable)
            .any(|entry| Some(entry.id) != except && entry.name.to_lowercase() == key)
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Project name already exists",
            )
            .into());
        }
        Ok(())
    }

    /// 发现不会创建目录。单个记录出错时继续列出其他工程。
    pub fn discover(root: &Path) -> Result<Self> {
        let mut list = Self {
            projects: vec![ProjectInfo {
                id: ProjectId::Default,
                name: "Default".into(),
                kind: ProjectKind::Root,
            }],
            recoverable: Vec::new(),
            issues: Vec::new(),
        };
        let Some(dir) = directory(root, false)? else {
            return Ok(list);
        };
        let mut ids = BTreeSet::new();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let main = if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bak"))
            {
                path.with_extension("")
            } else {
                path.clone()
            };
            if main
                .extension()
                .is_none_or(|ext| !ext.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            let id = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| {
                    s.strip_suffix(".json")
                        .or_else(|| s.strip_suffix(".json.bak"))
                })
                .and_then(ProjectId::parse_named);
            if let Some(id) = id {
                ids.insert(id);
            } else {
                list.issues.push(RecordIssue {
                    path,
                    error: invalid("Invalid project filename"),
                });
            }
        }
        for id in ids {
            list.inspect(root, id);
        }
        let by_name =
            |a: &ProjectInfo, b: &ProjectInfo| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id));
        list.projects[1..].sort_by(by_name);
        list.recoverable.sort_by(by_name);
        let roots: HashSet<_> = list
            .projects
            .iter()
            .filter(|p| p.kind == ProjectKind::Root)
            .map(|p| p.id)
            .collect();
        for info in &list.projects {
            if let ProjectKind::Album(AlbumSource::Root(parent)) = info.kind
                && !roots.contains(&parent)
            {
                list.issues.push(RecordIssue {
                    path: info.id.record_path(root),
                    error: invalid("Album source is unavailable or not a root project"),
                });
            }
        }
        list.issues.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(list)
    }
}

fn read(id: ProjectId, path: &Path) -> Result<(ProjectInfo, Project, Vec<u8>)> {
    let bytes = read_record(path)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let (info, project) = decode(id, &bytes)?;
    Ok((info, project, bytes))
}

fn random_id() -> io::Result<u128> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(u128::from_le_bytes(bytes))
}

fn allocate(root: &Path, mut next: impl FnMut() -> io::Result<u128>) -> Result<ProjectId> {
    for _ in 0..16 {
        if let Some(value) = NonZeroU128::new(next()?) {
            let id = ProjectId::Named(value);
            let path = id.record_path(root);
            if !occupied(&path)?
                && !occupied(&path.with_added_extension("bak"))?
                && !occupied(&removal::destination(&path))?
            {
                return Ok(id);
            }
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "No free project ID").into())
}

fn occupied(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

// Windows 用标记文件的共享模式排斥第二个写者，同时允许列表和扫描读取标记。
#[cfg(windows)]
fn write_lock(dir: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
    fs::OpenOptions::new()
        .write(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.parent().unwrap().join(MARKER))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::lock_directory as write_lock;

impl NamedProject {
    pub fn info(&self) -> &ProjectInfo {
        self.record.info()
    }

    pub fn image_root(&self) -> &Path {
        &self.record.root
    }

    pub(crate) fn into_parts(self) -> (NamedRecord, Project) {
        (self.record, self.project)
    }

    /// 创建时复制传入的排列，不扫描图片，也不保存来源工程。
    pub fn create(root: &Path, name: &str, kind: ProjectKind, project: Project) -> Result<Self> {
        let name = name.trim();
        validate_name(name)?;
        project.files()?;
        // 命名来源要求目录中已有对应根工程。来源不存在时也不创建空存储。
        let needs_parent = matches!(
            kind,
            ProjectKind::Album(AlbumSource::Root(ProjectId::Named(_)))
        );
        let dir = directory(root, !needs_parent)?.ok_or_else(|| invalid("Missing album source"))?;
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        let _lock = write_lock(&dir)?;
        let list = ProjectList::discover(root)?;
        list.check_source(kind)?;
        list.check_name(name, None)?;
        let id = allocate(root, random_id)?;
        let info = ProjectInfo {
            id,
            name: name.into(),
            kind,
        };
        let saved = encode(&info, &project)?;
        let stage = super::staged_record(&dir, &saved)?;
        super::publish(&id.record_path(root), stage, None)?;
        Ok(Self {
            record: NamedRecord {
                root: root.into(),
                info,
                saved,
            },
            project,
        })
    }

    /// 只读取指定工程。来源记录损坏时，相册仍可以独立读取。
    pub fn open(root: &Path, id: ProjectId) -> Result<Self> {
        if id == ProjectId::Default {
            return Err(invalid("Use Project::open for Default"));
        }
        directory(root, false)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let (info, project, saved) = read(id, &id.record_path(root))?;
        Ok(Self {
            record: NamedRecord {
                root: root.into(),
                info,
                saved,
            },
            project,
        })
    }

    /// 仅更新已保存的名称。内存中尚未保存的排列仍由调用者掌握。
    pub fn rename(&mut self, name: &str) -> Result<()> {
        self.record.rename(name)
    }

    /// 仅保存相册来源，保留原来的磁盘排列和调用者的未保存修改。
    pub fn change_source(&mut self, source: AlbumSource) -> Result<()> {
        self.record.change_source(source)
    }

    /// 写回原 ID，拒绝覆盖打开后被外部替换或删除的记录。
    pub fn save(&mut self) -> Result<()> {
        self.record.write(&self.project)
    }
}

impl NamedRecord {
    pub(crate) fn info(&self) -> &ProjectInfo {
        &self.info
    }

    /// 预览后复核目标的保存基线。此操作不写盘，也不改变保存状态。
    pub(crate) fn verify_current(&self) -> Result<()> {
        directory(&self.root, false)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        super::verify(&self.info.id.record_path(&self.root), Some(&self.saved))
    }

    pub(crate) fn write(&mut self, project: &Project) -> Result<()> {
        project.files()?;
        let data = encode(&self.info, project)?;
        self.commit(data, None)
    }

    pub(crate) fn rename(&mut self, name: &str) -> Result<()> {
        let name = name.trim();
        validate_name(name)?;
        let (mut info, saved_project) = decode(self.info.id, &self.saved)?;
        info.name = name.to_owned();
        self.commit(encode(&info, &saved_project)?, Some(&info))?;
        self.info = info;
        Ok(())
    }

    pub(crate) fn change_source(&mut self, source: AlbumSource) -> Result<()> {
        let (mut info, saved_project) = decode(self.info.id, &self.saved)?;
        if !matches!(info.kind, ProjectKind::Album(_)) {
            return Err(invalid("Only albums can change source"));
        }
        info.kind = ProjectKind::Album(source);
        self.commit(encode(&info, &saved_project)?, Some(&info))?;
        self.info = info;
        Ok(())
    }

    fn commit(&mut self, data: Vec<u8>, metadata: Option<&ProjectInfo>) -> Result<()> {
        let dir = directory(&self.root, false)?
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        let _lock = write_lock(&dir)?;
        let target = RecordTarget {
            main: self.info.id.record_path(&self.root),
        };
        debug_assert_eq!(target.directory(), dir);
        super::verify(&target.main, Some(&self.saved))?;
        if let Some(info) = metadata {
            if info == &self.info {
                return Ok(());
            }
            // 转为未分配不依赖其他记录。批量解除关联时避免逐项重读整个目录。
            if info.name != self.info.name {
                ProjectList::discover(&self.root)?.check_name(&info.name, Some(self.info.id))?;
            }
            if info.kind != self.info.kind
                && matches!(info.kind, ProjectKind::Album(AlbumSource::Root(_)))
            {
                ProjectList::discover(&self.root)?.check_source(info.kind)?;
            }
        }
        if self.saved != data {
            target.replace(&data, Some(&self.saved), |bytes| {
                decode(self.info.id, bytes).map(|_| ())
            })?;
            self.saved = data;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn named_save_and_restore_use_the_same_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut a = NamedProject::create(root, "A", ProjectKind::Root, Project::default()).unwrap();
        let mut b = NamedProject::create(root, "B", ProjectKind::Root, Project::default()).unwrap();
        let main = a.info().id.record_path(root);
        a.project.export_pattern = Some("a1b2".into());
        a.save().unwrap();
        fs::remove_file(&main).unwrap();
        let recovery = NamedRecovery::find(root, a.info().id).unwrap().unwrap();
        let lock = write_lock(main.parent().unwrap()).unwrap();
        b.project.export_pattern = Some("a1b3".into());
        assert!(b.save().is_err());
        assert!(recovery.restore().is_err());
        assert!(!main.exists());
        drop(lock);
        b.save().unwrap();
        recovery.restore().unwrap();
        assert_eq!(
            NamedProject::open(root, a.info().id).unwrap().project,
            Project::default()
        );
    }

    #[test]
    fn allocation_skips_existing_records_and_detached_backups() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        directory(root, true).unwrap();
        let id = |n| ProjectId::Named(NonZeroU128::new(n).unwrap());
        let main = id(1).record_path(root);
        let backup = id(2).record_path(root).with_added_extension("bak");
        fs::write(&main, b"existing").unwrap();
        fs::write(&backup, b"orphan").unwrap();
        let mut candidates = 0..;
        assert_eq!(
            allocate(root, || Ok(candidates.next().unwrap())).unwrap(),
            id(3)
        );
        assert!(allocate(root, || Ok(1)).is_err());
        assert_eq!(fs::read(main).unwrap(), b"existing");
        assert_eq!(fs::read(backup).unwrap(), b"orphan");
    }
}
