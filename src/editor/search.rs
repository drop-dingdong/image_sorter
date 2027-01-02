//! 查找期间只读工程。结果和预览共享页面序列，定位时才修改工作区导航。
mod formats;
use super::projects::album_view::ReferenceFilter;
use super::{
    Board, Editor, Lane,
    cache::Cache,
    cards, scroll,
    viewer::{Exit, Page, Viewer},
};
use egui::{Color32, Key, Modifiers, Rect, Sense, Ui, vec2};
use formats::{Format, Headers};
use std::sync::Arc;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Scope {
    #[default]
    All,
    Panel(Lane),
    CurrentGroup,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Status {
    #[default]
    All,
    Present,
    New,
    Missing,
}

#[derive(Default, PartialEq, Eq, Clone)]
struct Filter {
    query: String,
    scope: Scope,
    status: Status,
    references: ReferenceFilter,
    format: Format,
    by_header: bool,
}

impl Filter {
    fn matches(&self, page: &Page, b: &Board, query: &str, headers: &Headers) -> bool {
        let in_scope = match self.scope {
            Scope::All => true,
            Scope::Panel(lane) => page.lane() == lane,
            Scope::CurrentGroup => {
                page.lane() == Lane::Ordered && page.parent().starts_with(&b.path)
            }
        };
        if !in_scope {
            return false;
        }
        let file = page.file(b);
        if self.references != ReferenceFilter::All
            && !b
                .album_view
                .as_ref()
                .is_some_and(|view| self.references.matches(view.file(file)))
        {
            return false;
        }
        let missing = b.missing.contains(file);
        let status = match self.status {
            Status::All => true,
            Status::Present => !missing,
            Status::New => b.new_files.contains(file),
            Status::Missing => missing,
        };
        if !status {
            return false;
        }
        let checked = if self.by_header {
            headers.result.as_ref()
        } else {
            None
        };
        if !self.format.matches(file, missing, checked) {
            return false;
        }
        query.is_empty()
            || file.to_lowercase().contains(query)
            || page
                .label()
                .split_once(" / ")
                .is_some_and(|(_, groups)| groups.to_lowercase().contains(query))
    }
}

pub(super) struct Search {
    all: Arc<[Page]>,
    results: Arc<[Page]>,
    filter: Filter,
    headers: Headers,
    focus_input: bool,
    viewed: Option<usize>,
    reveal: Option<usize>,
    viewer: Option<Viewer>,
}

enum Action {
    Close,
    Locate(usize),
    Preview(usize),
}

impl Search {
    pub fn new(b: &Board) -> Self {
        let all = Page::all(b);
        let mut search = Self {
            results: all.clone(),
            all,
            filter: Filter::default(),
            headers: Headers::default(),
            focus_input: true,
            viewed: None,
            reveal: Some(0),
            viewer: None,
        };
        search.filter.references = b.reference_filter();
        if search.filter.references != ReferenceFilter::All {
            search.filter(b);
        }
        search
    }

    fn filter(&mut self, b: &Board) {
        let query = self.filter.query.trim().to_lowercase();
        self.results = if self.filter.scope == Scope::All
            && self.filter.status == Status::All
            && self.filter.references == ReferenceFilter::All
            && self.filter.format == Format::All
            && query.is_empty()
        {
            self.all.clone()
        } else {
            self.all
                .iter()
                .filter(|p| self.filter.matches(p, b, &query, &self.headers))
                .cloned()
                .collect()
        };
        self.viewed = None;
        self.reveal = Some(0);
    }

    fn controls(&mut self, ui: &mut Ui, b: &Board) -> Option<Action> {
        let old = self.filter.clone();
        let popup = egui::Popup::is_any_open(ui.ctx());
        let keys = ui.is_enabled() && !popup;
        let mut close = keys && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut preview = false;
        ui.horizontal(|ui| {
            ui.heading("Find images");
            let input = ui.add(
                egui::TextEdit::singleline(&mut self.filter.query)
                    .desired_width((ui.available_width() - 280.).clamp(180., 560.))
                    .hint_text("File name, relative path or group"),
            );
            preview = keys && input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if std::mem::take(&mut self.focus_input)
                || keys && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F))
            {
                input.request_focus();
            }
            if ui.button("Reset").clicked() {
                self.filter = Filter::default();
                self.headers.error = None;
                input.request_focus();
            }
            close |= ui.button("Close  Esc").clicked();
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.filter.scope, Scope::All, "All");
            for lane in [Lane::Ordered, Lane::Pending, Lane::Excluded] {
                ui.selectable_value(
                    &mut self.filter.scope,
                    Scope::Panel(lane),
                    format!("{lane:?}"),
                );
            }
            if !b.path.is_empty() {
                ui.selectable_value(&mut self.filter.scope, Scope::CurrentGroup, "Current group")
                    .on_hover_text(format!(
                        "{}  ·  {}",
                        super::board::position(b.path.iter().copied()),
                        b.group_names().collect::<Vec<_>>().join(" / ")
                    ));
            }
            ui.separator();
            let statuses = [
                (Status::All, "All statuses"),
                (Status::Present, "Present"),
                (Status::New, "New"),
                (Status::Missing, "Missing"),
            ];
            let label = statuses
                .iter()
                .find(|(s, _)| *s == self.filter.status)
                .unwrap()
                .1;
            egui::ComboBox::from_id_salt("search-status")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for (value, label) in statuses {
                        ui.selectable_value(&mut self.filter.status, value, label);
                    }
                });
            self.filter.format.controls(ui, &mut self.filter.by_header);
            if let Some(view) = b.album_view.as_ref().filter(|v| v.ready()) {
                ui.separator();
                ui.label(super::cards::short_name(ui, view.album_name(), 120.))
                    .on_hover_text(view.album_name());
                self.filter.references.menu(ui);
            }
        });
        let was_busy = self.headers.busy();
        self.headers
            .update(b, &self.all, &mut self.filter.by_header);
        if self.headers.busy() && !self.headers.waiting(ui) {
            ui.separator();
            if self.headers.progress(ui, self.all.len()) {
                self.filter.by_header = false;
                self.filter.format.extension_only();
                self.filter(b);
                ui.ctx().request_repaint();
            }
            return close.then_some(Action::Close);
        }
        if !self.filter.by_header {
            self.filter.format.extension_only();
        }
        if let Some(message) = &self.headers.error {
            ui.colored_label(Color32::DARK_RED, format!("Header check failed: {message}"));
        }
        if !self.headers.busy() && (was_busy || old != self.filter) {
            self.filter(b);
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} / {} images",
                self.results.len(),
                self.all.len()
            ));
            preview |= ui
                .add_enabled(
                    !self.results.is_empty(),
                    egui::Button::new("Preview results"),
                )
                .on_hover_text(
                    "Start with the first match. You can also press Enter in the search field.",
                )
                .clicked();
            ui.label("Click a thumbnail to preview. Locate returns to the workspace.");
        });
        if close {
            Some(Action::Close)
        } else if preview && !self.headers.busy() && !self.results.is_empty() {
            Some(Action::Preview(0))
        } else {
            None
        }
    }

    fn grid(&mut self, ui: &mut Ui, b: &Board, cache: &mut Cache, hover: bool) -> Option<Action> {
        let n = self.results.len();
        if n == 0 {
            ui.add_space(40.);
            ui.vertical_centered(|ui| {
                ui.heading("No matches");
                ui.label("Try another name or reset the filters.");
            });
            return None;
        }
        let bar = ui.spacing().scroll;
        let width = ui.available_width() - (bar.bar_width + 2.).max(bar.allocated_width());
        let gap = ui.spacing().item_spacing.x;
        let cols = (((width + gap) / (300. + gap)).floor() as usize).max(1);
        let card = (width + gap) / cols as f32 - gap;
        let id = ui.make_persistent_id("results");
        let mut action = None;
        scroll::show_rows(ui, id, n, cols, self.reveal.take(), None, |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    for i in row * cols..((row + 1) * cols).min(n) {
                        if let Some(clicked) = self.card(ui, b, cache, hover, card, i) {
                            action = Some(clicked);
                        }
                    }
                });
            }
        });
        action
    }

    fn card(
        &self,
        ui: &mut Ui,
        b: &Board,
        cache: &mut Cache,
        hover: bool,
        card: f32,
        i: usize,
    ) -> Option<Action> {
        let page = &self.results[i];
        let mut action = None;
        let file = page.file(b);
        let (rect, response) =
            ui.allocate_exact_size(vec2(card, scroll::CARD_HEIGHT), Sense::click());
        let fill = if self.viewed == Some(i) {
            Color32::from_rgb(220, 236, 255)
        } else if response.hovered() {
            Color32::from_rgb(232, 240, 250)
        } else {
            Color32::WHITE
        };
        ui.painter().rect_filled(rect, 6., fill);
        if self.viewed == Some(i) {
            ui.painter().rect_stroke(
                rect,
                6.,
                (1.5, Color32::from_rgb(25, 96, 163)),
                egui::StrokeKind::Inside,
            );
        }
        let image = Rect::from_min_size(rect.min + vec2(8., 8.), vec2(96., 96.));
        let detail = cards::picture(ui, b, cache, file, image);
        let (folder, name) = file.rsplit_once('/').unwrap_or((".", file));
        let location = format!("{}  ·  {}", page.position(), page.label());
        let area = rect.shrink(8.).with_min_x(image.right() + 10.);
        let mut text = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        text.set_clip_rect(text.clip_rect().intersect(area));
        let name = cards::short_name(&text, name, area.width() - 4.);
        text.add(
            egui::Label::new(egui::RichText::new(name).size(14.).strong())
                .truncate()
                .selectable(false),
        );
        text.add(egui::Label::new(folder).truncate().selectable(false));
        text.add(egui::Label::new(&location).truncate().selectable(false));
        text.horizontal(|ui| {
            let help = if page.lane() == Lane::Pending && !page.parent().is_empty() {
                "Highlight the outermost Pending group."
            } else {
                "Highlight this image in its panel."
            };
            if ui.button("Locate").on_hover_text(help).clicked() {
                action = Some(Action::Locate(i));
            }
            if self.filter.by_header
                && let Some(label) = self.headers.note(file)
            {
                ui.add(
                    egui::Label::new(egui::RichText::new(label).color(Color32::DARK_RED))
                        .selectable(false),
                )
                .on_hover_text(
                    "File header disagrees with the extension or could not be identified.",
                );
            }
            if b.new_files.contains(file) {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new("NEW").color(Color32::from_rgb(0, 115, 91)),
                    )
                    .selectable(false),
                );
            }
        });
        if response.clicked() {
            action = Some(Action::Preview(i));
        }
        response.on_hover_ui(|ui| {
            let info = match detail {
                Some(note) => format!("{location}\n{note}"),
                None => location,
            };
            cards::file_hover(ui, b, cache, file, Some(&info), hover, |_| {});
        });
        action
    }

    fn show(&mut self, ui: &mut Ui, b: &Board, cache: &mut Cache, hover: bool) -> Option<Action> {
        if let Some(viewer) = &mut self.viewer {
            let exit = viewer.show(ui, b, cache)?;
            cache.leave_viewer();
            let i = viewer.position();
            self.viewer = None;
            if exit == Exit::Locate {
                return Some(Action::Locate(i));
            }
            self.viewed = Some(i);
            self.reveal = Some(i);
            ui.ctx().request_repaint();
            return None;
        }
        let action = self.controls(ui, b);
        // 等待期间继续显示上次完整结果。新一轮结果就绪后才允许预览和定位。
        if self.headers.busy() {
            super::lock_workspace(ui);
        }
        let action = action.or(self.grid(ui, b, cache, hover));
        if let Some(Action::Preview(i)) = action {
            self.viewer = Some(Viewer::results(self.results.clone(), i, ui));
            ui.ctx().request_repaint();
            return None;
        }
        action
    }
}

impl Editor {
    pub(super) fn search_screen(&mut self, ui: &mut Ui) {
        let (Some(search), Some(b)) = (&mut self.search, &mut self.board) else {
            return;
        };
        let action = ui
            .push_id("find-images", |ui| {
                search.show(ui, b, &mut self.cache, self.prefs.hover_preview)
            })
            .inner;
        let Some(action) = action else { return };
        if let Action::Locate(i) = action {
            let page = &search.results[i];
            page.locate(b);
            if page.lane() == Lane::Excluded {
                self.prefs.collapsed = false;
            }
            self.message = format!("Located · {}", page.file(b));
        }
        self.search = None;
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Source, Target, Tile};
    use crate::project::{RECORD, ScanOptions};
    use egui::{Context, Event, PointerButton, Pos2, RawInput, Shape};
    use std::fs;

    fn fixture() -> (tempfile::TempDir, Board) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for folder in ["A", "B"] {
            fs::create_dir(root.join(folder)).unwrap();
        }
        for f in [
            "A/first.jpg",
            "B/first.jpg",
            "third.JPEG",
            "last.tif",
            "hidden.TIFF",
        ] {
            fs::write(root.join(f), []).unwrap();
        }
        let record = serde_json::json!({
            "version":4, "recursion":ScanOptions{depth:1,..Default::default()},
            "ordered":[
                {"type":"group","name":"Travel","children":[{"type":"image","file":"A/first.jpg"}]},
                {"type":"group","name":"Travel","children":[
                    {"type":"group","name":"夏日","children":[{"type":"image","file":"B/first.jpg"}]},
                    {"type":"image","file":"gone.png"}
                ]}
            ],
            "pending":[
                {"type":"image","file":"third.JPEG"},
                {"type":"group","name":"Staged","children":[
                    {"type":"group","name":"夏日","children":[{"type":"image","file":"last.tif"}]}
                ]}
            ],
            "excluded":["hidden.TIFF"]
        });
        fs::write(root.join(RECORD), record.to_string()).unwrap();
        let mut b = Board::open(root.into(), Default::default()).unwrap();
        b.path = vec![1];
        b.selection.replace(Lane::Ordered, [0]);
        b.focus = Some(Source(Lane::Ordered, 1));
        (dir, b)
    }

    fn files<'a>(s: &Search, b: &'a Board) -> Vec<&'a str> {
        s.results.iter().map(|p| p.file(b)).collect()
    }

    #[test]
    fn search_combines_scope_group_path_extension_and_file_status_in_project_order() {
        let (dir, mut b) = fixture();
        fs::write(dir.path().join("fresh.png"), []).unwrap();
        b.refresh(Default::default()).unwrap();
        let mut s = Search::new(&b);
        assert!(Arc::ptr_eq(&s.all, &s.results));
        assert_eq!(
            files(&s, &b),
            [
                "A/first.jpg",
                "B/first.jpg",
                "gone.png",
                "third.JPEG",
                "last.tif",
                "fresh.png",
                "hidden.TIFF"
            ]
        );
        s.filter.query = " FIRST.JpG ".into();
        s.filter(&b);
        assert_eq!(files(&s, &b), ["A/first.jpg", "B/first.jpg"]);
        s.filter.scope = Scope::CurrentGroup;
        s.filter(&b);
        assert_eq!(files(&s, &b), ["B/first.jpg"]);
        s.filter.scope = Scope::All;
        s.filter.query = "b/FiR".into();
        s.filter(&b);
        assert_eq!(files(&s, &b), ["B/first.jpg"]);
        s.filter.query = "夏日".into();
        s.filter(&b);
        assert_eq!(files(&s, &b), ["B/first.jpg", "last.tif"]);
        s.filter.scope = Scope::Panel(Lane::Pending);
        s.filter(&b);
        assert_eq!(files(&s, &b), ["last.tif"]);
        s.filter = Filter {
            format: Format::Image(image::ImageFormat::Jpeg),
            ..Default::default()
        };
        s.filter(&b);
        assert_eq!(files(&s, &b), ["A/first.jpg", "B/first.jpg", "third.JPEG"]);
        s.filter.format = Format::Image(image::ImageFormat::Tiff);
        s.filter(&b);
        assert_eq!(files(&s, &b), ["last.tif", "hidden.TIFF"]);
        s.filter = Filter {
            status: Status::Missing,
            ..Default::default()
        };
        s.filter(&b);
        assert_eq!(files(&s, &b), ["gone.png"]);
        s.filter.status = Status::New;
        s.filter(&b);
        assert_eq!(files(&s, &b), ["fresh.png"]);
        s.filter.status = Status::Present;
        s.filter.query = "travel".into();
        s.filter(&b);
        assert_eq!(files(&s, &b), ["A/first.jpg", "B/first.jpg"]);
        s.filter.query = "does not exist".into();
        s.filter(&b);
        assert!(s.results.is_empty());
    }

    #[test]
    fn absolute_location_handles_duplicate_names_and_nested_pending_without_editing() {
        let (_dir, mut b) = fixture();
        let s = Search::new(&b);
        let old = b.project.clone();
        assert_eq!(s.results[0].position(), "#1.1");
        assert_eq!(s.results[1].position(), "#2.1.1");
        assert_eq!(s.results[4].position(), "#2.1.1");
        assert_ne!(s.results[1].lane(), s.results[4].lane());
        s.results[1].locate(&mut b);
        assert_eq!(b.path, [1, 0]);
        assert!(matches!(
            b.tile(b.focus.unwrap()),
            Tile::File("B/first.jpg")
        ));
        s.results[0].locate(&mut b);
        assert_eq!(b.path, [0]);
        assert!(matches!(
            b.tile(b.focus.unwrap()),
            Tile::File("A/first.jpg")
        ));
        s.results[4].locate(&mut b);
        assert_eq!(b.path, [0]);
        assert!(b.focus == Some(Source(Lane::Pending, 1)) && b.reveal);
        assert!(matches!(b.tile(b.focus.unwrap()),Tile::Folder(g) if g.name=="Staged"));
        assert_eq!(b.selection.len(), 0);
        assert!(b.project == old && !b.order_dirty && !b.can_step(false));
    }

    fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
        [true, false]
            .into_iter()
            .map(|pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            })
            .collect()
    }

    fn frame(ctx: &Context, e: &mut Editor, events: Vec<Event>) -> Vec<(String, Rect)> {
        let out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 540.))),
                events,
                ..Default::default()
            },
            |ui| {
                e.cache.receive(ui.ctx());
                if e.search.is_some() {
                    e.search_screen(ui);
                } else {
                    e.header(ui, &mut crate::editor::view::Actions::default());
                }
            },
        );
        out.shapes
            .into_iter()
            .filter_map(|s| {
                let Shape::Text(t) = s.shape else { return None };
                Some((
                    t.galley.text().to_owned(),
                    Rect::from_min_size(t.pos, t.galley.size()),
                ))
            })
            .collect()
    }

    fn click(ctx: &Context, e: &mut Editor, text: &str, index: usize) {
        let labels = frame(ctx, e, vec![]);
        let pos = labels
            .iter()
            .filter(|(t, _)| t == text)
            .nth(index)
            .unwrap_or_else(|| panic!("{text} in {labels:?}"))
            .1
            .center();
        assert!(pos.x < 800. && pos.y < 540.);
        for pressed in [true, false] {
            frame(
                ctx,
                e,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    }

    #[test]
    fn ctrl_f_preview_only_matches_escape_preserves_editing_state_and_redo() {
        let (_dir, mut b) = fixture();
        b.place(Source(Lane::Pending, 0), Target::Gap(Lane::Excluded, 0))
            .unwrap();
        b.step(false);
        let old = b.project.clone();
        let mut e = Editor {
            board: Some(b),
            ..Default::default()
        };
        let ctx = Context::default();
        frame(&ctx, &mut e, key(Key::F, Modifiers::COMMAND));
        frame(&ctx, &mut e, vec![]);
        frame(&ctx, &mut e, vec![Event::Text("夏日".into())]);
        assert_eq!(e.search.as_ref().unwrap().results.len(), 2);
        frame(&ctx, &mut e, key(Key::Enter, Modifiers::NONE));
        for (k, i) in [
            (Key::ArrowRight, 1),
            (Key::ArrowRight, 1),
            (Key::Home, 0),
            (Key::End, 1),
        ] {
            frame(&ctx, &mut e, key(k, Modifiers::NONE));
            assert_eq!(
                e.search
                    .as_ref()
                    .unwrap()
                    .viewer
                    .as_ref()
                    .unwrap()
                    .position(),
                i
            );
        }
        frame(&ctx, &mut e, key(Key::Escape, Modifiers::NONE));
        let s = e.search.as_ref().unwrap();
        assert!(s.viewer.is_none());
        assert_eq!(s.viewed, Some(1));
        assert_eq!(s.filter.query, "夏日");
        frame(&ctx, &mut e, key(Key::Z, Modifiers::COMMAND));
        frame(&ctx, &mut e, key(Key::Escape, Modifiers::NONE));
        assert!(e.search.is_none());
        let b = e.board.unwrap();
        assert!(b.can_step(true) && !b.can_step(false) && !b.order_dirty && old == b.project);
        assert_eq!(b.path, [1]);
        assert!(b.focus == Some(Source(Lane::Ordered, 1)));
        assert!(b.selection.contains(Source(Lane::Ordered, 0)));
    }

    #[test]
    fn file_header_mode_is_opt_in_handles_renames_and_preserves_state() {
        use image::{DynamicImage, ImageFormat};
        let (dir, b) = fixture();
        let root = dir.path();
        let img = DynamicImage::new_rgb8(32, 16);
        for (file, format) in [
            ("A/first.jpg", ImageFormat::WebP),
            ("B/first.jpg", ImageFormat::Jpeg),
            ("third.JPEG", ImageFormat::Jpeg),
            ("last.tif", ImageFormat::Png),
        ] {
            img.save_with_format(root.join(file), format).unwrap();
        }
        let old = b.project.clone();
        let mut e = Editor {
            search: Some(Search::new(&b)),
            board: Some(b),
            ..Default::default()
        };
        let ctx = Context::default();
        let s = e.search.as_mut().unwrap();
        s.filter.format = Format::Image(ImageFormat::Jpeg);
        s.filter(e.board.as_ref().unwrap());
        assert_eq!(
            files(s, e.board.as_ref().unwrap()),
            ["A/first.jpg", "B/first.jpg", "third.JPEG"]
        );
        assert!(s.headers.result.is_none() && !s.headers.busy());
        click(&ctx, &mut e, "File headers", 0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while e.search.as_ref().unwrap().headers.busy() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
            frame(&ctx, &mut e, vec![]);
        }
        let b = e.board.as_ref().unwrap();
        let s = e.search.as_mut().unwrap();
        assert!(s.filter.by_header && s.headers.error.is_none());
        assert_eq!(files(s, b), ["B/first.jpg", "third.JPEG"]);
        for (format, expected) in [
            (Format::Image(ImageFormat::WebP), vec!["A/first.jpg"]),
            (Format::Image(ImageFormat::Png), vec!["last.tif"]),
            (Format::Mismatch, vec!["A/first.jpg", "last.tif"]),
            (Format::Unknown, vec!["hidden.TIFF"]),
        ] {
            s.filter.format = format;
            s.filter(b);
            assert_eq!(files(s, b), expected);
        }
        s.filter.format = Format::All;
        s.filter.status = Status::Missing;
        s.filter(b);
        assert_eq!(files(s, b), ["gone.png"]);
        s.filter.status = Status::All;
        s.filter.format = Format::Mismatch;
        s.filter.scope = Scope::Panel(Lane::Pending);
        s.filter(b);
        assert_eq!(files(s, b), ["last.tif"]);
        click(&ctx, &mut e, "File headers", 0);
        let s = e.search.as_ref().unwrap();
        assert!(!s.filter.by_header && s.filter.format == Format::All);
        let b = e.board.as_ref().unwrap();
        assert_eq!(files(s, b), ["third.JPEG", "last.tif"]);
        assert!(old == b.project && !b.order_dirty && !b.can_step(false));
        assert_eq!(b.path, [1]);
    }

    #[test]
    fn header_results_expire_when_search_closes() {
        use image::{DynamicImage, ImageFormat};
        let (dir, b) = fixture();
        let path = dir.path().join("A/first.jpg");
        let img = DynamicImage::new_rgb8(24, 16);
        img.save_with_format(&path, ImageFormat::Png).unwrap();
        let mut s = Search::new(&b);
        let mut enabled = true;
        let mut scan = |s: &mut Search| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                s.headers.update(&b, &s.all, &mut enabled);
                if !s.headers.busy() {
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(s.headers.error.is_none());
        };
        scan(&mut s);
        assert!(s.headers.note("A/first.jpg").unwrap().contains("PNG"));
        img.save_with_format(&path, ImageFormat::Jpeg).unwrap();
        scan(&mut s);
        assert!(s.headers.note("A/first.jpg").unwrap().contains("PNG"));
        let mut reopened = Search::new(&b);
        scan(&mut reopened);
        assert!(reopened.headers.note("A/first.jpg").is_none());
    }

    #[test]
    fn group_positions_follow_moves_and_undo_without_changing_names() {
        let (_dir, mut b) = fixture();
        b.path.clear();
        b.selection.clear();
        b.place(Source(Lane::Ordered, 0), Target::Gap(Lane::Ordered, 2))
            .unwrap();
        let position = |b: &Board| {
            let s = Search::new(b);
            let page = s
                .results
                .iter()
                .find(|p| p.file(b) == "A/first.jpg")
                .unwrap();
            assert_eq!(page.label(), "Ordered / Travel");
            page.position()
        };
        assert_eq!(position(&b), "#2.1");
        b.step(false);
        assert_eq!(position(&b), "#1.1");
        assert!(!b.order_dirty);
        b.step(true);
        assert_eq!(position(&b), "#2.1");
    }

    #[test]
    fn ten_thousand_results_draw_visible_rows_and_reveal_last_preview_then_reset() {
        let dir = tempfile::tempdir().unwrap();
        let pending: Vec<_> = (0..10000).map(|i| format!("image_{i:05}.jpg")).collect();
        let record = serde_json::json!({"version":1,"ordered":[],"pending":pending,"excluded":[]});
        fs::write(dir.path().join(RECORD), record.to_string()).unwrap();
        let b = Board::open(dir.path().into(), Default::default()).unwrap();
        let mut e = Editor {
            search: Some(Search::new(&b)),
            board: Some(b),
            ..Default::default()
        };
        let ctx = Context::default();
        let labels = frame(&ctx, &mut e, vec![]);
        assert!(labels.iter().any(|(s, _)| s == "image_00000.jpg"));
        assert!(
            labels
                .iter()
                .filter(|(s, _)| s.starts_with("image_"))
                .count()
                < 20
        );
        click(&ctx, &mut e, "Preview results", 0);
        frame(&ctx, &mut e, key(Key::End, Modifiers::NONE));
        frame(&ctx, &mut e, key(Key::Escape, Modifiers::NONE));
        let labels = frame(&ctx, &mut e, vec![]);
        assert!(
            labels
                .iter()
                .any(|(s, r)| s == "image_09999.jpg" && r.bottom() < 540.),
            "{labels:?}"
        );
        frame(&ctx, &mut e, key(Key::F, Modifiers::COMMAND));
        let labels = frame(&ctx, &mut e, vec![Event::Text("nonexistent".into())]);
        assert!(labels.iter().any(|(s, _)| s == "No matches"));
        frame(&ctx, &mut e, key(Key::Enter, Modifiers::NONE));
        assert!(e.search.as_ref().unwrap().viewer.is_none());
        click(&ctx, &mut e, "Reset", 0);
        let labels = frame(&ctx, &mut e, vec![]);
        assert!(labels.iter().any(|(s, _)| s == "image_00000.jpg"));
        assert!(e.search.as_ref().unwrap().viewed.is_none());
    }

    #[test]
    fn cards_open_filtered_preview_and_both_locate_buttons_return_to_workspace() {
        let (_dir, b) = fixture();
        let mut e = Editor {
            board: Some(b),
            ..Default::default()
        };
        e.prefs.collapsed = true;
        let ctx = Context::default();
        click(&ctx, &mut e, "Find images", 0);
        click(&ctx, &mut e, "first.jpg", 1);
        assert_eq!(
            e.search
                .as_ref()
                .unwrap()
                .viewer
                .as_ref()
                .unwrap()
                .position(),
            1
        );
        frame(&ctx, &mut e, key(Key::End, Modifiers::NONE));
        click(&ctx, &mut e, "Locate", 0);
        assert!(e.search.is_none() && !e.prefs.collapsed);
        assert!(e.board.as_ref().unwrap().focus == Some(Source(Lane::Excluded, 0)));
        click(&ctx, &mut e, "Find images", 0);
        click(&ctx, &mut e, "Pending", 0);
        assert_eq!(e.search.as_ref().unwrap().results.len(), 2);
        click(&ctx, &mut e, "Locate", 1);
        assert!(e.search.is_none());
        assert!(e.board.as_ref().unwrap().focus == Some(Source(Lane::Pending, 1)));
    }
}
