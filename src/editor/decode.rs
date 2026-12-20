//! 解码只在工作线程运行。扫描按扩展名选取路径，实际读取按文件头选择解码器。
use egui::ColorImage;
use image::{DynamicImage, ImageError, ImageFormat, ImageReader};
use std::fs::File;
use std::io::{self, BufReader, Seek};
use std::path::Path;

pub(super) type Pixels = (ColorImage, [u32; 2]);
const LIMIT: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Missing,
    Read,
    Format,
    Invalid,
    Limit,
    Decoder,
}

impl Failure {
    pub fn label(self) -> &'static str {
        match self {
            Self::Missing => "Missing",
            Self::Read => "Read error",
            Self::Format => "Unsupported",
            Self::Invalid => "Invalid",
            Self::Limit => "Too large",
            Self::Decoder => "Unreadable",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Missing => "File missing. Refresh to check the folder.",
            Self::Read => "Cannot read this file. Check access and refresh.",
            Self::Format => "Unsupported image format or encoding.",
            Self::Invalid => "Invalid or incomplete image data.",
            Self::Limit => "Image exceeds the decoder's size or memory limit.",
            Self::Decoder => "The image decoder stopped unexpectedly.",
        }
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::Missing,
            io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData => Self::Invalid,
            _ => Self::Read,
        }
    }
}

impl From<ImageError> for Failure {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::Limits(_) => Self::Limit,
            ImageError::Unsupported(_) => Self::Format,
            ImageError::IoError(e) => e.into(),
            _ => Self::Invalid,
        }
    }
}

// 仅在顺序 JPEG 可以直接缩小至少一半时使用 IDCT 缩放。
// 其他编码或快速路径失败时仍交给原解码器，保留原图尺寸和内存限制。
fn scaled_jpeg(file: &mut BufReader<File>, side: u32) -> Option<(DynamicImage, [u32; 2])> {
    use jpeg_decoder::{CodingProcess, Decoder, PixelFormat};
    let mut decoder = Decoder::new(file);
    decoder.set_max_decoding_buffer_size(LIMIT as usize);
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    let original = [u32::from(info.width), u32::from(info.height)];
    if info.coding_process != CodingProcess::DctSequential
        || info.pixel_format != PixelFormat::RGB24
        || u64::from(info.width) * u64::from(info.height) * 3 > LIMIT
        || original[0].max(original[1]) < 2 * side
    {
        return None;
    }
    let side = u16::try_from(side).ok()?;
    let (w, h) = decoder.scale(side, side).ok()?;
    let data = decoder.decode().ok()?;
    let img = image::RgbImage::from_raw(w.into(), h.into(), data)?;
    Some((img.into(), original))
}

pub(super) fn format(file: &mut BufReader<File>) -> Result<ImageFormat, Failure> {
    let format = ImageReader::new(file)
        .with_guessed_format()?
        .format()
        .ok_or(Failure::Invalid)?;
    if !matches!(
        format,
        ImageFormat::Jpeg
            | ImageFormat::Png
            | ImageFormat::WebP
            | ImageFormat::Bmp
            | ImageFormat::Gif
            | ImageFormat::Tiff
    ) {
        return Err(Failure::Format);
    }
    Ok(format)
}

pub(super) fn decode(path: &Path, side: u32) -> Result<Pixels, Failure> {
    let mut file = BufReader::new(File::open(path)?);
    let format = format(&mut file)?;
    let (img, original) = if format == ImageFormat::Jpeg
        && let Some(scaled) = scaled_jpeg(&mut file, side)
    {
        scaled
    } else {
        file.rewind()?;
        let mut reader = ImageReader::with_format(file, format);
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(LIMIT);
        reader.limits(limits);
        let img = reader.decode()?;
        let original = [img.width(), img.height()];
        (img, original)
    };
    Ok(pixels(img, original, side))
}

pub(super) fn pixels(img: DynamicImage, original: [u32; 2], side: u32) -> Pixels {
    let img = if img.width().max(img.height()) > side {
        img.thumbnail(side, side)
    } else {
        img
    };
    let size = [img.width() as usize, img.height() as usize];
    let pixels = match img {
        DynamicImage::ImageRgb8(rgb) => ColorImage::from_rgb(size, &rgb),
        other => ColorImage::from_rgba_unmultiplied(size, &other.into_rgba8()),
    };
    (pixels, original)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Instant};

    #[test]
    fn supported_formats_and_misnamed_files_use_their_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        let img = DynamicImage::new_rgb8(48, 24);
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::WebP,
            ImageFormat::Gif,
            ImageFormat::Tiff,
            ImageFormat::Bmp,
        ] {
            img.save_with_format(&path, format).unwrap();
            let (thumb, original) = decode(&path, 12).unwrap();
            assert_eq!(original, [48, 24]);
            assert_eq!(thumb.size, [12, 6]);
            assert_eq!(decode(&path, 3072).unwrap().0.size, [48, 24]);
        }
        fs::write(&path, b"").unwrap();
        assert_eq!(decode(&path, 192).unwrap_err(), Failure::Invalid);
        fs::write(&path, b"\x00\x00\x01\x00").unwrap();
        assert_eq!(decode(&path, 192).unwrap_err(), Failure::Format);
        assert_eq!(
            decode(&dir.path().join("missing.png"), 192).unwrap_err(),
            Failure::Missing
        );
    }

    #[test]
    fn gif_shows_first_frame_and_rejects_an_oversized_canvas() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("anim.gif");
        let mut bytes = Vec::new();
        {
            let mut gif = image::codecs::gif::GifEncoder::new(&mut bytes);
            for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
                gif.encode_frame(image::Frame::new(image::RgbaImage::from_pixel(
                    8,
                    8,
                    image::Rgba(color),
                )))
                .unwrap();
            }
        }
        fs::write(&path, &bytes).unwrap();
        assert_eq!(decode(&path, 192).unwrap().0.pixels[0], egui::Color32::RED);
        bytes[6..10].fill(255);
        fs::write(&path, &bytes).unwrap();
        assert_eq!(decode(&path, 192).unwrap_err(), Failure::Limit);
    }

    #[test]
    fn jpeg_downscale_preserves_original_dimensions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wide.jpg");
        image::RgbImage::new(2048, 1024).save(&path).unwrap();
        let (small, original) =
            scaled_jpeg(&mut BufReader::new(File::open(&path).unwrap()), 192).unwrap();
        assert_eq!(original, [2048, 1024]);
        assert_eq!(small.width(), 256);
        assert_eq!(decode(&path, 192).unwrap().0.size, [192, 96]);
        assert_eq!(decode(&path, 3072).unwrap().0.size, [2048, 1024]);
    }

    #[test]
    #[ignore = "release-mode decode timing, no texture upload"]
    fn measure_image_loading() {
        let dir = tempfile::tempdir().unwrap();
        let img = image::RgbImage::from_fn(4096, 2730, |x, y| {
            image::Rgb([((x + y) / 5) as u8, (x / 10) as u8, ((x * y) >> 12) as u8])
        });
        for name in ["sample.jpg", "sample.png"] {
            let path = dir.path().join(name);
            img.save(&path).unwrap();
            for side in [192, 3072] {
                let mut times = [Vec::new(), Vec::new()];
                for _ in 0..5 {
                    let start = Instant::now();
                    let rgba = ImageReader::open(&path)
                        .unwrap()
                        .decode()
                        .unwrap()
                        .thumbnail(side, side)
                        .into_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let baseline = ColorImage::from_rgba_unmultiplied(size, &rgba);
                    times[0].push(start.elapsed());
                    drop((rgba, baseline));
                    let start = Instant::now();
                    let (pixels, original) = decode(&path, side).unwrap();
                    times[1].push(start.elapsed());
                    assert_eq!(original, [4096, 2730]);
                    assert_eq!(pixels.size, size);
                }
                for t in &mut times {
                    t.sort();
                }
                eprintln!(
                    "{name} side {side} median of 5: before {:?}, after {:?}",
                    times[0][2], times[1][2]
                );
            }
        }
    }
}
