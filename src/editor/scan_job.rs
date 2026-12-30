//! 每次扫描独占一个消息通道。关闭对话框立即丢弃接收端，旧任务不能替换新工程。
use crate::project::ScanProgress;
use egui::Ui;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

pub(super) struct ScanJob<T> {
    progress: Arc<ScanProgress>,
    result: mpsc::Receiver<Result<T, String>>,
    started: Instant,
}

impl<T: Send + 'static> ScanJob<T> {
    pub fn spawn(
        work: impl FnOnce(&ScanProgress) -> Result<T, String> + Send + 'static,
    ) -> std::io::Result<Self> {
        let progress = Arc::new(ScanProgress::default());
        let signal = progress.clone();
        let (send, result) = mpsc::channel();
        std::thread::Builder::new()
            .name("folder-scan".into())
            .spawn(move || {
                let outcome = work(&signal);
                let _ = send.send(outcome);
            })?;
        Ok(Self {
            progress,
            result,
            started: Instant::now(),
        })
    }

    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.result.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("Folder scan stopped unexpectedly".into()))
            }
        }
    }

    // 小目录通常在一两帧内完成，避免短暂闪出模态窗口。
    pub fn waiting(&self, ui: &Ui) -> bool {
        if self.started.elapsed() >= Duration::from_millis(150) {
            return false;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        true
    }

    pub fn status(&self, ui: &mut Ui) {
        let (folders, images) = self.progress.counts();
        ui.horizontal(|ui| {
            ui.spinner();
            if folders == 0 && images > 0 {
                ui.label(format!("Album members checked {images}"));
            } else {
                ui.label(format!(
                    "Folders scanned {folders}   ·   Images found {images}"
                ));
            }
        });
        ui.ctx().request_repaint_after(Duration::from_millis(70));
    }
}

impl<T> Drop for ScanJob<T> {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn closing_a_busy_job_signals_the_worker_without_waiting_for_it() {
        let (entered, ready) = channel();
        let (resume, paused) = channel();
        let (send, done) = channel();
        let timeout = Duration::from_secs(5);
        let job = ScanJob::spawn(move |progress| {
            entered.send(()).unwrap();
            paused.recv_timeout(timeout).unwrap();
            send.send(progress.check().unwrap_err().kind()).unwrap();
            Ok(())
        })
        .unwrap();
        ready.recv_timeout(timeout).unwrap();
        assert!(job.poll().is_none());
        drop(job);
        resume.send(()).unwrap();
        assert_eq!(
            done.recv_timeout(timeout).unwrap(),
            std::io::ErrorKind::Interrupted
        );
    }
}
