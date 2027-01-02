//! 只使用 Selected / Images 左侧的空位，统计和当前工程的保存状态优先。
use super::super::{
    Dialog, Page,
    transfer::{Mode, Picker},
};
use super::{AlbumView, Chooser, Editor, State, identity};
use crate::editor::cards;
use egui::{Align, Button, Color32, Layout, Popup, Ui, vec2};

enum Control {
    Submit(Mode),
    Hide,
}

impl AlbumView {
    fn controls(&mut self, ui: &mut Ui, editor: &Editor) -> Option<Control> {
        let board = editor.board.as_ref()?;
        let open = editor.background.iter().find(|b| self.matches(b.id()));
        self.update(ui, &board.dir, open);
        ui.spacing_mut().item_spacing.x = 4.;
        let space = ui.available_width();
        let compact = space < 360.;
        let short_add = space < 450.;
        let (state, help) = match &self.state {
            State::Unknown(error) => ("Unknown", error.as_str()),
            State::Loading(_) | State::Reload => ("Loading…", "Reading album positions"),
            State::Ready(_) => match open {
                Some(b) if b.has_changes() => ("Open · unsaved", "Including unsaved album edits"),
                Some(_) => ("Open tab", "Showing the open album"),
                None => ("Disk snapshot", "Reload to check for external edits"),
            },
        };
        // 优先缩短 Add 和状态，再缩略名称。预留最长筛选项和下拉箭头。
        let reserve = if compact {
            217.
        } else if short_add {
            292.
        } else {
            346.
        };
        let width = (space - reserve).clamp(45., 160.);
        let name = cards::short_name(ui, &self.target.name, width - 27.);
        let button = ui
            .add_sized([width, 20.], Button::new(format!("{name} ▼")).truncate())
            .on_hover_text(format!(
                "{} · {state}\n{help}\n{}\nClick to change album.",
                self.target.name,
                identity(self.target.id)
            ));
        let popup = Popup::menu(&button)
            .id(ui.id().with(("album-picker", board.session)))
            .layout(Layout::top_down(Align::Min))
            .width(410.)
            .show(|ui| {
                ui.set_width(410.);
                let chooser = self.chooser.get_or_insert_with(|| {
                    Chooser::new(editor, crate::project::AlbumSource::Root(board.id()))
                });
                let picked = chooser.show(ui, editor);
                if picked.is_some() || ui.button("Cancel").clicked() {
                    ui.close();
                }
                picked
            });
        if popup.is_none() {
            self.chooser = None;
        }
        if let Some(target) = popup.and_then(|out| out.inner) {
            *self = *Self::new(target);
            ui.ctx().request_repaint();
            return None;
        }
        if !compact {
            let color = if matches!(self.state, State::Unknown(_)) {
                Color32::DARK_RED
            } else {
                ui.visuals().text_color()
            };
            ui.colored_label(color, state).on_hover_text(help);
        } else if !self.ready() {
            ui.strong(if matches!(self.state, State::Unknown(_)) {
                "?"
            } else {
                "…"
            })
            .on_hover_text(help);
        } else if open.is_some_and(|b| b.has_changes()) {
            ui.strong("•").on_hover_text(state);
        }
        if ui
            .button("↻")
            .on_hover_text("Reload album references")
            .clicked()
        {
            self.reload();
            ui.ctx().request_repaint();
        }
        self.filter_menu(ui);
        let mut submit = None;
        ui.add_enabled_ui(self.ready() && board.selection.len() > 0, |ui| {
            if ui
                .button(if short_add { "Add" } else { "Add to album" })
                .on_hover_text(format!(
                    "Review images for {} without choosing the album again.",
                    self.target.name
                ))
                .clicked()
            {
                submit = Some(Control::Submit(Mode::Add));
            }
            ui.menu_button("▼", |ui| {
                if ui
                    .button("Copy arrangement")
                    .on_hover_text(Mode::Copy.hint())
                    .clicked()
                {
                    submit = Some(Control::Submit(Mode::Copy));
                    ui.close();
                }
            })
            .response
            .on_hover_text("Copy arrangement to this album");
        })
        .response
        .on_disabled_hover_text("Select cards and wait for album references to load.");
        if ui
            .button("×")
            .on_hover_text("Hide album references and clear the filter")
            .clicked()
        {
            return Some(Control::Hide);
        }
        submit
    }
}

impl Editor {
    pub(in crate::editor) fn album_references_bar(&mut self, ui: &mut Ui) {
        let Some(mut view) = self.board.as_mut().and_then(|b| b.album_view.take()) else {
            return;
        };
        let locked = self.dialog_open() || self.search.is_some();
        let width = (ui.available_width() - 64.).clamp(246., 478.);
        let result = ui
            .allocate_ui_with_layout(
                vec2(width, 21.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_width(width);
                    if ui.is_enabled() && locked {
                        crate::editor::lock_workspace(ui);
                    }
                    ui.add_enabled_ui(self.drag.is_none(), |ui| view.controls(ui, self))
                        .inner
                },
            )
            .inner;
        ui.separator();
        if let Some(Control::Submit(mode)) = result {
            let board = self.board.as_ref().unwrap();
            let preview = Picker::direct(self, board, mode, view.target.clone());
            self.projects = Some(Dialog::new(board.session, Page::Manage(preview)));
        }
        if !matches!(result, Some(Control::Hide)) {
            let board = self.board.as_mut().unwrap();
            // 普通帧不遍历选择。重读或编辑后等索引就绪再去掉被隐藏的卡片。
            let check = view.ready() && std::mem::take(&mut view.check_selection);
            board.album_view = Some(view);
            if check
                && let Some(lane) = board.selection.lane()
                && board.selection.len() > 0
                && let Some(visible) = board.visible_cards(lane)
            {
                board.selection.retain_visible(&visible);
            }
        }
    }
}
