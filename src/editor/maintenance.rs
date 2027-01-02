//! 缺失清单按工程中的位置遍历。相对文件路径与虚拟组路径分别显示。
use super::{Board, Lane, cache::Cache, cards, scan_job::ScanJob};
use crate::project::{ImagePosition, Repair};
use egui::{Button, Color32, ScrollArea, Ui, vec2};
use std::collections::BTreeSet;

struct Entry {
    file: String,
    location: String,
    position: ImagePosition,
}

impl Entry {
    fn locate(&self, b: &mut Board) {
        b.locate(
            self.position.lane,
            &self.position.parent,
            self.position.index,
        );
    }

    fn matches(&self, lane: Option<Lane>, query: &str) -> bool {
        lane.is_none_or(|l| self.position.lane == l)
            && (query.is_empty()
                || self.file.to_lowercase().contains(query)
                || self.location.to_lowercase().contains(query))
    }
}

fn entries(b: &Board, candidates: bool) -> Vec<Entry> {
    let mut list = Vec::new();
    b.project
        .visit_images(
            candidates.then_some(Lane::Pending),
            |file, position, groups| {
                if b.missing.contains(file) != candidates {
                    let number = super::board::position(position.indices());
                    let mut location = format!("{number}  ·  {:?}", position.lane);
                    for name in groups {
                        location.push_str("  /  ");
                        location.push_str(name);
                    }
                    list.push(Entry {
                        file: file.into(),
                        position,
                        location,
                    });
                }
                Ok(())
            },
        )
        .expect("validated project");
    list
}

#[derive(Default)]
struct List {
    entries: Vec<Entry>,
    visible: Vec<usize>,
    query: String,
    lane: Option<Lane>,
    selected: BTreeSet<usize>,
    reset_scroll: bool,
}

impl List {
    fn new(entries: Vec<Entry>) -> Self {
        Self {
            visible: (0..entries.len()).collect(),
            entries,
            reset_scroll: true,
            ..Default::default()
        }
    }

    fn single(&self) -> Option<&Entry> {
        (self.selected.len() == 1).then(|| &self.entries[*self.selected.first().unwrap()])
    }

    fn filter(&mut self) {
        self.selected.clear();
        self.update_visible();
    }

    fn update_visible(&mut self) {
        let query = self.query.trim().to_lowercase();
        self.visible = (0..self.entries.len())
            .filter(|&i| self.entries[i].matches(self.lane, &query))
            .collect();
        self.reset_scroll = true;
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        b: &Board,
        mut cache: Option<&mut Cache>,
        height: f32,
        confirm: bool,
    ) {
        let choosing = cache.is_some();
        if !confirm {
            ui.horizontal(|ui| {
                let previous = self.lane;
                if !choosing {
                    ui.selectable_value(&mut self.lane, None, "All");
                    for lane in [Lane::Ordered, Lane::Pending, Lane::Excluded] {
                        ui.selectable_value(&mut self.lane, Some(lane), format!("{lane:?}"));
                    }
                    ui.separator();
                }
                let changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text("Search path or group")
                            .desired_width(220.),
                    )
                    .changed();
                if changed || previous != self.lane {
                    self.filter();
                }
                ui.label(format!("{} / {}", self.visible.len(), self.entries.len()));
            });
        }
        let mut scroll = ScrollArea::vertical()
            .id_salt(("missing-list", choosing, confirm))
            .auto_shrink(false)
            .min_scrolled_height(height)
            .max_height(height);
        if std::mem::take(&mut self.reset_scroll) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let count = self.visible.len();
        let row_height = 48.;
        scroll.show_rows(ui, row_height, count, |ui, range| {
            if count == 0 {
                ui.label(if choosing && self.entries.is_empty() {
                    "No available images in Pending. Refresh after moving or renaming files."
                } else {
                    "No matches."
                });
            }
            for row in range {
                let i = self.visible[row];
                let entry = &self.entries[i];
                let selected = self.selected.contains(&i);
                let (rect, response) = ui.allocate_exact_size(
                    vec2(ui.available_width(), row_height),
                    if confirm {
                        egui::Sense::hover()
                    } else {
                        egui::Sense::click()
                    },
                );
                if !confirm && response.clicked() {
                    if choosing {
                        self.selected.clear();
                    }
                    if selected {
                        self.selected.remove(&i);
                    } else {
                        self.selected.insert(i);
                    }
                }
                let fill = if selected && !confirm {
                    Color32::from_rgb(206, 230, 255)
                } else if response.hovered() && !confirm {
                    ui.visuals().widgets.hovered.bg_fill
                } else {
                    ui.visuals().faint_bg_color
                };
                ui.painter().rect_filled(rect, 4., fill);
                let mut left = rect.left() + 8.;
                if let Some(cache) = cache.as_deref_mut() {
                    let image = egui::Rect::from_min_size(rect.min + vec2(5., 3.), vec2(54., 42.));
                    cards::picture(ui, b, cache, &entry.file, image);
                    left += 60.;
                } else if !confirm {
                    let check = egui::Rect::from_center_size(
                        egui::pos2(left + 8., rect.center().y),
                        vec2(15., 15.),
                    );
                    ui.painter().rect_stroke(
                        check,
                        3.,
                        (1., ui.visuals().text_color()),
                        egui::StrokeKind::Inside,
                    );
                    if selected {
                        ui.painter().rect_filled(
                            check.shrink(3.),
                            1.,
                            Color32::from_rgb(25, 96, 163),
                        );
                    }
                    left += 24.;
                }
                let mut text = rect.shrink2(vec2(6., 3.));
                text.min.x = left;
                {
                    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(text));
                    ui.set_clip_rect(ui.clip_rect().intersect(text));
                    ui.add(
                        egui::Label::new(egui::RichText::new(&entry.file).strong())
                            .truncate()
                            .selectable(false),
                    );
                    ui.add(
                        egui::Label::new(egui::RichText::new(&entry.location).small())
                            .truncate()
                            .selectable(false),
                    );
                }
                response.on_hover_text(format!("{}\n{}", entry.file, entry.location));
            }
        });
    }
}

pub(super) struct Dialog {
    session: super::sessions::SessionId,
    missing: List,
    candidates: Option<List>,
    confirm: bool,
    job: Option<ScanJob<Repair>>,
    error: String,
}

pub(super) enum Action {
    Close,
    Locate,
    Refresh,
    Apply(Repair),
}

impl Dialog {
    pub fn new(b: &Board) -> Self {
        Self {
            session: b.session,
            missing: List::new(entries(b, false)),
            candidates: None,
            confirm: false,
            job: None,
            error: String::new(),
        }
    }

    fn choose(&mut self, b: &Board) {
        let source = self.missing.single().unwrap();
        let name = source.file.rsplit('/').next();
        let mut files = entries(b, true);
        files.retain(|e| b.reference_count(&e.file) == 1);
        files.sort_by_key(|e| {
            (
                e.file.rsplit('/').next() != name,
                !b.new_files.contains(&e.file),
            )
        });
        self.candidates = Some(List::new(files));
        self.error.clear();
    }

    fn start(&mut self, b: &Board) {
        let missing = self
            .missing
            .selected
            .iter()
            .map(|&i| self.missing.entries[i].file.clone())
            .collect();
        let replacement = match &self.candidates {
            Some(list) => {
                let Some(e) = list.single() else { return };
                Some(e.file.clone())
            }
            None if self.confirm => None,
            None => return,
        };
        let project = b.project.clone();
        let root = b.dir.clone();
        self.error.clear();
        match ScanJob::spawn(move |progress| {
            project
                .repair(&root, missing, replacement, progress)
                .map_err(|e| e.to_string())
        }) {
            Ok(job) => self.job = Some(job),
            Err(e) => self.error = e.to_string(),
        }
    }

    pub fn show(&mut self, ui: &Ui, b: &Board, cache: &mut Cache) -> Option<Action> {
        if self.session != b.session {
            return Some(Action::Close);
        }
        let modal = egui::Modal::new("missing-images".into()).show(ui.ctx(), |ui| {
            ui.set_width(680.);
            let height = (ui.ctx().input(|i| i.content_rect().height()) - 310.).clamp(120., 380.);
            let n = self.missing.selected.len();
            let mut action = None;
            let busy = self.job.is_some();
            ui.add_enabled_ui(!busy, |ui| {
                if let Some(list) = &mut self.candidates {
                    ui.heading("Relink from Pending");
                    let old = &self.missing.single().unwrap().file;
                    ui.add(egui::Label::new(format!("Replace   {old}")).truncate()).on_hover_text(old);
                    if b.project.has_repeated_references() {
                        ui.label(format!("Replace all {} positions. Only Pending images with one reference are listed.", b.reference_count(old)));
                    } else {
                        ui.label("The chosen image moves to the old position. Matching file names appear first.");
                    }
                    list.show(ui, b, Some(cache), height, false);
                    let new = list.single().map(|e| e.file.as_str()).unwrap_or("Select one image");
                    ui.add(egui::Label::new(format!("With   {new}")).truncate()).on_hover_text(new);
                } else if self.confirm {
                    ui.heading(format!("Remove {} missing records?", self.missing.visible.len()));
                    if self.missing.visible.len() > n {
                        ui.strong("This includes other positions of the selected images.");
                    }
                    ui.label("Only the records listed below and any groups left empty will be removed.");
                    self.missing.show(ui, b, None, height, true);
                } else {
                    ui.heading(format!("Missing images · {}     Positions · {}", b.workspace_missing(), self.missing.entries.len()));
                    ui.label("Restore files at their original paths and Refresh, or select records to maintain.");
                    self.missing.show(ui, b, None, height, false);
                    ui.horizontal(|ui| {
                        if ui.button("Select all matches").clicked() {
                            self.missing.selected = self.missing.visible.iter().copied().collect();
                        }
                        if ui.button("Clear").clicked() { self.missing.selected.clear(); }
                        ui.label(format!("{} selected", self.missing.selected.len()));
                    });
                }
                ui.separator();
                ui.small("Changes affect this project only. No files are moved or deleted. Undo is available.");
                if !self.error.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(&self.error).color(Color32::DARK_RED)).truncate()).on_hover_text(&self.error);
                }
                ui.horizontal(|ui| {
                    if self.confirm || self.candidates.is_some() {
                        let label = if self.confirm { "Confirm removal" } else { "Confirm relink" };
                        if ui.add_enabled(self.confirm || self.candidates.as_ref().and_then(List::single).is_some(), Button::new(label)).clicked() {
                            self.start(b);
                        }
                        if ui.button("Back").clicked() {
                            self.candidates = None;
                            if self.confirm { self.missing.update_visible(); }
                            self.confirm = false;
                            self.error.clear();
                        }
                    } else {
                        let n = self.missing.selected.len();
                        if ui.add_enabled(n == 1, Button::new("Locate")).clicked() { action = Some(Action::Locate); }
                        if ui.add_enabled(n == 1, Button::new("Relink…")).clicked() { self.choose(b); }
                        if ui.add_enabled(n > 0, Button::new("Remove selected…")).clicked() {
                            self.confirm = true;
                            let selected: std::collections::HashSet<_> = self.missing.selected.iter()
                                .map(|&i| self.missing.entries[i].file.as_str()).collect();
                            self.missing.visible = self.missing.entries.iter().enumerate()
                                .filter_map(|(i,e)| selected.contains(e.file.as_str()).then_some(i)).collect();
                            self.missing.reset_scroll = true;
                        }
                    }
                    if ui.button("Refresh").clicked() { action = Some(Action::Refresh); }
                });
            });
            ui.horizontal(|ui| {
                if ui.button(if busy {"Cancel"} else {"Close"}).clicked() { action = Some(Action::Close); }
                if busy { ui.spinner(); ui.label("Checking files…"); }
            });
            action
        });
        if modal.should_close() {
            return Some(Action::Close);
        }
        if modal.inner.is_some() {
            return modal.inner;
        }
        if let Some(job) = &self.job {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(32));
            if let Some(result) = job.poll() {
                self.job = None;
                match result {
                    Ok(repair) => return Some(Action::Apply(repair)),
                    Err(e) => self.error = e,
                }
            }
        }
        None
    }
}

impl super::Editor {
    pub(super) fn maintenance(&mut self, ui: &Ui) {
        let (Some(dialog), Some(b)) = (&mut self.maintenance, &mut self.board) else {
            return;
        };
        let Some(action) = dialog.show(ui, b, &mut self.cache) else {
            return;
        };
        match action {
            Action::Close => (),
            Action::Locate => {
                let entry = dialog.missing.single().unwrap();
                entry.locate(b);
                if entry.position.lane == Lane::Excluded {
                    self.prefs.collapsed = false;
                }
                self.message = format!("Missing · {}", entry.file);
            }
            Action::Refresh => {
                self.scan = Some(super::subfolders::Dialog::new(
                    b,
                    self.prefs.initial,
                    true,
                    &self.cache,
                ))
            }
            Action::Apply(repair) => {
                let message = if repair.replacement.is_some() {
                    "Image relinked".to_owned()
                } else {
                    format!("Removed missing paths · {}", repair.missing.len())
                };
                self.message = match b.apply_repair(repair) {
                    Ok(()) => format!(
                        "{message} · {} missing · {}",
                        b.workspace_missing(),
                        super::help::shortcut("Ctrl+Z to undo")
                    ),
                    Err(e) => e.to_string(),
                };
            }
        }
        self.maintenance = None;
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Target, board::OrderChange};
    use super::*;
    use crate::editor::Source;
    use crate::project::{Item, Project, RECORD, ScanOptions, ScanProgress};
    use std::fs;

    #[test]
    fn missing_and_search_agree_on_each_reference_and_locate_staged_cards() {
        use crate::editor::viewer::Page;
        let dir = tempfile::tempdir().unwrap();
        let mut b = Board::open(dir.path().into(), Default::default()).unwrap();
        b.project = crate::project::Project::from_json(
            br#"{
            "version":5,
            "ordered":[{"type":"group","name":"G","children":[{"type":"image","file":"a.jpg"}]},
                       {"type":"group","name":"G","children":[{"type":"image","file":"a.jpg"}]}],
            "pending":[{"type":"image","file":"b.jpg"},
                       {"type":"group","name":"G","children":[{"type":"image","file":"a.jpg"}]}],
            "excluded":["x.png"]
        }"#,
        )
        .unwrap();
        b.missing.insert("a.jpg".into());
        let pages = Page::all(&b);
        let missing = entries(&b, false);
        assert_eq!(missing.len(), 3);
        assert_eq!(pages.len(), 5);
        for (entry, i) in missing.iter().zip([0, 1, 3]) {
            let page = &pages[i];
            assert_eq!(entry.file, page.file(&b));
            assert_eq!(entry.position.lane, page.lane());
            assert!(entry.location.starts_with(&page.position()));
            entry.locate(&mut b);
            let path = b.path.clone();
            let focus = b.focus;
            page.locate(&mut b);
            assert_eq!(b.path, path);
            assert!(b.focus == focus);
        }
        assert!(b.focus == Some(Source(Lane::Pending, 1)));
        assert_eq!(
            entries(&b, true)
                .iter()
                .map(|e| e.file.as_str())
                .collect::<Vec<_>>(),
            ["b.jpg"]
        );
    }

    fn fixture() -> (tempfile::TempDir, Board) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("new")).unwrap();
        for f in ["keep.jpg", "new/old.jpg", "other.png"] {
            fs::write(root.join(f), b"pixels").unwrap();
        }
        let record = serde_json::json!({
            "version":4,
            "recursion":ScanOptions{depth:1,..Default::default()},
            "ordered":[
                {"type":"group","name":"Trip","children":[{"type":"image","file":"gone.webp"}]},
                {"type":"group","name":"Trip","children":[
                    {"type":"group","name":"Inside","children":[{"type":"image","file":"old.jpg"}]},
                    {"type":"image","file":"keep.jpg"}
                ]}
            ],
            "pending":[
                {"type":"group","name":"Staged","children":[{"type":"image","file":"lost.png"}]},
                {"type":"image","file":"other.png"},
                {"type":"group","name":"New","children":[{"type":"group","name":"Nested","children":[
                    {"type":"image","file":"new/old.jpg"}
                ]}]}
            ],
            "excluded":["hidden.jpg"]
        });
        fs::write(root.join(RECORD), record.to_string()).unwrap();
        let board = Board::open(root.into(), Default::default()).unwrap();
        assert_eq!(board.missing.len(), 4);
        (dir, board)
    }

    fn repair(
        b: &mut Board,
        files: &[&str],
        new: Option<&str>,
    ) -> Result<(), crate::project::Error> {
        let update = b.project.clone().repair(
            &b.dir,
            files.iter().map(|s| s.to_string()).collect(),
            new.map(str::to_owned),
            &ScanProgress::default(),
        )?;
        b.apply_repair(update)
    }

    #[test]
    fn external_rename_relink_export_and_refresh_with_history() {
        use crate::project::{Panel, export::Plan};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("a.png"), b"original").unwrap();
        let mut b = Board::open(root.to_owned(), Default::default()).unwrap();
        b.project
            .move_item(Panel::Pending, 0, Panel::Ordered(&[]), 0)
            .unwrap();
        b.save().unwrap();
        fs::rename(root.join("a.png"), root.join("renamed.png")).unwrap();
        b.refresh(Default::default()).unwrap();
        let target = root.join("export");
        assert!(
            Plan::new(&b.project, root, &target, "a2b3")
                .unwrap()
                .execute(|_| {})
                .is_err()
        );
        assert!(!target.exists());

        let mut d = Dialog::new(&b);
        d.missing.selected.insert(0);
        d.choose(&b);
        d.candidates.as_mut().unwrap().selected.insert(0);
        d.start(&b);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let result = loop {
            if let Some(result) = d.job.as_ref().unwrap().poll() {
                break result.unwrap();
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        b.apply_repair(result).unwrap();
        assert!(b.missing.is_empty() && b.project.pending().is_empty());
        let plan = Plan::new(&b.project, root, &target, "a2b3").unwrap();
        assert_eq!(plan.entries()[0].source, "renamed.png");
        plan.execute(|_| {}).unwrap();
        assert_eq!(
            fs::read(target.join(&plan.entries()[0].output)).unwrap(),
            b"original"
        );
        assert!(!root.join("a.png").exists());
        b.save().unwrap();
        b.step(false);
        assert!(b.missing.contains("a.png"));
        assert_eq!(b.unsaved().imported, 0);
        fs::write(root.join("extra.png"), []).unwrap();
        b.refresh(crate::project::ImportSettings {
            prepend: true,
            ..Default::default()
        })
        .unwrap();
        b.step(true);
        assert!(b.missing.is_empty());
        assert_eq!(b.project.pending().len(), 1);
        assert!(b.project.files().unwrap().contains("extra.png"));
        assert_eq!(b.unsaved().imported, 1);
        assert_eq!(b.unsaved().order, OrderChange::Unchanged);
    }

    #[test]
    fn ten_thousand_missing_records_are_one_undoable_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let files: Vec<_> = (0..10_000).map(|i| format!("gone_{i}.jpg")).collect();
        let record = serde_json::json!({"version":1,"ordered":[],"pending":files,"excluded":[]});
        fs::write(root.join(RECORD), record.to_string()).unwrap();
        let mut b = Board::open(root.into(), Default::default()).unwrap();
        let old = b.project.clone();
        let list = entries(&b, false);
        assert_eq!(list.len(), 10_000);
        let update = b
            .project
            .clone()
            .repair(root, b.missing.clone(), None, &ScanProgress::default())
            .unwrap();
        b.apply_repair(update).unwrap();
        assert!(b.missing.is_empty() && b.project.pending().is_empty());
        b.step(false);
        assert!(b.project == old && !b.order_dirty && b.missing.len() == 10_000);
        b.step(true);
        assert!(b.missing.is_empty() && b.project.pending().is_empty());
    }

    #[test]
    fn modal_at_minimum_window_size_allows_row_clicks_and_confirmation_review() {
        use egui::{Context, Event, Pos2, RawInput, Rect, Shape};
        let (_dir, b) = fixture();
        let ctx = Context::default();
        let mut d = Dialog::new(&b);
        let mut cache = Cache::default();
        let mut render = |d: &mut Dialog, events| {
            let frame = Rect::from_min_size(Pos2::ZERO, vec2(800., 540.));
            let out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(frame),
                    events,
                    ..Default::default()
                },
                |ui| {
                    assert!(d.show(ui, &b, &mut cache).is_none());
                },
            );
            out.shapes
                .into_iter()
                .filter_map(|s| {
                    let Shape::Text(t) = s.shape else { return None };
                    let rect = Rect::from_min_size(t.pos, t.galley.size());
                    Some((t.galley.text().to_owned(), rect))
                })
                .collect::<Vec<_>>()
        };
        let mut click = |d: &mut Dialog, text: &str| {
            render(d, vec![]);
            let labels = render(d, vec![]);
            let rect = labels
                .iter()
                .find(|(t, _)| t == text)
                .unwrap_or_else(|| panic!("{text} in {labels:?}"))
                .1;
            assert!(rect.top() >= 0. && rect.bottom() <= 540.);
            let pos = rect.center();
            for pressed in [true, false] {
                render(
                    d,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
        };
        click(&mut d, "old.jpg");
        assert_eq!(d.missing.single().unwrap().file, "old.jpg");
        click(&mut d, "Relink…");
        click(&mut d, "new/old.jpg");
        assert_eq!(
            d.candidates.as_ref().unwrap().single().unwrap().file,
            "new/old.jpg"
        );
        click(&mut d, "Back");
        click(&mut d, "Remove selected…");
        assert!(d.confirm);
        assert_eq!(d.missing.visible, [1]);
        click(&mut d, "Back");
        assert_eq!(d.missing.visible.len(), 4);
        click(&mut d, "Select all matches");
        assert_eq!(d.missing.selected.len(), 4);
        assert!(d.job.is_none());
    }

    #[test]
    fn search_locate_and_candidate_priority_use_paths_and_panel_positions() {
        let (_dir, mut b) = fixture();
        let mut d = Dialog::new(&b);
        assert!(
            d.missing.entries[0]
                .location
                .starts_with("#1.1  ·  Ordered")
        );
        assert!(
            d.missing.entries[1]
                .location
                .starts_with("#2.1.1  ·  Ordered")
        );
        assert!(
            d.missing.entries[2]
                .location
                .starts_with("#1.1  ·  Pending")
        );
        d.missing.selected.insert(0);
        d.missing.query = "inside".into();
        d.missing.filter();
        assert_eq!(d.missing.visible, [1]);
        assert!(d.missing.selected.is_empty());
        d.missing.selected.insert(1);
        d.choose(&b);
        let candidates = &d.candidates.as_ref().unwrap();
        assert!(candidates.single().is_none());
        assert_eq!(candidates.entries.len(), 2);
        assert_eq!(candidates.entries[0].file, "new/old.jpg");
        d.missing.entries[1].locate(&mut b);
        assert_eq!(b.path, [1, 0]);
        assert!(b.focus == Some(Source(Lane::Ordered, 0)) && b.reveal);
        d.missing.entries[2].locate(&mut b);
        assert!(b.focus == Some(Source(Lane::Pending, 0)));
        d.missing.entries[3].locate(&mut b);
        assert!(b.focus == Some(Source(Lane::Excluded, 0)));
        d.missing.lane = Some(Lane::Pending);
        d.missing.query.clear();
        d.missing.filter();
        assert_eq!(d.missing.visible, [2]);
        assert!(!b.can_step(false) && !b.order_dirty);
    }

    #[test]
    fn batch_prunes_empty_groups_remaps_survivors_and_round_trips_versions() {
        let (dir, mut b) = fixture();
        b.path = vec![1];
        b.selection.replace(Lane::Ordered, [0, 1]);
        b.focus = Some(Source(Lane::Ordered, 1));
        let old = b.project.clone();
        repair(
            &mut b,
            &["gone.webp", "old.jpg", "lost.png", "hidden.jpg"],
            None,
        )
        .unwrap();
        assert_eq!(b.path, [0]);
        assert!(b.focus == Some(Source(Lane::Ordered, 0)));
        assert_eq!(b.selection.indices().collect::<Vec<_>>(), [0]);
        assert_eq!(b.current().len(), 1);
        assert_eq!(b.project.pending().len(), 2);
        assert!(b.project.excluded().is_empty() && b.missing.is_empty());
        assert_eq!(b.unsaved().order, OrderChange::Undo(1));
        assert_eq!(Project::load(dir.path()).unwrap(), old);
        b.save().unwrap();
        assert_eq!(serde_json::to_value(&b.project).unwrap()["version"], 3);
        b.step(false);
        assert_eq!(b.project, old);
        assert_eq!(b.missing.len(), 4);
        assert_eq!(b.path, [1]);
        assert_eq!(b.selection.len(), 2);
        assert!(b.focus == Some(Source(Lane::Ordered, 1)));
        assert!(b.project.files().is_ok());
        b.step(true);
        assert!(!b.order_dirty);
        assert_eq!(
            Board::open(b.dir.clone(), Default::default())
                .unwrap()
                .project,
            b.project
        );
    }

    #[test]
    fn relink_in_all_lanes_keeps_slot_and_removes_only_donor_and_emptied_groups() {
        for old in ["old.jpg", "hidden.jpg", "lost.png"] {
            let (dir, mut b) = fixture();
            let original = b.project.clone();
            let replacement = "new/old.jpg";
            repair(&mut b, &[old], Some(replacement)).unwrap();
            assert!(!b.missing.contains(old));
            assert_eq!(b.project.pending().len(), 2);
            let files = b.project.files().unwrap();
            assert!(files.contains(replacement) && !files.contains(old));
            match old {
                "old.jpg" => {
                    b.path = vec![1, 0];
                    assert!(matches!(&b.current()[0], Item::Image {file} if file == replacement));
                }
                "hidden.jpg" => assert_eq!(b.project.excluded(), [replacement]),
                _ => assert!(matches!(&b.project.pending()[0],Item::Group(g)
                    if matches!(&g.children[0],Item::Image{file} if file == replacement))),
            }
            b.step(false);
            assert_eq!(b.project, original);
            assert!(b.missing.contains(old) && !b.order_dirty);
            b.step(true);
            b.save().unwrap();
            let reopened = Board::open(b.dir.clone(), Default::default()).unwrap();
            assert_eq!(reopened.project, b.project);
            assert_eq!(reopened.missing, b.missing);
            assert_eq!(fs::read(dir.path().join(replacement)).unwrap(), b"pixels");
        }
    }

    #[test]
    fn refuse_recovered_files_unavailable_donors_and_non_pending_replacements_atomically() {
        let (dir, mut b) = fixture();
        let before = b.project.clone();
        fs::write(dir.path().join("gone.webp"), b"restored").unwrap();
        assert!(repair(&mut b, &["old.jpg", "gone.webp"], None).is_err());
        assert!(repair(&mut b, &["old.jpg"], Some("keep.jpg")).is_err());
        assert!(repair(&mut b, &["old.jpg"], Some("lost.png")).is_err());
        assert!(repair(&mut b, &["old.jpg"], Some("../other.png")).is_err());
        fs::create_dir(dir.path().join("old.jpg")).unwrap();
        assert!(repair(&mut b, &["old.jpg"], None).is_err());
        assert_eq!(b.project, before);
        assert!(!b.can_step(false) && !b.order_dirty);
    }

    #[test]
    fn rediscovery_merges_history_once_and_keeps_unrelated_imports() {
        let (dir, mut b) = fixture();
        b.path = vec![1, 0];
        repair(&mut b, &["old.jpg", "hidden.jpg"], Some("other.png")).unwrap_err();
        repair(&mut b, &["old.jpg", "hidden.jpg"], None).unwrap();
        assert_eq!(b.path, [1]);
        repair(&mut b, &["gone.webp"], None).unwrap();
        assert_eq!(b.path, [0]);
        for f in ["old.jpg", "gone.webp", "new/another.png"] {
            fs::write(dir.path().join(f), []).unwrap();
        }
        b.refresh(crate::project::ImportSettings {
            prepend: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(b.unsaved().imported, 1);
        let after = b.project.clone();
        let expected = after.files().unwrap().len();
        for redo in [false, false, true, true] {
            b.step(redo);
            assert!(!b.missing.contains("gone.webp") && !b.missing.contains("old.jpg"));
            let files = b.project.files().unwrap();
            assert!(files.contains("new/another.png"));
            assert_eq!(
                files.len(),
                expected + usize::from(b.missing.contains("hidden.jpg"))
            );
            assert!(b.project.files().is_ok());
        }
        assert_eq!(b.project, after);
        b.save().unwrap();
        assert_eq!(
            Board::open(b.dir.clone(), Default::default())
                .unwrap()
                .project,
            b.project
        );
    }

    #[test]
    fn refresh_after_undo_prevents_removing_recovered_files_but_keeps_other_redo() {
        let (dir, mut b) = fixture();
        b.place(Source(Lane::Pending, 1), Target::Gap(Lane::Excluded, 1))
            .unwrap();
        repair(&mut b, &["old.jpg"], None).unwrap();
        b.step(false);
        b.step(false);
        fs::write(dir.path().join("old.jpg"), []).unwrap();
        b.refresh(Default::default()).unwrap();
        assert!(!b.missing.contains("old.jpg"));
        assert!(b.can_step(true));
        b.step(true);
        assert!(!b.can_step(true));
        assert!(b.project.files().unwrap().contains("old.jpg"));
    }

    #[test]
    fn removing_an_unsaved_import_can_return_to_saved_order() {
        let (dir, mut b) = fixture();
        let added = dir.path().join("temp.jpg");
        fs::write(&added, []).unwrap();
        b.refresh(Default::default()).unwrap();
        fs::remove_file(added).unwrap();
        b.refresh(Default::default()).unwrap();
        repair(&mut b, &["temp.jpg"], None).unwrap();
        assert!(!b.order_dirty && b.deadline.is_none());
        b.step(false);
        assert!(b.order_dirty && b.missing.contains("temp.jpg"));
        b.step(true);
        assert!(!b.order_dirty);
    }
}
