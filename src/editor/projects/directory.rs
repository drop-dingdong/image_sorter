//! 公共入口用扫描结果列出图片。可额外对照一个未分配相册，筛选不改变勾选。
use super::album_view::{AlbumView, Chooser, Control, ReferenceFilter};
use super::{Action, Button, Editor, ScrollArea, Ui};
use crate::editor::cards;
use crate::project::AlbumSource;
use crate::project::{
    ImportSettings, MAX_GROUP_DEPTH, Project, ScanOptions, ScanPlan, ScanProgress,
};
use std::collections::BTreeSet;
use std::path::Path;

pub(super) fn scan_directory(
    dir: &Path,
    order: ImportSettings,
    progress: &ScanProgress,
) -> Result<ScanPlan, String> {
    let options = ScanOptions {
        depth: MAX_GROUP_DEPTH as u8,
        prefer_records: false,
        skip_exports: true,
    };
    Project::default()
        .plan_scan_with_progress(dir, order, options, progress)
        .map_err(|e| e.to_string())
}

pub(super) struct Browser {
    paths: Vec<String>,
    visible: Vec<usize>,
    selected: BTreeSet<usize>,
    filter: String,
    applied: ReferenceFilter,
    notices: String,
    chooser: Option<Box<Chooser>>,
    album_view: Option<Box<AlbumView>>,
}

impl Browser {
    pub(super) fn new(plan: ScanPlan) -> Self {
        let paths = plan.changes.added;
        Self {
            visible: (0..paths.len()).collect(),
            selected: BTreeSet::new(),
            paths,
            filter: String::new(),
            applied: ReferenceFilter::All,
            notices: plan.notices.join("\n"),
            chooser: None,
            album_view: None,
        }
    }

    fn selected_paths(&self) -> Vec<String> {
        self.selected
            .iter()
            .map(|&i| self.paths[i].clone())
            .collect()
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        editor: &mut Editor,
        name: &mut String,
    ) -> Option<Action> {
        if let Some(chooser) = &mut self.chooser {
            if let Some(info) = chooser.show(ui, editor) {
                self.album_view = Some(AlbumView::new(info));
                self.chooser = None;
            } else if ui.button("Back").clicked() {
                self.chooser = None;
            }
            return None;
        }
        let dir = &editor.board.as_ref().unwrap().dir;
        ui.horizontal(|ui| {
            ui.heading("Directory images");
            if self.album_view.is_none() && ui.button("Show album references").clicked() {
                self.chooser = Some(Box::new(Chooser::new(editor, AlbumSource::Directory)));
            }
        });
        if let Some(view) = &mut self.album_view {
            let open = editor.boards().find(|b| view.matches(b.id()));
            match view.bar(ui, dir, open) {
                Some(Control::Hide) => self.album_view = None,
                Some(Control::Change) => {
                    self.chooser = Some(Box::new(Chooser::new(editor, AlbumSource::Directory)))
                }
                None => (),
            }
        }
        ui.label("Includes subfolders, skips known export copies. Select images for an existing unassigned album or create a new one.");
        if !self.notices.is_empty() {
            ui.label("Scan notices · hover for details")
                .on_hover_text(&self.notices);
        }
        ui.horizontal(|ui| {
            let changed = ui
                .add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("Filter paths")
                        .desired_width(if self.album_view.is_some() {
                            175.
                        } else {
                            235.
                        }),
                )
                .changed();
            let current = if let Some(view) = &mut self.album_view {
                view.filter_menu(ui);
                view.filter()
            } else {
                ReferenceFilter::All
            };
            if changed || current != self.applied {
                self.applied = current;
                let query = self.filter.to_lowercase();
                self.visible = self
                    .paths
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| {
                        ((query.is_empty() || p.to_lowercase().contains(&query))
                            && self
                                .album_view
                                .as_ref()
                                .is_none_or(|view| view.matches_file(p)))
                        .then_some(i)
                    })
                    .collect();
            }
            if ui.button("Select filtered").clicked() {
                self.selected.extend(&self.visible);
            }
            if ui.button("Clear all").clicked() {
                self.selected.clear();
            }
        });
        ScrollArea::vertical()
            .id_salt("directory")
            .max_height(210.)
            .auto_shrink([false, false])
            .show_rows(ui, 44., self.visible.len(), |ui, rows| {
                for &i in &self.visible[rows] {
                    let path = &self.paths[i];
                    let mut selected = self.selected.contains(&i);
                    ui.horizontal(|ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(44., 44.), egui::Sense::click());
                        let detail = cards::thumbnail(ui, dir, &mut editor.cache, path, rect);
                        if response.clicked() {
                            selected = !selected;
                        }
                        if let Some(detail) = detail {
                            response.on_hover_text(detail);
                        }
                        if let Some(view) = &self.album_view {
                            let mark = view.file(path);
                            let (text, color) = mark.label();
                            let label = egui::Label::new(egui::RichText::new(text).color(color));
                            ui.add_sized([60., 22.], label.truncate())
                                .on_hover_ui(|ui| mark.hover(ui));
                        }
                        ui.scope(|ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.checkbox(&mut selected, path).on_hover_text(path);
                        });
                    });
                    if selected {
                        self.selected.insert(i);
                    } else {
                        self.selected.remove(&i);
                    }
                }
            });
        let count = self.selected.len();
        ui.label(format!(
            "{} shown · {} total · {count} selected",
            self.visible.len(),
            self.paths.len()
        ));
        egui::Grid::new("directory-album-actions")
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(name)
                        .hint_text("Album name")
                        .desired_width(225.),
                );
                if ui
                    .add_enabled(!name.trim().is_empty(), Button::new("Create album"))
                    .clicked()
                {
                    return Some(Action::DirectoryAlbum(self.selected_paths()));
                }
                ui.end_row();
                for mode in super::transfer::Mode::ALL {
                    if ui
                        .add_enabled(count > 0, Button::new(mode.label()))
                        .on_disabled_hover_text("Select images first.")
                        .on_hover_text(mode.hint())
                        .clicked()
                    {
                        let picker = super::transfer::Picker::from_directory(
                            dir.clone(),
                            self.selected_paths(),
                            mode,
                        );
                        return Some(Action::Manage(picker));
                    }
                }
                None
            })
            .inner
    }
}
