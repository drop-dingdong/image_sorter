//! 排序工程、桌面编辑器及可选的旧版复制重命名界面。
pub mod editor;
pub mod project;
pub mod rename;
pub use rename::idx_name;

#[cfg(feature = "legacy")]
pub mod legacy;
// 保留原来的公开路径，已有调用方可继续使用 image_sorter::app 等接口。
#[cfg(feature = "legacy")]
pub use legacy::*;
