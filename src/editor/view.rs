use super::{Board, Lane, Source, Target, Tile};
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

fn picture(ui: &Ui, b: &Board, file: &str, rect: Rect) {
    if b.missing.contains(file) {
        title(ui, rect, "Missing", Color32::DARK_RED);
        return;
    }
    let img = egui::Image::new(format!("file://{}", b.dir.join(file).display()));
    match img.load_for_size(ui.ctx(), rect.size()) {
        Ok(egui::load::TexturePoll::Ready { texture }) => {
            let scale = (rect.size() / texture.size).min_elem();
            ui.painter().image(
                texture.id,
                Rect::from_center_size(rect.center(), texture.size * scale),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        Ok(_) => title(ui, rect, "Loading", ACCENT),
        Err(_) => title(ui, rect, "Unreadable", Color32::DARK_RED),
    }
}

fn panel(
    ui: &mut Ui,
    b: &Board,
    lane: Lane,
    area: Rect,
    actions: &mut Actions,
    drag: Option<Source>,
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
    child.heading(format!("{name}    {n}"));
    if active {
        actions.target = Some(Target::Gap(lane, n));
    }
    if n == 0 {
        child.label("Drop images here");
        return;
    }
    let cols = (((child.available_width() - 12.) / 106.) as usize).max(1);
    let height = 112.;
    ScrollArea::vertical()
        .id_salt((&b.dir, &b.path, lane))
        .show_rows(&mut child, height, n.div_ceil(cols), |ui, rows| {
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
                        let number = format!("{:04}", i + 1);
                        match b.tile(source) {
                            Tile::File(file) => {
                                picture(ui, b, file, image);
                                title(
                                    ui,
                                    caption,
                                    if lane == Lane::Ordered { &number } else { file },
                                    ACCENT,
                                );
                                response.on_hover_text(file);
                            }
                            Tile::Folder(g) => {
                                ui.painter().rect_filled(
                                    image,
                                    5.,
                                    Color32::from_rgb(255, 224, 147),
                                );
                                title(
                                    ui,
                                    image,
                                    &format!("Group ({})", g.children.len()),
                                    Color32::BLACK,
                                );
                                title(ui, caption, &format!("{} {}", number, g.name), ACCENT);
                                response.on_hover_text(&g.name);
                            }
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
) {
    if let Some((&index, parent)) = b.path.split_last() {
        ui.horizontal(|ui| {
            let up = ui.button("Up / drop here to move out");
            if up.clicked()
                || (ui.input(|i| i.key_pressed(egui::Key::Escape))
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
                match b.project.rename_group(&b.path, name.clone()) {
                    Ok(()) => b.dirty = true,
                    Err(e) => actions.error = Some(e.to_string()),
                }
            }
            if ui.button("Ungroup").clicked() {
                match b.project.ungroup(parent, index) {
                    Ok(()) => {
                        b.dirty = true;
                        actions.navigate = true;
                    }
                    Err(e) => actions.error = Some(e.to_string()),
                }
            }
        });
        if actions.navigate {
            b.path.pop();
        }
    } else {
        ui.label("Drag to an edge to insert, to the center to group, or to blank space to append. Click a group to open it.");
    }
    let area = ui.available_rect_before_wrap();
    let x = area.left() + area.width() * 0.67;
    let y = area.top() + area.height() * 0.67;
    panel(
        ui,
        b,
        Lane::Ordered,
        Rect::from_min_max(area.min, pos2(x - 5., y - 5.)),
        actions,
        drag,
    );
    panel(
        ui,
        b,
        Lane::Pending,
        Rect::from_min_max(pos2(x + 5., area.top()), pos2(area.right(), y - 5.)),
        actions,
        drag,
    );
    panel(
        ui,
        b,
        Lane::Excluded,
        Rect::from_min_max(pos2(area.left(), y + 5.), pos2(x - 5., area.bottom())),
        actions,
        drag,
    );
    let preview = Rect::from_min_max(pos2(x + 5., y + 5.), area.max);
    if let Some(file) = &b.preview {
        let mut frame = preview.shrink(8.);
        frame.min.y += 24.;
        picture(ui, b, file, frame);
        title(
            ui,
            Rect::from_min_max(preview.min, pos2(preview.right(), frame.top())),
            file,
            ACCENT,
        );
    } else {
        title(ui, preview, "Click an image to preview", ACCENT);
    }
    if let Some(src) = drag
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
    {
        let rect = Rect::from_min_size(pos + vec2(12., 12.), vec2(98., 28.));
        ui.painter().rect_filled(rect, 5., ACCENT);
        title(ui, rect, &format!("Move #{}", src.1 + 1), Color32::WHITE);
    }
}
