//! 实际标签按会话打开顺序显示，操作始终使用对应的工程 ID。
use super::{Board, Button, Color32, Editor, ProjectId, ScrollArea, SessionId, Ui, identity, kind};
use crate::editor::cards;

pub(super) enum TabAction {
    Switch(ProjectId),
    Close(ProjectId, bool),
}

fn tab(ui: &mut Ui, b: &Board, current: bool, reveal: bool) -> Option<TabAction> {
    let mut action = None;
    let suffix = if b.save_error.is_some() {
        " !"
    } else if b.has_changes() {
        " •"
    } else {
        ""
    };
    let name = cards::short_name(ui, b.name(), 148.);
    let fill = if current {
        Color32::from_rgb(220, 235, 252)
    } else {
        Color32::from_rgb(238, 241, 245)
    };
    let border = if current {
        cards::ACCENT
    } else {
        Color32::from_rgb(208, 215, 223)
    };
    let color = if b.save_error.is_some() {
        Color32::DARK_RED
    } else if current {
        Color32::from_rgb(18, 73, 125)
    } else {
        Color32::from_rgb(65, 76, 88)
    };
    let frame = egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1., border))
        .corner_radius(5.)
        .inner_margin(egui::Margin::symmetric(3, 2));
    let tab = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            let title = egui::RichText::new(format!("{name}{suffix}")).color(color);
            let title = if current { title.strong() } else { title };
            if ui
                .add(Button::new(title).frame_when_inactive(false))
                .on_hover_text(format!(
                    "{} · {}\n{}",
                    b.name(),
                    kind(b.kind()),
                    identity(b.id())
                ))
                .clicked()
            {
                action = Some(TabAction::Switch(b.id()));
            }
            if ui
                .add(
                    Button::new("×")
                        .min_size(egui::vec2(20., 20.))
                        .frame_when_inactive(false),
                )
                .on_hover_text(format!("Close {}", b.name()))
                .clicked()
            {
                action = Some(TabAction::Close(b.id(), b.has_changes()));
            }
        });
    });
    if current && reveal {
        ui.scroll_to_rect(tab.response.rect, Some(egui::Align::Center));
    }
    action
}

pub(super) fn show(ui: &mut Ui, editor: &Editor, session: SessionId) -> Option<TabAction> {
    let mut action = None;
    let mut tabs: Vec<_> = editor.boards().collect();
    tabs.sort_by_key(|b| b.session);
    let key = ui.make_persistent_id("front-session");
    let reveal = ui.data_mut(|d| {
        let changed = d.get_temp::<SessionId>(key) != Some(session);
        d.insert_temp(key, session);
        changed
    });
    ScrollArea::horizontal()
        .id_salt("project-tabs")
        .max_height(30.)
        .show(ui, |ui| {
            for b in tabs {
                let current = b.session == session;
                if let Some(clicked) = tab(ui, b, current, reveal) {
                    action = Some(clicked);
                }
            }
        });
    action
}
