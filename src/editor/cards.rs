//! 工作区、查找和缺失管理共用的图片卡片及悬停预览。
use super::{
    Board,
    cache::{Cache, Picture, State},
};
use crate::project::{Group, Item};
use egui::{Align2, Color32, FontId, Rect, Ui, pos2, vec2};

pub(super) const ACCENT: Color32 = Color32::from_rgb(25, 96, 163);

pub(super) fn title(ui: &Ui, rect: Rect, text: &str, color: Color32) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(14.),
        color,
    );
}

pub(super) fn picture(
    ui: &Ui,
    b: &Board,
    cache: &mut Cache,
    file: &str,
    rect: Rect,
) -> Option<&'static str> {
    let compact = rect.width() < 80.;
    if b.missing.contains(file) {
        title(
            ui,
            rect,
            if compact { "?" } else { "Missing" },
            Color32::DARK_RED,
        );
        return Some("File missing. Refresh to check the folder.");
    }
    thumbnail(ui, &b.dir, cache, file, rect)
}

// 公共入口独立于当前标签的缺失清单。
pub(super) fn thumbnail(
    ui: &Ui,
    dir: &std::path::Path,
    cache: &mut Cache,
    file: &str,
    rect: Rect,
) -> Option<&'static str> {
    let compact = rect.width() < 80.;
    match cache.thumbnail(ui.ctx(), dir, file) {
        State::Ready(pic) => {
            let size = pic.texture.size_vec2();
            ui.painter().image(
                pic.texture.id(),
                Rect::from_center_size(rect.center(), size * (rect.size() / size).min_elem()),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            if pic.desktop {
                return Some("Using a desktop thumbnail.");
            }
        }
        State::Loading(_) => title(ui, rect, if compact { "…" } else { "Loading" }, ACCENT),
        State::Failed(reason) => {
            title(
                ui,
                rect,
                if compact { "!" } else { reason.label() },
                Color32::DARK_RED,
            );
            return Some(reason.detail());
        }
    }
    None
}

pub(super) fn file_hover(
    ui: &mut Ui,
    b: &Board,
    cache: &Cache,
    file: &str,
    detail: Option<&str>,
    hover: bool,
    extra: impl FnOnce(&mut Ui),
) {
    let pic = if hover && !b.missing.contains(file) {
        cache.hover(file)
    } else {
        None
    };
    let size = pic.map(|p| fitted_size(p, hover_size(ui)));
    let slot = hover_layout(ui, size, file, detail, extra);
    if let (Some(pic), Some(rect)) = (pic, slot) {
        hover_image(ui, pic, rect);
    }
}

pub(super) fn group_hover(
    ui: &mut Ui,
    board: &Board,
    cache: &mut Cache,
    group: &Group,
    (description, hint): (&str, &str),
    hover: bool,
    extra: impl FnOnce(&mut Ui),
) {
    let size = hover.then(|| hover_size(ui));
    if let Some(rect) = hover_layout(ui, size, description, Some(hint), extra) {
        group_cover(ui, board, cache, group, rect, true);
    }
}

fn hover_size(ui: &Ui) -> egui::Vec2 {
    (ui.ctx().input(|i| i.content_rect().size()) * 0.45).min(vec2(256., 224.))
}

fn fitted_size(pic: &Picture, bounds: egui::Vec2) -> egui::Vec2 {
    let original = vec2(pic.original[0] as f32, pic.original[1] as f32);
    original * (bounds / original).min_elem()
}

// 先为图像留位，等文件名和提示换行后再按浮窗的实际内容宽度居中。
fn hover_layout(
    ui: &mut Ui,
    size: Option<egui::Vec2>,
    label: &str,
    detail: Option<&str>,
    extra: impl FnOnce(&mut Ui),
) -> Option<Rect> {
    ui.set_max_width(ui.spacing().tooltip_width);
    let slot = size.map(|size| ui.allocate_space(size).1);
    ui.label(label);
    if let Some(detail) = detail {
        ui.small(detail);
    }
    extra(ui);
    slot.map(|rect| {
        Rect::from_center_size(pos2(ui.min_rect().center().x, rect.center().y), rect.size())
    })
}

fn hover_image(ui: &Ui, pic: &Picture, rect: Rect) {
    ui.painter().image(
        pic.texture.id(),
        rect,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
}

// 只找前三个叶节点，嵌套组不需要扫描整棵树或加载大图。
fn cover_files<'a>(items: &'a [Item], files: &mut Vec<&'a str>) {
    for item in items {
        if files.len() == 3 {
            break;
        }
        match item {
            Item::Image { file } => files.push(file),
            Item::Group(g) => cover_files(&g.children, files),
        }
    }
}

pub(super) fn group_cover(
    ui: &Ui,
    b: &Board,
    cache: &mut Cache,
    group: &Group,
    rect: Rect,
    hover: bool,
) {
    let mut files = Vec::with_capacity(3);
    cover_files(&group.children, &mut files);
    let painter = ui.painter();
    painter.rect_filled(rect, 5., Color32::from_rgb(255, 224, 147));
    let ink = Color32::from_rgb(119, 77, 12);
    let count = group.children.len().to_string();
    let x = rect.right() - 6. - 8. * count.len() as f32;
    let y = rect.top() + 10.;
    painter.rect_filled(
        Rect::from_min_size(pos2(x - 18., y - 5.), vec2(7., 4.)),
        1.,
        ink,
    );
    painter.rect_filled(
        Rect::from_min_size(pos2(x - 18., y - 3.), vec2(14., 9.)),
        1.,
        ink,
    );
    painter.text(
        pos2(rect.right() - 5., y),
        Align2::RIGHT_CENTER,
        count,
        FontId::proportional(13.),
        ink,
    );

    let mut area = rect.shrink(3.);
    area.min.y = rect.top() + 22.;
    let mid = area.center();
    for (i, file) in files.iter().enumerate() {
        let mut cell = area;
        if files.len() > 1 && i == 0 {
            cell.max.x = mid.x - 1.;
        }
        if i > 0 {
            cell.min.x = mid.x + 1.;
        }
        if files.len() == 3 && i == 1 {
            cell.max.y = mid.y - 1.;
        } else if i == 2 {
            cell.min.y = mid.y + 1.;
        }
        painter.rect_filled(cell, 2., Color32::from_gray(250));
        if hover && !b.missing.contains(*file) {
            if let Some(pic) = cache.hover(file) {
                let size = fitted_size(pic, cell.size());
                hover_image(ui, pic, Rect::from_center_size(cell.center(), size));
            }
        } else {
            picture(ui, b, cache, file, cell);
        }
    }
}

// 按真实绘制宽度截断，保留字素边界和文件后缀。
pub(super) fn shorten(text: &str, fits: impl Fn(&str) -> bool) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    if fits(text) {
        return text.into();
    }
    let parts: Vec<_> = text.graphemes(true).collect();
    let mut best = "…".to_string();
    for n in 1..parts.len() {
        let left = (n * 2 / 5).max(1);
        let candidate = format!(
            "{}…{}",
            parts[..left].concat(),
            parts[parts.len() - (n - left)..].concat()
        );
        if !fits(&candidate) {
            break;
        }
        best = candidate;
    }
    best
}

pub(super) fn short_name(ui: &Ui, text: &str, width: f32) -> String {
    shorten(text, |s| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), FontId::proportional(14.), ACCENT)
            .size()
            .x
            <= width
    })
}

pub(super) fn caption_text(ui: &Ui, rect: Rect, text: &str) {
    let label = short_name(ui, text, rect.width() - 4.);
    title(ui, rect, &label, ACCENT);
}

pub(super) fn badge(ui: &Ui, image: Rect, text: &str, color: Color32) {
    let size = vec2(12. + 8. * text.len() as f32, 20.);
    let rect = Rect::from_min_size(image.min, size);
    ui.painter().rect_filled(rect, 4., color);
    title(ui, rect, text, Color32::WHITE);
}

#[test]
fn middle_ellipsis_preserves_graphemes() {
    use unicode_segmentation::UnicodeSegmentation;
    let fits = |s: &str| s.graphemes(true).count() <= 12;
    let name = shorten("👩‍🎨旅行照片非常非常长的名字012.png", fits);
    assert!(fits(&name));
    assert!(name.starts_with("👩‍🎨旅") && name.contains('…') && name.ends_with("12.png"));
    assert_eq!(shorten("短.png", fits), "短.png");
}

#[test]
fn group_cover_uses_first_three_images_in_nested_order() {
    let image = |name: &str| Item::Image { file: name.into() };
    let folder = |children| {
        Item::Group(Group {
            name: "same".into(),
            children,
        })
    };
    let items = [
        folder(vec![image("a"), folder(vec![image("b")])]),
        image("c"),
        image("d"),
    ];
    let mut files = vec![];
    cover_files(&items, &mut files);
    assert_eq!(files, ["a", "b", "c"]);
}
