//! 只使用公开 API 和临时目录。工程与导出副本都应能独立迁移到新路径。
use image_sorter::project::{
    Changes, Item, Panel, Project, ScanOptions,
    export::{Layout, Options, Plan},
};
use std::fs;

#[test]
fn moving_a_project_and_its_exports_preserves_distinct_same_named_images()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("原图 01");
    let albums = [("A 相册", 17), ("B 相册", 234)];
    for (name, value) in albums {
        let folder = root.join(name);
        fs::create_dir_all(&folder)?;
        image::GrayImage::from_pixel(2, 3, image::Luma([value])).save(folder.join("照片.png"))?;
    }
    let mut project = Project::default();
    project.refresh_with_options(
        &root,
        Default::default(),
        ScanOptions {
            depth: 1,
            ..Default::default()
        },
    )?;
    // 颠倒原本的目录顺序，重开时不能退回名称排序。
    for _ in 0..2 {
        project.move_item(Panel::Pending, 0, Panel::Ordered(&[]), 0)?;
    }
    project.save(&root)?;
    let moved = temp.path().join("工作 02");
    fs::rename(root, &moved)?;
    let (reopened, changes) = Project::open(&moved)?;
    assert_eq!(changes, Changes::default());
    assert_eq!(reopened, project);

    for layout in [Layout::Flat, Layout::Folders] {
        let out = moved.join("导出");
        let plan = Plan::with_options(
            &reopened,
            &moved,
            &out,
            "a1b2",
            Options {
                layout,
                keep_name: true,
                write_record: true,
                ..Default::default()
            },
        )?;
        plan.execute(|_| {})?;
        let copy = temp.path().join(format!("副本 {layout:?}"));
        fs::rename(out, &copy)?;
        let (exported, changes) = Project::open(&copy)?;
        assert_eq!(changes, Changes::default());
        assert_eq!(exported.ordered().len(), albums.len());
        for (item, (name, value)) in exported.ordered().iter().zip(albums.into_iter().rev()) {
            let Item::Group(group) = item else {
                panic!("missing album {name}")
            };
            assert_eq!(group.name, name);
            let [Item::Image { file }] = group.children.as_slice() else {
                panic!("missing photo")
            };
            assert_eq!(file.contains('/'), layout == Layout::Folders);
            assert!(file.ends_with("_照片.png"));
            let path = copy.join(file);
            assert_eq!(
                fs::read(&path)?,
                fs::read(moved.join(name).join("照片.png"))?
            );
            assert_eq!(image::open(path)?.into_luma8().as_raw(), &[value; 6]);
        }
    }
    Ok(())
}
