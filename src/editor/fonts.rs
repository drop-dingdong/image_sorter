use egui::{Context, FontData, FontDefinitions};
use skrifa::{FontRef, MetadataProvider};
use std::{path::Path, process::Command};

fn chinese_face(path: &Path, index: u32) -> Option<FontData> {
    let bytes = std::fs::read(path).ok()?;
    let face = FontRef::from_index(&bytes, index).ok()?;
    let map = face.charmap();
    if !"中文图片"
        .chars()
        .all(|c| map.map(c).is_some_and(|id| id.to_u32() != 0))
    {
        return None;
    }
    let mut font = FontData::from_owned(bytes);
    font.index = index;
    Some(font)
}

fn discover() -> Option<FontData> {
    if let Some(path) = std::env::var_os("IMAGE_SORTER_FONT")
        && let Some(face) = chinese_face(Path::new(&path), 0)
    {
        return Some(face);
    }
    // 由 Fontconfig 给出实际字体文件与字体集合中的字面索引。
    if let Ok(output) = Command::new("fc-match")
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
                && let Some(face) = chinese_face(Path::new(path), index & 0xffff)
            {
                return Some(face);
            }
        }
    }
    let candidates = [
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
        ("/System/Library/Fonts/PingFang.ttc", 0),
        ("C:/Windows/Fonts/msyh.ttc", 0),
    ];
    candidates
        .iter()
        .find_map(|&(path, index)| chinese_face(Path::new(path), index))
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
