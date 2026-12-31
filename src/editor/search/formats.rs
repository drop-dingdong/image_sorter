//! 只在用户选择文件头筛选时执行一次。结果与查找界面同寿命，保存后缀与文件头的差异。
use super::{Board, Page};
use crate::editor::{
    decode::{self, Failure},
    scan_job::ScanJob,
};
use crate::project::regular_source;
use egui::Ui;
use image::ImageFormat;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::BufReader,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

const TYPES: &[(ImageFormat, &str)] = &[
    (ImageFormat::Jpeg, "JPEG"),
    (ImageFormat::Png, "PNG"),
    (ImageFormat::WebP, "WebP"),
    (ImageFormat::Bmp, "BMP"),
    (ImageFormat::Gif, "GIF"),
    (ImageFormat::Tiff, "TIFF"),
];

fn name(format: ImageFormat) -> &'static str {
    TYPES
        .iter()
        .find(|(f, _)| *f == format)
        .map_or("Unknown", |(_, label)| label)
}

fn extension(file: &str) -> Option<ImageFormat> {
    ImageFormat::from_extension(file.rsplit_once('.')?.1)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Format {
    #[default]
    All,
    Image(ImageFormat),
    Mismatch,
    Unknown,
}

impl Format {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All formats",
            Self::Image(f) => name(f),
            Self::Mismatch => "Mismatch",
            Self::Unknown => "Unknown",
        }
    }

    pub fn controls(&mut self, ui: &mut Ui, by_header: &mut bool) {
        egui::ComboBox::from_id_salt("search-format")
            .width(94.)
            .selected_text(self.label())
            .show_ui(ui, |ui| {
                ui.selectable_value(self, Self::All, Self::All.label());
                for &(format, label) in TYPES {
                    ui.selectable_value(self, Self::Image(format), label);
                }
                if *by_header {
                    ui.separator();
                    ui.selectable_value(self, Self::Mismatch, "Mismatch")
                        .on_hover_text("Recognized format differs from the extension.");
                    ui.selectable_value(self, Self::Unknown, "Unknown")
                        .on_hover_text("Unreadable or unrecognized file headers. Missing records are separate.");
                }
            });
        ui.checkbox(by_header, "File headers").on_hover_text(
            "Use file headers instead of extensions. Checks the whole project once per search.",
        );
    }

    pub fn extension_only(&mut self) {
        if matches!(self, Self::Unknown | Self::Mismatch) {
            *self = Self::All;
        }
    }

    pub fn matches(self, file: &str, missing: bool, checked: Option<&Differences>) -> bool {
        if checked.is_some() && missing {
            return self == Self::All;
        }
        let difference = checked.and_then(|map| map.get(file));
        match self {
            Self::Image(expected) => match difference {
                Some(result) => result.as_ref().is_ok_and(|&actual| actual == expected),
                None => extension(file) == Some(expected),
            },
            Self::Mismatch => matches!(difference, Some(Ok(_))),
            Self::Unknown => matches!(difference, Some(Err(_))),
            Self::All => true,
        }
    }
}

pub(super) type Differences = HashMap<String, Result<ImageFormat, Failure>>;

fn identify(root: &Path, file: &str) -> Result<ImageFormat, Failure> {
    regular_source(root, file)?;
    let input = File::open(root.join(file))?;
    decode::format(&mut BufReader::with_capacity(32, input))
}

#[derive(Default)]
pub(super) struct Headers {
    job: Option<ScanJob<Differences>>,
    done: Arc<AtomicUsize>,
    pub result: Option<Differences>,
    pub error: Option<String>,
}

impl Headers {
    fn start(&mut self, b: &Board, pages: Arc<[Page]>) -> std::io::Result<()> {
        let project = b.project.clone();
        let root = b.dir.clone();
        let missing = b.missing.clone();
        self.done = Arc::default();
        let done = self.done.clone();
        self.job = Some(ScanJob::spawn(move |progress| {
            let mut differences = Differences::new();
            // 文件头属于资源。同一路径只读一次，进度仍按页面推进。
            let mut checked = HashSet::new();
            for (i, page) in pages.iter().enumerate() {
                progress.check().map_err(|e| e.to_string())?;
                let file = page.file_in(&project);
                if !missing.contains(file) && checked.insert(file) {
                    let actual = identify(&root, file);
                    if !actual.is_ok_and(|f| Some(f) == extension(file)) {
                        differences.insert(file.to_owned(), actual);
                    }
                }
                done.store(i + 1, Ordering::Relaxed);
            }
            Ok(differences)
        })?);
        Ok(())
    }

    pub fn update(&mut self, b: &Board, pages: &Arc<[Page]>, enabled: &mut bool) {
        if !*enabled {
            self.job = None;
            return;
        }
        if self.result.is_some() {
            return;
        }
        self.error = None;
        if self.job.is_none()
            && let Err(e) = self.start(b, pages.clone())
        {
            self.error = Some(e.to_string());
            *enabled = false;
            return;
        }
        if let Some(result) = self.job.as_ref().and_then(ScanJob::poll) {
            self.job = None;
            match result {
                Ok(data) => self.result = Some(data),
                Err(e) => {
                    self.error = Some(e);
                    *enabled = false;
                }
            }
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn waiting(&self, ui: &Ui) -> bool {
        self.job.as_ref().is_some_and(|job| job.waiting(ui))
    }

    pub fn progress(&mut self, ui: &mut Ui, total: usize) -> bool {
        let done = self.done.load(Ordering::Relaxed);
        ui.ctx().request_repaint_after(Duration::from_millis(50));
        ui.horizontal(|ui| {
            ui.add(
                egui::ProgressBar::new(done as f32 / total.max(1) as f32)
                    .desired_width(ui.available_width() - 100.)
                    .text(format!("Checking file headers   {done} / {total}")),
            );
            if ui.button("Cancel").clicked() {
                self.job = None;
                return true;
            }
            false
        })
        .inner
    }

    pub fn note(&self, file: &str) -> Option<String> {
        self.result.as_ref()?.get(file).map(|result| match *result {
            Ok(f) => format!("Header · {}", name(f)),
            Err(_) => "Unknown".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc::channel, time::Duration};

    #[test]
    fn switching_back_to_extensions_discards_an_in_flight_header_check() {
        let dir = tempfile::tempdir().unwrap();
        let b = Board::open(dir.path().into(), Default::default()).unwrap();
        let pages = Page::all(&b);
        let (entered, ready) = channel();
        let (release, wait) = channel();
        let (send, done) = channel();
        let timeout = Duration::from_secs(5);
        let job = ScanJob::spawn(move |progress| {
            entered.send(()).unwrap();
            wait.recv_timeout(timeout).unwrap();
            send.send(progress.check().is_err()).unwrap();
            Ok(Differences::new())
        })
        .unwrap();
        let mut headers = Headers {
            job: Some(job),
            ..Default::default()
        };
        ready.recv_timeout(timeout).unwrap();
        let mut enabled = false;
        headers.update(&b, &pages, &mut enabled);
        release.send(()).unwrap();
        assert!(done.recv_timeout(timeout).unwrap());
        assert!(!headers.busy() && headers.result.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn header_check_does_not_follow_replaced_subfolders() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        image::DynamicImage::new_rgb8(1, 1)
            .save(outside.path().join("a.png"))
            .unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("album")).unwrap();
        assert_eq!(identify(root.path(), "album/a.png"), Err(Failure::Read));
    }
}
