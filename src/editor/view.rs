//! 工作区排版、拖放命中检测、分组导航和分隔线交互。
#[cfg(test)]
mod tests;

use super::{
    Board, Lane, Source, Target, Tile,
    board::ReferenceEdit,
    cache::Cache,
    cards::{
        ACCENT, badge, caption_text, file_hover, group_cover, group_hover, picture, shorten, title,
    },
    groups::{Command, GroupTarget},
    preferences::{self, Preferences},
    scroll::{self, CARD_HEIGHT},
};
use crate::project::Item;
use egui::{Color32, Rect, Sense, Ui, UiBuilder, pos2, vec2};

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
    pub remove_members: Option<Source>,
    pub archive: Option<Vec<usize>>,
    pub reference: Option<(Source, ReferenceEdit)>,
    pub group_at: Option<usize>,
    pub split_pending: Option<usize>,
    pub group: Option<Command>,
    pub sort: Option<crate::project::ImportSettings>,
    rename_key: Option<GroupTarget>,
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

fn marquee(
    ui: &Ui,
    background: &egui::Response,
    origin: egui::Pos2,
    session: super::sessions::SessionId,
) -> Option<Rect> {
    use egui::PointerButton::Primary;
    let id = background.id.with("start");
    let ctx = &background.ctx;
    if background.drag_started_by(Primary) {
        let start = ctx.input(|i| i.pointer.press_origin())? - origin.to_vec2();
        ctx.data_mut(|d| d.insert_temp(id, (session, start)));
    }
    if !background.dragged_by(Primary) && !background.drag_stopped_by(Primary) {
        return None;
    }
    let (owner, start) =
        ctx.data_mut(|d| d.get_temp::<(super::sessions::SessionId, egui::Pos2)>(id))?;
    if owner != session {
        return None;
    }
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
        if modifiers.shift
            && let Some(visible) = b.visible_cards(source.0)
        {
            b.selection.retain_visible(&visible);
        }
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
    (lane, area): (Lane, Rect),
    actions: &mut Actions,
    drag: Option<Drag>,
    prefs: &mut Preferences,
    cache: &mut Cache,
) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(lane).max_rect(area.shrink(10.)));
    let visible = b.visible_cards(lane);
    let n = visible
        .as_ref()
        .map_or_else(|| b.len(lane), |cards| cards.len());
    let original = |i: usize| visible.as_ref().map_or(i, |cards| cards[i]);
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
        actions.target = Some(Target::Gap(lane, b.len(lane)));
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
    let id = child.make_persistent_id((b.session, path, b.reference_filter()));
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
        child.label(if visible.is_some() {
            "No matches"
        } else {
            "Drop images here"
        });
        return;
    }
    let (cols, gap) = grid(child.available_width() - gutter, n);
    let reveal = match (lane, actions.rename_key, b.focus) {
        (Lane::Ordered, Some(GroupTarget::Card(i)), _) => Some(i),
        (_, _, Some(Source(l, i))) if b.reveal && l == lane => Some(i),
        _ => None,
    };
    let reveal = match &visible {
        Some(indices) => reveal.and_then(|i| indices.binary_search(&i).ok()),
        None => reveal,
    };
    let inserted = if lane == Lane::Pending && visible.is_none() {
        b.pending_insertions.take()
    } else {
        None
    };
    scroll::show_rows(&mut child, id, n, cols, reveal, inserted, |ui, rows| {
        let pitch = vec2(CARD_WIDTH + gap, CARD_HEIGHT + ui.spacing().item_spacing.y);
        let origin = ui.max_rect().min - vec2(0., rows.start as f32 * pitch.y);
        let band = marquee(ui, &background, origin, b.session);
        if let Some(rect) = band {
            b.selection
                .replace(lane, enclosed_cards(rect, pitch, cols, n).map(original));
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
                    let i = original(i);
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
                    let album = matches!(b.kind(), crate::project::ProjectKind::Album(_));
                    if drag.is_none() {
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
                            if lane != Lane::Excluded {
                                ui.separator();
                                if ui.button("Duplicate").on_hover_text("Add references after the selection. Original files stay unchanged.").clicked() {
                                    actions.reference = Some((source, ReferenceEdit::Duplicate));
                                    ui.close();
                                }
                                if b.project.has_repeated_references() {
                                    if b.same_image_selection(source) && ui.button("Keep this one in selection").clicked() {
                                        actions.reference = Some((source, ReferenceEdit::KeepClicked));
                                        ui.close();
                                    }
                                    if ui.add_enabled(b.can_remove_references(source), egui::Button::new("Remove reference"))
                                        .on_disabled_hover_text("Each image must keep at least one position in this project.")
                                        .on_hover_text("Remove these positions only. Other references stay in place.")
                                        .clicked() {
                                        actions.reference = Some((source, ReferenceEdit::Remove));
                                        ui.close();
                                    }
                                }
                            }
                            if lane == Lane::Excluded && ui.button("Archive…").clicked() {
                                actions.archive = Some(b.selection.items_for(source));
                                ui.close();
                            }
                            if album && ui.button("Remove from album…").clicked() {
                                actions.remove_members = Some(source);
                                ui.close();
                            }
                        });
                    }
                    let can_hover = drag.is_none()
                        && response.hovered()
                        && ui.is_enabled()
                        && !ui.input(|i| i.pointer.any_down());
                    let album = b.album_view.as_ref().map(|view| view.mark(b, source));
                    let extra = |ui: &mut Ui| {
                        if let Some(mark) = &album {
                            mark.card_hover(ui);
                        }
                    };
                    let mut split = false;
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
                                    file_hover(ui, b, cache, file, detail, prefs.hover_preview, extra);
                                });
                            }
                        }
                        Tile::Folder(g) => {
                            group_cover(ui, b, cache, g, image, false);
                            caption_text(ui, caption, &g.name);
                            if staged && b.statistics().new_cards.binary_search(&i).is_ok()
                            {
                                let offset = if album.is_some() { 40. } else { 20. };
                                let area = image.translate(vec2(0., image.height() - offset));
                                badge(ui, area, "NEW", Color32::from_rgb(0, 115, 91));
                            }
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
                                    group_hover(ui, b, cache, g, (&description, hint), prefs.hover_preview, extra);
                                });
                            }
                        }
                    }
                    if let Some(mark) = album {
                        mark.paint(ui, image);
                    }
                    if split {
                        card_click(ui, b, source, actions, true);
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
        let id = current.id.with(("last-click", board.session, &board.path));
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
            Lane::Archived => unreachable!(),
        };
        if lane == Lane::Excluded && ui.button(if prefs.collapsed { "+" } else { "−" }).clicked() {
            prefs.collapsed = !prefs.collapsed;
        }
        let title = match b.visible_cards(lane) {
            Some(indices) => format!("{name}  {}/{}", indices.len(), b.len(lane)),
            None => format!("{name}  {}", b.len(lane)),
        };
        if lane == Lane::Excluded {
            let count = b.project.archived().len();
            let caption = if count == 0 {
                "Archive".to_owned()
            } else {
                format!("Archive ({count})")
            };
            let width = (ui.available_width() - ui.spacing().item_spacing.x - 90.).max(40.);
            let label = egui::Label::new(egui::RichText::new(&title).strong())
                .truncate()
                .halign(egui::Align::Min);
            ui.add_sized([width, HEADER_HEIGHT], label).on_hover_text(title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let enabled = drag.is_none() && (count > 0 || !b.project.excluded().is_empty());
                if ui.add_enabled(enabled, egui::Button::new(caption).truncate())
                    .on_hover_text("Archive excluded images or restore archived images to Excluded.")
                    .clicked()
                {
                    let selected = if b.selection.lane() == Some(Lane::Excluded) {
                        b.selection.indices().collect()
                    } else {
                        Vec::new()
                    };
                    actions.archive = Some(selected);
                }
            });
            return;
        }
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
        if let Some(visible) = b.visible_cards(lane) {
            b.selection.replace(lane, visible.iter().copied());
        } else {
            b.selection.replace(lane, 0..b.len(lane));
        }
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
    for bounds in panels {
        panel(ui, b, bounds, actions, drag, prefs, cache);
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
