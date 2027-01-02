//! 底栏左侧保留操作反馈。右侧的统计和 NEW 定位只属于当前工作区，不进入工程记录。
use super::{Board, Editor, Lane, Source, Tile, maintenance};
use crate::project::Item;
use egui::{Align, Button, Color32, Image, Layout, RichText, Ui, vec2};
use std::sync::OnceLock;

#[derive(Default)]
pub(super) struct Status {
    cached: OnceLock<Statistics>,
    next: usize,
    pub show_selection: bool,
}

impl Status {
    pub fn invalidate(&mut self) {
        self.cached.take();
        self.next = 0;
    }
}

#[derive(Default)]
struct Count {
    images: usize,
    missing: usize,
    groups: usize,
    new: usize,
}

impl Count {
    fn file(&mut self, b: &Board, file: &str, pending: bool) {
        if b.missing.contains(file) {
            self.missing += 1;
        } else {
            self.images += 1;
            if pending && b.new_files.contains(file) {
                self.new += 1;
            }
        }
    }

    fn item(&mut self, b: &Board, item: &Item, pending: bool) {
        match item {
            Item::Image { file } => self.file(b, file, pending),
            Item::Group(g) => {
                self.groups += 1;
                for child in &g.children {
                    self.item(b, child, pending);
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Statistics {
    extra_images: usize,
    repeated: std::collections::HashMap<String, usize>,
    ordered: Count,
    pending: Count,
    excluded: Count,
    archived_missing: usize,
    // 每张含新图的顶层卡片只出现一次，按面板显示顺序排列。
    pub new_cards: Vec<usize>,
}

pub(super) fn missing_label(images: usize, positions: usize) -> String {
    if positions > images {
        format!("Missing {images} ({positions})")
    } else {
        format!("Missing {images}")
    }
}

impl Statistics {
    pub(super) fn excluded_missing(&self) -> usize {
        self.excluded.missing
    }

    fn missing_positions(&self) -> usize {
        self.ordered.missing + self.pending.missing + self.excluded.missing
    }

    fn images(&self) -> usize {
        self.ordered.images + self.pending.images + self.excluded.images - self.extra_images
    }

    fn tooltip(&self, ui: &mut Ui, b: &Board) {
        ui.strong("Project statistics");
        if !self.repeated.is_empty() {
            ui.label("Panel rows count positions. Totals count unique images.");
        }
        egui::Grid::new("project-statistics").show(ui, |ui| {
            ui.label("Panel");
            ui.label("Images");
            ui.label("Missing");
            ui.end_row();
            for (name, count) in [
                ("Ordered", &self.ordered),
                ("Pending", &self.pending),
                ("Excluded", &self.excluded),
            ] {
                ui.label(name);
                ui.label(count.images.to_string());
                ui.label(count.missing.to_string());
                ui.end_row();
            }
            ui.strong(if self.repeated.is_empty() {
                "Total"
            } else {
                "Unique"
            });
            ui.strong(self.images().to_string());
            ui.strong(b.workspace_missing().to_string());
            ui.end_row();
        });
        ui.label(format!(
            "{} groups · {} new images in Pending",
            self.ordered.groups + self.pending.groups,
            self.pending.new
        ));
        if !b.project.archived().is_empty() {
            ui.label(format!(
                "Archived separately · {}    Missing · {}",
                b.project.archived().len(),
                self.archived_missing
            ));
        }
        if let Some(lane) = b.selection.lane().filter(|_| b.selection.len() > 0) {
            let mut selected = Count::default();
            let mut groups = 0;
            for i in b.selection.indices() {
                match b.tile(Source(lane, i)) {
                    Tile::File(file) => selected.file(b, file, false),
                    Tile::Folder(g) => {
                        groups += 1;
                        for item in &g.children {
                            selected.item(b, item, false);
                        }
                    }
                }
            }
            ui.separator();
            ui.label(format!(
                "Selected: {} items ({} groups)\n{} images · {} missing",
                b.selection.len(),
                groups,
                selected.images,
                selected.missing
            ));
        }
    }
}

impl Board {
    pub(super) fn workspace_missing(&self) -> usize {
        self.missing.len() - self.statistics().archived_missing
    }

    pub(super) fn reference_count(&self, file: &str) -> usize {
        self.statistics().repeated.get(file).copied().unwrap_or(1)
    }

    pub(super) fn statistics(&self) -> &Statistics {
        self.status.cached.get_or_init(|| {
            let mut stats = Statistics::default();
            for item in self.project.ordered() {
                stats.ordered.item(self, item, false);
            }
            for (i, item) in self.project.pending().iter().enumerate() {
                let before = stats.pending.new;
                stats.pending.item(self, item, true);
                if before != stats.pending.new {
                    stats.new_cards.push(i);
                }
            }
            for file in self.project.excluded() {
                stats.excluded.file(self, file, false);
            }
            if !self.missing.is_empty() {
                stats.archived_missing = self
                    .project
                    .archived()
                    .iter()
                    .filter(|path| self.missing.contains(*path))
                    .count();
            }
            if self.project.has_repeated_references() {
                let mut counts = std::collections::HashMap::new();
                let mut new = std::collections::HashSet::new();
                self.project
                    .visit_images(None, |file, pos, _| {
                        let count = counts.entry(file).or_insert(0);
                        *count += 1;
                        if *count > 1 && !self.missing.contains(file) {
                            stats.extra_images += 1;
                        }
                        if pos.lane == Lane::Pending
                            && self.new_files.contains(file)
                            && !self.missing.contains(file)
                        {
                            new.insert(file);
                        }
                        Ok(())
                    })
                    .expect("validated project");
                stats.pending.new = new.len();
                stats.repeated = counts
                    .into_iter()
                    .filter(|(_, count)| *count > 1)
                    .map(|(file, count)| (file.to_owned(), count))
                    .collect();
            }
            stats
        })
    }

    pub(super) fn locate_new(&mut self) {
        self.reveal_unfiltered();
        let cards = &self.statistics().new_cards;
        if let Some(&index) = cards.get(self.status.next) {
            self.status.next = (self.status.next + 1) % cards.len();
            self.focus = Some(Source(Lane::Pending, index));
            self.reveal = true;
        }
    }

    fn save_label(&self) -> &'static str {
        match (
            self.order_dirty,
            self.pattern_changed() || self.scan_changed(),
        ) {
            (true, true) => "Unsaved · Settings changed",
            (true, false) => "Unsaved",
            (false, true) => "Settings changed",
            (false, false) if self.has_record() => "Saved",
            _ => "No record",
        }
    }
}

fn action(
    ui: &mut Ui,
    icon: Image<'_>,
    text: String,
    color: Color32,
    active: bool,
    help: &str,
) -> bool {
    let color = if active {
        color
    } else {
        ui.visuals().weak_text_color()
    };
    let button = Button::image_and_text(
        icon.fit_to_exact_size(vec2(15., 15.)).tint(color),
        RichText::new(text).color(color),
    )
    .frame_when_inactive(false);
    let response = ui.add_enabled_ui(active, |ui| ui.add(button)).inner;
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(help)
        .clicked()
}

impl Editor {
    pub(super) fn status_bar(&mut self, ui: &mut Ui) {
        let available = self.drag.is_none() && !self.dialog_open() && self.search.is_none();
        egui::Panel::bottom("project-status")
            .resizable(false)
            .exact_size(29.)
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 4)))
            .show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.status_contents(ui, available)
                });
            });
    }

    fn status_contents(&mut self, ui: &mut Ui, available: bool) {
        ui.spacing_mut().item_spacing.x = 6.;
        if let Some(b) = &mut self.board {
            let label = RichText::new(b.save_label()).strong();
            ui.label(if b.has_changes() {
                label.color(Color32::from_rgb(149, 77, 0))
            } else {
                label
            })
            .on_hover_text("Save order writes both the order and project settings.");
            ui.separator();
            let missing = b.workspace_missing();
            if action(
                ui,
                egui::include_image!("../../asset/icons/missing.svg").into(),
                missing_label(missing, b.statistics().missing_positions()),
                Color32::DARK_RED,
                missing > 0,
                "Missing images (affected positions). Click to locate, relink or remove records.",
            ) && available
            {
                self.maintenance = Some(maintenance::Dialog::new(b));
            }
            ui.separator();
            let new = b.statistics().pending.new;
            if action(
                ui,
                egui::include_image!("../../asset/icons/locate.svg").into(),
                format!("New {new}"),
                Color32::from_rgb(0, 106, 85),
                new > 0,
                "Locate the next NEW card in Pending. Each group is visited once.\nUse Find images to preview individual images.",
            ) && available
            {
                b.locate_new();
            }
            ui.separator();
            b.status.show_selection |= b.selection.len() > 0;
            let count = if b.status.show_selection {
                format!("Selected {}", b.selection.len())
            } else {
                format!("Images {}", b.statistics().images())
            };
            ui.label(count)
                .on_hover_ui(|ui| b.statistics().tooltip(ui, b));
            ui.separator();
        }
        self.album_references_bar(ui);
        // 编辑新地址期间保留实际工程路径。长消息只能占用统计区剩余空间。
        let current = self.board.as_ref().map(|b| b.dir.display().to_string());
        let message = match current.as_deref() {
            Some(path) if path != self.directory => {
                format!("Current folder: {path}  ·  {}", self.message)
            }
            _ => self.message.clone(),
        };
        // 确认退出后统计区会先消失，消息区的 ID 不能依赖前面有多少控件。
        ui.scope_builder(
            egui::UiBuilder::new()
                .id(ui.make_persistent_id("status-message"))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.add(egui::Label::new(&message).truncate())
                    .on_hover_text(message);
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Panel, ScanOptions};
    use std::fs;

    #[test]
    fn embedded_status_icons_load_without_external_files() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        for source in [
            egui::include_image!("../../asset/icons/missing.svg"),
            egui::include_image!("../../asset/icons/locate.svg"),
        ] {
            let image = Image::new(source);
            assert!(matches!(
                image.load_for_size(&ctx, vec2(15., 15.)).unwrap(),
                egui::load::TexturePoll::Ready { .. }
            ));
        }
    }

    #[test]
    fn new_cycles_pending_cards_without_changing_selection_record_or_history() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("group/nested")).unwrap();
        for file in ["group/a.jpg", "group/nested/b.jpg", "c.jpg", "d.jpg"] {
            fs::write(root.join(file), []).unwrap();
        }
        let mut b = Board::open(root.into(), Default::default()).unwrap();
        let plan = b
            .project
            .plan_scan(
                root,
                Default::default(),
                ScanOptions {
                    depth: 2,
                    ..Default::default()
                },
            )
            .unwrap();
        b.apply_scan(plan, false);
        assert_eq!(b.statistics().images(), 4);
        assert_eq!(b.statistics().pending.new, 2);
        // 首图是旧图，另外两张新图在不同层级。
        b.edit(|b| {
            b.project
                .move_items(Panel::Pending, &[0, 1], Panel::Ordered(&[]), 0)?;
            b.project
                .move_items(Panel::Ordered(&[]), &[1], Panel::Ordered(&[0]), 0)?;
            b.project
                .move_items(Panel::Ordered(&[]), &[0], Panel::Pending, 0)
        })
        .unwrap();
        assert_eq!(b.statistics().new_cards, [0]);
        b.save().unwrap();
        fs::write(root.join("e.jpg"), []).unwrap();
        fs::write(root.join("group/nested/x.jpg"), []).unwrap();
        fs::write(root.join("group/nested/y.jpg"), []).unwrap();
        b.refresh(Default::default()).unwrap();
        let cards = b.statistics().new_cards.clone();
        assert_eq!(cards.len(), 2);
        assert_eq!(b.statistics().pending.new, 3);
        b.save().unwrap();
        b.selection.replace(Lane::Pending, [0, 2]);
        let original = b.project.clone();
        for index in [cards[0], cards[1], cards[0]] {
            b.locate_new();
            assert!(b.focus == Some(Source(Lane::Pending, index)) && b.reveal);
            assert_eq!(b.selection.indices().collect::<Vec<_>>(), [0, 2]);
            assert_eq!(b.project, original);
            assert!(!b.has_changes());
        }
        b.step(false);
        assert!(!b.can_step(false));
        b.step(true);
        assert_eq!(b.project, original);
        b.refresh(Default::default()).unwrap();
        assert_eq!(b.statistics().pending.new, 0);
        assert!(b.statistics().new_cards.is_empty());
    }

    #[test]
    fn statistics_follow_moves_undo_missing_and_restoration() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for file in ["a.jpg", "b.jpg", "c.jpg"] {
            fs::write(root.join(file), []).unwrap();
        }
        let mut b = Board::open(root.into(), Default::default()).unwrap();
        assert_eq!(b.statistics().pending.new, 3);
        b.edit(|b| {
            b.project
                .move_items(Panel::Pending, &[0], Panel::Ordered(&[]), 0)?;
            b.project
                .move_items(Panel::Pending, &[0], Panel::Excluded, 0)
        })
        .unwrap();
        assert_eq!(b.statistics().pending.new, 1);
        assert_eq!(b.statistics().excluded.images, 1);
        b.step(false);
        assert_eq!(b.statistics().pending.new, 3);
        b.step(true);
        assert_eq!(b.statistics().pending.new, 1);
        b.status.show_selection = true;
        fs::remove_file(root.join("a.jpg")).unwrap();
        b.refresh(Default::default()).unwrap();
        assert!(b.status.show_selection);
        assert_eq!(b.statistics().images(), 2);
        assert_eq!(b.statistics().ordered.missing, 1);
        fs::write(root.join("a.jpg"), []).unwrap();
        let plan = b
            .project
            .plan_scan(root, Default::default(), Default::default())
            .unwrap();
        b.apply_scan(plan, false);
        assert!(!b.status.show_selection);
        assert_eq!(b.statistics().images(), 3);
        assert_eq!(b.statistics().ordered.missing, 0);
        b.save().unwrap();
        assert_eq!(b.save_label(), "Saved");
        b.remember_pattern("a1b2");
        assert_eq!(b.save_label(), "Settings changed");
        b.group_at(0).unwrap();
        assert_eq!(b.save_label(), "Unsaved · Settings changed");
    }

    #[test]
    fn refresh_extends_history_but_counts_shared_new_and_missing_images_once() {
        use crate::editor::ReferenceEdit;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut b = Board::open(root.into(), Default::default()).unwrap();
        fs::write(root.join("a.jpg"), []).unwrap();
        b.refresh(Default::default()).unwrap();
        b.edit_references(Source(Lane::Pending, 0), ReferenceEdit::Duplicate)
            .unwrap();
        assert_eq!(b.statistics().images(), 1);
        assert_eq!(b.statistics().pending.new, 1);
        assert_eq!(b.statistics().new_cards, [0, 1]);
        fs::write(root.join("b.webp"), []).unwrap();
        fs::remove_file(root.join("a.jpg")).unwrap();
        b.refresh(Default::default()).unwrap();
        assert_eq!(b.missing.len(), 1);
        assert_eq!(b.statistics().pending.missing, 2);
        assert_eq!(b.statistics().images(), 1);
        assert_eq!(b.statistics().pending.new, 1);
        b.step(false);
        assert_eq!(b.statistics().pending.missing, 1);
        assert_eq!(serde_json::to_value(&b.project).unwrap()["version"], 4);
        b.save().unwrap();
        b.step(true);
        assert!(b.project.has_repeated_references());
        assert_eq!(b.project.pending().len(), 3);
        b.save().unwrap();
        assert_eq!(crate::project::Project::open(root).unwrap().0, b.project);
    }
}
