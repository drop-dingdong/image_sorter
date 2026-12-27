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

pub(super) fn show(ui: &Ui) -> bool {
    let modal = Modal::new("workspace-help".into()).show(ui.ctx(), |ui| {
        ui.set_width(540.);
        ui.heading("Keyboard and mouse shortcuts");
        ui.separator();
        egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 150.).min(500.)).show(ui, |ui| {
            section(ui, "Folder address", &[
                ("Ctrl + L", "Select the folder address. An amber border marks an unopened path."),
                ("Up / Down", "Choose a folder. Left and Right move the text cursor."),
                ("Tab / click a folder", "Complete the path and keep typing."),
                ("Enter", "Accept an explicit choice, otherwise open the typed path."),
                ("Esc", "Dismiss suggestions, then restore the current folder."),
                ("F5 in the address", "Reload suggestions. Refresh always scans the open project."),
            ]);
            section(ui, "Selection", &[
                ("Ctrl + click", "Toggle a card. Select within one panel and level."),
                ("Shift + click", "Select a range. Add Ctrl to keep earlier selections."),
                ("Drag empty space", "Replace the selection with the cards inside the box."),
                ("Ctrl + A", "Select all in the panel under the pointer."),
                ("Esc", "Cancel a drag, clear selection, or go up one level."),
            ]);
            section(ui, "Moving and grouping", &[
                ("Drag a selection", "Move cards in display order. Drop on a selected slot to gather them there."),
                ("Edge / blank space", "Insert at an edge or append on empty space."),
                ("Center in Ordered", "Drop on an image to group or on a group to add items."),
                ("Up", "Click to return to the parent. Drop here to move items up."),
                ("Right-click a card", "Group items in Ordered or split a staged group in Pending."),
                ("F2", "Rename one selected Ordered group, or the current group with no selection."),
                ("Group menu", "Rename or ungroup the current group. Double-click its name to rename."),
                ("Enter / Esc", "Apply or cancel a group name edit."),
            ]);
            section(ui, "Browsing", &[
                ("Click / Space", "Preview an image or the selection. Use Find images for staged groups."),
                ("Left / Right", "Previous or next image. Home and End go to the first and last."),
                ("Esc in preview", "Return to the workspace or search results."),
                ("Ctrl + F", "Find images and locate matching cards."),
                ("New / Missing", "Cycle through new cards or manage missing images."),
            ]);
            section(ui, "Project", &[
                ("F5", "Refresh files and keep current edits. Open reloads the saved order."),
                ("Import / Sort", "Import sets the order for new files. Sort reorders existing Pending cards once."),
                ("Ctrl + Z / Ctrl + Shift + Z", "Undo or redo an edit."),
                ("Ctrl + S", "Save the order and settings. Original files stay in place."),
                ("Ctrl + E", "Export copies of all Ordered images."),
                ("F1", "Open or close this help window."),
            ]);
        });
        ui.separator();
        ui.button("Close").clicked()
    });
    modal.inner || modal.should_close() || ui.input(|i| i.key_pressed(Key::Escape))
}

fn section(ui: &mut Ui, title: &str, rows: &[(&str, &str)]) {
    ui.add_space(6.);
    ui.strong(title);
    for &(key, text) in rows {
        ui.horizontal_top(|ui| {
            ui.allocate_ui(egui::vec2(166., 0.), |ui| {
                ui.label(shortcut(key));
            });
            ui.add(egui::Label::new(shortcut(text)).wrap());
        });
    }
}
