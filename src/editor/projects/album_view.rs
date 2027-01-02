//! 一个来源会话只查看一个相册。读取与索引都在后台进行，不打开标签或写入记录。
mod controls;
mod filter;
use super::{
    AlbumSource, Board, Button, Editor, NamedProject, ProjectInfo, ProjectKind, ProjectList,
    ScanJob, ScrollArea, SessionId, Ui, identity,
};
use crate::editor::{Lane, Source, Tile, board::position, cards};
use crate::project::{Group, ImagePosition, Item};
use egui::{Color32, Rect, vec2};
pub(in crate::editor) use filter::ReferenceFilter;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

pub(super) struct Chooser {
    source: AlbumSource,
    discovery: Option<ScanJob<ProjectList>>,
    albums: Vec<ProjectInfo>,
    notice: String,
}

impl Chooser {
    pub(super) fn new(editor: &Editor, source: AlbumSource) -> Self {
        let root = editor.board.as_ref().unwrap().dir.clone();
        let albums = editor
            .boards()
            .filter(|b| b.kind() == ProjectKind::Album(source))
            .map(|b| ProjectInfo {
                id: b.id(),
                name: b.name().into(),
                kind: b.kind(),
            })
            .collect();
        let mut notice = String::new();
        let discovery =
            ScanJob::spawn(move |_| ProjectList::discover(&root).map_err(|e| e.to_string()))
                .map_err(|e| notice = e.to_string())
                .ok();
        Self {
            source,
            discovery,
            albums,
            notice,
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, editor: &Editor) -> Option<ProjectInfo> {
        ui.heading("Show album references");
        ui.label(match self.source {
            AlbumSource::Directory => {
                "Choose an unassigned album. This view keeps your directory selection."
            }
            AlbumSource::Root(_) => {
                "Choose an album linked to this root. Open tabs include unsaved edits."
            }
        });
        if let Some(job) = &self.discovery {
            let Some(result) = job.poll() else {
                job.status(ui);
                return None;
            };
            self.discovery = None;
            match result {
                Ok(list) => {
                    let open: HashSet<_> = editor.open_projects().collect();
                    let kind = ProjectKind::Album(self.source);
                    self.albums.extend(
                        list.projects
                            .into_iter()
                            .filter(|p| p.kind == kind && !open.contains(&p.id)),
                    );
                    self.albums
                        .sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
                    if !list.issues.is_empty() || list.recoverable.iter().any(|p| p.kind == kind) {
                        self.notice =
                            "Some records are unavailable. Check Projects for details.".into();
                    }
                }
                Err(error) => self.notice = error,
            }
        }
        if !self.notice.is_empty() {
            ui.add(egui::Label::new(&self.notice).truncate())
                .on_hover_text(&self.notice);
        }
        if self.albums.is_empty() {
            ui.label("No available albums for this source.");
        }
        let mut picked = None;
        ScrollArea::vertical().max_height(235.).show(ui, |ui| {
            for album in &self.albums {
                ui.horizontal(|ui| {
                    let id = identity(album.id);
                    let state = match editor.boards().find(|b| b.id() == album.id) {
                        Some(b) if b.has_changes() => "Unsaved",
                        Some(_) => "Open",
                        None => "On disk",
                    };
                    let button = Button::new(format!("View · {}", album.name)).truncate();
                    if ui
                        .add_sized([ui.available_width() - 145., 25.], button)
                        .on_hover_text(format!("{}\n{id}", album.name))
                        .clicked()
                    {
                        picked = Some(album.clone());
                    }
                    ui.label(format!("{state} · {id:.8}"));
                });
            }
        });
        picked
    }
}

type Locations = HashMap<String, Vec<ImagePosition>>;

enum State {
    Reload,
    Loading(ScanJob<(String, Locations)>),
    Unknown(String),
    Ready(Locations),
}

pub(in crate::editor) struct AlbumView {
    target: ProjectInfo,
    session: Option<SessionId>,
    state: State,
    groups: RefCell<HashMap<ImagePosition, Coverage>>,
    filtered: RefCell<HashMap<Lane, filter::Visible>>,
    filter: ReferenceFilter,
    check_selection: bool,
    chooser: Option<Chooser>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::editor) struct Coverage {
    images: usize,
    members: usize,
    positions: usize,
    excluded: usize,
    archived: usize,
}

impl Coverage {
    fn group(group: &Group, locations: &Locations) -> Self {
        fn collect<'a>(items: &'a [Item], paths: &mut HashSet<&'a str>) {
            for item in items {
                match item {
                    Item::Image { file } => {
                        paths.insert(file);
                    }
                    Item::Group(child) => collect(&child.children, paths),
                }
            }
        }
        let mut paths = HashSet::new();
        collect(&group.children, &mut paths);
        let mut coverage = Self {
            images: paths.len(),
            ..Default::default()
        };
        for path in paths {
            if let Some(positions) = locations.get(path) {
                coverage.members += 1;
                coverage.positions += positions.len();
                coverage.excluded += usize::from(positions[0].lane == Lane::Excluded);
                coverage.archived += usize::from(positions[0].lane == Lane::Archived);
            }
        }
        coverage
    }
}

pub(super) enum Control {
    Change,
    Hide,
}

impl AlbumView {
    pub(super) fn new(target: ProjectInfo) -> Box<Self> {
        Box::new(Self {
            target,
            session: None,
            state: State::Reload,
            groups: Default::default(),
            filtered: Default::default(),
            filter: ReferenceFilter::All,
            check_selection: false,
            chooser: None,
        })
    }

    pub(in crate::editor) fn reload(&mut self) {
        self.state = State::Reload;
        self.clear_groups();
    }

    pub(in crate::editor) fn clear_groups(&mut self) {
        self.groups.get_mut().clear();
        self.filtered.get_mut().clear();
        self.check_selection = true;
    }

    pub(in crate::editor) fn album_name(&self) -> &str {
        &self.target.name
    }

    pub(super) fn matches(&self, id: crate::project::ProjectId) -> bool {
        self.target.id == id
    }

    // 切换目标、重读、关闭标签都会丢弃旧通道。打开的相册只读当前内存快照。
    fn load(&mut self, dir: &Path, open: Option<&Board>) {
        self.session = open.map(|b| b.session);
        self.clear_groups();
        let live = open.map(|b| (b.name().to_owned(), b.kind(), b.project.clone()));
        let target = self.target.clone();
        let root = dir.to_owned();
        self.state = match ScanJob::spawn(move |progress| {
            let (name, kind, project) = match live {
                Some(snapshot) => snapshot,
                None => {
                    let album = NamedProject::open(&root, target.id).map_err(|e| e.to_string())?;
                    (album.info().name.clone(), album.info().kind, album.project)
                }
            };
            if kind != target.kind {
                return Err("Album source changed. Choose another album.".into());
            }
            let mut locations = Locations::new();
            project
                .visit_members(|file, pos, _| {
                    progress.check()?;
                    locations
                        .entry(file.to_owned())
                        .or_insert_with(|| Vec::with_capacity(1))
                        .push(pos);
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            Ok((name, locations))
        }) {
            Ok(job) => State::Loading(job),
            Err(e) => State::Unknown(e.to_string()),
        };
    }

    fn update(&mut self, ui: &Ui, dir: &Path, open: Option<&Board>) {
        if matches!(self.state, State::Reload) || self.session != open.map(|b| b.session) {
            self.load(dir, open);
        }
        if let State::Loading(job) = &self.state {
            match job.poll() {
                Some(Ok((name, locations))) => {
                    self.target.name = name;
                    self.state = State::Ready(locations);
                }
                Some(Err(e)) => self.state = State::Unknown(e),
                None => ui.ctx().request_repaint_after(Duration::from_millis(25)),
            }
        }
        if matches!(self.state, State::Unknown(_)) {
            self.filter = ReferenceFilter::All;
        }
    }

    pub(super) fn bar(&mut self, ui: &mut Ui, dir: &Path, open: Option<&Board>) -> Option<Control> {
        self.update(ui, dir, open);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 355.).clamp(90., 235.);
            let name = cards::short_name(ui, &self.target.name, width);
            ui.strong(format!("Album · {name}")).on_hover_text(format!(
                "{}\n{}",
                self.target.name,
                identity(self.target.id)
            ));
            ui.allocate_ui(vec2(96., 18.), |ui| {
                ui.set_min_width(96.);
                match &self.state {
                    State::Loading(_) | State::Reload => ui.label("Loading…"),
                    State::Unknown(error) => ui
                        .colored_label(Color32::DARK_RED, "Unknown")
                        .on_hover_text(error),
                    State::Ready(_) => {
                        let state = match open {
                            Some(b) if b.has_changes() => "Open · unsaved",
                            Some(_) => "Open tab",
                            None => "Disk snapshot",
                        };
                        ui.label(state).on_hover_text(
                            "In counts album positions. No means absent. Excl means excluded. Arch means archived.\n\
                        Groups count distinct images, including excluded and archived members.",
                        )
                    }
                }
            });
            if ui.button("Change album").clicked() {
                return Some(Control::Change);
            }
            if ui
                .button("Reload")
                .on_hover_text("Check the open tab or reread the saved album.")
                .clicked()
            {
                self.reload();
                ui.ctx().request_repaint();
            }
            if ui.button("Hide").clicked() {
                return Some(Control::Hide);
            }
            None
        })
        .inner
    }

    pub(in crate::editor) fn mark<'a>(&'a self, board: &Board, source: Source) -> Mark<'a> {
        match board.tile(source) {
            Tile::File(file) => self.file(file),
            Tile::Folder(group) => {
                let locations = match &self.state {
                    State::Ready(locations) => locations,
                    State::Unknown(error) => return Mark::Unknown(error),
                    _ => return Mark::Loading,
                };
                let parent = if source.0 == Lane::Ordered {
                    board.path.as_slice()
                } else {
                    &[]
                };
                let key = ImagePosition {
                    lane: source.0,
                    parent: parent.into(),
                    index: source.1,
                };
                let mut groups = self.groups.borrow_mut();
                let coverage = groups
                    .entry(key)
                    .or_insert_with(|| Coverage::group(group, locations));
                Mark::Group(*coverage)
            }
        }
    }

    pub(in crate::editor) fn file(&self, file: &str) -> Mark<'_> {
        match &self.state {
            State::Ready(locations) => Mark::File(locations.get(file).map_or(&[], Vec::as_slice)),
            State::Unknown(error) => Mark::Unknown(error),
            _ => Mark::Loading,
        }
    }
}

pub(in crate::editor) enum Mark<'a> {
    Unknown(&'a str),
    Loading,
    File(&'a [ImagePosition]),
    Group(Coverage),
}

impl Mark<'_> {
    pub(super) fn label(&self) -> (String, Color32) {
        const IN: Color32 = Color32::from_rgb(0, 100, 96);
        const OUT: Color32 = Color32::from_rgb(78, 88, 103);
        const EXCLUDED: Color32 = Color32::from_rgb(143, 76, 15);
        match self {
            Self::Unknown(_) => ("?".into(), Color32::DARK_RED),
            Self::Loading => ("…".into(), OUT),
            Self::File([]) => ("No".into(), OUT),
            Self::File([p]) if p.lane == Lane::Archived => {
                ("Arch".into(), Color32::from_rgb(99, 65, 138))
            }
            Self::File([p]) if p.lane == Lane::Excluded => ("Excl".into(), EXCLUDED),
            Self::File(items) => (format!("In {}", items.len()), IN),
            Self::Group(c) => (
                format!("{}/{}", c.members, c.images),
                if c.members == 0 {
                    OUT
                } else if c.members == c.images {
                    IN
                } else {
                    cards::ACCENT
                },
            ),
        }
    }

    pub(in crate::editor) fn paint(&self, ui: &Ui, image: Rect) {
        let (text, color) = self.label();
        let width = (image.width() - 20.).max(20.);
        let size = vec2((text.chars().count() as f32 * 8. + 10.).min(width), 18.);
        let rect = Rect::from_min_size(image.left_bottom() - vec2(0., size.y), size);
        ui.painter().rect_filled(rect, 4., color);
        let compact = cards::short_name(ui, &text, width - 4.);
        let text = match self {
            Self::Group(c) if compact != text && c.images > 0 => {
                format!("{}%", 100 * c.members / c.images)
            }
            _ => compact,
        };
        cards::title(ui, rect, &text, Color32::WHITE);
    }

    pub(in crate::editor) fn card_hover(&self, ui: &mut Ui) {
        let y = ui.cursor().top() + 2.;
        ui.add_space(5.);
        self.hover(ui);
        // 标准分隔线会占满浮窗最大宽度，等文字排完再按实际宽度绘制。
        ui.painter().hline(
            ui.min_rect().x_range(),
            y,
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
    }

    pub(super) fn hover(&self, ui: &mut Ui) {
        match self {
            Self::Unknown(error) => {
                ui.label(format!("Album references unknown. {error}"));
            }
            Self::Loading => {
                ui.label("Loading album references…");
            }
            Self::File([]) => {
                ui.label("Not in this album");
            }
            Self::File(items) => {
                ui.strong(format!("Album positions · {}", items.len()));
                for p in items.iter().take(6) {
                    ui.label(format!("{:?} {}", p.lane, position(p.indices())));
                }
                if items.len() > 6 {
                    ui.label(format!("{} more positions", items.len() - 6));
                }
            }
            Self::Group(c) => {
                ui.strong(format!("Album images · {} of {}", c.members, c.images));
                ui.label(format!(
                    "Positions · {}    Excluded · {}",
                    c.positions, c.excluded
                ));
                if c.archived > 0 {
                    ui.label(format!("Archived · {}", c.archived));
                }
            }
        }
    }
}

impl super::Dialog {
    pub(super) fn choose_references(editor: &Editor) -> Self {
        let board = editor.board.as_ref().unwrap();
        Self::new(
            board.session,
            super::Page::ChooseReferences(Chooser::new(editor, AlbumSource::Root(board.id()))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_album_tooltips_do_not_fill_the_available_width() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            for mark in [
                Mark::File(&[]),
                Mark::Group(Coverage {
                    images: 3,
                    members: 1,
                    positions: 2,
                    excluded: 0,
                    archived: 0,
                }),
            ] {
                ui.scope(|ui| {
                    ui.set_max_width(500.);
                    ui.label("short.jpg");
                    mark.card_hover(ui);
                    assert!(ui.min_rect().width() < 300.);
                });
            }
        });
    }
}
