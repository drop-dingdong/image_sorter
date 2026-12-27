use super::*;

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
                    (
                        Lane::Pending,
                        Rect::from_min_size(pos2(0., 0.), vec2(400., 300.)),
                    ),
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
    for modifier in [Modifiers::COMMAND, Modifiers::CTRL] {
        assert!(click(&mut b, 48., modifier).is_none());
        assert_eq!(b.selection.len(), 1);
        b.selection.clear();
    }
    assert!(click(&mut b, 48., Modifiers::COMMAND).is_none());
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
                        (Lane::Pending, screen),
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
