//! 只读 Freedesktop PNG。命中仅用于缩略图，任何异常都由调用方回退到原图。
use super::decode::{self, Pixels};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, metadata::Orientation};
use std::env;
use std::fs::{File, Metadata};
use std::io::{BufReader, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_BYTES: usize = 8 * 1024 * 1024;
// 优先保留 192 像素的清晰度。仅有 normal 时，128 像素已足够覆盖普通缩放下的卡片。
// 兼容非标准的单数目录，仍执行相同的来源、时间和尺寸检查。
const TIERS: [(&str, u32); 5] = [
    ("thumbnails/large", 256),
    ("thumbnails/x-large", 512),
    ("thumbnails/xx-large", 1024),
    ("thumbnails/normal", 128),
    ("thumbnail/normal", 128),
];

pub(super) fn lookup(path: &Path, meta: &Metadata, side: u32) -> Option<Pixels> {
    let base = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|p| p.join(".cache")))?;
    find(&base, path, meta, side)
}

fn find(base: &Path, path: &Path, meta: &Metadata, side: u32) -> Option<Pixels> {
    let uri = url::Url::from_file_path(std::path::absolute(path).ok()?).ok()?;
    let uri = uri.as_str();
    // Qt 的 FullyEncoded 还会转义 ^ 和 |。保留原始 URL 写法供其他桌面使用。
    if uri.contains(['^', '|']) {
        let qt_uri = uri.replace('^', "%5E").replace('|', "%7C");
        if let Some(hit) = find_uri(base, path, meta, side, &qt_uri) {
            return Some(hit);
        }
    }
    find_uri(base, path, meta, side, uri)
}

fn find_uri(base: &Path, path: &Path, meta: &Metadata, side: u32, uri: &str) -> Option<Pixels> {
    // Freedesktop 以完整 URI 的 MD5 十六进制值命名文件，仍需比对 PNG 内的 URI。
    let name = format!("{:x}.png", md5::compute(uri));
    let mut original = None;
    for (tier, max) in TIERS {
        let candidate = base.join(tier).join(&name);
        let Some(file) = open_candidate(&candidate, meta) else {
            continue;
        };
        let dims = match original {
            Some(dims) => dims,
            None => *original.insert(source_dimensions(path)?),
        };
        let required = side.min(max).min(dims[0].max(dims[1]));
        if let Some(img) = read_png(file, max, required, uri, meta, dims) {
            return Some(decode::pixels(img, dims, side));
        }
    }
    None
}

fn open_candidate(path: &Path, source: &Metadata) -> Option<File> {
    use rustix::fs::OFlags;
    let file = File::options()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)
        .ok()?;
    let cached = file.metadata().ok()?;
    // Thumb::MTime 只有秒精度。同一秒内改写或保留原修改时间替换也要回退。
    if !cached.is_file()
        || cached.len() > MAX_BYTES as u64
        || (cached.mtime(), cached.mtime_nsec()) < (source.mtime(), source.mtime_nsec())
        || (cached.mtime(), cached.mtime_nsec()) < (source.ctime(), source.ctime_nsec())
    {
        return None;
    }
    Some(file)
}

// 仅在找到候选文件后读原图头，确认可读取、原始比例和方向。
// 当前高清解码没有应用 EXIF 旋转，桌面可能已旋转，此时直接使用原解码器。
fn source_dimensions(path: &Path) -> Option<[u32; 2]> {
    let mut file = BufReader::new(File::open(path).ok()?);
    let format = decode::format(&mut file).ok()?;
    let ((w, h), orientation) = if format == ImageFormat::Jpeg {
        let mut reader = jpeg_decoder::Decoder::new(file.take(MAX_BYTES as u64));
        reader.read_info().ok()?;
        let info = reader.info()?;
        (
            (info.width.into(), info.height.into()),
            reader
                .exif_data()
                .and_then(Orientation::from_exif_chunk)
                .unwrap_or(Orientation::NoTransforms),
        )
    } else {
        let mut reader = ImageReader::with_format(file, format);
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(MAX_BYTES as u64);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().ok()?;
        (decoder.dimensions(), decoder.orientation().ok()?)
    };
    (w > 0 && h > 0 && orientation == Orientation::NoTransforms).then_some([w, h])
}

fn read_png(
    file: File,
    max: u32,
    required: u32,
    uri: &str,
    meta: &Metadata,
    [w, h]: [u32; 2],
) -> Option<DynamicImage> {
    let mut decoder =
        png::Decoder::new_with_limits(BufReader::new(file), png::Limits { bytes: MAX_BYTES });
    decoder.set_ignore_iccp_chunk(true);
    decoder.ignore_checksums(false);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let (width, height) = decoder.read_header_info().ok()?.size();
    let longest = width.max(height);
    // 允许长宽按整像素向上或向下舍入。
    if longest > max
        || longest < required
        || (u64::from(width) * u64::from(h)).abs_diff(u64::from(height) * u64::from(w))
            > u64::from(w.max(h))
    {
        return None;
    }
    let mut reader = decoder.read_info().ok()?;
    if reader.info().animation_control.is_some() {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    reader.finish().ok()?; // 文本块也可以出现在像素之后。
    if !matches_source(reader.info(), uri, meta, [w, h])? {
        return None;
    }
    Some(match frame.color_type {
        png::ColorType::Rgb => image::RgbImage::from_raw(width, height, buf)?.into(),
        png::ColorType::Rgba => image::RgbaImage::from_raw(width, height, buf)?.into(),
        png::ColorType::Grayscale => image::GrayImage::from_raw(width, height, buf)?.into(),
        png::ColorType::GrayscaleAlpha => {
            image::GrayAlphaImage::from_raw(width, height, buf)?.into()
        }
        png::ColorType::Indexed => return None,
    })
}

fn matches_source(
    info: &png::Info<'_>,
    uri: &str,
    meta: &Metadata,
    [w, h]: [u32; 2],
) -> Option<bool> {
    let modified = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    let mut found_uri = false;
    let mut found_time = false;
    let mut check = |key: &str, value: &str| -> Option<()> {
        match key {
            "Thumb::URI" if value == uri => found_uri = true,
            "Thumb::MTime" if value.parse::<u64>().ok()? == modified => found_time = true,
            "Thumb::Size" if value.parse::<u64>().ok()? == meta.len() => (),
            "Thumb::Image::Width" if value.parse::<u32>().ok()? == w => (),
            "Thumb::Image::Height" if value.parse::<u32>().ok()? == h => (),
            "Thumb::URI"
            | "Thumb::MTime"
            | "Thumb::Size"
            | "Thumb::Image::Width"
            | "Thumb::Image::Height" => return None,
            _ => (),
        }
        Some(())
    };
    for chunk in &info.uncompressed_latin1_text {
        check(&chunk.keyword, &chunk.text)?;
    }
    for chunk in &info.compressed_latin1_text {
        if chunk.keyword.starts_with("Thumb::") {
            let mut chunk = chunk.clone();
            chunk.decompress_text_with_limit(16384).ok()?;
            check(&chunk.keyword, &chunk.get_text().ok()?)?;
        }
    }
    for chunk in &info.utf8_text {
        if chunk.keyword.starts_with("Thumb::") {
            let mut chunk = chunk.clone();
            chunk.decompress_text_with_limit(16384).ok()?;
            check(&chunk.keyword, &chunk.get_text().ok()?)?;
        }
    }
    Some(found_uri && found_time)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write_thumb(
        file: &Path,
        width: u32,
        height: u32,
        uri: &str,
        meta: &Metadata,
        extra: Option<(&str, &str)>,
    ) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut png = png::Encoder::new(File::create(file).unwrap(), width, height);
        png.set_color(png::ColorType::Rgb);
        png.add_text_chunk("Thumb::URI".into(), uri.into()).unwrap();
        png.add_itxt_chunk("Thumb::MTime".into(), meta.mtime().to_string())
            .unwrap();
        png.add_ztxt_chunk("Thumb::Size".into(), meta.len().to_string())
            .unwrap();
        if let Some((key, value)) = extra {
            png.add_text_chunk(key.into(), value.into()).unwrap();
        }
        let mut data = vec![0; (width * height * 3) as usize];
        for rgb in data.chunks_exact_mut(3) {
            rgb[0] = 255;
        }
        png.write_header().unwrap().write_image_data(&data).unwrap();
    }

    #[test]
    fn dolphin_normal_is_a_fallback_and_never_upscaled() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let path = base.join("图 #100%+.jpg");
        image::RgbImage::new(720, 360).save(&path).unwrap();
        let meta = path.metadata().unwrap();
        let uri = url::Url::from_file_path(&path).unwrap();
        let name = format!("{:x}.png", md5::compute(uri.as_str()));
        let normal = base.join("thumbnails/normal").join(&name);
        let large = base.join("thumbnails/large").join(&name);
        let lookup = || find(base, &path, &meta, 192);
        assert!(lookup().is_none());
        write_thumb(&normal, 128, 64, uri.as_str(), &meta, None);
        let (small, dims) = lookup().unwrap();
        assert_eq!(dims, [720, 360]);
        assert_eq!(small.size, [128, 64]);
        assert_eq!(small.pixels[0], egui::Color32::RED);
        write_thumb(&large, 256, 128, uri.as_str(), &meta, None);
        assert_eq!(lookup().unwrap().0.size, [192, 96]);
        fs::write(&large, b"damaged").unwrap();
        assert_eq!(lookup().unwrap().0.size, [128, 64]);
        write_thumb(&normal, 96, 48, uri.as_str(), &meta, None);
        assert!(lookup().is_none());
        write_thumb(&normal, 128, 64, "file:///other.jpg", &meta, None);
        assert!(lookup().is_none());
        write_thumb(&normal, 128, 64, uri.as_str(), &meta, None);
        let alternate = base.join("thumbnail/normal").join(name);
        fs::create_dir_all(alternate.parent().unwrap()).unwrap();
        fs::rename(&normal, &alternate).unwrap();
        assert_eq!(lookup().unwrap().0.size, [128, 64]);
        File::open(alternate)
            .unwrap()
            .set_modified(UNIX_EPOCH)
            .unwrap();
        assert!(lookup().is_none());
    }

    #[test]
    fn qt_and_unescaped_uri_names_are_both_checked_against_png_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let path = base.join("a^b|c.png");
        image::RgbImage::new(720, 360).save(&path).unwrap();
        let meta = path.metadata().unwrap();
        let prefix = url::Url::from_directory_path(base).unwrap();
        let qt = format!("{prefix}a%5Eb%7Cc.png");
        let raw = format!("{prefix}a^b|c.png");
        let cached = |uri: &str| {
            base.join("thumbnails/normal")
                .join(format!("{:x}.png", md5::compute(uri)))
        };
        write_thumb(&cached(&qt), 128, 64, &raw, &meta, None);
        assert!(find(base, &path, &meta, 192).is_none());
        for uri in [&qt, &raw] {
            write_thumb(&cached(uri), 128, 64, uri, &meta, None);
            assert_eq!(find(base, &path, &meta, 192).unwrap().0.size, [128, 64]);
            fs::remove_file(cached(uri)).unwrap();
        }
    }

    #[test]
    fn read_only_hit_with_escaped_uri_and_fallback_between_tiers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("图 #100%+.jpg");
        image::RgbImage::new(720, 360).save(&path).unwrap();
        let meta = path.metadata().unwrap();
        let uri = format!("file://{}/%E5%9B%BE%20%23100%25+.jpg", root.display());
        let name = format!("{:x}.png", md5::compute(&uri));
        let base = root.join("thumbnails");
        assert!(find(root, &path, &meta, 192).is_none());
        assert!(!base.exists());
        let large = base.join("large").join(&name);
        write_thumb(&large, 256, 128, &uri, &meta, None);
        let before = fs::read(&large).unwrap();
        let (small, dims) = find(root, &path, &meta, 192).unwrap();
        assert_eq!(dims, [720, 360]);
        assert_eq!(small.size, [192, 96]);
        assert_eq!(small.pixels[0], egui::Color32::RED);
        assert_eq!(fs::read(&large).unwrap(), before);
        assert_eq!(
            decode::decode(&path, 3072).unwrap().0.pixels[0],
            egui::Color32::BLACK
        );
        fs::write(&large, b"damaged").unwrap();
        let larger = base.join("x-large").join(&name);
        write_thumb(&larger, 512, 256, &uri, &meta, None);
        assert!(find(root, &path, &meta, 192).is_some());
        assert_eq!(fs::read(&large).unwrap(), b"damaged");
    }

    #[test]
    fn reject_invalid_metadata_size_shape_stale_and_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let path = base.join("photo.png");
        image::RgbImage::new(400, 200).save(&path).unwrap();
        let meta = path.metadata().unwrap();
        let uri = url::Url::from_file_path(&path).unwrap();
        let cached = base
            .join("thumbnails/large")
            .join(format!("{:x}.png", md5::compute(uri.as_str())));
        let miss = || assert!(find(base, &path, &meta, 192).is_none());
        for extra in [
            ("Thumb::URI", "file:///other.png"),
            ("Thumb::MTime", "0"),
            ("Thumb::Size", "1"),
            ("Thumb::Image::Height", "999"),
        ] {
            write_thumb(&cached, 256, 128, uri.as_str(), &meta, Some(extra));
            miss();
        }
        for (w, h) in [(128, 64), (200, 180), (258, 129)] {
            write_thumb(&cached, w, h, uri.as_str(), &meta, None);
            miss();
        }
        image::RgbImage::new(256, 128).save(&cached).unwrap();
        miss();
        write_thumb(&cached, 256, 128, uri.as_str(), &meta, None);
        assert!(find(base, &path, &meta, 192).is_some());
        File::open(&cached)
            .unwrap()
            .set_modified(UNIX_EPOCH)
            .unwrap();
        miss();
        fs::remove_file(&cached).unwrap();
        std::os::unix::fs::symlink(&path, &cached).unwrap();
        assert!(open_candidate(&cached, &meta).is_none());
    }

    #[test]
    fn exif_rotated_jpeg_uses_original_decoder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        image::RgbImage::new(80, 40).save(&path).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        // APP1 小端 EXIF 方向 3，宽高不变，单靠比例无法发现。
        let exif = b"\xff\xe1\x00\x22Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x03\0\0\0\0\0\0\0";
        bytes.splice(2..2, exif.iter().copied());
        fs::write(&path, bytes).unwrap();
        assert!(source_dimensions(&path).is_none());
        assert_eq!(decode::decode(&path, 192).unwrap().1, [80, 40]);
    }
}
