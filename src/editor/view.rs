use super::{
    Board, Lane, Source, Target, Tile,
    cache::{Cache, State},
    preferences::Preferences,
};
use egui::{Align2, Color32, FontId, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

#[derive(Default)]
pub(super) struct Actions {
    pub started: Option<Source>,
    pub target: Option<Target>,
    pub clicked: Option<Source>,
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
    if b.missing.contains(file) {
        title(ui, rect, "Missing", Color32::DARK_RED);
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
        State::Loading => title(ui, rect, "Loading", ACCENT),
        State::Failed => title(ui, rect, "Unreadable", Color32::DARK_RED),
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
    let cols = (((child.available_width() - 4.) / 104.) as usize).max(1);
    let height = 112.;
    let mut scroll = ScrollArea::vertical().id_salt((&b.dir, &b.path, lane));
    if b.reveal
        && let Some(Source(l, i)) = b.focus
        && l == lane
    {
        let y = (i / cols) as f32 * (height + child.spacing().item_spacing.y);
        scroll =
            scroll.vertical_scroll_offset((y - (child.available_height() - height) / 2.).max(0.));
    }
    scroll.show_rows(&mut child, height, n.div_ceil(cols), |ui, rows| {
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
                for i in row * cols..((row + 1) * cols).min(n) {
                    let source = Source(lane, i);
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(96., height), Sense::click_and_drag());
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
                            response.on_hover_text(file);
                        }
                        Tile::Folder(g) => {
                            ui.painter()
                                .rect_filled(image, 5., Color32::from_rgb(255, 224, 147));
                            title(
                                ui,
                                image,
                                &format!("Group ({})", g.children.len()),
                                Color32::BLACK,
                            );
                            caption_text(ui, caption, &g.name);
                            response.on_hover_text(&g.name);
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

pub(super) fn workspace(
    ui: &mut Ui,
    b: &mut Board,
    name: &mut String,
    actions: &mut Actions,
    drag: Option<Source>,
    prefs: &mut Preferences,
    cache: &mut Cache,
) {
    if let Some(&index) = b.path.last() {
        ui.horizontal(|ui| {
            let up = ui.button("Up / drop here to move out");
            if up.clicked()
                || (ui.input(|i| i.key_pressed(egui::Key::Escape))
                    && ui.is_enabled()
                    && !ui.ctx().egui_wants_keyboard_input()
                    && drag.is_none())
            {
                actions.navigate = true;
            }
            if drag.is_some() && up.contains_pointer() {
                actions.target = Some(Target::Parent);
            }
            ui.label(format!("Group level {}", b.path.len()));
            ui.text_edit_singleline(name);
            if ui.button("Rename").clicked() {
                match b.edit(|b| b.project.rename_group(&b.path, name.clone())) {
                    Ok(()) => (),
                    Err(e) => actions.error = Some(e.to_string()),
                }
            }
            if ui.button("Ungroup").clicked() {
                match b.edit(|b| b.project.ungroup(&b.path[..b.path.len() - 1], index)) {
                    Ok(()) => {
                        actions.navigate = true;
                    }
                    Err(e) => actions.error = Some(e.to_string()),
                }
            }
        });
        if actions.navigate {
            b.path.pop();
            b.focus = None;
        }
    } else {
        ui.label("Drag to an edge to insert, to the center to group, or to blank space to append. Click a group to open it.");
    }
    let area = ui.available_rect_before_wrap();
    let x = area.left() + area.width() * prefs.split.clamp(0.45, 0.74);
    let y = if prefs.collapsed {
        area.bottom() - 48.
    } else {
        area.top() + area.height() * prefs.pending.clamp(0.35, 0.76)
    };
    let bar = Rect::from_min_max(pos2(x - 5., area.top()), pos2(x + 5., area.bottom()));
    let divider = ui
        .interact(bar, ui.id().with("width"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if divider.dragged() {
        prefs.split = (prefs.split + divider.drag_delta().x / area.width()).clamp(0.45, 0.74);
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
        if divider.dragged() {
            prefs.pending =
                (prefs.pending + divider.drag_delta().y / area.height()).clamp(0.35, 0.76);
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
        title(ui, rect, &format!("Move #{}", src.1 + 1), Color32::WHITE);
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
