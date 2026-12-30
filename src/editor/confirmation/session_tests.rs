//! 使用真实的后台打开、确认和保存路径，覆盖同一目录中的会话切换。
use super::tests::{fixture, wait_for_open};
use super::*;
use crate::editor::{Lane::*, Source, Target::Gap};
use crate::project::{AlbumSource, NamedProject, Project, ProjectKind, RECORD};
use std::fs;

fn switch(editor: &mut Editor, id: ProjectId) {
    editor.open_project(id).unwrap();
    wait_for_open(editor);
    assert!(editor.confirm.is_none(), "{}", editor.message);
    assert_eq!(editor.active_project(), Some(id), "{}", editor.message);
}

fn create(editor: &Editor, name: &str) -> ProjectId {
    let b = editor.board.as_ref().unwrap();
    NamedProject::create(&b.dir, name, ProjectKind::Root, b.project.clone())
        .unwrap()
        .info()
        .id
}

#[test]
fn switching_preserves_unsaved_order_history_selection_path_and_save_target() {
    let (dir, mut editor) = fixture();
    let root = dir.path();
    let a = editor.board.as_mut().unwrap();
    a.save().unwrap();
    let original = fs::read(root.join(RECORD)).unwrap();
    let session = a.session;
    a.place(Source(Pending, 0), Gap(Ordered, 0)).unwrap();
    a.group_at(0).unwrap();
    a.path.push(0);
    a.selection.replace(Ordered, [0]);
    a.focus = Some(Source(Ordered, 0));
    a.remember_pattern("a1b3");
    let edited = a.project.clone();
    let deadline = a.deadline;
    let id = create(&editor, "B");
    switch(&mut editor, id);
    let b = editor.board.as_mut().unwrap();
    assert_eq!(b.project, edited);
    assert!(!b.has_changes() && !b.can_step(false) && b.path.is_empty());
    assert_eq!(b.selection.len(), 0);
    b.place(Source(Pending, 0), Gap(Excluded, 0)).unwrap();
    b.save().unwrap();
    let b_saved = b.project.clone();
    let b_session = b.session;
    assert_eq!(NamedProject::open(root, id).unwrap().project, b_saved);
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), original);
    // 外部替换后切回旧会话也不应读盘或丢掉修改。
    fs::write(root.join(RECORD), b"external").unwrap();
    switch(&mut editor, ProjectId::Default);
    switch(&mut editor, ProjectId::Default);
    assert_eq!(
        editor.open_projects().collect::<Vec<_>>(),
        [ProjectId::Default, id]
    );
    let a = editor.board.as_mut().unwrap();
    assert_eq!(a.session, session);
    assert_eq!(a.project, edited);
    assert_eq!(a.path, [0]);
    assert!(a.selection.contains(Source(Ordered, 0)));
    assert!(a.focus == Some(Source(Ordered, 0)));
    assert_eq!(a.deadline, deadline);
    assert!(a.order_dirty && a.pattern_changed());
    assert!(a.save().is_err());
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), b"external");
    a.step(false);
    assert!(a.can_step(true));
    switch(&mut editor, id);
    let b = editor.board.as_ref().unwrap();
    assert_eq!(b.session, b_session);
    assert_eq!(b.project, b_saved);
    assert!(!b.has_changes() && b.can_step(false) && !b.can_step(true));
    assert!(editor.close_project(ProjectId::Default).is_err());
    switch(&mut editor, ProjectId::Default);
    let a = editor.board.as_mut().unwrap();
    a.step(true);
    assert_eq!(a.project, edited);
    fs::write(root.join(RECORD), original).unwrap();
    a.save().unwrap();
    assert_eq!(Project::load(root).unwrap(), edited);
    assert_eq!(NamedProject::open(root, id).unwrap().project, b_saved);
}

#[test]
fn root_discovers_on_open_album_checks_members_and_switch_does_not_refresh() {
    let (dir, mut editor) = fixture();
    let root = dir.path();
    editor.board.as_mut().unwrap().save().unwrap();
    let a = create(&editor, "A");
    let album = NamedProject::create(
        root,
        "album",
        ProjectKind::Album(AlbumSource::Root(a)),
        Project::load(root).unwrap(),
    )
    .unwrap()
    .info()
    .id;
    fs::remove_file(root.join("a.jpg")).unwrap();
    fs::write(root.join("new.jpg"), []).unwrap();
    switch(&mut editor, a);
    let b = editor.board.as_mut().unwrap();
    assert!(b.new_files.contains("new.jpg") && b.missing.contains("a.jpg"));
    assert!(b.order_dirty);
    b.save().unwrap();
    switch(&mut editor, album);
    let b = editor.board.as_mut().unwrap();
    assert!(b.new_files.is_empty() && b.missing.contains("a.jpg"));
    assert!(!b.has_changes());
    fs::write(root.join("a.jpg"), []).unwrap();
    b.refresh(Default::default()).unwrap();
    assert!(b.missing.is_empty() && b.new_files.is_empty());
    assert_eq!(b.project, Project::load(root).unwrap());
    switch(&mut editor, a);
    assert!(editor.board.as_ref().unwrap().missing.contains("a.jpg"));
    switch(&mut editor, ProjectId::Default);
    assert_eq!(editor.board.as_ref().unwrap().project.pending().len(), 3);
    editor.close_project(a).unwrap();
    assert_eq!(
        editor.open_projects().collect::<Vec<_>>(),
        [ProjectId::Default, album]
    );
}

#[test]
fn failed_cancelled_or_stale_opens_do_not_replace_the_workspace() {
    let (dir, mut editor) = fixture();
    let id = create(&editor, "B");
    let another = create(&editor, "C");
    let a = editor.board.as_mut().unwrap();
    a.save().unwrap();
    let old = a.session;
    editor.open_project(id).unwrap();
    assert!(editor.open_project(another).is_err());
    assert!(editor.close_project(ProjectId::Default).is_err());
    editor.resolve(Choice::Cancel);
    assert!(!editor.poll_open());
    assert_eq!(editor.open_projects().count(), 1);
    fs::write(id.record_path(dir.path()), b"broken").unwrap();
    editor.open_project(id).unwrap();
    wait_for_open(&mut editor);
    assert!(editor.message.contains("Open failed"));
    assert_eq!(editor.board.as_ref().unwrap().session, old);

    // 暂存仍持有旧会话的异步任务，模拟迟到结果。
    editor.open_project(another).unwrap();
    let late = editor.confirm.take();
    switch(&mut editor, another);
    editor.close_project(ProjectId::Default).unwrap();
    switch(&mut editor, ProjectId::Default);
    assert_ne!(editor.board.as_ref().unwrap().session, old);
    editor.confirm = late;
    assert!(editor.poll_open());
    assert!(editor.confirm.is_none());
    assert_eq!(editor.active_project(), Some(ProjectId::Default));
    assert_eq!(editor.open_projects().count(), 2);
}

#[test]
fn pending_background_edits_block_close_and_save_conflicts_are_independent() {
    let (dir, mut editor) = fixture();
    let root = dir.path();
    editor.board.as_mut().unwrap().save().unwrap();
    let id = create(&editor, "B");
    switch(&mut editor, id);
    let b = editor.board.as_mut().unwrap();
    b.place(Source(Pending, 1), Gap(Ordered, 0)).unwrap();
    let edited = b.project.clone();
    switch(&mut editor, ProjectId::Default);
    editor.request(Next::Close);
    assert!(matches!(
        editor.confirm.as_ref().unwrap().prompt,
        Prompt::Save { .. }
    ));
    editor.resolve(Choice::Cancel);
    let a = editor.board.as_mut().unwrap();
    a.place(Source(Pending, 2), Gap(Excluded, 0)).unwrap();
    let a_edit = a.project.clone();
    fs::write(id.record_path(root), b"external").unwrap();
    editor.request(Next::Close);
    assert!(!editor.resolve(Choice::Save));
    assert_eq!(editor.open_projects().count(), 2);
    assert!(
        editor
            .confirm
            .as_ref()
            .unwrap()
            .error
            .as_ref()
            .unwrap()
            .contains("B")
    );
    assert_eq!(Project::load(root).unwrap(), a_edit);
    assert!(!editor.board.as_ref().unwrap().has_changes());
    editor.resolve(Choice::Cancel);
    switch(&mut editor, id);
    let b = editor.board.as_ref().unwrap();
    assert!(b.order_dirty && b.can_step(false) && b.deadline.is_none());
    assert_eq!(b.project, edited);
    assert_eq!(fs::read(id.record_path(root)).unwrap(), b"external");
    let next = tempfile::tempdir().unwrap();
    editor.request(Next::Open(next.path().join("missing")));
    editor.resolve(Choice::Discard);
    wait_for_open(&mut editor);
    assert_eq!(editor.open_projects().count(), 2);
    assert_eq!(editor.board.as_ref().unwrap().project, edited);
    editor.request(Next::Open(next.path().into()));
    editor.resolve(Choice::Discard);
    wait_for_open(&mut editor);
    assert_eq!(
        editor.open_projects().collect::<Vec<_>>(),
        [ProjectId::Default]
    );
    assert_eq!(editor.board.as_ref().unwrap().dir, next.path());
    editor.close_project(ProjectId::Default).unwrap();
    assert!(editor.active_project().is_none());
    assert!(editor.open_project(id).is_err());
}

#[test]
fn named_backup_confirmation_rechecks_files_and_keeps_other_tabs() {
    let (dir, mut editor) = fixture();
    let root = dir.path();
    let id = create(&editor, "Trip");
    let main = id.record_path(root);
    let first = fs::read(&main).unwrap();
    let mut named = NamedProject::open(root, id).unwrap();
    named.project.export_pattern = Some("a2b1".into());
    named.save().unwrap();
    fs::write(&main, b"broken").unwrap();
    let old = editor.board.as_ref().unwrap().session;
    for choice in [Choice::Cancel, Choice::Restore] {
        editor.open_project(id).unwrap();
        wait_for_open(&mut editor);
        assert!(matches!(
            editor.confirm.as_ref().unwrap().prompt,
            Prompt::Recover(_)
        ));
        editor.resolve(choice);
        if editor.confirm.is_some() {
            fs::write(&main, b"changed").unwrap();
            wait_for_open(&mut editor);
            assert!(editor.confirm.as_ref().unwrap().error.is_some());
            editor.resolve(Choice::Cancel);
            assert_eq!(fs::read(&main).unwrap(), b"changed");
        } else {
            assert_eq!(fs::read(&main).unwrap(), b"broken");
        }
        assert_eq!(editor.board.as_ref().unwrap().session, old);
    }
    editor.open_project(id).unwrap();
    wait_for_open(&mut editor);
    editor.resolve(Choice::Restore);
    wait_for_open(&mut editor);
    assert_eq!(editor.active_project(), Some(id));
    assert_eq!(fs::read(&main).unwrap(), first);
    assert_eq!(editor.open_projects().count(), 2);
    switch(&mut editor, ProjectId::Default);
    assert_eq!(editor.board.as_ref().unwrap().session, old);
    assert!(!root.join(RECORD).exists());
}

#[test]
fn folder_memory_tracks_successful_activation_and_falls_back_when_record_disappears() {
    let (dir, mut editor) = fixture();
    let root = dir.path();
    editor.board.as_mut().unwrap().save().unwrap();
    let id = create(&editor, "Trip");
    switch(&mut editor, id);
    let prefs = serde_json::to_vec(&editor.prefs).unwrap();
    let mut reopened = Editor {
        prefs: serde_json::from_slice(&prefs).unwrap(),
        ..Editor::default()
    };
    reopened.open(root.into());
    wait_for_open(&mut reopened);
    assert_eq!(reopened.active_project(), Some(id));
    switch(&mut reopened, ProjectId::Default);
    assert_eq!(reopened.prefs.last_project(root), None);
    fs::remove_file(id.record_path(root)).unwrap();
    editor.open(root.into());
    wait_for_open(&mut editor);
    assert_eq!(editor.active_project(), Some(ProjectId::Default));
    assert_eq!(editor.open_projects().count(), 1);
    assert!(editor.message.contains("Opened Default"));
    assert_eq!(editor.prefs.last_project(root), None);
}

#[test]
fn broken_default_does_not_block_an_independent_named_project() {
    let (dir, mut editor) = fixture();
    let root = dir.path();
    let id = create(&editor, "Trip");
    let original = editor.board.as_ref().unwrap().session;
    fs::write(root.join(RECORD), b"broken default").unwrap();
    editor.open(root.into());
    wait_for_open(&mut editor);
    assert!(matches!(
        editor.confirm.as_ref().unwrap().prompt,
        Prompt::Choose(_)
    ));
    editor.resolve(Choice::Cancel);
    assert_eq!(editor.board.as_ref().unwrap().session, original);
    editor.open(root.into());
    wait_for_open(&mut editor);
    editor.resolve(Choice::Pick(id));
    wait_for_open(&mut editor);
    assert_eq!(editor.active_project(), Some(id));
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), b"broken default");

    fs::write(id.record_path(root), b"broken named").unwrap();
    fs::write(
        root.join(RECORD),
        serde_json::to_vec(&Project::default()).unwrap(),
    )
    .unwrap();
    editor.open(root.into());
    wait_for_open(&mut editor);
    assert!(matches!(
        editor.confirm.as_ref().unwrap().prompt,
        Prompt::Choose(_)
    ));
    editor.resolve(Choice::Pick(ProjectId::Default));
    wait_for_open(&mut editor);
    assert_eq!(editor.active_project(), Some(ProjectId::Default));
    assert_eq!(fs::read(id.record_path(root)).unwrap(), b"broken named");
}

#[test]
fn autosave_uses_independent_deadlines_and_restarts_only_order_edits() {
    use std::time::{Duration, Instant};
    let (dir, mut editor) = fixture();
    let ctx = egui::Context::default();
    let a = ProjectId::Default;
    let b = create(&editor, "B");
    let c = create(&editor, "Settings");
    switch(&mut editor, b);
    editor
        .board
        .as_mut()
        .unwrap()
        .place(Source(Pending, 0), Gap(Ordered, 0))
        .unwrap();
    switch(&mut editor, c);
    editor.board.as_mut().unwrap().remember_pattern("a1b3");
    let start = Instant::now();
    let sec = Duration::from_secs;
    editor.autosave(&ctx, start + sec(60));
    assert!(!dir.path().join(RECORD).exists());
    editor.prefs.autosave = true;
    editor.reset_autosave(start);
    assert!(editor.board.as_ref().unwrap().deadline.is_none());
    switch(&mut editor, b);
    editor.board.as_mut().unwrap().schedule_save(start + sec(1));
    switch(&mut editor, c);
    editor.autosave(&ctx, start + sec(2));
    assert!(editor.boards().all(Board::has_changes));
    editor.autosave(&ctx, start + sec(3));
    assert!(dir.path().join(RECORD).exists());
    assert!(
        !editor
            .boards()
            .find(|board| board.id() == a)
            .unwrap()
            .has_changes()
    );
    assert!(
        editor
            .boards()
            .find(|board| board.id() == b)
            .unwrap()
            .order_dirty
    );
    editor.prefs.autosave = false;
    editor.reset_autosave(start + sec(3));
    assert!(editor.boards().all(|board| board.deadline.is_none()));
    editor.autosave(&ctx, start + sec(10));
    editor.prefs.autosave = true;
    editor.reset_autosave(start + sec(10));
    editor.autosave(&ctx, start + sec(12));
    assert!(
        NamedProject::open(dir.path(), b)
            .unwrap()
            .project
            .ordered()
            .is_empty()
    );
    editor.autosave(&ctx, start + sec(13));
    assert_eq!(
        NamedProject::open(dir.path(), b)
            .unwrap()
            .project
            .ordered()
            .len(),
        1
    );
    assert_eq!(editor.active_project(), Some(c));
    let report = editor.save_all();
    assert_eq!(report.saved, ["Settings"]);
    assert!(report.failed.is_empty());
    assert_eq!(
        NamedProject::open(dir.path(), c)
            .unwrap()
            .project
            .export_pattern
            .as_deref(),
        Some("a1b3")
    );
}

#[test]
fn background_autosave_conflict_stays_paused_until_explicit_retry() {
    use std::time::{Duration, Instant};
    let (dir, mut editor) = fixture();
    let root = dir.path();
    let ctx = egui::Context::default();
    let b = create(&editor, "B");
    let record = b.record_path(root);
    let original = fs::read(&record).unwrap();
    switch(&mut editor, b);
    editor
        .board
        .as_mut()
        .unwrap()
        .place(Source(Pending, 0), Gap(Ordered, 0))
        .unwrap();
    switch(&mut editor, ProjectId::Default);
    fs::write(&record, b"external").unwrap();
    editor.prefs.autosave = true;
    let due = Instant::now() + Duration::from_secs(10);
    editor.autosave(&ctx, due);
    assert_eq!(fs::read(&record).unwrap(), b"external");
    assert!(editor.message.contains("B"));
    assert!(editor.background[0].save_error.is_some());
    assert!(editor.background[0].can_step(false));
    assert!(!editor.board.as_ref().unwrap().has_changes());
    assert!(root.join(RECORD).exists());
    switch(&mut editor, b);
    let board = editor.board.as_mut().unwrap();
    board.step(false);
    board.step(true);
    let edited = board.project.clone();
    assert!(board.order_dirty && board.deadline.is_none());
    fs::write(&record, &original).unwrap();
    editor.prefs.autosave = false;
    editor.reset_autosave(due);
    editor.prefs.autosave = true;
    editor.reset_autosave(due);
    editor.autosave(&ctx, due + Duration::from_secs(10));
    assert_eq!(fs::read(&record).unwrap(), original);
    assert_eq!(editor.save_all().saved, ["B"]);
    assert_eq!(NamedProject::open(root, b).unwrap().project, edited);
    let board = editor.board.as_mut().unwrap();
    assert!(board.save_error.is_none());
    board.step(false);
    assert!(board.deadline.is_some());
    editor.autosave(&ctx, due);
    assert!(!editor.board.as_ref().unwrap().has_changes());
}

#[test]
fn autosave_waits_for_folder_confirmation_and_retry_skips_saved_tabs() {
    let (dir, mut editor) = fixture();
    let next = tempfile::tempdir().unwrap();
    let root = dir.path();
    let b = create(&editor, "B");
    switch(&mut editor, b);
    editor
        .board
        .as_mut()
        .unwrap()
        .place(Source(Pending, 0), Gap(Excluded, 0))
        .unwrap();
    let path = b.record_path(root);
    let original = fs::read(&path).unwrap();
    let edited = editor.board.as_ref().unwrap().project.clone();
    editor.prefs.autosave = true;
    let due = std::time::Instant::now() + std::time::Duration::from_secs(30);
    editor.request(Next::Open(next.path().into()));
    editor.autosave(&egui::Context::default(), due);
    assert!(!root.join(RECORD).exists());
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::write(&path, b"external").unwrap();
    assert!(!editor.resolve(Choice::Save));
    let message = editor.confirm.as_ref().unwrap().error.as_deref().unwrap();
    assert!(message.contains("Save failed: B") && message.contains("Saved: Default"));
    assert!(root.join(RECORD).exists());
    assert_eq!(editor.active_project(), Some(b));
    assert_eq!(editor.board.as_ref().unwrap().project, edited);
    fs::write(root.join(RECORD), b"changed after save").unwrap();
    fs::write(&path, original).unwrap();
    editor.resolve(Choice::Save);
    wait_for_open(&mut editor);
    assert_eq!(editor.board.as_ref().unwrap().dir, next.path());
    assert_eq!(NamedProject::open(root, b).unwrap().project, edited);
    assert_eq!(fs::read(root.join(RECORD)).unwrap(), b"changed after save");
}
