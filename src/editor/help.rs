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

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) enum Page {
    Shortcuts,
    License,
}

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const LICENSE: &str = include_str!("../../LICENSE");

fn license(ui: &mut Ui) {
    ui.label(REPOSITORY);
    for paragraph in LICENSE.replace("\r\n", "\n").trim().split("\n\n").skip(1) {
        ui.add_space(8.);
        ui.label(paragraph.replace('\n', " "));
    }
    ui.add_space(8.);
    ui.separator();
    ui.label("See THIRD-PARTY.txt in the download for dependency and font licenses.");
}

pub(super) fn show(ui: &Ui, page: &mut Page) -> bool {
    let modal = Modal::new("workspace-help".into()).show(ui.ctx(), |ui| {
        ui.set_width(600.);
        ui.heading(match page {
            Page::Shortcuts => "Keyboard and mouse shortcuts",
            Page::License => "MIT License",
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(*page)
            .auto_shrink([false, false])
            .max_height((ui.ctx().content_rect().height() - 150.).min(500.))
            .show(ui, |ui| match page {
                Page::Shortcuts => contents(ui),
                Page::License => license(ui),
            });
        ui.separator();
        ui.horizontal(|ui| {
            let close = ui.button("Close").clicked();
            let (label, next) = match page {
                Page::Shortcuts => ("License", Page::License),
                Page::License => ("Back to shortcuts", Page::Shortcuts),
            };
            if ui.button(label).clicked() {
                *page = next;
            }
            if ui.button("GitHub").on_hover_text(REPOSITORY).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(REPOSITORY));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(concat!("Image Sorter ", env!("CARGO_PKG_VERSION")));
            });
            close
        })
        .inner
    });
    modal.inner || modal.should_close() || ui.input(|i| i.key_pressed(Key::Escape))
}

fn contents(ui: &mut Ui) {
    use Action::*;
    ui.spacing_mut().item_spacing.y = 5.;
    section(
        ui,
        "Folder address",
        &[
            (
                Key("Ctrl + L"),
                "Select the folder address. Green marks an unopened draft.",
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
                "Scan the open folder and keep edits. Albums check only their members.",
            ),
        ],
    );
    ui.add(egui::Separator::default().spacing(12.));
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
    ui.add(egui::Separator::default().spacing(12.));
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
                Mouse("Drop in Excluded"),
                "For repeated images, keep other positions or exclude every position in this project.",
            ),
            (
                Button("Archive"),
                "In Excluded, archive images or restore them to Excluded. Refresh keeps archived paths hidden. Files stay in place.",
            ),
            (
                Button("Up"),
                "Click to return to the parent group. Drop items here to move them up.",
            ),
            (
                Mouse("Right-click a card"),
                "In Ordered, choose Create group (1) to group one card.",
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
                "Use Create group (n) in Ordered to group the selected cards. Preview selection shows images and Ordered groups.",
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
    ui.add(egui::Separator::default().spacing(12.));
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
                "Cycle through new cards or review missing images. Parentheses count affected positions.",
            ),
        ],
    );
    ui.add(egui::Separator::default().spacing(12.));
    section(
        ui,
        "Project",
        &[
            (
                Button("Projects"),
                "Open a project, scan a new root, duplicate the active tab or rename a named project.",
            ),
            (
                Button("New album"),
                "In the Album menu, create an album from the root’s selection. Clear the selection to start empty.",
            ),
            (
                Button("Add to album"),
                "Add each image once. Review existing references and choose whether to switch tabs after adding.",
            ),
            (
                Button("Copy arrangement"),
                "Keep selected groups and repeated positions. Review excluded and archived images before copying.",
            ),
            (
                Button("Show album references"),
                "Choose an album to compare. Filter with All images. In a root, use the status bar to switch albums or submit cards.",
            ),
            (
                Mouse("Right-click in an album"),
                "Remove from album drops membership. Excluded keeps the image in this album.",
            ),
            (
                Menu("Import / View"),
                "Changes apply immediately. Click outside or press Esc to close the menu and keep your selection.",
            ),
            (
                Menu("Sort"),
                "Reorder Pending once. Staged groups stay at the front.",
            ),
            (Key("Ctrl + Z"), "Undo an edit."),
            (Key("Ctrl + Shift + Z"), "Redo an edit."),
            (
                Key("Ctrl + S"),
                "Save the active tab’s order and settings. Original files stay in place.",
            ),
            (
                Button("Save all"),
                "Save every changed tab. Check Save failed for details and retry after resolving the error.",
            ),
            (
                Button("Auto-save"),
                "Save each tab after 3 seconds without order edits. Settings alone do not start the timer.",
            ),
            (Key("Ctrl + E"), "Export copies of all Ordered images."),
            (Key("F1"), "Open or close this help window."),
        ],
    );
}

fn section(ui: &mut Ui, title: &str, rows: &[(Action, &str)]) {
    const COLUMN: f32 = 205.;
    ui.add_space(3.);
    ui.strong(title);
    let top = ui.cursor().top();
    let x = ui.max_rect().left() + COLUMN;
    for &(action, text) in rows {
        // 先按右栏宽度排版说明，再让两栏在同一高度内居中。换行时保持键帽高度。
        let width = ui.available_width();
        let description = egui::WidgetText::from(shortcut(text)).into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            width - COLUMN - ui.spacing().item_spacing.x,
            egui::FontSelection::Default,
        );
        let height = ui.spacing().interact_size.y.max(description.size().y);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(width, height), layout, |ui| {
            ui.allocate_ui(egui::vec2(COLUMN, 18.), |ui| {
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
            ui.label(description);
        });
    }
    ui.painter().vline(
        x,
        top..=ui.min_rect().bottom(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}
