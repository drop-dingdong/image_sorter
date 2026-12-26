use super::{
    Board, Lane, Source, Target, Tile,
    cache::{Cache, Picture, State},
    groups::{Command, GroupTarget},
    preferences::{self, Preferences},
    scroll::{self, CARD_HEIGHT},
};
use crate::project::{Group, Item};
use egui::{Align2, Color32, FontId, Rect, Sense, Ui, UiBuilder, pos2, vec2};

#[derive(Clone, Copy)]
pub(super) struct Drag {
    pub source: Source,
    count: usize,
    has_group: bool,
}

impl Drag {
    fn new(board: &Board, source: Source) -> Self {
        let selected = board.selection.contains(source);
        let count = if selected { board.selection.len() } else { 1 };
        let has_group = source.0 != Lane::Excluded && {
            let items = if source.0 == Lane::Ordered {
                board.current()
            } else {
                board.project.pending()
            };
            let is_group = |i: usize| matches!(items[i], Item::Group(_));
            if selected {
                board.selection.indices().any(is_group)
            } else {
                is_group(source.1)
            }
        };
        Self {
            source,
            count,
            has_group,
        }
    }

    fn accepts(self, lane: Lane) -> bool {
        lane != Lane::Excluded || !self.has_group
    }
}

#[derive(Default)]
pub(super) struct Actions {
    pub started: Option<Drag>,
    pub blocked: bool,
    gather: bool,
    pub target: Option<Target>,
    pub clicked: Option<Source>,
    pub preview_selection: bool,
    pub group_at: Option<usize>,
    pub split_pending: Option<usize>,
    pub group: Option<Command>,
    pub sort: Option<crate::project::ImportSettings>,
    rename_key: Option<GroupTarget>,
}

const ACCENT: Color32 = Color32::from_rgb(25, 96, 163);

fn title(ui: &Ui, rect: Rect, text: &str, color: Color32) {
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
    match cache.thumbnail(ui.ctx(), &b.dir, file) {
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
) {
    let pic = if hover && !b.missing.contains(file) {
        cache.hover(file)
    } else {
        None
    };
    let size = pic.map(|p| fitted_size(p, hover_size(ui)));
    let slot = hover_layout(ui, size, file, detail);
    if let (Some(pic), Some(rect)) = (pic, slot) {
        hover_image(ui, pic, rect);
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
) -> Option<Rect> {
    ui.set_max_width(ui.spacing().tooltip_width);
    let slot = size.map(|size| ui.allocate_space(size).1);
    ui.label(label);
    if let Some(detail) = detail {
        ui.small(detail);
    }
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

fn group_cover(ui: &Ui, b: &Board, cache: &mut Cache, group: &Group, rect: Rect, hover: bool) {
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
fn shorten(text: &str, fits: impl Fn(&str) -> bool) -> String {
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

fn caption_text(ui: &Ui, rect: Rect, text: &str) {
    let label = short_name(ui, text, rect.width() - 4.);
    title(ui, rect, &label, ACCENT);
}

fn badge(ui: &Ui, image: Rect, text: &str, color: Color32) {
    let size = vec2(12. + 8. * text.len() as f32, 20.);
    let rect = Rect::from_min_size(image.min, size);
    ui.painter().rect_filled(rect, 4., color);
    title(ui, rect, text, Color32::WHITE);
}

const CARD_WIDTH: f32 = 96.;

fn grid(width: f32, count: usize) -> (usize, f32) {
    let min_gap = 8.;
    let cols = (((width + min_gap) / (CARD_WIDTH + min_gap)).floor() as usize).max(1);
    let gap = if cols > 1 && count > cols {
        ((width - cols as f32 * CARD_WIDTH) / (cols - 1) as f32).clamp(min_gap, 32.)
    } else {
        min_gap
    };
    (cols, gap)
}

// 以内容区为坐标系，框选跨过滚动区域后仍包含已滚出视口的卡片。
fn enclosed_cards(
    rect: Rect,
    pitch: egui::Vec2,
    cols: usize,
    count: usize,
) -> impl Iterator<Item = usize> {
    let first = (rect.top() / pitch.y).floor() as usize;
    let last = (rect.bottom() / pitch.y).floor() as usize;
    let start = (rect.left() / pitch.x).floor() as usize;
    let end = (rect.right() / pitch.x).floor() as usize;
    (first..(last + 1).min(count.div_ceil(cols))).flat_map(move |row| {
        (start..=end.min(cols - 1)).filter_map(move |col| {
            let index = row * cols + col;
            let cell = Rect::from_min_size(
                pos2(col as f32 * pitch.x, row as f32 * pitch.y),
                vec2(CARD_WIDTH, CARD_HEIGHT),
            );
            (index < count && rect.intersects(cell)).then_some(index)
        })
    })
}

// 同一帧内还可能收到移动指针或松开 Ctrl 的事件，按鼠标释放时的状态判定。
fn primary_release(ui: &Ui) -> Option<(egui::Pos2, egui::Modifiers)> {
    ui.input(|input| {
        input.events.iter().rev().find_map(|event| match event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers,
            } => Some((*pos, *modifiers)),
            _ => None,
        })
    })
}

fn marquee(ui: &Ui, background: &egui::Response, origin: egui::Pos2) -> Option<Rect> {
    use egui::PointerButton::Primary;
    let id = background.id.with("start");
    let ctx = &background.ctx;
    if background.drag_started_by(Primary) {
        let start = ctx.input(|i| i.pointer.press_origin())? - origin.to_vec2();
        ctx.data_mut(|d| d.insert_temp(id, start));
    }
    if !background.dragged_by(Primary) && !background.drag_stopped_by(Primary) {
        return None;
    }
    let start = ctx.data_mut(|d| d.get_temp::<egui::Pos2>(id))?;
    let pointer = primary_release(ui)
        .map(|p| p.0)
        .or_else(|| background.interact_pointer_pos())?;
    let end = background.rect.clamp(pointer);
    Some(Rect::from_two_pos(start, end - origin.to_vec2()))
}

// 即使点在 Split 按钮上，Ctrl / Shift 也只修改选择，不解组。
fn card_click(ui: &Ui, b: &mut Board, source: Source, actions: &mut Actions, split: bool) {
    let modifiers = primary_release(ui).map_or_else(|| ui.input(|i| i.modifiers), |p| p.1);
    let additive = modifiers.command || modifiers.ctrl;
    if modifiers.shift || additive {
        b.selection.click(source, modifiers.shift, additive);
        ui.ctx().request_repaint();
    } else if split {
        actions.split_pending = Some(source.1);
    } else {
        actions.clicked = Some(source);
    }
}

fn checkmark(ui: &Ui, image: Rect) {
    let center = image.right_bottom() - vec2(8., 8.);
    let painter = ui.painter();
    painter.circle_filled(center, 9., ACCENT);
    painter.circle_stroke(center, 9., (1., Color32::WHITE));
    let joint = center + vec2(-1., 3.);
    painter.line_segment([center - vec2(5., 1.), joint], (2., Color32::WHITE));
    painter.line_segment([joint, center + vec2(5., -4.)], (2., Color32::WHITE));
}

fn panel(
    ui: &mut Ui,
    b: &mut Board,
    lane: Lane,
    area: Rect,
    actions: &mut Actions,
    drag: Option<Drag>,
    prefs: &mut Preferences,
    cache: &mut Cache,
) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(lane).max_rect(area.shrink(10.)));
    let n = b.len(lane);
    let pointer = primary_release(ui)
        .map(|p| p.0)
        .or_else(|| ui.input(|i| i.pointer.interact_pos()));
    // 标题中的 Up 有自己的投放语义。其余标题控件都不能触发末尾追加。
    let over = drag.is_some()
        && pointer.is_some_and(|p| area.contains(p) && p.y >= area.top() + 10. + HEADER_HEIGHT);
    let blocked = over && drag.is_some_and(|d| !d.accepts(lane));
    let active = over && !blocked;
    actions.blocked |= blocked;
    ui.painter().rect_filled(
        area,
        8.,
        if blocked {
            Color32::from_rgb(250, 222, 222)
        } else if active {
            Color32::from_rgb(214, 232, 250)
        } else {
            Color32::from_gray(232)
        },
    );
    panel_header(&mut child, b, lane, actions, drag, prefs);
    if lane == Lane::Excluded && prefs.collapsed {
        return;
    }
    if active {
        actions.target = Some(Target::Gap(lane, n));
    }
    // 背景先注册，卡片及滚动条优先响应操作。
    let bar = child.spacing().scroll;
    let gutter = (bar.bar_width + 2.).max(bar.allocated_width());
    // 分组路径只影响 Ordered 的滚动位置。框选区域始终属于同一个面板。
    let path = if lane == Lane::Ordered {
        b.path.as_slice()
    } else {
        &[]
    };
    let id = child.make_persistent_id((&b.dir, path));
    let viewport = child.available_rect_before_wrap();
    let background = child.interact(
        viewport
            .with_min_x(area.left())
            .with_max_x(viewport.right() - gutter),
        child.make_persistent_id("marquee"),
        Sense::click_and_drag(),
    );
    if background.clicked() || (n == 0 && background.drag_started()) {
        b.selection.replace(lane, []);
        ui.ctx().request_repaint();
    }
    if n == 0 {
        child.label("Drop images here");
        return;
    }
    let (cols, gap) = grid(child.available_width() - gutter, n);
    let reveal = match (lane, actions.rename_key, b.focus) {
        (Lane::Ordered, Some(GroupTarget::Card(i)), _) => Some(i),
        (_, _, Some(Source(l, i))) if b.reveal && l == lane => Some(i),
        _ => None,
    };
    let inserted = if lane == Lane::Pending {
        b.pending_insertions.take()
    } else {
        None
    };
    scroll::show_rows(&mut child, id, n, cols, reveal, inserted, |ui, rows| {
        let pitch = vec2(CARD_WIDTH + gap, CARD_HEIGHT + ui.spacing().item_spacing.y);
        let origin = ui.max_rect().min - vec2(0., rows.start as f32 * pitch.y);
        let band = marquee(ui, &background, origin);
        if let Some(rect) = band {
            b.selection
                .replace(lane, enclosed_cards(rect, pitch, cols, n));
            ui.ctx().request_repaint();
        }
        if (active || background.dragged_by(egui::PointerButton::Primary))
            && let Some(p) = pointer
        {
            let delta = if p.y < viewport.top() + 24. {
                8.
            } else if p.y > viewport.bottom() - 24. {
                -8.
            } else {
                0.
            };
            if delta != 0. {
                ui.scroll_with_delta_animation(
                    vec2(0., delta),
                    egui::style::ScrollAnimation::none(),
                );
                ui.ctx().request_repaint();
            }
        }
        for row in rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for i in row * cols..((row + 1) * cols).min(n) {
                    let source = Source(lane, i);
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(CARD_WIDTH, CARD_HEIGHT),
                        Sense::click_and_drag(),
                    );
                    if response.drag_started_by(egui::PointerButton::Primary) {
                        actions.started = Some(Drag::new(b, source));
                    }
                    if response.clicked() {
                        card_click(ui, b, source, actions, false);
                    }
                    let selected = b.selection.contains(source);
                    let mut image = rect.shrink(5.);
                    image.max.y -= 22.;
                    let caption = Rect::from_min_max(
                        pos2(rect.left() + 3., image.bottom()),
                        rect.right_bottom(),
                    );
                    let fill = if selected {
                        Color32::from_rgb(206, 230, 255)
                    } else {
                        Color32::WHITE
                    };
                    ui.painter().rect_filled(rect, 6., fill);
                    if b.focus == Some(source) {
                        ui.painter().rect_stroke(
                            rect,
                            6.,
                            (2., Color32::from_rgb(182, 91, 8)),
                            egui::StrokeKind::Inside,
                        );
                    } else if selected {
                        ui.painter()
                            .rect_stroke(rect, 6., (2., ACCENT), egui::StrokeKind::Inside);
                    }
                    let folder = matches!(b.tile(source), Tile::Folder(_));
                    let staged = lane == Lane::Pending && folder;
                    if lane == Lane::Ordered && folder && actions.rename_key == Some(GroupTarget::Card(i)) {
                        actions.group = Some(Command::Rename(GroupTarget::Card(i), caption.left_top()));
                    }
                    if (lane == Lane::Ordered || selected || staged) && drag.is_none() {
                        response.context_menu(|ui| {
                            let count = if selected { b.selection.len() } else { 1 };
                            if lane == Lane::Ordered && folder && count == 1 {
                                if ui.button("Enter group").clicked() {
                                    actions.group = Some(Command::Enter(i));
                                    ui.close();
                                }
                                group_menu(ui, GroupTarget::Card(i), caption.left_top(), actions);
                                ui.separator();
                            }
                            if lane == Lane::Ordered
                                && ui.button(format!("Create group ({count})")).clicked()
                            {
                                actions.group_at = Some(i);
                                ui.close();
                            }
                            if staged && ui.button("Split this group here").clicked() {
                                actions.split_pending = Some(i);
                                ui.close();
                            }
                            if selected
                                && b.can_preview_selection()
                                && ui.button("Preview selection    Space").clicked()
                            {
                                actions.preview_selection = true;
                                ui.close();
                            }
                        });
                    }
                    let can_hover = drag.is_none()
                        && response.hovered()
                        && ui.is_enabled()
                        && !ui.input(|i| i.pointer.any_down());
                    match b.tile(source) {
                        Tile::File(file) => {
                            if !prefs.names {
                                image.max.y += 22.;
                            }
                            let detail = picture(ui, b, cache, file, image);
                            if prefs.names {
                                let file = file.rsplit('/').next().unwrap();
                                let text = if prefs.extensions {
                                    file
                                } else {
                                    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
                                };
                                caption_text(ui, caption, text);
                            }
                            if lane == Lane::Pending && b.new_files.contains(file) {
                                badge(ui, image, "NEW", Color32::from_rgb(0, 115, 91));
                            }
                            if can_hover {
                                response.on_hover_ui(|ui| {
                                    file_hover(ui, b, cache, file, detail, prefs.hover_preview);
                                });
                            }
                        }
                        Tile::Folder(g) => {
                            group_cover(ui, b, cache, g, image, false);
                            caption_text(ui, caption, &g.name);
                            if staged && b.statistics().new_cards.binary_search(&i).is_ok()
                            {
                                let area = image.translate(vec2(0., image.height() - 20.));
                                badge(ui, area, "NEW", Color32::from_rgb(0, 115, 91));
                            }
                            let mut split = false;
                            let hint = if staged {
                                let button =
                                    Rect::from_min_size(image.min + vec2(2., 1.), vec2(39., 19.));
                                if ui
                                    .place(button, egui::Button::new("Split").small())
                                    .on_hover_text("Ungroup here. Nested groups stay intact.")
                                    .clicked()
                                {
                                    split = true;
                                }
                                "Use Find images to preview. Drag to Ordered to edit or Split to ungroup here."
                            } else {
                                "Click to open the group."
                            };
                            if can_hover {
                                response.on_hover_ui(|ui| {
                                    let parent = if staged { &[][..] } else { b.path.as_slice() };
                                    let place = super::board::position(parent.iter().copied().chain([i]));
                                    let description = format!("{place}  ·  {}\nItems at this level · {}", g.name, g.children.len());
                                    let size = prefs.hover_preview.then(|| hover_size(ui));
                                    if let Some(rect) =
                                        hover_layout(ui, size, &description, Some(hint))
                                    {
                                        group_cover(ui, b, cache, g, rect, true);
                                    }
                                });
                            }
                            if split {
                                card_click(ui, b, source, actions, true);
                            }
                        }
                    }
                    // Split 的 ui.place 消耗一个自动 ID。给普通卡片也保留该位置，
                    // 避免拆组或移动暂存组时，同一行后续卡片的交互 ID 整体移动。
                    if lane == Lane::Pending && !staged {
                        ui.skip_ahead_auto_ids(1);
                    }
                    if lane == Lane::Ordered && prefs.numbers {
                        badge(
                            ui,
                            image,
                            &format!("{:02}", i + 1),
                            Color32::from_black_alpha(185),
                        );
                    }
                    if selected {
                        checkmark(ui, image);
                    }
                    let placeholder = selected && drag.is_some_and(|d| d.count > 1);
                    if placeholder {
                        ui.painter()
                            .rect_filled(rect, 6., Color32::from_white_alpha(175));
                        ui.painter()
                            .rect_stroke(rect, 6., (1., ACCENT), egui::StrokeKind::Inside);
                    }
                    if active
                        && let Some(p) = pointer
                        && rect.expand2(ui.spacing().item_spacing * 0.5).contains(p)
                        && ui.clip_rect().contains(p)
                    {
                        if placeholder {
                            actions.target = Some(Target::Gap(lane, i));
                            actions.gather = true;
                            ui.painter().rect_stroke(
                                rect,
                                6.,
                                (3., ACCENT),
                                egui::StrokeKind::Inside,
                            );
                            continue;
                        }
                        if drag.is_some_and(|d| d.source == source) {
                            actions.target = None;
                            continue;
                        }
                        let x = (p.x - rect.left()) / rect.width();
                        if lane == Lane::Ordered && (0.25..0.75).contains(&x) {
                            actions.target = Some(Target::Center(i));
                            ui.painter().rect_filled(image, 5., ACCENT);
                            let label = match b.tile(source) {
                                Tile::Folder(_) => "Append",
                                Tile::File(_) => "Group",
                            };
                            title(ui, image, label, Color32::WHITE);
                        } else {
                            let right = x >= 0.5;
                            let line = if right { rect.right() } else { rect.left() };
                            ui.painter().vline(line, rect.y_range(), (4., ACCENT));
                            actions.target = Some(Target::Gap(lane, i + usize::from(right)));
                        }
                    }
                }
            });
        }
        if let Some(rect) = band {
            let painter = ui
                .painter()
                .with_clip_rect(viewport.intersect(ui.clip_rect()));
            let rect = rect.translate(origin.to_vec2());
            painter.rect_filled(rect, 1., ACCENT.gamma_multiply(0.13));
            painter.rect_stroke(rect, 1., (1., ACCENT), egui::StrokeKind::Inside);
        }
    });
}

// 保留能放下的最长路径后缀，当前组始终可见，过长时由 shorten 缩略。
fn hidden_ancestors(widths: &[f32], available: f32) -> usize {
    let mut remaining = available;
    for (i, width) in widths.iter().enumerate().rev() {
        remaining -= width;
        if remaining < 0. {
            return (i + 1).min(widths.len() - 1);
        }
    }
    0
}

fn group_menu(ui: &mut Ui, target: GroupTarget, anchor: egui::Pos2, actions: &mut Actions) {
    if ui.button("Rename").clicked() {
        actions.group = Some(Command::Rename(target, anchor));
        ui.close();
    }
    if ui.button("Ungroup").clicked() {
        actions.group = Some(Command::Ungroup(target));
        ui.close();
    }
}

fn breadcrumbs(ui: &mut Ui, board: &Board, actions: &mut Actions) -> egui::Pos2 {
    if board.path.is_empty() {
        return ui
            .label("./")
            .on_hover_text("Top level of Ordered")
            .rect
            .left_top();
    }
    let names: Vec<_> = board.group_names().collect();
    let full = format!(
        "{}  ·  ./{}/",
        super::board::position(board.path.iter().copied()),
        names.join("/")
    );
    ui.spacing_mut().item_spacing.x = 2.;
    if ui.link("./").on_hover_text(&full).clicked() {
        actions.group = Some(Command::Jump(0));
    }
    let font = egui::TextStyle::Body.resolve(ui.style());
    let painter = ui.painter().clone();
    let measure = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), ACCENT)
            .size()
            .x
    };
    let widths: Vec<_> = names
        .iter()
        .map(|n| measure(n) + measure("/") + 2.)
        .collect();
    let available = ui.available_width();
    let skip = if widths.iter().sum::<f32>() > available && names.len() > 1 {
        hidden_ancestors(&widths, available - measure("…/") - 18.)
    } else {
        0
    };
    if skip > 0 {
        ui.menu_button("…/", |ui| {
            egui::ScrollArea::vertical()
                .max_height(280.)
                .show(ui, |ui| {
                    for (i, name) in names[..skip].iter().enumerate() {
                        let short = shorten(name, |s| s.chars().count() <= 28);
                        if ui
                            .button(format!("{}  {short}", i + 1))
                            .on_hover_text(*name)
                            .clicked()
                        {
                            actions.group = Some(Command::Jump(i + 1));
                            ui.close();
                        }
                    }
                });
        });
    }
    for (i, name) in names[..names.len() - 1].iter().enumerate().skip(skip) {
        if ui.link(format!("{name}/")).on_hover_text(&full).clicked() {
            actions.group = Some(Command::Jump(i + 1));
        }
    }
    let text = shorten(names.last().unwrap(), |s| {
        measure(s) + measure("/") + 2. <= ui.available_width()
    });
    let current = ui
        .add(
            egui::Label::new(format!("{text}/"))
                .sense(Sense::click())
                .truncate(),
        )
        .on_hover_text(format!(
            "{full}\nDouble-click to rename or right-click for group actions."
        ));
    let anchor = current.rect.left_top();
    // egui 可能把刚进入组后的两次点击算作三击。只接受发生在同一路径末段的连续点击。
    let rename = current.clicked() && {
        let id = current.id.with(("last-click", &board.dir, &board.path));
        let now = ui.input(|i| i.time);
        let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
        let previous = ui.data_mut(|d| {
            let time = d.get_temp::<f64>(id);
            d.insert_temp(id, now);
            time
        });
        (current.double_clicked() || current.triple_clicked())
            && previous.is_some_and(|t| now - t < delay)
    };
    if rename || actions.rename_key == Some(GroupTarget::Current) {
        actions.group = Some(Command::Rename(GroupTarget::Current, anchor));
    }
    current.context_menu(|ui| group_menu(ui, GroupTarget::Current, anchor, actions));
    anchor
}

const HEADER_HEIGHT: f32 = 26.;

// 浅色主题的默认按钮与面板底色几乎相同。只调整标题行，保留禁用时的透明度。
fn header_button_colors(ui: &mut Ui) {
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.weak_bg_fill = Color32::from_rgb(245, 249, 253);
    widgets.inactive.bg_stroke = egui::Stroke::new(1., Color32::from_rgb(103, 124, 144));
    widgets.hovered.weak_bg_fill = Color32::from_rgb(218, 236, 255);
    widgets.hovered.bg_stroke = egui::Stroke::new(1., ACCENT);
    for state in [&mut widgets.active, &mut widgets.open] {
        state.weak_bg_fill = Color32::from_rgb(188, 218, 248);
        state.bg_stroke = egui::Stroke::new(1., ACCENT);
    }
}

fn panel_header(
    ui: &mut Ui,
    b: &Board,
    lane: Lane,
    actions: &mut Actions,
    drag: Option<Drag>,
    prefs: &mut Preferences,
) {
    ui.horizontal(|ui| {
        header_button_colors(ui);
        ui.set_height(HEADER_HEIGHT);
        ui.spacing_mut().item_spacing.x = 6.;
        ui.spacing_mut().interact_size.y = 22.;
        let name = match lane {
            Lane::Ordered => "Ordered",
            Lane::Pending => "Pending",
            Lane::Excluded => "Excluded",
        };
        if lane == Lane::Excluded && ui.button(if prefs.collapsed { "+" } else { "−" }).clicked() {
            prefs.collapsed = !prefs.collapsed;
        }
        let title = format!("{name}  {}", b.len(lane));
        if ui.available_width() < 220. {
            ui.strong(title);
        } else {
            ui.heading(title);
        }
        if lane == Lane::Pending {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                actions.sort = preferences::pending_menu(ui);
            });
        }
        if lane != Lane::Ordered {
            return;
        }
        let nested = !b.path.is_empty();
        let up = ui.add_enabled(nested, egui::Button::new("Up"))
            .on_hover_text("Return to the parent. Drop here to move items up and stay in this group while it has items.");
        if nested && up.clicked() {
            actions.group = Some(Command::Jump(b.path.len() - 1));
        }
        if nested && drag.is_some() && primary_release(ui).map_or_else(|| up.contains_pointer(), |p| up.rect.contains(p.0)) {
            actions.target = Some(Target::Parent);
        }
        let width = (ui.available_width() - 60.).max(40.);
        let anchor = ui.allocate_ui_with_layout(vec2(width, HEADER_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                breadcrumbs(ui, b, actions)
            }).inner;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled_ui(nested, |ui| {
                ui.menu_button("Group", |ui| group_menu(ui, GroupTarget::Current, anchor, actions))
                    .response.on_hover_text("Rename or ungroup the current group");
            });
        });
    });
}

// 保留按下时指针与分隔线的距离。按下前的移动和拖过边界的距离都不能累加。
fn dragged_center(divider: &egui::Response) -> Option<egui::Pos2> {
    if !divider.dragged() && !divider.drag_stopped() {
        return None;
    }
    let pointer = divider.interact_pointer_pos()?;
    if divider.drag_started() {
        let start = divider.ctx.input(|i| i.pointer.press_origin())?;
        let grab = start - divider.rect.center();
        divider.ctx.data_mut(|d| d.insert_temp(divider.id, grab));
    }
    let grab = divider
        .ctx
        .data_mut(|d| d.get_temp::<egui::Vec2>(divider.id))?;
    Some(pointer - grab)
}

pub(super) fn workspace(
    ui: &mut Ui,
    b: &mut Board,
    actions: &mut Actions,
    drag: Option<Drag>,
    prefs: &mut Preferences,
    cache: &mut Cache,
) {
    let keys = ui.is_enabled()
        && !ui.ctx().egui_wants_keyboard_input()
        && !egui::Popup::is_any_open(ui.ctx())
        && drag.is_none();
    let escape = keys && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let clear = escape && (b.selection.len() > 0 || ui.ctx().dragged_id().is_some());
    if clear {
        b.selection.clear();
        ui.ctx().stop_dragging();
        ui.ctx().request_repaint();
    }
    if escape && !clear && !b.path.is_empty() {
        actions.group = Some(Command::Jump(b.path.len() - 1));
    }
    if keys && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F2)) {
        actions.rename_key = GroupTarget::for_shortcut(b);
    }
    let area = ui.available_rect_before_wrap();
    let mut x = area.left() + area.width() * prefs.split.clamp(0.45, 0.74);
    let mut y = if prefs.collapsed {
        area.bottom() - 48.
    } else {
        area.top() + area.height() * prefs.pending.clamp(0.35, 0.76)
    };
    let bar = Rect::from_min_max(pos2(x - 5., area.top()), pos2(x + 5., area.bottom()));
    let divider = ui
        .interact(bar, ui.id().with("width"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if let Some(center) = dragged_center(&divider) {
        prefs.split = ((center.x - area.left()) / area.width()).clamp(0.45, 0.74);
        x = area.left() + area.width() * prefs.split;
    }
    ui.painter().vline(
        x,
        area.center().y - 18.0..=area.center().y + 18.,
        (2., Color32::GRAY),
    );
    if !prefs.collapsed {
        let bar = Rect::from_min_max(pos2(x + 5., y - 5.), pos2(area.right(), y + 5.));
        let divider = ui
            .interact(bar, ui.id().with("height"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeVertical);
        if let Some(center) = dragged_center(&divider) {
            prefs.pending = ((center.y - area.top()) / area.height()).clamp(0.35, 0.76);
            y = area.top() + area.height() * prefs.pending;
        }
        ui.painter().hline(
            bar.center().x - 18.0..=bar.center().x + 18.,
            y,
            (2., Color32::GRAY),
        );
    }
    let panels = [
        (
            Lane::Ordered,
            Rect::from_min_max(area.min, pos2(x - 5., area.bottom())),
        ),
        (
            Lane::Pending,
            Rect::from_min_max(pos2(x + 5., area.top()), pos2(area.right(), y - 5.)),
        ),
        (
            Lane::Excluded,
            Rect::from_min_max(pos2(x + 5., y + 5.), area.max),
        ),
    ];
    if prefs.collapsed && b.selection.lane() == Some(Lane::Excluded) {
        b.selection.clear();
    }
    if keys
        && ui.ctx().dragged_id().is_none()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A))
    {
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let visible = |l| l != Lane::Excluded || !prefs.collapsed;
        let lane = panels
            .iter()
            .find(|(lane, rect)| visible(*lane) && pointer.is_some_and(|p| rect.contains(p)))
            .map(|(lane, _)| *lane)
            .or(b.selection.lane())
            .or(b.focus.map(|s| s.0).filter(|l| visible(*l)))
            .unwrap_or(if b.len(Lane::Ordered) > 0 {
                Lane::Ordered
            } else {
                Lane::Pending
            });
        b.selection.replace(lane, 0..b.len(lane));
    }
    if keys
        && actions.group.is_none()
        && b.can_preview_selection()
        && ui.ctx().dragged_id().is_none()
        && ui.input_mut(|i| {
            !i.pointer.any_down() && i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
        })
    {
        actions.preview_selection = true;
    }
    for (lane, rect) in panels {
        panel(ui, b, lane, rect, actions, drag, prefs, cache);
    }
    b.reveal = false;
    if let Some(drag) = drag
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
    {
        let (text, color) = if actions.blocked {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            ("Images only".into(), Color32::DARK_RED)
        } else if actions.target.is_none() {
            ("Cancel".into(), Color32::DARK_GRAY)
        } else if actions.gather {
            (format!("Gather {} here", drag.count), ACCENT)
        } else if drag.count > 1 {
            (format!("Move {} items", drag.count), ACCENT)
        } else {
            (format!("Move #{}", drag.source.1 + 1), ACCENT)
        };
        let size = vec2(if actions.blocked { 162. } else { 128. }, 30.);
        let x = if pos.x + size.x + 12. > ui.max_rect().right() {
            (pos.x - size.x - 12.).max(ui.max_rect().left())
        } else {
            pos.x + 12.
        };
        let height = size.y + if drag.count > 1 { 63. } else { 0. };
        let y = if pos.y + 12. + height > ui.max_rect().bottom() {
            (pos.y - height - 12.).max(ui.max_rect().top())
        } else {
            pos.y + 12.
        };
        let rect = Rect::from_min_size(pos2(x, y), size);
        ui.painter().rect_filled(rect, 5., color);
        title(ui, rect, &text, Color32::WHITE);
        if drag.count > 1 {
            let thumb = Rect::from_min_size(rect.left_bottom() + vec2(0., 3.), vec2(64., 60.));
            if ui.max_rect().contains_rect(thumb) {
                ui.painter().rect_filled(thumb, 4., Color32::WHITE);
                match b.tile(drag.source) {
                    Tile::File(file) => {
                        picture(ui, b, cache, file, thumb.shrink(2.));
                    }
                    Tile::Folder(g) => group_cover(ui, b, cache, g, thumb, false),
                }
            }
        }
    }
}

#[test]
fn panel_area_stays_fixed_when_entering_and_leaving_groups() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.jpg"), []).unwrap();
    let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
    b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Ordered, 0))
        .unwrap();
    b.group_at(0).unwrap();
    b.group_at(0).unwrap();
    b.project
        .rename_group(&[0], "Long group name ".repeat(6))
        .unwrap();
    let ctx = egui::Context::default();
    for width in [320., 768., 1148.] {
        let mut area = |depth| {
            b.path.resize(depth, 0);
            let mut rect = Rect::NOTHING;
            let _ = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                panel_header(
                    ui,
                    &b,
                    Lane::Ordered,
                    &mut Actions::default(),
                    None,
                    &mut Preferences::default(),
                );
                rect = ui.available_rect_before_wrap();
            });
            rect
        };
        let root = area(0);
        for depth in [1, 2, 1, 0] {
            assert_eq!(area(depth), root, "width {width}, depth {depth}");
        }
    }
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
fn grid_spreads_cards_until_there_is_room_for_another_column() {
    assert_eq!(grid(90., 20), (1, 8.));
    assert_eq!(grid(512., 20), (5, 8.));
    assert_eq!(grid(552., 20), (5, 18.));
    assert_eq!(grid(615., 20), (5, 32.));
    assert_eq!(grid(616., 20), (6, 8.));
    for width in 96..2000 {
        let (cols, gap) = grid(width as f32, 100);
        assert!((8.0..=32.0).contains(&gap));
        assert!(cols as f32 * CARD_WIDTH + (cols - 1) as f32 * gap <= width as f32 + 0.001);
    }
}

#[test]
fn narrow_breadcrumbs_preserve_the_nearest_parent_that_fits() {
    let widths = [140., 50., 70., 80.];
    assert_eq!(hidden_ancestors(&widths, 340.), 0);
    assert_eq!(hidden_ancestors(&widths, 150.), 2);
    assert_eq!(hidden_ancestors(&widths, 149.), 3);
    assert_eq!(hidden_ancestors(&widths, 40.), 3);
}

#[test]
fn single_row_keeps_minimum_spacing_across_column_thresholds() {
    for width in 304..1200 {
        assert_eq!(grid(width as f32, 3).1, 8.);
    }
    assert_eq!(grid(300., 3), (2, 32.));
    assert_eq!(grid(304., 3), (3, 8.));
    assert_eq!(grid(345., 4), (3, 28.5));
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

#[test]
fn divider_uses_grab_position_even_after_overshoot() {
    use egui::{Context, Event, PointerButton, RawInput};
    let ctx = Context::default();
    let mut center = 200.;
    let mut frame = |x: f32, pressed: Option<bool>| {
        let pos = pos2(x, 100.);
        let mut input = RawInput::default();
        input.events.push(Event::PointerMoved(pos));
        if let Some(pressed) = pressed {
            input.events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        let _ = ctx.run_ui(input, |ui| {
            let bar = Rect::from_center_size(pos2(center, 100.), vec2(10., 100.));
            let divider = ui.interact(bar, ui.id().with("width"), Sense::drag());
            if let Some(p) = dragged_center(&divider) {
                center = p.x.clamp(100., 300.);
            }
        });
        center
    };
    frame(20., None);
    assert_eq!(frame(203., Some(true)), 200.);
    assert_eq!(frame(375., None), 300.);
    assert_eq!(frame(305., None), 300.);
    assert_eq!(frame(180., None), 177.);
    assert_eq!(frame(203., Some(false)), 200.);
}

#[test]
fn marquee_excludes_blank_gaps_and_keeps_offscreen_rows_and_partial_last_row() {
    let pitch = vec2(104., 116.);
    let hits = |a, b| enclosed_cards(Rect::from_two_pos(a, b), pitch, 3, 11).collect::<Vec<_>>();
    assert_eq!(hits(pos2(101., 20.), pos2(100., 500.)), Vec::<usize>::new());
    assert_eq!(hits(pos2(105., 115.), pos2(302., 370.)), [4, 5, 7, 8, 10]);
    assert_eq!(hits(pos2(302., 370.), pos2(105., 115.)), [4, 5, 7, 8, 10]);
    assert_eq!(
        hits(pos2(310., 465.), pos2(410., 510.)),
        Vec::<usize>::new()
    );
}

#[test]
fn ordinary_clicks_and_modified_clicks_have_distinct_actions() {
    use egui::{Context, Event, Modifiers, PointerButton, RawInput};
    let dir = tempfile::tempdir().unwrap();
    let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
    for file in ["a.jpg", "b.jpg", "c.jpg"] {
        std::fs::write(dir.path().join(file), []).unwrap();
    }
    b.refresh(Default::default()).unwrap();
    b.save().unwrap();
    let ctx = Context::default();
    let mut prefs = Preferences::default();
    let mut cache = Cache::default();
    let mut render = |b: &mut Board, events| {
        let mut actions = Actions::default();
        let _ = ctx.run_ui(
            RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                panel(
                    ui,
                    b,
                    Lane::Pending,
                    Rect::from_min_size(pos2(0., 0.), vec2(400., 300.)),
                    &mut actions,
                    None,
                    &mut prefs,
                    &mut cache,
                );
            },
        );
        actions.clicked
    };
    render(&mut b, vec![]);
    let mut click = |b: &mut Board, x, modifiers| {
        let pos = pos2(x, 70.);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        render(b, vec![Event::PointerMoved(pos), button(true)]);
        render(b, vec![button(false)])
    };
    assert!(click(&mut b, 48., Modifiers::CTRL).is_none());
    assert!(click(&mut b, 166., Modifiers::SHIFT).is_none());
    assert_eq!(b.selection.len(), 2);
    assert!(click(&mut b, 48., Modifiers::NONE) == Some(Source(Lane::Pending, 0)));
    assert!(click(&mut b, 266., Modifiers::NONE) == Some(Source(Lane::Pending, 2)));
    assert_eq!(b.selection.len(), 2);
    assert!(click(&mut b, 355., Modifiers::NONE).is_none());
    assert_eq!(b.selection.len(), 0);
    assert!(!b.order_dirty && b.deadline.is_none() && !b.can_step(false));
}

#[test]
fn navigating_and_splitting_groups_keeps_widget_ids_stable() {
    use crate::project::Panel;
    let dir = tempfile::tempdir().unwrap();
    for i in 0..15 {
        std::fs::write(dir.path().join(format!("{i}.png")), []).unwrap();
    }
    let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
    let mut group = |name: &str| {
        b.project
            .move_item(Panel::Pending, 0, Panel::Ordered(&[]), 0)
            .unwrap();
        b.project.group(&[], 0..1, name.into()).unwrap();
    };
    group("one");
    group("two");
    b.project
        .move_item(Panel::Ordered(&[]), 0, Panel::Pending, 0)
        .unwrap();
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let mut prefs = Preferences::default();
    let mut frames = |b: &mut Board| {
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1080., 640.))),
                ..Default::default()
            },
            |ui| {
                workspace(ui, b, &mut Actions::default(), None, &mut prefs, &mut cache);
            },
        );
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Rect(r) if r.stroke.color == Color32::RED => Some(r.rect),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    frames(&mut b);
    frames(&mut b);
    b.path.push(0);
    let enter = frames(&mut b);
    b.path.clear();
    let leave = frames(&mut b);
    b.ungroup_pending(0).unwrap();
    let split = frames(&mut b);
    assert!(
        enter.is_empty() && leave.is_empty() && split.is_empty(),
        "enter {enter:?}, leave {leave:?}, split {split:?}"
    );
}

#[test]
fn hovering_cards_and_groups_reuses_texture_without_selecting() {
    check_hover("wide.png", 480, 240);
}

#[test]
fn narrow_hover_previews_are_centered_above_long_filenames() {
    check_hover(
        "portrait_with_a_filename_wider_than_the_image.png",
        120,
        480,
    );
    check_hover(
        "方形图片_带有需要换行的文件名_abcdefghijklmnopqrstuvwxyz_1234567890.png",
        300,
        300,
    );
}

#[cfg(test)]
fn check_hover(file: &str, width: u32, height: u32) {
    use egui::{Context, Event, RawInput, Shape};
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    image::RgbImage::new(width, height)
        .save(dir.path().join(file))
        .unwrap();
    let mut board = Board::open(dir.path().into(), Default::default()).unwrap();
    board.save().unwrap();
    let ctx = Context::default();
    ctx.global_style_mut(|s| s.visuals.popup_shadow = Default::default());
    let mut cache = Cache::default();
    cache.thumbnail(&ctx, dir.path(), file);
    let start = Instant::now();
    while cache.hover(file).is_none() {
        cache.receive(&ctx);
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(1));
    }
    let id = cache.hover(file).unwrap().texture.id();
    let screen = Rect::from_min_size(pos2(0., 0.), vec2(900., 720.));
    let mut time = 0.;
    let mut render = |board: &mut Board, enabled: bool, pos| {
        let mut prefs = Preferences {
            hover_preview: enabled,
            ..Default::default()
        };
        let mut output = None;
        for i in 0..5 {
            time += 0.5;
            output = Some(ctx.run_ui(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    events: if i == 0 {
                        vec![Event::PointerMoved(pos)]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                },
                |ui| {
                    panel(
                        ui,
                        board,
                        Lane::Pending,
                        screen,
                        &mut Actions::default(),
                        None,
                        &mut prefs,
                        &mut cache,
                    );
                },
            ));
        }
        let mut images = Vec::new();
        let mut popup = None;
        for shape in output.unwrap().shapes {
            match shape.shape {
                Shape::Mesh(mesh) if mesh.texture_id == id => images.push(mesh.calc_bounds()),
                Shape::Rect(r) if r.fill == ctx.global_style().visuals.window_fill() => {
                    popup = Some(r.rect)
                }
                _ => (),
            }
        }
        if images.len() == 2 {
            let frame = popup.unwrap();
            let preview = images[1];
            assert!(
                (frame.center().x - preview.center().x).abs() <= 1.,
                "{frame:?} {preview:?}"
            );
        }
        images
    };
    let card = pos2(60., 100.);
    let images = render(&mut board, true, card);
    assert_eq!(images.len(), 2, "{images:?}");
    assert!(images[1].height() > images[0].height() * 2.);
    assert_eq!(images[1].aspect_ratio(), width as f32 / height as f32);
    assert_eq!(render(&mut board, false, card).len(), 1);
    assert_eq!(render(&mut board, true, pos2(600., 450.)).len(), 1);
    assert!(
        board.selection.len() == 0
            && board.focus.is_none()
            && !board.can_step(false)
            && !board.has_changes()
    );
    board
        .project
        .move_item(
            crate::project::Panel::Pending,
            0,
            crate::project::Panel::Ordered(&[]),
            0,
        )
        .unwrap();
    board.project.group(&[], 0..1, file.into()).unwrap();
    board
        .project
        .move_item(
            crate::project::Panel::Ordered(&[]),
            0,
            crate::project::Panel::Pending,
            0,
        )
        .unwrap();
    assert_eq!(render(&mut board, true, card).len(), 2);
}
