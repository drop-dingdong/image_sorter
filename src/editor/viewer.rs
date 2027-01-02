use super::{
    Board, Lane, Source,
    cache::{Cache, State},
};
use crate::project::Item;
use egui::{Align2, Color32, FontId, Key, Rect, Sense, Ui, Vec2, pos2, vec2};
use std::sync::Arc;

// 同组图片共享显示路径和导航下标，避免逐张复制长组名。
struct PageGroup {
    lane: Lane,
    label: String,
    path: Arc<[usize]>,
}

#[derive(Clone)]
pub(super) struct Page {
    group: Arc<PageGroup>,
    index: usize,
}

impl Page {
    // 预览期间工作区不可编辑，只为实际显示和预读的页面解析文件名。
    pub(super) fn file<'a>(&self, board: &'a Board) -> &'a str {
        self.file_in(&board.project)
    }

    pub(super) fn file_in<'a>(&self, project: &'a crate::project::Project) -> &'a str {
        project
            .file_in(self.lane(), self.parent(), self.index)
            .expect("unchanged preview position")
    }

    fn owner(&self, b: &Board) -> usize {
        let depth = if self.lane() == Lane::Ordered {
            b.path.len()
        } else {
            0
        };
        self.group.path.get(depth).copied().unwrap_or(self.index)
    }

    pub(super) fn lane(&self) -> Lane {
        self.group.lane
    }
    pub(super) fn label(&self) -> &str {
        &self.group.label
    }
    pub(super) fn parent(&self) -> &[usize] {
        &self.group.path
    }
    pub(super) fn position(&self) -> String {
        super::board::position(self.parent().iter().copied().chain([self.index]))
    }

    pub(super) fn locate(&self, b: &mut Board) {
        b.locate(self.lane(), self.parent(), self.index);
    }

    // 查找始终从工程根部开始，包括暂存组。普通面板预览的范围独立决定。
    pub(super) fn all(b: &Board) -> Arc<[Page]> {
        let mut pages: Vec<Page> = Vec::new();
        b.project
            .visit_images(None, |_, position, groups| {
                let group = match pages.last() {
                    Some(prev)
                        if prev.lane() == position.lane
                            && Arc::ptr_eq(&prev.group.path, &position.parent) =>
                    {
                        prev.group.clone()
                    }
                    _ => {
                        let mut label = format!("{:?}", position.lane);
                        for name in groups {
                            label.push_str(" / ");
                            label.push_str(name);
                        }
                        Arc::new(PageGroup {
                            lane: position.lane,
                            path: position.parent,
                            label,
                        })
                    }
                };
                pages.push(Page {
                    group,
                    index: position.index,
                });
                Ok(())
            })
            .expect("validated project");
        pages.into()
    }
}

fn flatten(
    items: &[Item],
    indices: impl Iterator<Item = usize>,
    parent: &Arc<PageGroup>,
    pages: &mut Vec<Page>,
) {
    for index in indices {
        match &items[index] {
            Item::Image { .. } => pages.push(Page {
                group: Arc::clone(parent),
                index,
            }),
            Item::Group(g) => {
                let path = parent.path.iter().copied().chain([index]).collect();
                let child = Arc::new(PageGroup {
                    lane: parent.lane,
                    label: format!("{} / {}", parent.label, g.name),
                    path,
                });
                flatten(&g.children, 0..g.children.len(), &child, pages);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Exit {
    Return,
    Locate,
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

#[derive(PartialEq, Eq)]
enum Scope {
    Panel,
    Selection,
    Search,
}

pub struct Viewer {
    clicks: Clicks,
    pages: Arc<[Page]>,
    scope: Scope,
    at: usize,
    backwards: bool,
    zoom: f32,
    offset: Vec2,
}

impl Viewer {
    pub fn new(b: &Board, Source(lane, i): Source) -> Self {
        let mut viewer = Self::from_indices(b, lane, 0..b.len(lane), Scope::Panel);
        if let Some(view) = &b.album_view
            && b.reference_filter() != Default::default()
        {
            viewer.pages = viewer
                .pages
                .iter()
                .filter(|page| view.matches_file(page.file(b)))
                .cloned()
                .collect();
        }
        viewer.at = viewer.pages.partition_point(|p| p.owner(b) < i);
        viewer
    }

    pub fn selected(b: &Board) -> Option<Self> {
        let lane = b.selection.lane()?;
        if b.selection.len() == 0 {
            return None;
        }
        let viewer = Self::from_indices(b, lane, b.selection.indices(), Scope::Selection);
        (!viewer.pages.is_empty()).then_some(viewer)
    }

    fn from_indices(
        b: &Board,
        lane: Lane,
        indices: impl ExactSizeIterator<Item = usize>,
        scope: Scope,
    ) -> Self {
        let root = Arc::new(PageGroup {
            lane,
            label: if lane == Lane::Ordered && !b.path.is_empty() {
                b.group_name().to_owned()
            } else {
                format!("{lane:?}")
            },
            path: if lane == Lane::Ordered {
                b.path.as_slice().into()
            } else {
                Arc::default()
            },
        });
        let mut pages = Vec::with_capacity(indices.len());
        // 在当前层按原始索引取卡片，只展开本次浏览范围内的组。
        if lane == Lane::Ordered {
            flatten(b.current(), indices, &root, &mut pages);
        } else {
            // Pending 暂存组只显示封面。保留原始下标，以便退出时定位到正确卡片。
            pages.extend(indices.filter_map(|index| {
                let super::Tile::File(_) = b.tile(Source(lane, index)) else {
                    return None;
                };
                Some(Page {
                    group: Arc::clone(&root),
                    index,
                })
            }));
        }
        Self::from_pages(pages.into(), 0, scope)
    }

    fn from_pages(pages: Arc<[Page]>, at: usize, scope: Scope) -> Self {
        Self {
            clicks: Clicks::default(),
            pages,
            scope,
            at,
            backwards: false,
            zoom: 1.,
            offset: Vec2::ZERO,
        }
    }

    pub(super) fn results(pages: Arc<[Page]>, at: usize, ui: &Ui) -> Self {
        let mut viewer = Self::from_pages(pages, at, Scope::Search);
        viewer.clicks.opening = ui.input(|i| i.pointer.interact_pos().map(|pos| (i.time, pos)));
        viewer
    }

    pub(super) fn position(&self) -> usize {
        self.at
    }

    pub fn opened(b: &Board, source: Source, ui: &Ui) -> Self {
        let mut viewer = Self::new(b, source);
        viewer.clicks.opening = ui.input(|i| i.pointer.interact_pos().map(|pos| (i.time, pos)));
        viewer
    }

    pub fn finish(&self, b: &mut Board, exit: Exit) {
        let page = &self.pages[self.at];
        match exit {
            Exit::Return if self.scope == Scope::Search => (),
            Exit::Return => {
                b.focus = Some(Source(page.lane(), page.owner(b)));
                b.reveal = true;
            }
            Exit::Locate => page.locate(b),
        }
    }

    fn neighbors<'a>(&self, b: &'a Board) -> [Option<&'a str>; 2] {
        let mut adjacent = [self.at.checked_add(1), self.at.checked_sub(1)];
        if self.backwards {
            adjacent.reverse();
        }
        adjacent.map(|index| {
            self.pages
                .get(index?)
                .map(|p| p.file(b))
                .filter(|f| !b.missing.contains(*f))
        })
    }

    pub fn show(&mut self, ui: &mut Ui, b: &Board, cache: &mut Cache) -> Option<Exit> {
        let area = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(area, 10., Color32::from_rgb(18, 26, 39));
        if !ui.is_enabled() {
            return None;
        }
        let mut exit = ui
            .input(|i| i.key_pressed(Key::Escape))
            .then_some(Exit::Return);
        let last = self.pages.len() - 1;
        let old = self.at;
        ui.add_space(10.);
        ui.horizontal(|ui| {
            ui.add_space(12.);
            let search = self.scope == Scope::Search;
            if ui
                .button(if search { "Results  Esc" } else { "Close  Esc" })
                .clicked()
            {
                exit = Some(Exit::Return);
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
            let fit = ui
                .button("Fit to window")
                .on_hover_text("Center the entire image and reset zoom to 1.0× the fitted size.");
            if fit.clicked() || self.at != old {
                self.clicks.picture = None;
                self.zoom = 1.;
                self.offset = Vec2::ZERO;
            }
            let page = &self.pages[self.at];
            if (search || page.lane() == Lane::Ordered && page.parent().len() > b.path.len())
                && ui
                    .button(if search { "Locate" } else { "Show in group" })
                    .on_hover_text(
                        "Return to the workspace and highlight this image or its Pending group.",
                    )
                    .clicked()
            {
                exit = Some(Exit::Locate);
            }
            let scope = match self.scope {
                Scope::Selection => "Selection   ",
                Scope::Search => "Results   ",
                Scope::Panel => "",
            };
            let location = format!("{}   {}", page.position(), page.label());
            let position = format!("{scope}{} / {}     {location}", self.at + 1, last + 1);
            let label = egui::RichText::new(position).color(Color32::WHITE);
            ui.add(egui::Label::new(label).truncate())
                .on_hover_text(location);
        });
        let page = &self.pages[self.at];
        let frame = area.shrink2(vec2(38., 50.));
        let response = ui.interact(frame, ui.id().with("picture"), Sense::click_and_drag());
        let mut shown = Rect::NOTHING;
        let file = page.file(b);
        let mut info = file.to_owned();
        if self.at != old {
            self.backwards = self.at < old;
        }
        let neighbors = self.neighbors(b);
        let result = cache.viewer(ui.ctx(), &b.dir, file, b.missing.contains(file), neighbors);
        if let State::Ready(pic) | State::Loading(Some(pic)) = result {
            // 始终使用原始宽高比，缩略图换成大图时避免舍入导致的位置跳动。
            let size = vec2(pic.original[0] as f32, pic.original[1] as f32);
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
            if matches!(result, State::Loading(_)) {
                info = format!("Loading…     {info}");
            }
        } else {
            let msg = match result {
                State::Failed(error) => error.detail(),
                _ => "Loading…",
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
            let bounds = (!matches!(result, State::Loading(None))).then(|| shown.intersect(frame));
            match self.clicks.handle(time, pos, bounds, delay, distance) {
                Action::Close => exit = Some(Exit::Return),
                Action::Zoom => {
                    if let State::Ready(pic) | State::Loading(Some(pic)) = result {
                        let size = vec2(pic.original[0] as f32, pic.original[1] as f32);
                        let fit = (frame.size() / size).min_elem();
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
        exit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Target, Tile};
    use crate::project::Panel::*;
    #[test]
    fn prefetch_respects_direction_selection_missing_and_boundaries() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.selection.replace(Lane::Pending, [0, 2, 3]);
        let mut v = Viewer::selected(&b).unwrap();
        assert_eq!(v.neighbors(&b), [Some("c.jpg"), None]);
        v.at = 1;
        assert_eq!(v.neighbors(&b), [Some("d.jpg"), Some("a.jpg")]);
        v.backwards = true;
        assert_eq!(v.neighbors(&b), [Some("a.jpg"), Some("d.jpg")]);
        b.missing.insert("a.jpg".into());
        assert_eq!(v.neighbors(&b), [None, Some("d.jpg")]);
        v.at = 2;
        assert_eq!(v.neighbors(&b), [Some("c.jpg"), None]);
    }

    #[test]
    fn selection_preview_expands_only_selected_groups_and_keeps_real_locations() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg", "f.jpg"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.project
            .move_items(Pending, &[0, 1, 2, 3, 4, 5], Ordered(&[]), 0)
            .unwrap();
        b.project.group(&[], 2..4, "inner".into()).unwrap();
        b.project.group(&[], 1..3, "selected".into()).unwrap();
        b.project.group(&[], 0..1, "skip".into()).unwrap();
        b.project.group(&[], 0..4, "outer".into()).unwrap();
        b.path.push(0);
        b.save().unwrap();
        let lane = Lane::Ordered;
        b.selection.click(Source(lane, 3), false, true);
        b.selection.click(Source(lane, 1), false, true);
        b.focus = Some(Source(lane, 2));
        let mut v = Viewer::selected(&b).unwrap();
        assert!(v.scope == Scope::Selection && v.at == 0);
        assert_eq!(
            v.pages.iter().map(|p| p.file(&b)).collect::<Vec<_>>(),
            ["b.jpg", "c.jpg", "d.jpg", "f.jpg"]
        );
        assert!(Arc::ptr_eq(&v.pages[1].group, &v.pages[2].group));
        assert_eq!(v.pages[2].group.label, "outer / selected / inner");
        v.at = 2;
        v.finish(&mut b, Exit::Return);
        assert_eq!(b.path, [0]);
        assert!(b.focus == Some(Source(lane, 1)));
        assert_eq!(b.selection.items_for(Source(lane, 3)), [1, 3]);
        let all = Viewer::new(&b, Source(lane, 2));
        assert!(all.scope == Scope::Panel);
        assert_eq!(all.pages.len(), 6);
        assert_eq!(all.pages[all.at].file(&b), "e.jpg");
        v.finish(&mut b, Exit::Locate);
        assert_eq!(b.path, [0, 1, 1]);
        assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("d.jpg")));
        assert_eq!(b.selection.len(), 0);
        assert!(!b.order_dirty && !b.can_step(false));
    }

    #[test]
    fn pending_and_excluded_preview_preserve_selection_and_redo() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.selection.replace(Lane::Pending, []);
        assert!(Viewer::selected(&b).is_none());
        b.selection.replace(Lane::Pending, 0..4);
        b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
            .unwrap();
        for lane in [Lane::Excluded, Lane::Pending] {
            b.selection.replace(lane, [1, 3]);
            let mut v = Viewer::selected(&b).unwrap();
            assert_eq!(v.pages.len(), 2);
            assert_eq!(v.pages[0].file(&b), "b.jpg");
            v.at = 1;
            v.finish(&mut b, Exit::Return);
            assert!(b.focus == Some(Source(lane, 3)));
            assert_eq!(b.selection.items_for(Source(lane, 1)), [1, 3]);
            if lane == Lane::Excluded {
                b.step(false);
            }
        }
        assert!(b.can_step(true) && !b.can_step(false));
        b.step(true);
        assert_eq!(b.selection.len(), 4);
        assert_eq!(b.selection.lane(), Some(Lane::Excluded));
    }

    #[test]
    fn pending_previews_skip_whole_groups_and_retain_card_indices() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.project
            .move_items(Pending, &[1, 2], Ordered(&[]), 0)
            .unwrap();
        b.project.group(&[], 0..2, "G".into()).unwrap();
        b.project.move_item(Ordered(&[]), 0, Pending, 1).unwrap();
        b.selection.replace(Lane::Pending, [1]);
        assert!(Viewer::selected(&b).is_none());
        let v = Viewer::new(&b, Source(Lane::Pending, 2));
        assert_eq!(v.pages.len(), 2);
        assert_eq!(v.at, 1);
        b.selection.replace(Lane::Pending, [1, 2]);
        let v = Viewer::selected(&b).unwrap();
        assert_eq!(v.pages.len(), 1);
        assert_eq!(v.pages[0].file(&b), "d.jpg");
        v.finish(&mut b, Exit::Return);
        assert!(b.focus == Some(Source(Lane::Pending, 2)));
        assert_eq!(b.selection.len(), 2);
        assert!(b.path.is_empty());
    }

    #[test]
    fn large_pending_preview_handles_sparse_and_full_selections() {
        let dir = tempfile::tempdir().unwrap();
        let files = (0..10_000).map(|i| format!("{i}.jpg")).collect::<Vec<_>>();
        let record = serde_json::json!({"version":1,"ordered":[],"pending":files,"excluded":[]});
        std::fs::write(dir.path().join(crate::project::RECORD), record.to_string()).unwrap();
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.selection.replace(Lane::Pending, [123, 9999]);
        let sparse = Viewer::selected(&b).unwrap();
        assert_eq!(sparse.pages.len(), 2);
        assert_eq!(sparse.pages[1].file(&b), "9999.jpg");
        b.selection.replace(Lane::Pending, 0..10_000);
        let all = Viewer::selected(&b).unwrap();
        assert_eq!(all.pages.len(), 10_000);
        assert!(Arc::ptr_eq(&all.pages[0].group, &all.pages[9999].group));
        assert_eq!(all.pages[9999].owner(&b), 9999);
    }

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
    fn locate_uses_relative_indices_for_same_named_groups_inside_a_group() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "b.jpg", "c.jpg"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        for i in 0..3 {
            b.project.move_item(Pending, 0, Ordered(&[]), i).unwrap();
        }
        b.project.group(&[], 0..3, "outer".into()).unwrap();
        for i in 1..=2 {
            b.project.group(&[0], i..i + 1, "same".into()).unwrap();
        }
        b.path.push(0);
        b.save().unwrap();
        let mut viewer = Viewer::new(&b, Source(Lane::Ordered, 0));
        viewer.at = 2;
        viewer.finish(&mut b, Exit::Locate);
        assert_eq!(b.path, [0, 2]);
        assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("c.jpg")));
        assert!(!b.order_dirty && !b.can_step(false));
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
            viewer.pages.iter().map(|p| p.file(&b)).collect::<Vec<_>>(),
            ["a.jpg", "b.jpg", "c.jpg"]
        );
        viewer.at = 2;
        assert_eq!(viewer.pages[2].group.label, "Ordered / outer / inner");
        b.selection.replace(Lane::Ordered, [0]);
        viewer.finish(&mut b, Exit::Return);
        assert!(b.selection.contains(Source(Lane::Ordered, 0)));
        assert!(!b.selection.contains(Source(Lane::Ordered, 1)));
        assert!(b.path.is_empty());
        assert!(b.focus == Some(Source(Lane::Ordered, 1)));
        viewer.finish(&mut b, Exit::Locate);
        assert_eq!(b.selection.len(), 0);
        assert_eq!(b.path, [1, 0]);
        assert!(b.focus == Some(Source(Lane::Ordered, 1)) && b.reveal);
        assert!(matches!(b.tile(b.focus.unwrap()), Tile::File("c.jpg")));
        assert!(!b.can_step(false));
        assert_eq!(Viewer::new(&b, Source(Lane::Ordered, 1)).pages.len(), 2);
        for lane in [Lane::Pending, Lane::Excluded] {
            assert_eq!(Viewer::new(&b, Source(lane, 0)).pages.len(), 1);
        }
    }
}
