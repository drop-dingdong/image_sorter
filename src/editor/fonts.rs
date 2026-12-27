use egui::{Context, FontData, FontDefinitions};
use skrifa::{FontRef, MetadataProvider, raw::FileRef, string::StringId};
use std::path::Path;

fn covers_chinese(face: &FontRef<'_>) -> bool {
    let map = face.charmap();
    "中文图片组"
        .chars()
        .all(|c| map.map(c).is_some_and(|id| id.to_u32() != 0))
}

fn chinese_face(path: &Path, preferred: Option<u32>) -> Option<FontData> {
    let bytes = std::fs::read(path).ok()?;
    // 字体集合中第一个字面可能不支持中文。优先使用系统指定的索引，其次找简中常规字面。
    let index = preferred
        .filter(|&i| FontRef::from_index(&bytes, i).is_ok_and(|face| covers_chinese(&face)))
        .or_else(|| {
            let mut first = None;
            for (i, face) in FileRef::new(&bytes).ok()?.fonts().enumerate() {
                let Ok(face) = face else { continue };
                if !covers_chinese(&face) {
                    continue;
                }
                first.get_or_insert(i as u32);
                if face
                    .localized_strings(StringId::POSTSCRIPT_NAME)
                    .any(|s| s.to_string().ends_with("SC-Regular"))
                {
                    return Some(i as u32);
                }
            }
            first
        })?;
    let mut font = FontData::from_owned(bytes);
    font.index = index;
    Some(font)
}

fn discover() -> Option<FontData> {
    std::env::var_os("IMAGE_SORTER_FONT")
        .and_then(|path| chinese_face(Path::new(&path), None))
        .or_else(system_font)
}

#[cfg(windows)]
fn system_font() -> Option<FontData> {
    let system = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("Fonts"));
    let user = dirs::data_local_dir().map(|dir| dir.join("Microsoft/Windows/Fonts"));
    for dir in [user, system].into_iter().flatten() {
        for name in [
            "msyh.ttc",
            "msyh.ttf",
            "simsun.ttc",
            "simhei.ttf",
            "mingliu.ttc",
        ] {
            if let Some(face) = chinese_face(&dir.join(name), Some(0)) {
                return Some(face);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn system_font() -> Option<FontData> {
    [
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/Supplemental/Songti.ttc",
        "/Library/Fonts/Arial Unicode.ttf",
    ]
    .iter()
    .find_map(|path| chinese_face(Path::new(path), None))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_font() -> Option<FontData> {
    // 由 Fontconfig 给出实际字体文件与字体集合中的字面索引。
    if let Ok(output) = std::process::Command::new("fc-match")
        .args([
            "-s",
            "-f",
            "%{file}\t%{index}\\n",
            ":lang=zh-cn:charset=4e2d",
        ])
        .output()
    {
        for line in String::from_utf8_lossy(&output.stdout).lines().take(32) {
            if let Some((path, index)) = line.rsplit_once('\t')
                && let Ok(index) = index.parse::<u32>()
                && let Some(face) = chinese_face(Path::new(path), Some(index & 0xffff))
            {
                return Some(face);
            }
        }
    }
    let candidates = [
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
    ];
    candidates
        .iter()
        .find_map(|&(path, index)| chinese_face(Path::new(path), Some(index)))
}

pub(super) fn install(ctx: &Context) -> bool {
    let Some(face) = discover() else {
        return false;
    };
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("CJK".into(), face.into());
    for list in fonts.families.values_mut() {
        list.push("CJK".into());
    }
    ctx.set_fonts(fonts);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovered_font_supplies_glyphs_for_labels_and_the_address_bar() {
        let ctx = Context::default();
        if !install(&ctx) {
            // 无中文字体的机器仍支持运行。Linux CI 会安装 Noto CJK。
            #[cfg(target_os = "linux")]
            assert!(!Path::new("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc").is_file());
            return;
        }
        let _ = ctx.run_ui(Default::default(), |ui| {
            ui.fonts_mut(|fonts| {
                for font in [
                    egui::FontId::proportional(14.),
                    egui::FontId::monospace(14.),
                ] {
                    assert!(fonts.has_glyphs(&font, "中文图片组"));
                }
            });
        });
    }

    #[test]
    fn rejects_invalid_and_latin_only_fonts() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("字体.ttc");
        std::fs::write(&path, b"not a font").unwrap();
        assert!(chinese_face(&path, None).is_none());
        let fonts = FontDefinitions::default();
        for font in fonts.font_data.values() {
            std::fs::write(&path, &font.font).unwrap();
            assert!(chinese_face(&path, Some(0)).is_none());
        }
    }
}
