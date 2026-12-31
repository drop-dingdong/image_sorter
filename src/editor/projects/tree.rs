//! 只对 Projects 的显示分组。存储发现的名称顺序和工作区标签顺序都保持不变。
use super::{
    AlbumSource, Button, Color32, Dialog, Editor, ProjectId, ProjectInfo, ProjectKind, ProjectList,
    ScrollArea, Ui,
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Hash)]
enum Branch {
    Root(ProjectId),
    Unassigned,
    Unavailable,
    Backups,
}

fn toggle(ui: &mut Ui, tree: egui::Id, branch: Branch) -> bool {
    let key = tree.with(branch);
    let mut folded = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
    if ui
        .add_sized(
            [22., 23.],
            Button::new(if folded { "▶" } else { "▼" }).frame_when_inactive(false),
        )
        .on_hover_text(if folded { "Expand" } else { "Collapse" })
        .clicked()
    {
        folded = !folded;
        ui.data_mut(|d| d.insert_temp(key, folded));
    }
    !folded
}

fn children(
    ui: &mut Ui,
    editor: &Editor,
    items: &[&ProjectInfo],
    recover: bool,
) -> Option<ProjectId> {
    let mut chosen = None;
    for info in items {
        ui.push_id(info.id, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(48.);
                if Dialog::row(ui, Some(editor), info, recover) {
                    chosen = Some(info.id);
                }
            });
        });
    }
    chosen
}

pub(super) fn show(ui: &mut Ui, editor: &Editor, list: &ProjectList) -> Option<ProjectId> {
    let dir = &editor.board.as_ref()?.dir;
    let tree = ui.make_persistent_id(("project-tree", dir));
    let mut albums: HashMap<_, Vec<_>> = list
        .projects
        .iter()
        .filter(|p| p.kind == ProjectKind::Root)
        .map(|p| (p.id, Vec::new()))
        .collect();
    let mut unassigned = Vec::new();
    let mut unavailable = Vec::new();
    for info in &list.projects {
        match info.kind {
            ProjectKind::Root => (),
            ProjectKind::Album(AlbumSource::Root(id)) => {
                albums.get_mut(&id).unwrap_or(&mut unavailable).push(info)
            }
            ProjectKind::Album(AlbumSource::Directory) => unassigned.push(info),
        }
    }

    let mut chosen = None;
    // 按全部展开时的行数确定高度。折叠时保持弹窗位置，少量工程无需占满窗口。
    let groups = [
        !unassigned.is_empty(),
        !unavailable.is_empty(),
        !list.recoverable.is_empty(),
    ];
    let rows = list.projects.len() + list.recoverable.len() + list.issues.len();
    let content = rows as f32 * (25. + ui.spacing().item_spacing.y)
        + groups.into_iter().filter(|present| *present).count() as f32 * 38.;
    let limit = (ui.ctx().input(|i| i.content_rect().height()) - 260.).clamp(110., 360.);
    let height = content.clamp(80., limit);
    ScrollArea::vertical()
        .id_salt(("project-tree", dir))
        .max_height(height)
        .min_scrolled_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for root in list.projects.iter().filter(|p| p.kind == ProjectKind::Root) {
                let items = &albums[&root.id];
                let mut expanded = false;
                ui.push_id(root.id, |ui| {
                    ui.horizontal(|ui| {
                        if items.is_empty() {
                            ui.allocate_space(egui::vec2(22., 23.));
                        } else {
                            expanded = toggle(ui, tree, Branch::Root(root.id));
                        }
                        if Dialog::row(ui, Some(editor), root, false) {
                            chosen = Some(root.id);
                        }
                    });
                });
                if expanded {
                    chosen = children(ui, editor, items, false).or(chosen);
                }
            }
            let backups = list.recoverable.iter().collect();
            for (branch, title, items) in [
                (Branch::Unassigned, "Unassigned", unassigned),
                (Branch::Unavailable, "Unavailable sources", unavailable),
                (Branch::Backups, "Available backups", backups),
            ] {
                if items.is_empty() {
                    continue;
                }
                ui.separator();
                let expanded = ui
                    .horizontal(|ui| {
                        let expanded = toggle(ui, tree, branch);
                        ui.strong(title);
                        ui.weak(format!("({})", items.len()));
                        expanded
                    })
                    .inner;
                if expanded {
                    chosen =
                        children(ui, editor, &items, matches!(branch, Branch::Backups)).or(chosen);
                }
            }
            for issue in &list.issues {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "{} · {}",
                            issue.path.file_name().unwrap_or_default().to_string_lossy(),
                            issue.error
                        ))
                        .color(Color32::DARK_RED),
                    )
                    .wrap(),
                )
                .on_hover_text(issue.path.display().to_string());
            }
        });
    chosen
}
