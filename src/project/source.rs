//! 扫描、图片缓存和导出的文件检查。元数据仅用于判断文件是否变化，不作为工程身份。
use super::scan::valid_image_path;
use std::{
    fs::{self, File, Metadata},
    io,
    path::Path,
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
    #[cfg(not(unix))]
    created: Option<SystemTime>,
}

impl FileStamp {
    pub(crate) fn new(meta: &Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
            #[cfg(not(unix))]
            created: meta.created().ok(),
        }
    }

    // 缓存要求能验证修改时间。导出即使缺少该字段也能比较其余元数据。
    pub(crate) fn reusable(self) -> Option<Self> {
        self.modified.map(|_| self)
    }

    pub(super) fn check(&self, meta: &Metadata) -> io::Result<()> {
        if !meta.is_file() || *self != Self::new(meta) {
            return Err(io::Error::other(
                "Source changed during export. Refresh and retry.",
            ));
        }
        Ok(())
    }
}

// 不让记录中的相对路径通过中间层符号链接跳出工程。
pub(crate) fn regular_source(root: &Path, file: &str) -> io::Result<fs::Metadata> {
    if !valid_image_path(file) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, file.to_owned()));
    }
    let mut path = root.to_owned();
    let mut parts = file.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let meta = fs::symlink_metadata(&path)?;
        if parts.peek().is_none() && meta.is_file() {
            return Ok(meta);
        }
        if parts.peek().is_none() || !meta.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Unexpected file type: {}", path.display()),
            ));
        }
    }
    unreachable!("split always yields a final component")
}

// 调用前仍须检查目录层级。Linux 还在打开时拒绝末级符号链接。
pub(super) fn open_regular(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a regular file",
        ));
    }
    Ok(file)
}
