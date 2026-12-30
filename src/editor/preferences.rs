use crate::project::{ImportSettings, ProjectId, SortBy};
use egui::{
    PopupCloseBehavior, Ui,
    menu::{MenuButton, MenuConfig},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

// 设置立即生效，可连续更改多项。Sort 等命令菜单仍在执行后关闭。
const SETTINGS_CLOSE: PopupCloseBehavior = PopupCloseBehavior::CloseOnClickOutside;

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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) recent_projects: Arc<Vec<(PathBuf, String)>>,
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
            recent_projects: Arc::default(),
        }
    }
}

const FILE: &str = "image_sorter/preferences.json";

fn config() -> io::Result<PathBuf> {
    dirs::config_dir()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(FILE))
        .ok_or_else(|| io::Error::other("No config directory"))
}

// 旧版在所有平台都使用 XDG / HOME。相对路径不能用作配置目录。
fn legacy_config() -> Option<PathBuf> {
    let absolute = |key| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|dir| dir.join(".config")))
        .map(|dir| dir.join(FILE))
}

impl Preferences {
    pub(super) fn last_project(&self, dir: &Path) -> Option<ProjectId> {
        let path = std::path::absolute(dir).ok()?;
        let (_, id) = self
            .recent_projects
            .iter()
            .find(|(root, _)| *root == path)?;
        ProjectId::parse_named(id)
    }

    // Default 不需要记录。只在本机保留最近 32 个使用命名工程的目录。
    pub(super) fn remember_project(&mut self, dir: &Path, id: ProjectId) {
        let Ok(path) = std::path::absolute(dir) else {
            return;
        };
        if path.to_str().is_none() {
            return;
        }
        let recent = Arc::make_mut(&mut self.recent_projects);
        recent.retain(|(root, _)| *root != path);
        if let ProjectId::Named(value) = id {
            recent.insert(0, (path, format!("{value:032x}")));
        }
        recent.truncate(32);
    }

    pub fn load() -> Self {
        config()
            .and_then(|path| Self::read(&path, legacy_config().as_deref()))
            .unwrap_or_default()
    }

    fn read(path: &Path, legacy: Option<&Path>) -> io::Result<Self> {
        // 仅在新位置不存在时读取旧文件。下次用户修改偏好才写新位置。
        let data = match fs::read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let old = legacy.filter(|old| *old != path).ok_or(e)?;
                fs::read(old)?
            }
            result => result?,
        };
        Ok(serde_json::from_slice(&data)?)
    }

    pub fn save(&self) -> io::Result<()> {
        self.write(&config()?)
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&serde_json::to_vec_pretty(self)?)?;
        temp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn menu(&mut self, ui: &mut Ui) {
        MenuButton::new("View")
            .config(MenuConfig::default().close_behavior(SETTINGS_CLOSE))
            .ui(ui, |ui| {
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
        .close_behavior(SETTINGS_CLOSE)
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

#[test]
fn legacy_preferences_are_read_only_when_native_settings_are_absent() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("old").join(FILE);
    let native = root.path().join("新 位置").join(FILE);
    let mut prefs = Preferences {
        names: false,
        ..Default::default()
    };
    prefs.write(&old).unwrap();
    let load = || Preferences::read(&native, Some(&old));
    assert!(load().unwrap() == prefs);
    assert!(!native.exists());
    prefs.numbers = false;
    prefs.write(&native).unwrap();
    assert!(load().unwrap() == prefs);
    assert!(Preferences::read(&old, None).unwrap().numbers);
    fs::write(&native, "{").unwrap();
    assert!(load().is_err());
}

#[test]
fn native_preferences_path_is_absolute_and_user_specific() {
    let path = config().unwrap();
    assert!(path.is_absolute() && path.ends_with(FILE));
    #[cfg(target_os = "macos")]
    assert!(path.ends_with(Path::new("Library/Application Support").join(FILE)));
    #[cfg(windows)]
    assert_eq!(path, dirs::data_dir().unwrap().join(FILE));
}

#[test]
fn named_project_memory_is_local_bounded_and_skips_default() {
    let dir = tempfile::tempdir().unwrap();
    let mut prefs = Preferences::default();
    let id = ProjectId::Named(std::num::NonZeroU128::new(42).unwrap());
    for i in 0..33 {
        prefs.remember_project(&dir.path().join(i.to_string()), id);
    }
    assert_eq!(prefs.last_project(&dir.path().join("0")), None);
    assert_eq!(prefs.last_project(&dir.path().join("1")), Some(id));
    prefs.remember_project(&dir.path().join("1"), ProjectId::Default);
    assert_eq!(prefs.last_project(&dir.path().join("1")), None);
    assert_eq!(prefs.recent_projects.len(), 31);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
