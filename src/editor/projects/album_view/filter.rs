//! 只过滤显示。选择、焦点和拖放始终使用工程中的原下标。
use super::{AlbumView, Board, Lane, Mark, Source, State};
use egui::Ui;
use std::sync::Arc;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub(in crate::editor) enum ReferenceFilter {
    #[default]
    All,
    Absent,
    Member,
    Repeated,
    Excluded,
    Archived,
}

impl ReferenceFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All images",
            Self::Absent => "Not in album",
            Self::Member => "In album",
            Self::Repeated => "Repeated",
            Self::Excluded => "Excluded",
            Self::Archived => "Archived",
        }
    }

    pub(in crate::editor) fn matches(self, mark: Mark<'_>) -> bool {
        match mark {
            Mark::File(positions) => match self {
                Self::All => true,
                Self::Absent => positions.is_empty(),
                Self::Member => !positions.is_empty(),
                Self::Repeated => positions.len() > 1,
                Self::Archived => positions.first().is_some_and(|p| p.lane == Lane::Archived),
                Self::Excluded => positions.first().is_some_and(|p| p.lane == Lane::Excluded),
            },
            Mark::Group(c) => match self {
                Self::All => true,
                Self::Absent => c.images > c.members,
                Self::Member => c.members > 0,
                Self::Repeated => c.positions > c.members,
                Self::Excluded => c.excluded > 0,
                Self::Archived => c.archived > 0,
            },
            _ => self == Self::All,
        }
    }

    pub(in crate::editor) fn menu(&mut self, ui: &mut Ui) -> bool {
        let before = *self;
        let response = ui
            .menu_button(format!("{} ▼", self.label()), |ui| {
                for value in [
                    Self::All,
                    Self::Absent,
                    Self::Member,
                    Self::Repeated,
                    Self::Excluded,
                    Self::Archived,
                ] {
                    if ui.selectable_value(self, value, value.label()).clicked() {
                        ui.close();
                    }
                }
            })
            .response;
        response.on_hover_text("Filter by album membership. In album includes excluded and archived members.\nGroups with any match are shown. Selecting a group includes the whole group.");
        *self != before
    }
}

pub(super) struct Visible {
    path: Vec<usize>,
    indices: Arc<[usize]>,
}

impl AlbumView {
    pub(in crate::editor) fn ready(&self) -> bool {
        matches!(self.state, State::Ready(_))
    }

    pub(in crate::editor::projects) fn filter_menu(&mut self, ui: &mut Ui) {
        let changed = ui
            .add_enabled_ui(self.ready(), |ui| self.filter.menu(ui))
            .inner;
        if changed {
            self.filtered.get_mut().clear();
            self.check_selection = true;
        }
    }

    pub(in crate::editor) fn filter(&self) -> ReferenceFilter {
        if self.ready() {
            self.filter
        } else {
            ReferenceFilter::All
        }
    }

    pub(in crate::editor) fn matches_file(&self, file: &str) -> bool {
        self.filter().matches(self.file(file))
    }
}

impl Board {
    pub(in crate::editor) fn reference_filter(&self) -> ReferenceFilter {
        self.album_view
            .as_deref()
            .map_or(ReferenceFilter::All, AlbumView::filter)
    }

    pub(in crate::editor) fn visible_cards(&self, lane: Lane) -> Option<Arc<[usize]>> {
        let view = self.album_view.as_ref()?;
        let filter = view.filter();
        if filter == ReferenceFilter::All {
            return None;
        }
        let path = if lane == Lane::Ordered {
            self.path.as_slice()
        } else {
            &[]
        };
        let mut cache = view.filtered.borrow_mut();
        if let Some(visible) = cache.get(&lane)
            && visible.path == path
        {
            return Some(visible.indices.clone());
        }
        let indices: Arc<[usize]> = (0..self.len(lane))
            .filter(|&i| filter.matches(view.mark(self, Source(lane, i))))
            .collect();
        cache.insert(
            lane,
            Visible {
                path: path.to_owned(),
                indices: indices.clone(),
            },
        );
        Some(indices)
    }

    pub(in crate::editor) fn reveal_unfiltered(&mut self) {
        if let Some(view) = &mut self.album_view {
            view.filter = ReferenceFilter::All;
            view.filtered.get_mut().clear();
        }
    }
}
