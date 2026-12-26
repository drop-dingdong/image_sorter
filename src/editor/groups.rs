//! 按当前层的真实下标操作 Ordered 分组。显示名允许重复，不能用来寻找目标。
use super::{Board, Lane, Source, Tile};
use egui::{Area, Color32, Key, Modal, Order, Pos2, TextEdit, Ui, text::CCursorRange};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum GroupTarget {
    Current,
    Card(usize),
}

impl GroupTarget {
    pub fn for_shortcut(b: &Board) -> Option<Self> {
        match (b.selection.len(), b.selection.lane()) {
            (0, _) if !b.path.is_empty() => Some(Self::Current),
            (1, Some(Lane::Ordered)) => {
                let i = b.selection.indices().next()?;
                matches!(b.tile(Source(Lane::Ordered, i)), Tile::Folder(_)).then_some(Self::Card(i))
            }
            _ => None,
        }
    }
}

pub(super) enum Command {
    Jump(usize),
    Enter(usize),
    Rename(GroupTarget, Pos2),
    Ungroup(GroupTarget),
}

impl Command {
    pub fn apply(self, b: &mut Board, message: &mut String) -> Option<Rename> {
        match self {
            Self::Jump(depth) => {
                b.focus = Some(Source(Lane::Ordered, b.path[depth]));
                b.reveal = true;
                b.path.truncate(depth);
                b.selection.clear();
            }
            Self::Enter(index) => {
                b.focus = None;
                b.selection.clear();
                b.path.push(index);
            }
            Self::Rename(target, anchor) => {
                let mut path = b.path.clone();
                let name = match target {
                    GroupTarget::Current => b.group_name(),
                    GroupTarget::Card(i) => {
                        let Tile::Folder(g) = b.tile(Source(Lane::Ordered, i)) else {
                            return None;
                        };
                        path.push(i);
                        &g.name
                    }
                };
                return Some(Rename {
                    path,
                    name: name.to_owned(),
                    anchor,
                    first: true,
                    error: None,
                });
            }
            Self::Ungroup(target) => {
                let result = match target {
                    GroupTarget::Current => b.ungroup(),
                    GroupTarget::Card(i) => b.ungroup_card(i),
                };
                *message = match result {
                    Ok(()) => "Group dissolved".into(),
                    Err(e) => e.to_string(),
                };
            }
        }
        None
    }
}

pub(super) struct Rename {
    path: Vec<usize>,
    name: String,
    anchor: Pos2,
    first: bool,
    error: Option<String>,
}

impl Rename {
    // 输入框锚定在卡片标题或路径末段，独立浮层避免挤动相邻卡片和路径。
    pub fn show(&mut self, ui: &Ui, b: &mut Board, message: &mut String) -> bool {
        let id = egui::Id::new("rename-ordered-group");
        let area = Area::new(id)
            .order(Order::Foreground)
            .fixed_pos(self.anchor - egui::vec2(8., 10.))
            .movable(false);
        let popup = Modal::new(id)
            .area(area)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ui.ctx(), |ui| {
                let mut field = TextEdit::singleline(&mut self.name)
                    .desired_width(246.)
                    .hint_text("Group name")
                    .show(ui);
                if self.first {
                    field.response.request_focus();
                    field.state.clear_undoer();
                    field
                        .state
                        .cursor
                        .set_char_range(Some(CCursorRange::select_all(&field.galley)));
                    field.state.store(ui.ctx(), field.response.id);
                    self.first = false;
                }
                if field.response.changed() {
                    self.error = None;
                }
                if let Some(error) = &self.error {
                    ui.colored_label(Color32::DARK_RED, error);
                }
                ui.horizontal(|ui| {
                    let apply = ui.button("Rename").clicked()
                        || (field.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                    (apply, field.response)
                })
                .inner
            });
        if popup.should_close() || ui.input(|i| i.key_pressed(Key::Escape)) {
            return true;
        }
        let (apply, field) = popup.inner;
        if apply {
            if self.name.trim().is_empty() {
                self.error = Some("Enter a group name.".into());
            } else {
                match b.edit(|b| b.project.rename_group(&self.path, self.name.clone())) {
                    Ok(()) => {
                        *message = "Group renamed".into();
                        return true;
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            field.request_focus();
        }
        false
    }
}
