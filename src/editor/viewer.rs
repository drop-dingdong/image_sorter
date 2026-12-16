use super::{
    Board, Lane, Source,
    cache::{Cache, State},
};
use crate::project::Item;
use egui::{Align2, Color32, FontId, Key, Rect, Sense, Ui, Vec2, pos2, vec2};

struct Page {
    file: String,
    group: String,
    // 在进入浏览的层级上，定位到图片或包含它的分组。
    index: usize,
}

fn flatten(items: &[Item], parent: &str, owner: Option<usize>, pages: &mut Vec<Page>) {
    for (i, item) in items.iter().enumerate() {
        let index = owner.unwrap_or(i);
        match item {
            Item::Image { file } => pages.push(Page {
                file: file.clone(),
                group: parent.into(),
                index,
            }),
            Item::Group(g) => flatten(
                &g.children,
                &format!("{parent} / {}", g.name),
                Some(index),
                pages,
            ),
        }
    }
}

#[derive(Default)]
struct Clicks {
    opening: Option<(f64, egui::Pos2)>,
    picture: Option<(f64, egui::Pos2)>,
}

#[derive(Debug, PartialEq)]
enum Action {
    Ignore,
    Zoom,
    Close,
}

impl Clicks {
    fn handle(
        &mut self,
        time: f64,
        pos: egui::Pos2,
        image: Option<Rect>,
        delay: f64,
        distance: f32,
    ) -> Action {
        let same = |(t, p): (f64, egui::Pos2)| time - t < delay && p.distance(pos) < distance;
        if self.opening.take().is_some_and(same) {
            return Action::Ignore;
        }
        let Some(image) = image else {
            return Action::Ignore;
        };
        if !image.contains(pos) {
            return Action::Close;
        }
        if self.picture.take().is_some_and(same) {
            return Action::Zoom;
        }
        self.picture = Some((time, pos));
        Action::Ignore
    }
}

pub struct Viewer {
    clicks: Clicks,
    pages: Vec<Page>,
    lane: Lane,
    at: usize,
    zoom: f32,
    offset: Vec2,
}

impl Viewer {
    pub fn new(b: &Board, Source(lane, i): Source) -> Self {
        let mut pages = vec![];
        if lane == Lane::Ordered {
            let root = if b.path.is_empty() {
                "Ordered"
            } else {
                b.group_name()
            };
            flatten(b.current(), root, None, &mut pages);
        } else {
            let files = if lane == Lane::Pending {
                b.project.pending()
            } else {
                b.project.excluded()
            };
            pages.extend(files.iter().enumerate().map(|(index, file)| Page {
                file: file.clone(),
                group: format!("{lane:?}"),
                index,
            }));
        }
        let at = pages.iter().position(|p| p.index == i).unwrap();
        Self {
            clicks: Clicks::default(),
            pages,
            lane,
            at,
            zoom: 1.,
            offset: Vec2::ZERO,
        }
    }

    pub fn opened(b: &Board, source: Source, ui: &Ui) -> Self {
        let mut viewer = Self::new(b, source);
        viewer.clicks.opening = ui.input(|i| i.pointer.interact_pos().map(|pos| (i.time, pos)));
        viewer
    }

    pub fn focus(&self) -> Source {
        Source(self.lane, self.pages[self.at].index)
    }

    pub fn show(&mut self, ui: &mut Ui, b: &Board, cache: &mut Cache) -> bool {
        let area = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(area, 10., Color32::from_rgb(18, 26, 39));
        if !ui.is_enabled() {
            return false;
        }
        let mut close = ui.input(|i| i.key_pressed(Key::Escape));
        let last = self.pages.len() - 1;
        let old = self.at;
        ui.add_space(10.);
        ui.horizontal(|ui| {
            ui.add_space(12.);
            if ui.button("Close  Esc").clicked() {
                close = true;
            }
            if ui.button("Previous").clicked() || ui.input(|i| i.key_pressed(Key::ArrowLeft)) {
                self.at = self.at.saturating_sub(1);
            }
            if ui.button("Next").clicked() || ui.input(|i| i.key_pressed(Key::ArrowRight)) {
                self.at = (self.at + 1).min(last);
            }
            if ui.input(|i| i.key_pressed(Key::Home)) {
                self.at = 0
            }
            if ui.input(|i| i.key_pressed(Key::End)) {
                self.at = last
            }
            if ui.button("Fit").clicked() || self.at != old {
                self.clicks.picture = None;
                self.zoom = 1.;
                self.offset = Vec2::ZERO;
            }
            ui.colored_label(
                Color32::WHITE,
                format!(
                    "{} / {}     {}",
                    self.at + 1,
                    last + 1,
                    self.pages[self.at].group
                ),
            );
        });
        let page = &self.pages[self.at];
        let frame = area.shrink2(vec2(38., 50.));
        let response = ui.interact(frame, ui.id().with("picture"), Sense::click_and_drag());
        let mut shown = Rect::NOTHING;
        let mut info = page.file.clone();
        let result = if b.missing.contains(&page.file) {
            State::Failed
        } else {
            cache.get(ui.ctx(), &b.dir, &page.file, true)
        };
        if let State::Ready(pic) = result {
            let size = pic.texture.size_vec2();
            let fit = (frame.size() / size).min_elem();
            let scroll = ui.input(|i| i.smooth_scroll_delta().y);
            self.zoom = (self.zoom * (scroll * 0.003).exp()).clamp(1., 16.);
            let extent = size * fit * self.zoom;
            let limit = ((extent - frame.size()) * 0.5).max(Vec2::ZERO);
            self.offset = (self.offset + response.drag_delta()).clamp(-limit, limit);
            shown = Rect::from_center_size(frame.center() + self.offset, extent);
            ui.painter().with_clip_rect(frame).image(
                pic.texture.id(),
                shown,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            info.push_str(&format!(
                "     {} × {}     {:.1}x",
                pic.original[0], pic.original[1], self.zoom
            ));
        } else {
            let msg = if b.missing.contains(&page.file) {
                "Missing"
            } else if matches!(result, State::Loading) {
                "Loading…"
            } else {
                "Unreadable"
            };
            ui.painter().text(
                frame.center(),
                Align2::CENTER_CENTER,
                msg,
                FontId::proportional(20.),
                Color32::WHITE,
            );
        }
        ui.painter().text(
            area.center_bottom() - vec2(0., 15.),
            Align2::CENTER_BOTTOM,
            info,
            FontId::proportional(16.),
            Color32::WHITE,
        );
        let click = ui.input(|i| {
            i.pointer
                .interact_pos()
                .filter(|p| i.pointer.primary_clicked() && area.contains(*p) && p.y >= frame.top())
                .map(|p| (i.time, p))
        });
        if let Some((time, pos)) = click {
            let (delay, distance) = ui.ctx().options(|o| {
                (
                    o.input_options.max_double_click_delay,
                    o.input_options.max_click_dist,
                )
            });
            let bounds = (!matches!(result, State::Loading)).then(|| shown.intersect(frame));
            match self.clicks.handle(time, pos, bounds, delay, distance) {
                Action::Close => close = true,
                Action::Zoom => {
                    if let State::Ready(pic) = result {
                        let fit = (frame.size() / pic.texture.size_vec2()).min_elem();
                        self.zoom = if self.zoom > 1. {
                            1.
                        } else {
                            (1. / fit).clamp(2., 16.)
                        };
                        ui.ctx().request_repaint();
                    }
                }
                Action::Ignore => {}
            }
        }
        for i in [self.at.checked_add(1), self.at.checked_sub(1)]
            .into_iter()
            .flatten()
        {
            if let Some(other) = self.pages.get(i)
                && !b.missing.contains(&other.file)
            {
                cache.get(ui.ctx(), &b.dir, &other.file, true);
            }
        }
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Panel::*;
    #[test]
    fn thumbnail_double_click_neither_zooms_nor_closes() {
        let image = Rect::from_min_max(pos2(100., 100.), pos2(200., 200.));
        let inside = image.center();
        let outside = pos2(30., 120.);
        for pos in [inside, outside] {
            for bounds in [None, Some(image)] {
                let mut clicks = Clicks {
                    opening: Some((0., pos)),
                    picture: None,
                };
                assert_eq!(clicks.handle(0.1, pos, bounds, 0.3, 6.), Action::Ignore);
                assert_eq!(clicks.handle(0.5, outside, None, 0.3, 6.), Action::Ignore);
                assert_eq!(
                    clicks.handle(1., inside, Some(image), 0.3, 6.),
                    Action::Ignore
                );
                assert_eq!(
                    clicks.handle(1.1, inside, Some(image), 0.3, 6.),
                    Action::Zoom
                );
                assert_eq!(
                    clicks.handle(1.5, outside, Some(image), 0.3, 6.),
                    Action::Close
                );
            }
        }
    }

    #[test]
    fn viewer_stays_in_scope_and_locates_group() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        for i in 0..3 {
            b.project.move_item(Pending, 0, Ordered(&[]), i).unwrap();
        }
        b.project.move_item(Pending, 1, Excluded, 0).unwrap();
        b.project.group(&[], 1..3, "inner".into()).unwrap();
        b.project.group(&[], 1..2, "outer".into()).unwrap();
        let mut viewer = Viewer::new(&b, Source(Lane::Ordered, 0));
        assert_eq!(
            viewer
                .pages
                .iter()
                .map(|p| p.file.as_str())
                .collect::<Vec<_>>(),
            ["a.jpg", "b.jpg", "c.jpg"]
        );
        viewer.at = 2;
        assert!(viewer.focus() == Source(Lane::Ordered, 1));
        assert_eq!(viewer.pages[2].group, "Ordered / outer / inner");
        b.path = vec![1, 0];
        assert_eq!(Viewer::new(&b, Source(Lane::Ordered, 1)).pages.len(), 2);
        for lane in [Lane::Pending, Lane::Excluded] {
            assert_eq!(Viewer::new(&b, Source(lane, 0)).pages.len(), 1);
        }
    }
}
