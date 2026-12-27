//! 工作区帮助随窗口高度滚动，空工程也可查看。
use egui::{Key, Modal, Ui};

// 快捷键输入统一使用 egui 的 Modifiers::COMMAND。仅替换固定提示，不改动用户文本。
pub(super) fn shortcut(text: &str) -> std::borrow::Cow<'_, str> {
    if cfg!(target_os = "macos") && text.contains("Ctrl") {
        text.replace("Ctrl", "Cmd").into()
    } else {
        text.into()
    }
}

#[derive(Clone, Copy)]
enum Action {
    Key(&'static str),
    Button(&'static str),
    Menu(&'static str),
    Mouse(&'static str),
}

pub(super) fn show(ui: &Ui) -> bool {
    let modal = Modal::new("workspace-help".into()).show(ui.ctx(), |ui| {
        ui.set_width(600.);
        ui.heading("Keyboard and mouse shortcuts");
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 150.).min(500.))
            .show(ui, contents);
        ui.separator();
        ui.button("Close").clicked()
    });
    modal.inner || modal.should_close() || ui.input(|i| i.key_pressed(Key::Escape))
}

fn contents(ui: &mut Ui) {
    use Action::*;
    section(
        ui,
        "Folder address",
        &[
            (
                Key("Ctrl + L"),
                "Select the folder address. Amber marks an unopened path.",
            ),
            (
                Key("Up / Down"),
                "Choose a suggestion. Left and Right move the text cursor.",
            ),
            (
                Key("Tab"),
                "Complete the path. Clicking a suggestion also completes it.",
            ),
            (
                Key("Enter"),
                "Complete a highlighted choice, or open the typed path.",
            ),
            (
                Key("Esc"),
                "Dismiss suggestions or an error first. With no popup, stop editing and restore the open folder.",
            ),
            (Key("F5"), "Reload suggestions while editing the address."),
            (
                Button("Refresh"),
                "Scan the open folder and keep edits. Open reloads the saved order.",
            ),
        ],
    );
    section(
        ui,
        "Selection",
        &[
            (
                Mouse("Ctrl + click"),
                "Toggle a card. Select within one panel and level.",
            ),
            (
                Mouse("Shift + click"),
                "Select a range. Add Ctrl to keep earlier selections.",
            ),
            (
                Mouse("Drag empty space"),
                "Replace the selection with the cards inside the box.",
            ),
            (
                Key("Ctrl + A"),
                "Select all in the panel under the pointer.",
            ),
            (
                Key("Esc"),
                "Cancel a drag, clear selection, or go up one level.",
            ),
        ],
    );
    section(
        ui,
        "Moving and grouping",
        &[
            (
                Mouse("Drag a selection"),
                "Move cards in display order. Drop on a selected slot to gather them there.",
            ),
            (
                Mouse("Drop at an edge"),
                "Insert beside a card. Drop on blank space to append.",
            ),
            (
                Mouse("Drop on a card"),
                "In Ordered, drop on an image to group or on a group to add items.",
            ),
            (
                Button("Up"),
                "Click to return to the parent group. Drop items here to move them up.",
            ),
            (
                Mouse("Right-click a card"),
                "In Ordered, use Create group for one item or the selection.",
            ),
            (
                Mouse("Right-click a group"),
                "For a single Ordered group, choose Enter group, Rename or Ungroup.",
            ),
            (
                Mouse("Right-click in Pending"),
                "On a staged group, choose Split this group here. Nested groups stay intact.",
            ),
            (
                Mouse("Right-click selection"),
                "Preview selection is available for images and Ordered groups.",
            ),
            (
                Menu("Group"),
                "Rename or ungroup the current group. Double-click its name to rename.",
            ),
            (
                Key("F2"),
                "Rename one selected Ordered group, or the current group with no selection.",
            ),
            (Key("Enter / Esc"), "Apply or cancel a group name edit."),
        ],
    );
    section(
        ui,
        "Browsing",
        &[
            (
                Mouse("Click an image"),
                "Open the image. Use Find images to preview inside staged groups.",
            ),
            (Key("Space"), "Preview the selection."),
            (
                Key("Left / Right"),
                "Previous or next image. Home and End go to the first and last.",
            ),
            (
                Key("Esc"),
                "Leave the preview and return to the workspace or search results.",
            ),
            (Key("Ctrl + F"), "Find images and locate matching cards."),
            (
                Button("New / Missing"),
                "Cycle through new cards or manage missing images.",
            ),
        ],
    );
    section(
        ui,
        "Project",
        &[
            (
                Menu("Import / View"),
                "Change import order or display options. Changes apply immediately. Click outside or press Esc to close.",
            ),
            (
                Menu("Sort"),
                "Reorder Pending once. Staged groups stay at the front.",
            ),
            (Key("Ctrl + Z"), "Undo an edit."),
            (Key("Ctrl + Shift + Z"), "Redo an edit."),
            (
                Key("Ctrl + S"),
                "Save the order and settings. Original files stay in place.",
            ),
            (Key("Ctrl + E"), "Export copies of all Ordered images."),
            (Key("F1"), "Open or close this help window."),
        ],
    );
}

fn section(ui: &mut Ui, title: &str, rows: &[(Action, &str)]) {
    const COLUMN: f32 = 205.;
    ui.add_space(8.);
    ui.strong(title);
    let top = ui.cursor().top();
    let x = ui.max_rect().left() + COLUMN;
    for &(action, text) in rows {
        ui.horizontal(|ui| {
            ui.allocate_ui(egui::vec2(COLUMN, 0.), |ui| {
                ui.set_width(COLUMN);
                let (kind, name) = match action {
                    Action::Key(name) => ("Key", name),
                    Action::Button(name) => ("Button", name),
                    Action::Menu(name) => ("Menu", name),
                    Action::Mouse(name) => ("Mouse", name),
                };
                ui.add_sized(
                    [44., 18.],
                    egui::Label::new(egui::RichText::new(kind).size(12.)),
                );
                let label = shortcut(name);
                if matches!(action, Action::Key(_)) {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(5, 1))
                        .corner_radius(3)
                        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                        .fill(ui.visuals().faint_bg_color)
                        .show(ui, |ui| {
                            ui.label(label);
                        });
                } else if matches!(action, Action::Mouse(_)) {
                    ui.label(label);
                } else {
                    ui.strong(label);
                }
            });
            ui.add(egui::Label::new(shortcut(text)).wrap());
        });
    }
    ui.painter().vline(
        x,
        top..=ui.min_rect().bottom(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}
