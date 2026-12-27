//! 旧版直接加载原图和 128 像素缩略图，结果按文件名匹配到占位卡片。
use image::{ImageFormat, RgbaImage, imageops::FilterType};
use rayon::prelude::*;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

type Entry = (String, String);
type Pictures = (RgbaImage, RgbaImage);
pub type LoadReceiver = Receiver<(String, Result<Pictures, String>)>;

fn files(dir: &Path) -> Result<Vec<Entry>, String> {
    let entries = fs::read_dir(dir).map_err(|err| format!("无法打开该目录，错误 {err}"))?;
    Ok(entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            let ext = path.extension()?.to_str()?.to_ascii_lowercase();
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") || !path.is_file() {
                return None;
            }
            Some((entry.file_name().into_string().ok()?, ext))
        })
        .collect())
}

pub fn thread_load_image(name: &str, ext: &str, file: File) -> Result<Pictures, String> {
    let format = match ext {
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        _ => return Err(format!("{name}: 不支持的图片格式")),
    };
    let image =
        image::load(BufReader::new(file), format).map_err(|err| format!("{name}: {err}"))?;
    let thumbnail = image.resize(128, 128, FilterType::Lanczos3).into_rgba8();
    Ok((thumbnail, image.into_rgba8()))
}

fn load(dir: &Path, name: &str, ext: &str) -> Result<Pictures, String> {
    // 开始解码时再打开文件，避免大目录耗尽文件描述符。
    let file = File::open(dir.join(name)).map_err(|err| format!("{name}: {err}"))?;
    std::panic::catch_unwind(|| thread_load_image(name, ext, file))
        .unwrap_or_else(|_| Err(format!("{name}: 图片解码异常")))
}

pub fn load_image(dir: PathBuf) -> Result<Vec<(String, String, Pictures)>, String> {
    files(&dir)?
        .into_par_iter()
        .map(|(name, ext)| {
            let images = load(&dir, &name, &ext)?;
            Ok((name, ext, images))
        })
        .collect()
}

pub(super) fn parallel_load(dir: PathBuf) -> Result<(Vec<Entry>, LoadReceiver), String> {
    let entries = files(&dir)?;
    let jobs = entries.clone();
    let (sender, receiver) = mpsc::channel();
    // 旧版同时解码完整原图，保持原先的四个工作线程上限。
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .map_err(|err| err.to_string())?;
    pool.spawn(move || {
        // 切换目录后接收端会关闭，停止分派剩余图片。
        let _ = jobs.into_par_iter().try_for_each(|(name, ext)| {
            let pixels = load(&dir, &name, &ext);
            sender.send((name, pixels))
        });
    });
    Ok((entries, receiver))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    #[test]
    fn legacy_queue_reports_each_file_and_disconnects() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        image::RgbImage::new(300, 150)
            .save(root.join("wide.JPG"))
            .unwrap();
        image::RgbaImage::new(100, 200)
            .save(root.join("tall.png"))
            .unwrap();
        fs::write(root.join("broken.jpeg"), b"broken").unwrap();
        fs::write(root.join("skip.webp"), []).unwrap();
        fs::create_dir(root.join("skip.png")).unwrap();
        let (entries, receiver) = parallel_load(root.to_owned()).unwrap();
        assert_eq!(entries.len(), 3);
        let mut results = std::collections::HashMap::new();
        let timeout = Duration::from_secs(10);
        for _ in &entries {
            let (name, result) = receiver.recv_timeout(timeout).unwrap();
            results.insert(name, result);
        }
        assert_eq!(
            receiver.recv_timeout(timeout).unwrap_err(),
            RecvTimeoutError::Disconnected
        );
        assert!(results["broken.jpeg"].is_err());
        let (thumb, full) = results["wide.JPG"].as_ref().unwrap();
        assert_eq!(thumb.dimensions(), (128, 64));
        assert_eq!(full.dimensions(), (300, 150));
        let (thumb, full) = results["tall.png"].as_ref().unwrap();
        assert_eq!(thumb.dimensions(), (64, 128));
        assert_eq!(full.dimensions(), (100, 200));
    }
}
