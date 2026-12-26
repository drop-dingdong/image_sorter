use crate::project::{ImportSettings, SortBy};
use egui::Ui;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub names: bool,
    pub numbers: bool,
    pub extensions: bool,
    pub hover_preview: bool,
    pub autosave: bool,
    pub split: f32,
    pub pending: f32,
    pub collapsed: bool,
    pub initial: ImportSettings,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            names: true,
            numbers: true,
            extensions: true,
            hover_preview: true,
            autosave: false,
            split: 0.68,
            pending: 0.72,
            collapsed: false,
            initial: Default::default(),
        }
    }
}

fn config() -> io::Result<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| io::Error::other("No config directory"))?;
    Ok(base.join("image_sorter/preferences.json"))
}

impl Preferences {
    pub fn load() -> Self {
        config()
            .ok()
            .and_then(|path| fs::read(path).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let path = config()?;
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&serde_json::to_vec_pretty(self)?)?;
        temp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn menu(&mut self, ui: &mut Ui) {
        ui.menu_button("View", |ui| {
            ui.checkbox(&mut self.names, "File names");
            ui.checkbox(&mut self.extensions, "Extensions");
            ui.checkbox(&mut self.numbers, "Order badges");
            ui.checkbox(&mut self.hover_preview, "Hover preview");
            ui.checkbox(&mut self.collapsed, "Collapse Excluded");
        });
    }
}

use SortBy::*;
const CHOICES: [(SortBy, &str); 5] = [
    (Name, "File name"),
    (Modified, "Modified"),
    (Created, "Created"),
    (Size, "File size"),
    (Extension, "File type"),
];
pub fn import_menu(ui: &mut Ui, order: &mut ImportSettings, width: f32) {
    let by = CHOICES.iter().find(|(k, _)| *k == order.by).unwrap().1;
    let direction = if order.descending {
        "Descending"
    } else {
        "Ascending"
    };
    let label = if width < 132. {
        "Import".to_string()
    } else if width < 210. {
        format!("Import · {by}")
    } else {
        format!("Import · {by} · {direction}")
    };
    egui::ComboBox::from_id_salt("import")
        .width(width)
        .height(300.)
        .truncate()
        .selected_text(label)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.strong("Sort new images");
            for (key, label) in CHOICES {
                ui.selectable_value(&mut order.by, key, label);
            }
            ui.separator();
            ui.radio_value(&mut order.descending, false, "Ascending");
            ui.radio_value(&mut order.descending, true, "Descending");
            ui.separator();
            ui.checkbox(&mut order.prepend, "New first").on_hover_text(
                "Insert new images before the first individual image in Pending. Keep existing cards in order.",
            );
        })
        .response
        .on_hover_text(format!("{by} · {direction}\nSort new files on Open or Refresh. Use Sort in Pending for existing files."));
}

pub fn pending_menu(ui: &mut Ui) -> Option<ImportSettings> {
    let mut selected = None;
    ui.menu_button("Sort", |ui| {
        ui.strong("Apply once to Pending");
        egui::Grid::new("sort-pending").show(ui, |ui| {
            for (by, label) in CHOICES {
                ui.label(label);
                for (descending, text) in [(false, "Ascending"), (true, "Descending")] {
                    if ui.button(text).clicked() {
                        selected = Some(ImportSettings {
                            by,
                            descending,
                            prepend: false,
                        });
                        ui.close();
                    }
                }
                ui.end_row();
            }
        });
    })
    .response
    .on_hover_text(
        "Move all Pending groups to the front in their current order. Sort only individual images.",
    );
    selected
}

#[test]
fn old_preferences_enable_hover_and_a_disabled_preview_round_trips() {
    let mut prefs: Preferences = serde_json::from_str(r#"{"names":false}"#).unwrap();
    assert!(prefs.hover_preview && !prefs.names);
    prefs.hover_preview = false;
    let data = serde_json::to_vec(&prefs).unwrap();
    assert!(
        !serde_json::from_slice::<Preferences>(&data)
            .unwrap()
            .hover_preview
    );
}
