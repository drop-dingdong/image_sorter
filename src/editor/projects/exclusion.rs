//! 只在拖动涉及重复引用时核对影响范围。确认前工作区和历史保持不变。
use super::{Action, Board, Dialog, Page, ScrollArea, Ui};
use crate::editor::{Lane, Source, Tile};
use crate::project::ExclusionScope;
use indexmap::IndexMap;

pub(super) struct Review {
    pub source: Source,
    pub at: usize,
    dragged: IndexMap<String, usize>,
    outside: usize,
    fully_dragged: usize,
}

impl Dialog {
    pub(in crate::editor) fn exclusion(board: &Board, source: Source, at: usize) -> Option<Self> {
        if source.0 == Lane::Excluded || !board.project.has_repeated_references() {
            return None;
        }
        let mut dragged = IndexMap::new();
        for index in board.selection.items_for(source) {
            let Tile::File(file) = board.tile(Source(source.0, index)) else {
                return None;
            };
            *dragged.entry(file.to_owned()).or_insert(0) += 1;
        }
        if dragged.keys().all(|file| board.reference_count(file) == 1) {
            return None;
        }
        let mut outside = 0;
        let mut fully_dragged = 0;
        for (file, &count) in &dragged {
            let other = board.reference_count(file) - count;
            outside += other;
            fully_dragged += usize::from(other == 0);
        }
        Some(Self::new(
            board.session,
            Page::Exclusion(Review {
                source,
                at,
                dragged,
                outside,
                fully_dragged,
            }),
        ))
    }
}

impl Review {
    pub(super) fn show(&self, ui: &mut Ui, board: &Board) -> Option<Action> {
        ui.heading("Exclude repeated images?");
        ui.add(egui::Label::new(board.name()).truncate())
            .on_hover_text(board.name());
        ui.label(format!(
            "Images · {}     Positions outside this drag · {}",
            self.dragged.len(),
            self.outside
        ));
        ui.separator();
        ScrollArea::vertical().max_height(124.).show_rows(
            ui,
            ui.text_style_height(&egui::TextStyle::Body),
            self.dragged.len(),
            |ui, rows| {
                for i in rows {
                    let (file, &count) = self.dragged.get_index(i).unwrap();
                    let total = board.reference_count(file);
                    let label = format!("{count} of {total} dragged  ·  {file}");
                    ui.add(egui::Label::new(label).truncate())
                        .on_hover_text(file);
                }
            },
        );
        ui.separator();
        let mut action = None;
        if self.outside > 0 {
            ui.label(
                "Remove the dragged positions of images still used elsewhere in this project.",
            );
            if self.fully_dragged > 0 {
                ui.strong(format!(
                    "Images with all positions dragged will still move to Excluded · {}",
                    self.fully_dragged
                ));
            }
            if ui.button("Keep other positions").clicked() {
                action = Some(Action::ResolveExclusion(ExclusionScope::DraggedOnly));
            }
            ui.separator();
        }
        ui.label("Move each listed image to Excluded once, removing all its positions from Ordered and Pending in this project.");
        if ui.button("Exclude all positions").clicked() {
            action = Some(Action::ResolveExclusion(ExclusionScope::AllPositions));
        }
        action
    }
}
