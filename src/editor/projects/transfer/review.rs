use super::{
    Action, Button, Color32, Manage, Mode, Review, ScrollArea, Ui,
    batch::{Batch, Entry, Plan, Status},
    identity,
};
use crate::editor::board::position;
use egui::{Checkbox, Label, RichText};

impl Review {
    pub(in crate::editor::projects) fn show(&mut self, ui: &mut Ui) -> Option<Action> {
        let copy = self.picker.mode == Mode::Copy;
        let batch = &mut self.batch;
        let existing = batch.entries.len() - batch.new;
        ui.heading(if copy {
            "Review arrangement"
        } else {
            "Review images"
        });
        ui.add(Label::new(format!("Album · {}", self.info.name)).truncate())
            .on_hover_text(identity(self.info.id));
        ui.strong(format!(
            "New · {}    Already in album · {existing}    Missing among new · {}",
            batch.new, batch.missing_new
        ));
        ui.label(if copy {
            "Keep groups and repeated positions. Skipping an image removes all its copies from this batch and drops empty groups."
        } else {
            "Add each checked image once, without groups. Existing positions stay in place."
        });
        if batch.repeated > 0 || batch.excluded > 0 {
            ui.label(format!(
                "Repeated in selection · {}    Excluded in album · {}",
                batch.repeated, batch.excluded
            ));
        }
        if batch.archived > 0 {
            ui.label(format!(
                "Archived in album · {}    Check to restore to Pending.",
                batch.archived
            ));
        }
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.preview, false, "Images");
            ui.selectable_value(&mut self.preview, true, "Pending preview");
        });
        if self.preview {
            if let Ok(plan) = &self.plan {
                ui.label("New positions at the end of Pending");
                if plan.next.is_none() {
                    ui.label("No images selected.");
                }
                ScrollArea::vertical()
                    .id_salt("pending-preview")
                    .max_height(130.)
                    .show_rows(
                        ui,
                        ui.text_style_height(&egui::TextStyle::Body),
                        plan.preview.len(),
                        |ui, range| {
                            for row in &plan.preview[range] {
                                ui.add(Label::new(row).truncate()).on_hover_text(row);
                            }
                        },
                    );
            }
        } else {
            changed = batch.choices(ui, self.plan.as_ref().ok());
        }
        if changed {
            self.plan = batch.plan(&self.before, self.info.kind, &self.picker);
        }
        let mut enabled = false;
        let mut label = if copy {
            "Copy to Pending"
        } else {
            "Add to Pending"
        };
        match &self.plan {
            Err(error) => {
                ui.colored_label(Color32::DARK_RED, error);
            }
            Ok(plan) => {
                enabled = plan.next.is_some();
                if !copy && existing > 0 && plan.existing + plan.restored == 0 {
                    label = "Add new only";
                }
                ui.strong(format!(
                    "Positions to add · {}    Restore · {}    Skipped images · {}",
                    plan.positions,
                    plan.restored,
                    batch.entries.len() - plan.images
                ));
                if !plan.missing.is_empty() {
                    ui.colored_label(
                        Color32::DARK_RED,
                        format!("Missing images included by path · {}", plan.missing.len()),
                    );
                }
                if let Some(v) = plan.upgrade {
                    ui.label(format!("Saving or auto-saving will use order format v{v}. Older builds may not open it."));
                }
            }
        }
        if let Some(switch) = &mut self.switch {
            ui.checkbox(switch, "Switch to album after adding")
                .on_hover_text("Remember this choice for this window. Undo in the album tab.");
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(enabled, Button::new(label)).clicked() {
                return Some(Action::AddToAlbum);
            }
            if !self.picker.targets.is_empty() && ui.button("Choose another album").clicked() {
                return Some(Action::Manage(Manage::Albums(self.picker.clone())));
            }
            None
        })
        .inner
    }
}

impl Batch {
    fn choices(&mut self, ui: &mut Ui, plan: Option<&Plan>) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for (status, label, total) in [
                (Status::New, "New images", self.new),
                (
                    Status::Existing,
                    "Add references",
                    self.entries.len() - self.new - self.excluded - self.archived,
                ),
                (Status::Excluded, "Restore excluded", self.excluded),
                (Status::Archived, "Restore archived", self.archived),
            ] {
                if total == 0 {
                    continue;
                }
                let count = match plan {
                    Some(plan) => match status {
                        Status::New => plan.images - plan.restored - plan.existing,
                        Status::Existing => plan.existing,
                        Status::Excluded => plan.restored - plan.from_archive,
                        Status::Archived => plan.from_archive,
                    },
                    None => self
                        .entries
                        .values()
                        .filter(|e| e.status == status && e.selected)
                        .count(),
                };
                let mut all = count == total;
                let partial = count > 0 && !all;
                if ui
                    .add(Checkbox::new(&mut all, label).indeterminate(partial))
                    .changed()
                {
                    for entry in self.entries.values_mut().filter(|e| e.status == status) {
                        entry.selected = all;
                    }
                    changed = true;
                }
            }
        });
        ScrollArea::vertical()
            .id_salt("album-review")
            .max_height(120.)
            .show_rows(
                ui,
                ui.spacing().interact_size.y,
                self.entries.len(),
                |ui, range| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    for &index in &self.display[range] {
                        let (path, entry) = self.entries.get_index_mut(index).unwrap();
                        changed |= entry.checkbox(ui, path);
                    }
                },
            );
        changed
    }
}

impl Entry {
    fn checkbox(&mut self, ui: &mut Ui, path: &str) -> bool {
        let prefix = match self.status {
            Status::New if self.missing => "Add missing".into(),
            Status::New => "Add".into(),
            _ if self.target.len() > 1 => format!("Existing · {} positions", self.target.len()),
            _ => format!("Existing · {}", self.locations()),
        };
        let text = if self.source.len() > 1 {
            format!("{prefix} · ×{} selected · {path}", self.source.len())
        } else {
            format!("{prefix} · {path}")
        };
        let mut caption = RichText::new(text);
        if self.missing {
            caption = caption.color(Color32::DARK_RED);
        }
        let response = ui.checkbox(&mut self.selected, caption);
        response
            .on_hover_ui(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.strong(path);
                ui.label(format!(
                    "Positions in selection · {} (in display order)",
                    self.source.len()
                ));
                ui.label(
                    self.source
                        .iter()
                        .map(|&i| position([i]))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                if !self.target.is_empty() {
                    ui.label(format!("Positions in album · {}", self.target.len()));
                    ui.label(self.locations());
                }
                if self.status == Status::Archived {
                    ui.label("Check to restore this archived image to Pending.");
                } else if self.status == Status::Excluded {
                    ui.label("Check to remove this image from Excluded and restore it to Pending.");
                }
                if self.missing {
                    ui.label("Missing file");
                }
            })
            .changed()
    }
}
