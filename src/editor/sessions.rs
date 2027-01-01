//! 一个窗口绑定一个图片目录。前台和后台各自持有完整工作区，切换时只移动所有权。
use super::{Board, Editor};
use crate::project::ProjectId;
use std::sync::atomic::{AtomicU64, Ordering};

/// 同一工程关闭重开后也必须与前一次打开隔离。此标识不写入记录。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, PartialOrd, Ord)]
pub(super) struct SessionId(u64);

impl SessionId {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl Editor {
    pub fn active_project(&self) -> Option<ProjectId> {
        self.board.as_ref().map(Board::id)
    }

    /// 前台在先，后台按最近使用时间倒序。每个工程只出现一次。
    pub fn open_projects(&self) -> impl Iterator<Item = ProjectId> + '_ {
        self.boards().map(Board::id)
    }

    pub(super) fn boards(&self) -> impl Iterator<Item = &Board> {
        self.board.iter().chain(self.background.iter().rev())
    }

    fn check_switch(&self) -> Result<(), String> {
        if self.dialog_open()
            || self.search.is_some()
            || self.viewer.is_some()
            || self.drag.is_some()
        {
            return Err("Finish the current operation before switching projects.".into());
        }
        Ok(())
    }

    /// 激活已有会话，或在当前目录异步打开指定记录。异步失败与取消均保留原会话。
    pub fn open_project(&mut self, id: ProjectId) -> Result<(), String> {
        self.check_switch()?;
        let active = self.board.as_ref().ok_or("Open a folder first.")?;
        if active.id() == id {
            return Ok(());
        }
        if let Some(index) = self.background.iter().position(|b| b.id() == id) {
            let board = self.background.remove(index);
            self.activate(board);
            return Ok(());
        }
        self.start_project_open(id)
    }

    /// 仅关闭没有未保存修改的会话。关闭前台时返回最近使用的工程。
    pub fn close_project(&mut self, id: ProjectId) -> Result<(), String> {
        self.check_switch()?;
        let board = self
            .boards()
            .find(|b| b.id() == id)
            .ok_or("Project is not open.")?;
        if board.has_changes() {
            return Err(format!("{} has unsaved changes.", board.name()));
        }
        self.remove_session(id);
        Ok(())
    }

    // 已确认放弃，或已经完成保存。
    pub(super) fn remove_session(&mut self, id: ProjectId) {
        if self.active_project() == Some(id) {
            self.board = self.background.pop();
            if self.board.is_none() {
                self.directory.clear();
                self.cache.clear();
            }
            self.reset_front();
        } else {
            self.background.retain(|b| b.id() != id);
        }
    }

    pub(super) fn activate(&mut self, board: Board) {
        debug_assert!(self.board.as_ref().is_some_and(|b| b.dir == board.dir));
        debug_assert!(!self.open_projects().any(|id| id == board.id()));
        if let Some(previous) = self.board.replace(board) {
            self.background.push(previous);
        }
        self.reset_front();
    }

    // 只有成功切换目录才清理旧目录的工作区和图片缓存。
    pub(super) fn install(&mut self, board: Board) {
        self.background.clear();
        self.board = Some(board);
        self.cache.clear();
        self.reset_front();
    }

    fn reset_front(&mut self) {
        self.drag = None;
        self.entered_by_click = false;
        self.viewer = None;
        self.search = None;
        self.restore_directory();
        if let Some(b) = &mut self.board {
            if let Some(view) = &mut b.album_view {
                view.reload();
            }
            self.prefs.remember_project(&b.dir, b.id());
        }
        self.message = self.board.as_ref().map_or_else(String::new, |b| {
            if self.background.is_empty() && b.id() == ProjectId::Default {
                format!("{} new", b.new_files.len())
            } else {
                format!("{} · {} new", b.name(), b.new_files.len())
            }
        });
    }
}
