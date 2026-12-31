//! 公共入口只使用目录扫描结果，不读取任何工程的排列或选择。
use super::{Action, Button, Editor, ScrollArea, Ui};
use crate::editor::cards;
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
    notices: String,
}

impl Browser {
    pub(super) fn new(plan: ScanPlan) -> Self {
        let paths = plan.changes.added;
        Self {
            visible: (0..paths.len()).collect(),
            selected: BTreeSet::new(),
            paths,
            filter: String::new(),
            notices: plan.notices.join("\n"),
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
        ui.heading("Directory images");
        ui.label("Includes subfolders, skips known export copies. Select images for an existing unassigned album or create a new one.");
        if !self.notices.is_empty() {
            ui.label("Scan notices · hover for details")
                .on_hover_text(&self.notices);
        }
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("Filter paths")
                        .desired_width(235.),
                )
                .changed()
            {
                let query = self.filter.to_lowercase();
                self.visible = self
                    .paths
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| p.to_lowercase().contains(&query).then_some(i))
                    .collect();
            }
            if ui.button("Select filtered").clicked() {
                self.selected.extend(&self.visible);
            }
            if ui.button("Clear all").clicked() {
                self.selected.clear();
            }
        });
        let dir = &editor.board.as_ref().unwrap().dir;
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
        ui.horizontal(|ui| {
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
            if ui
                .add_enabled(count > 0, Button::new("Add to album"))
                .on_disabled_hover_text("Select images first.")
                .clicked()
            {
                let picker =
                    super::transfer::Picker::from_directory(dir.clone(), self.selected_paths());
                return Some(Action::Manage(picker));
            }
            None
        })
        .inner
    }
}
