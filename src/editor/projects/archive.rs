//! 归档窗口只编辑勾选状态。确认后在当前标签中一次提交，路径仍由工程保存。
use super::{Action, Board, Button, Color32, Dialog, Editor, Page, ScrollArea, Ui};
use crate::editor::cards;
use egui::{Label, RichText, Sense, TextEdit, vec2};
use std::collections::BTreeSet;

pub(super) struct Archive {
    restoring: bool,
    query: String,
    visible: Vec<usize>,
    checked: BTreeSet<usize>,
}

impl Dialog {
    pub(in crate::editor) fn archive(b: &Board, selected: Vec<usize>) -> Self {
        let restoring = selected.is_empty() && !b.project.archived().is_empty();
        let mut archive = Archive::new(b, restoring);
        archive.checked.extend(selected);
        Self::new(b.session, Page::Archive(archive))
    }
}

impl Archive {
    fn new(b: &Board, restoring: bool) -> Self {
        let mut page = Self {
            restoring,
            query: String::new(),
            visible: Vec::new(),
            checked: BTreeSet::new(),
        };
        page.visible = (0..page.paths(b).len()).collect();
        page
    }

    fn paths<'a>(&self, b: &'a Board) -> &'a [String] {
        if self.restoring {
            b.project.archived()
        } else {
            b.project.excluded()
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, editor: &mut Editor) -> Option<Action> {
        let b = editor.board.as_ref()?;
        ui.heading("Manage archive");
        ui.add(Label::new(b.name()).truncate())
            .on_hover_text(b.name());
        ui.horizontal(|ui| {
            for (restore, title, len) in [
                (false, "Excluded", b.project.excluded().len()),
                (true, "Archived", b.project.archived().len()),
            ] {
                if ui
                    .selectable_label(self.restoring == restore, format!("{title} ({len})"))
                    .clicked()
                    && self.restoring != restore
                {
                    *self = Self::new(b, restore);
                }
            }
        });
        if self.restoring {
            ui.label(
                "Restore to the end of Excluded in archive order. Original files stay in place.",
            );
            if b.reference_filter() != Default::default() {
                ui.label("Restoring clears the workspace filter to show the cards.");
            }
        } else {
            ui.label("Hide from this project’s panels and search. Refresh will not add these images back. Files and other projects stay unchanged.");
            if b.project.archived().is_empty() {
                ui.strong("Saving or auto-saving will use order format v6.");
                ui.label("Older builds cannot open v6. Back up your order separately to keep the previous version beyond the next save.");
            }
        }
        let paths = self.paths(b);
        ui.horizontal(|ui| {
            if ui
                .add(
                    TextEdit::singleline(&mut self.query)
                        .desired_width(200.)
                        .hint_text("Filter paths"),
                )
                .changed()
            {
                let query = self.query.to_lowercase();
                self.visible = paths
                    .iter()
                    .enumerate()
                    .filter_map(|(i, f)| f.to_lowercase().contains(&query).then_some(i))
                    .collect();
                self.checked
                    .retain(|i| self.visible.binary_search(i).is_ok());
            }
            if ui
                .button(if self.query.is_empty() {
                    "Select all"
                } else {
                    "Select filtered"
                })
                .clicked()
            {
                self.checked.extend(&self.visible);
            }
            if ui.button("Clear").clicked() {
                self.checked.clear();
            }
        });
        let missing = if self.restoring {
            b.missing.len() - b.workspace_missing()
        } else {
            b.statistics().excluded_missing()
        };
        ui.label(format!(
            "{} shown · {} selected · {} missing in this list",
            self.visible.len(),
            self.checked.len(),
            missing
        ));
        ScrollArea::vertical()
            .id_salt(("archive", self.restoring))
            .max_height(186.)
            .auto_shrink([false, false])
            .show_rows(ui, 42., self.visible.len(), |ui, range| {
                for &i in &self.visible[range] {
                    let path = &paths[i];
                    ui.horizontal(|ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(42., 42.), Sense::click());
                        let detail = cards::picture(ui, b, &mut editor.cache, path, rect);
                        let mut checked = self.checked.contains(&i);
                        if response.clicked() {
                            checked = !checked;
                        }
                        response.on_hover_ui(|ui| {
                            cards::file_hover(
                                ui,
                                b,
                                &editor.cache,
                                path,
                                detail,
                                editor.prefs.hover_preview,
                                |_| {},
                            )
                        });
                        let text = if b.missing.contains(path) {
                            RichText::new(format!("Missing · {path}")).color(Color32::DARK_RED)
                        } else {
                            RichText::new(path)
                        };
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        ui.checkbox(&mut checked, text).on_hover_text(path);
                        if checked {
                            self.checked.insert(i);
                        } else {
                            self.checked.remove(&i);
                        }
                    });
                }
            });
        let label = if self.restoring {
            "Restore to Excluded"
        } else {
            "Archive selected"
        };
        ui.add_enabled(!self.checked.is_empty(), Button::new(label))
            .clicked()
            .then_some(Action::ApplyArchive)
    }

    pub(super) fn apply(&self, editor: &mut Editor) -> Result<(), String> {
        let b = editor.board.as_mut().unwrap();
        let indices: Vec<_> = self.checked.iter().copied().collect();
        b.change_archive(&indices, self.restoring)
            .map_err(|e| e.to_string())?;
        let n = indices.len();
        editor.message = if self.restoring {
            editor.prefs.collapsed = false;
            format!("Restored to Excluded · {n}")
        } else {
            format!("Archived · {n} · Restore with Archive in Excluded")
        };
        Ok(())
    }
}
