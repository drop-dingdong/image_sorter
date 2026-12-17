use super::{
    Board, Lane, Source, Target, Tile,
    cache::{Cache, State},
    preferences::Preferences,
    scroll::{self, CARD_HEIGHT},
};
use crate::project::{Group, Item};
use egui::{Align2, Color32, FontId, Rect, Sense, Ui, UiBuilder, pos2, vec2};

#[derive(Default)]
pub(super) struct Actions {
    pub started: Option<Source>,
    pub target: Option<Target>,
    pub clicked: Option<Source>,
    pub group_one: Option<usize>,
    pub navigate: bool,
    pub error: Option<String>,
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

fn picture(ui: &Ui, b: &Board, cache: &mut Cache, file: &str, rect: Rect) {
    let compact = rect.width() < 80.;
    if b.missing.contains(file) {
        title(
            ui,
            rect,
            if compact { "?" } else { "Missing" },
            Color32::DARK_RED,
        );
        return;
    }
    match cache.get(ui.ctx(), &b.dir, file, false) {
        State::Ready(pic) => {
            let size = pic.texture.size_vec2();
            ui.painter().image(
                pic.texture.id(),
                Rect::from_center_size(rect.center(), size * (rect.size() / size).min_elem()),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        State::Loading => title(ui, rect, if compact { "…" } else { "Loading" }, ACCENT),
        State::Failed => title(
            ui,
            rect,
            if compact { "!" } else { "Unreadable" },
            Color32::DARK_RED,
        ),
    }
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

fn group_cover(ui: &Ui, b: &Board, cache: &mut Cache, group: &Group, rect: Rect) {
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
        picture(ui, b, cache, file, cell);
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

fn caption_text(ui: &Ui, rect: Rect, text: &str) {
    let label = shorten(text, |s| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), FontId::proportional(14.), ACCENT)
            .size()
            .x
            <= rect.width() - 4.
    });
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

fn panel(
    ui: &mut Ui,
    b: &Board,
    lane: Lane,
    area: Rect,
    actions: &mut Actions,
    drag: Option<Source>,
    prefs: &mut Preferences,
    cache: &mut Cache,
) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(lane).max_rect(area.shrink(10.)));
    let name = match lane {
        Lane::Ordered => "Ordered",
        Lane::Pending => "Pending",
        Lane::Excluded => "Excluded",
    };
    let n = b.len(lane);
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let active = drag.is_some() && pointer.is_some_and(|p| area.contains(p));
    ui.painter().rect_filled(
        area,
        8.,
        if active {
            Color32::from_rgb(214, 232, 250)
        } else {
            Color32::from_gray(232)
        },
    );
    child.horizontal(|ui| {
        if lane == Lane::Excluded && ui.button(if prefs.collapsed { "+" } else { "−" }).clicked()
        {
            prefs.collapsed = !prefs.collapsed;
        }
        ui.heading(format!("{name}    {n}"));
    });
    if lane == Lane::Excluded && prefs.collapsed {
        return;
    }
    if active {
        actions.target = Some(Target::Gap(lane, n));
    }
    if n == 0 {
        child.label("Drop images here");
        return;
    }
    // 始终预留滚动条宽度，避免滚动条出现时改变列数。
    let bar = child.spacing().scroll;
    let gutter = (bar.bar_width + 2.).max(bar.allocated_width());
    let (cols, gap) = grid(child.available_width() - gutter, n);
    let id = child.make_persistent_id((&b.dir, &b.path, lane));
    let reveal = match b.focus {
        Some(Source(l, i)) if b.reveal && l == lane => Some(i),
        _ => None,
    };
    scroll::show_rows(&mut child, id, n, cols, reveal, |ui, rows| {
        if active && let Some(p) = pointer {
            let viewport = ui.clip_rect();
            let delta = if p.y < viewport.top() + 24. {
                8.
            } else if p.y > viewport.bottom() - 24. {
                -8.
            } else {
                0.
            };
            if delta != 0. {
                ui.scroll_with_delta(vec2(0., delta));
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
                    if response.drag_started() {
                        actions.started = Some(source);
                    }
                    if response.clicked() {
                        actions.clicked = Some(source);
                    }
                    let mut image = rect.shrink(5.);
                    image.max.y -= 22.;
                    let caption = Rect::from_min_max(
                        pos2(rect.left() + 3., image.bottom()),
                        rect.right_bottom(),
                    );
                    ui.painter().rect_filled(rect, 6., Color32::WHITE);
                    if b.focus == Some(source) {
                        ui.painter()
                            .rect_stroke(rect, 6., (2., ACCENT), egui::StrokeKind::Inside);
                    }
                    match b.tile(source) {
                        Tile::File(file) => {
                            if !prefs.names {
                                image.max.y += 22.;
                            }
                            picture(ui, b, cache, file, image);
                            if prefs.names {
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
                            if lane == Lane::Ordered {
                                response.context_menu(|ui| {
                                    if ui.button("Create group").clicked() {
                                        actions.group_one = Some(i);
                                        ui.close();
                                    }
                                });
                            }
                            response.on_hover_text(file);
                        }
                        Tile::Folder(g) => {
                            group_cover(ui, b, cache, g, image);
                            caption_text(ui, caption, &g.name);
                            response.on_hover_text(format!(
                                "{}\nItems at this level · {}\nClick to open the group.",
                                g.name,
                                g.children.len()
                            ));
                        }
                    }
                    if lane == Lane::Ordered && prefs.numbers {
                        badge(
                            ui,
                            image,
                            &format!("{:02}", i + 1),
                            Color32::from_black_alpha(185),
                        );
                    }
                    if active
                        && let Some(p) = pointer
                        && rect.expand2(ui.spacing().item_spacing * 0.5).contains(p)
                        && ui.clip_rect().contains(p)
                    {
                        if drag == Some(source) {
                            actions.target = None;
                            continue;
                        }
                        let x = (p.x - rect.left()) / rect.width();
                        if lane == Lane::Ordered && (0.25..0.75).contains(&x) {
                            actions.target = Some(Target::Center(i));
                            ui.painter().rect_filled(image, 5., ACCENT);
                            title(ui, image, "Group", Color32::WHITE);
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

fn breadcrumbs(ui: &mut Ui, board: &Board, width: f32) -> Option<usize> {
    let names: Vec<_> = board.group_names().collect();
    let full = format!("./{}/", names.join("/"));
    let mut jump = None;
    ui.spacing_mut().item_spacing.x = 2.;
    if ui.link("./").on_hover_text(&full).clicked() {
        jump = Some(0);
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
    let mut available = width - measure("./") - 6.;
    let skip = if widths.iter().sum::<f32>() > available && names.len() > 1 {
        available -= measure("…/") + 16.;
        hidden_ancestors(&widths, available)
    } else {
        0
    };
    if skip > 0 {
        ui.menu_button("…/", |ui| {
            for (i, name) in names[..skip].iter().enumerate() {
                if ui
                    .button(format!(
                        "{}  {}",
                        i + 1,
                        shorten(name, |s| s.chars().count() <= 28)
                    ))
                    .on_hover_text(*name)
                    .clicked()
                {
                    jump = Some(i + 1);
                    ui.close();
                }
            }
        });
    }
    for (i, name) in names.iter().enumerate().skip(skip) {
        let text = shorten(name, |s| measure(s) + measure("/") + 2. <= available);
        if i + 1 == names.len() {
            ui.label(format!("{text}/")).on_hover_text(&full);
        } else if ui.link(format!("{text}/")).on_hover_text(&full).clicked() {
            jump = Some(i + 1);
        }
    }
    jump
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
    name: &mut String,
    actions: &mut Actions,
    drag: Option<Source>,
    prefs: &mut Preferences,
    cache: &mut Cache,
) {
    if !b.path.is_empty() {
        ui.horizontal(|ui| {
            let up = ui
                .button("Up")
                .on_hover_text("Click to return to the parent. Drop an item here to move it out and stay in this group while it has items.");
            let mut jump = if up.clicked()
                || (ui.input(|i| i.key_pressed(egui::Key::Escape))
                    && ui.is_enabled()
                    && !ui.ctx().egui_wants_keyboard_input()
                    && !egui::Popup::is_any_open(ui.ctx())
                    && drag.is_none())
            {
                Some(b.path.len() - 1)
            } else {
                None
            };
            if drag.is_some() && up.contains_pointer() {
                actions.target = Some(Target::Parent);
            }
            let width = (ui.available_width() - 360.).max(120.);
            let clicked = ui
                .allocate_ui(vec2(width, 24.), |ui| breadcrumbs(ui, b, width))
                .inner;
            if clicked.is_some() {
                jump = clicked;
            }
            ui.add(egui::TextEdit::singleline(name).desired_width(165.));
            if ui.button("Rename").clicked()
                && let Err(e) = b.edit(|b| b.project.rename_group(&b.path, name.clone()))
            {
                actions.error = Some(e.to_string());
            }
            if ui.button("Ungroup").clicked() {
                match b.ungroup() {
                    Ok(()) => actions.navigate = true,
                    Err(e) => actions.error = Some(e.to_string()),
                }
            } else if let Some(depth) = jump {
                b.focus = Some(Source(Lane::Ordered, b.path[depth]));
                b.reveal = true;
                b.path.truncate(depth);
                actions.navigate = true;
            }
        });
    } else {
        ui.label("Drag to an edge to insert, to the center to group, or to blank space to append. Click a group to open it.");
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
    for (lane, rect) in [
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
    ] {
        panel(ui, b, lane, rect, actions, drag, prefs, cache);
    }
    b.reveal = false;
    if let Some(src) = drag
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
    {
        let rect = Rect::from_min_size(pos + vec2(12., 12.), vec2(98., 28.));
        ui.painter().rect_filled(rect, 5., ACCENT);
        let label = if actions.target.is_none() {
            "Cancel".to_owned()
        } else {
            format!("Move #{}", src.1 + 1)
        };
        title(ui, rect, &label, Color32::WHITE);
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
