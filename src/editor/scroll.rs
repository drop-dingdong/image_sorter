//! 网格重新换行时，按图片位置恢复视口。只在布局改变或显式定位时设置偏移，
//! 普通滚动、拖动滚动条和拖拽到边缘时仍由 egui 处理。
use egui::{Id, ScrollArea, Ui, scroll_area::ScrollAreaOutput};
use std::ops::Range;

pub(super) const CARD_HEIGHT: f32 = 112.;

#[derive(Clone, Copy, PartialEq)]
struct Layout {
    count: usize,
    cols: usize,
    pitch: f32,
    height: f32,
}

#[derive(Clone, Copy)]
enum Anchor {
    Top,
    Bottom,
    Item { index: usize, clipped: f32 },
}

impl Layout {
    fn max_offset(self) -> f32 {
        let rows = self.count.div_ceil(self.cols);
        let content = rows.saturating_sub(1) as f32 * self.pitch + CARD_HEIGHT;
        (content - self.height).max(0.)
    }

    fn anchor(self, offset: f32) -> Anchor {
        if offset <= 0. || self.max_offset() == 0. {
            return Anchor::Top;
        }
        if offset >= self.max_offset() - 0.5 {
            return Anchor::Bottom;
        }
        let (index, clipped) = self.visible_item(offset);
        Anchor::Item { index, clipped }
    }

    fn visible_item(self, offset: f32) -> (usize, f32) {
        let mut row = (offset / self.pitch).floor() as usize;
        // 顶边落在行间空隙时，保留下方首张可见图片及其上方空隙。
        if offset - row as f32 * self.pitch >= CARD_HEIGHT {
            row += 1;
        }
        (row * self.cols, offset - row as f32 * self.pitch)
    }

    fn offset(self, anchor: Anchor) -> f32 {
        match anchor {
            Anchor::Top => 0.,
            Anchor::Bottom => self.max_offset(),
            Anchor::Item { index, clipped } => {
                let y = (index / self.cols) as f32 * self.pitch + clipped;
                y.clamp(0., self.max_offset())
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Position {
    layout: Layout,
    anchor: Anchor,
    offset: f32,
}

pub(super) fn show_rows(
    ui: &mut Ui,
    id: Id,
    count: usize,
    cols: usize,
    reveal: Option<usize>,
    inserted: Option<crate::project::Insertions>,
    draw: impl FnOnce(&mut Ui, Range<usize>),
) -> ScrollAreaOutput<()> {
    let layout = Layout {
        count,
        cols,
        pitch: CARD_HEIGHT + ui.spacing().item_spacing.y,
        height: ui.available_height(),
    };
    let saved = ui.data_mut(|d| d.get_temp::<Position>(id));
    let previous = saved.filter(|p| p.layout.count == count);
    let target = if let Some(index) = reveal {
        Some(layout.offset(Anchor::Item {
            index,
            clipped: (CARD_HEIGHT - layout.height) / 2.,
        }))
    } else if let (Some(p), Some(insertions)) = (saved, inserted)
        && p.layout.count + insertions.iter().map(|(_, n)| n).sum::<usize>() == count
    {
        // 刷新锚定旧首行。即使之前在底部，末尾追加图片也不跟随新末尾。
        let (mut index, clipped) = p.layout.visible_item(p.offset);
        for (at, n) in insertions {
            if index >= at {
                index += n;
            }
        }
        Some(layout.offset(Anchor::Item { index, clipped }))
    } else {
        previous
            .filter(|p| p.layout != layout)
            .map(|p| layout.offset(p.anchor))
    };
    // 滚动条属于面板，位置按工程和组路径独立记忆。切换路径时清除上一层的惯性。
    let active = ui.make_persistent_id("active-card-list");
    if let Some((last, scrollbar)) = ui.data_mut(|d| d.get_temp::<(Id, Id)>(active))
        && last != id
    {
        let mut state = egui::scroll_area::State::default();
        state.offset.y = saved.map_or(0., |p| p.offset.min(layout.max_offset()));
        state.store(ui.ctx(), scrollbar);
    }
    let mut scroll = ScrollArea::vertical()
        .id_salt("cards")
        .auto_shrink(false)
        .min_scrolled_height(0.);
    if let Some(y) = target {
        scroll = scroll.vertical_scroll_offset(y);
    }
    let output = scroll.show_rows(ui, CARD_HEIGHT, count.div_ceil(cols), draw);
    let offset = output.state.offset.y;

    // 分割线按下和松开都以当时可见位置为准。系统窗口缩放没有统一的结束事件，
    // 只要没有新的输入或滚动就保留原始锚点，避免逐帧按列数取整造成漂移。
    let boundary = ui.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
    let anchor = previous
        .filter(|p| !boundary && reveal.is_none() && offset == target.unwrap_or(p.offset))
        .map_or_else(|| layout.anchor(offset), |p| p.anchor);
    let position = Position {
        layout,
        offset,
        anchor,
    };
    ui.data_mut(|d| {
        d.insert_temp(active, (id, output.id));
        d.insert_temp(id, position);
    });
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, PointerButton, RawInput, Rect, UiBuilder, pos2, vec2};

    fn frame(
        ctx: &Context,
        cols: usize,
        height: f32,
        reveal: Option<usize>,
        events: Vec<Event>,
    ) -> f32 {
        let mut offset = 0.;
        let input = RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| {
            let rect = Rect::from_min_size(pos2(0., 0.), vec2(650., height));
            let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
            child.spacing_mut().item_spacing.y = 4.;
            let result = show_rows(
                &mut child,
                Id::new("cards"),
                121,
                cols,
                reveal,
                None,
                |ui, _| {
                    ui.set_min_width(96. * cols as f32);
                },
            );
            assert_eq!(result.inner_rect.right(), rect.right());
            offset = result.state.offset.y;
        });
        offset
    }

    #[test]
    fn refresh_keeps_the_same_partially_visible_row_across_both_insertions() {
        let ctx = Context::default();
        let show = |n, reveal, inserted| {
            let mut y = 0.;
            let _ = ctx.run_ui(Default::default(), |ui| {
                let rect = Rect::from_min_size(pos2(0., 0.), vec2(650., 232.));
                let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                child.spacing_mut().item_spacing.y = 4.;
                y = show_rows(
                    &mut child,
                    Id::new("pending"),
                    n,
                    5,
                    reveal,
                    inserted,
                    |_, _| {},
                )
                .state
                .offset
                .y;
            });
            y
        };
        let start = show(121, Some(50), None);
        let shifted = show(128, None, Some([(0, 3), (10, 4)]));
        assert_eq!(shifted, start + 116.);
        assert_eq!(show(128, None, None), shifted);
        let bottom = show(128, Some(127), None);
        assert_eq!(show(140, None, Some([(0, 0), (128, 12)])), bottom);
    }

    #[test]
    fn one_scrollbar_restores_separate_offsets_for_each_group() {
        let ctx = Context::default();
        let show = |path, reveal| {
            let mut y = 0.;
            let _ = ctx.run_ui(Default::default(), |ui| {
                let rect = Rect::from_min_size(pos2(0., 0.), vec2(650., 232.));
                let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                y = show_rows(&mut child, Id::new(path), 121, 5, reveal, None, |_, _| {})
                    .state
                    .offset
                    .y;
            });
            y
        };
        let root = show("root", Some(75));
        assert!(root > 0.);
        assert_eq!(show("group", None), 0.);
        let group = show("group", Some(20));
        assert!(group > 0. && group < root);
        assert_eq!(show("root", None), root);
        assert_eq!(show("group", None), group);
    }

    #[test]
    fn keeps_partial_row_through_repeated_reflow_and_stable_frames() {
        let ctx = Context::default();
        // 5 列时定位到第 50 号项（从零计），最上行首项为 45，露出下半张。
        let start = frame(&ctx, 5, 232., Some(50), vec![]);
        assert_eq!(start, 9. * 116. + 56.);
        for cols in [4, 4, 3, 4, 5, 3, 5] {
            let y = frame(&ctx, cols, 232., None, vec![]);
            assert_eq!(y, (45 / cols) as f32 * 116. + 56.);
        }
    }

    #[test]
    fn even_a_small_trackpad_scroll_sets_a_new_anchor() {
        let ctx = Context::default();
        frame(&ctx, 5, 232., Some(50), vec![]);
        let y = frame(&ctx, 4, 232., None, vec![]);
        let events = vec![
            Event::PointerMoved(pos2(40., 40.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -0.25),
                phase: egui::TouchPhase::Move,
                modifiers: Default::default(),
            },
        ];
        let scrolled = frame(&ctx, 4, 232., None, events);
        assert!(scrolled > y);
        assert_eq!(
            frame(&ctx, 5, 232., None, vec![]),
            8. * 116. + 56. + (scrolled - y)
        );
    }

    #[test]
    fn releasing_and_pressing_again_uses_new_first_item() {
        let ctx = Context::default();
        let pointer = |pressed| {
            vec![Event::PointerButton {
                pos: pos2(680., 20.),
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }]
        };
        frame(&ctx, 5, 232., Some(50), vec![]);
        frame(&ctx, 5, 232., None, pointer(true));
        frame(&ctx, 4, 232., None, pointer(false)); // 首项从 45 变为 44
        frame(&ctx, 4, 232., None, pointer(true));
        assert_eq!(frame(&ctx, 5, 232., None, pointer(false)), 8. * 116. + 56.);
    }

    #[test]
    fn top_bottom_and_explicit_reveal_override_resize() {
        let ctx = Context::default();
        assert_eq!(frame(&ctx, 4, 350., None, vec![]), 0.);
        assert_eq!(frame(&ctx, 3, 245., None, vec![]), 0.);
        frame(&ctx, 3, 245., Some(120), vec![]);
        for (cols, height) in [(2, 245.), (2, 380.), (5, 350.), (1, 120.)] {
            let expected = 121usize.div_ceil(cols) as f32 * 116. - 4. - height;
            assert_eq!(frame(&ctx, cols, height, None, vec![]), expected);
        }
        assert_eq!(frame(&ctx, 4, 232., Some(40), vec![]), 10. * 116. - 60.);
        assert_eq!(frame(&ctx, 4, 4000., None, vec![]), 0.);
    }

    #[test]
    fn blank_gap_anchors_next_visible_row_and_short_content_starts_at_top() {
        let layout = Layout {
            count: 100,
            cols: 5,
            pitch: 116.,
            height: 240.,
        };
        let anchor = layout.anchor(2. * 116. + 114.);
        assert_eq!(Layout { cols: 3, ..layout }.offset(anchor), 5. * 116. - 2.);
        let fits = Layout {
            count: 10,
            ..layout
        };
        assert_eq!(layout.offset(fits.anchor(0.)), 0.);
    }
}
