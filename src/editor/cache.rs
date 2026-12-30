//! 当前大图有独立的解码名额。后台只提交可见缩略图或相邻页面，不积压请求。
use super::decode::{Failure, Pixels, decode};
use crate::project::FileStamp;
use egui::{Context, TextureHandle, TextureOptions};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const LARGE_SIDE: u32 = 3072;
// 预算仍能容纳当前页和左右两张最大纹理。较小图片可以多保留几页。
const LARGE_BYTES: usize = 3 * LARGE_SIDE as usize * LARGE_SIDE as usize * 4;
const LARGE_COUNT: usize = 12;
const THUMB_COUNT: usize = 384;

#[derive(Clone, Hash, Eq, PartialEq)]
struct Key {
    file: String,
    large: bool,
    generation: u64,
}

// 仅记录在用的路径，缩略图与大图共享一次检查。缺失或无法验证时放弃复用。
#[derive(Clone, Default)]
pub(super) struct Validation(HashMap<String, Check>);

#[derive(Clone, Copy)]
enum Check {
    OutsideAlbum,
    Checked(Option<FileStamp>),
}

impl Validation {
    // 共用相册缺失核对已读取的元数据。未被访问的路径属于其他工程。
    pub fn album_member(&mut self, file: &str, meta: Option<&std::fs::Metadata>) {
        if let Some(slot) = self.0.get_mut(file) {
            *slot = Check::Checked(meta.and_then(|m| FileStamp::new(m).reusable()));
        }
    }

    pub fn check(
        &mut self,
        root: &Path,
        progress: &crate::project::ScanProgress,
    ) -> std::io::Result<()> {
        for (file, slot) in &mut self.0 {
            progress.check()?;
            *slot = Check::Checked(
                crate::project::regular_source(root, file)
                    .ok()
                    .and_then(|meta| FileStamp::new(&meta).reusable()),
            );
        }
        Ok(())
    }
}

struct Loaded {
    pixels: Pixels,
    stamp: Option<FileStamp>,
    desktop: bool,
}

fn load(root: &Path, key: &Key, side: u32) -> Result<Loaded, Failure> {
    let meta = crate::project::regular_source(root, &key.file)?;
    let stamp = FileStamp::new(&meta).reusable();
    let path = root.join(&key.file);
    #[cfg(target_os = "linux")]
    if !key.large
        && let Ok(Some(pixels)) =
            std::panic::catch_unwind(|| super::system_thumbnails::lookup(&path, &meta, side))
    {
        return Ok(Loaded {
            pixels,
            stamp,
            desktop: true,
        });
    }
    Ok(Loaded {
        pixels: decode(&path, side)?,
        stamp,
        desktop: false,
    })
}

type Decoded = (Key, Option<Result<Loaded, Failure>>);

pub struct Picture {
    pub texture: TextureHandle,
    pub original: [u32; 2],
    stamp: Option<FileStamp>,
    pub desktop: bool,
}

#[derive(Clone, Copy)]
pub enum State<'a> {
    Loading(Option<&'a Picture>),
    Failed(Failure),
    Ready(&'a Picture),
}

struct Entry {
    picture: Result<Picture, Failure>,
    used: u64,
}

struct Job {
    foreground: bool,
    cancelled: Arc<AtomicBool>,
}

pub struct Cache {
    items: HashMap<Key, Entry>,
    pending: HashMap<Key, Job>,
    tx: mpsc::Sender<Decoded>,
    rx: mpsc::Receiver<Decoded>,
    generation: u64,
    tick: u64,
    focus: Option<(String, Instant)>,
}

impl Default for Cache {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            items: HashMap::new(),
            pending: HashMap::new(),
            tx,
            rx,
            generation: 0,
            tick: 0,
            focus: None,
        }
    }
}

impl Cache {
    pub fn clear(&mut self) {
        self.items.clear();
        self.generation += 1;
        self.cancel_pending();
    }

    pub fn validation(&self) -> Validation {
        Validation(
            self.items
                .keys()
                .chain(self.pending.keys())
                .filter(|key| key.generation == self.generation)
                .map(|key| (key.file.clone(), Check::OutsideAlbum))
                .collect(),
        )
    }

    pub fn refresh(&mut self, validation: Validation) -> usize {
        self.focus = None;
        for (key, job) in &self.pending {
            if !matches!(validation.0.get(&key.file), Some(Check::OutsideAlbum)) {
                job.cancelled.store(true, Ordering::Relaxed);
            }
        }
        self.items
            .retain(|key, entry| match validation.0.get(&key.file).copied() {
                Some(Check::OutsideAlbum) => true,
                Some(Check::Checked(Some(stamp))) => entry
                    .picture
                    .as_ref()
                    .is_ok_and(|picture| picture.stamp == Some(stamp)),
                _ => false,
            });
        self.items.len()
    }

    fn cancel_pending(&mut self) {
        self.focus = None;
        for job in self.pending.values() {
            job.cancelled.store(true, Ordering::Relaxed);
        }
    }

    pub fn leave_viewer(&mut self) {
        self.focus = None;
        for (key, job) in &self.pending {
            if key.large {
                job.cancelled.store(true, Ordering::Relaxed);
            }
        }
    }

    fn make_room(&mut self, large: bool, incoming: usize, budget: usize) {
        let max = if large { LARGE_COUNT } else { THUMB_COUNT };
        let mut count = 0;
        let mut bytes = incoming;
        for (key, entry) in &self.items {
            if key.large == large {
                count += 1;
                if large && let Ok(pic) = &entry.picture {
                    bytes += pic.texture.byte_size();
                }
            }
        }
        while count >= max || (large && bytes > budget) {
            let Some(old) = self
                .items
                .iter()
                .filter(|(k, _)| {
                    k.large == large
                        && !(large && self.focus.as_ref().is_some_and(|(file, _)| *file == k.file))
                })
                .min_by_key(|(_, entry)| entry.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(Entry {
                picture: Ok(pic), ..
            }) = self.items.remove(&old)
                && large
            {
                bytes -= pic.texture.byte_size();
            }
            count -= 1;
        }
    }

    // 悬停只借用现有纹理，不占用解码名额，也不影响大图的淘汰顺序。
    pub fn hover(&self, file: &str) -> Option<&Picture> {
        [true, false].into_iter().find_map(|large| {
            self.items
                .get(&self.key(file, large))?
                .picture
                .as_ref()
                .ok()
        })
    }

    pub fn receive(&mut self, ctx: &Context) {
        while let Ok((key, decoded)) = self.rx.try_recv() {
            let job = self.pending.remove(&key);
            let Some(decoded) = decoded else { continue };
            if key.generation != self.generation
                || job.is_some_and(|j| j.cancelled.load(Ordering::Relaxed))
            {
                continue;
            }
            let bytes = decoded
                .as_ref()
                .map_or(0, |loaded| loaded.pixels.0.pixels.len() * 4);
            self.make_room(key.large, bytes, LARGE_BYTES);
            let picture = decoded.map(
                |Loaded {
                     pixels: (pixels, original),
                     stamp,
                     desktop,
                 }| Picture {
                    stamp,
                    desktop,
                    texture: ctx.load_texture(&key.file, pixels, TextureOptions::LINEAR),
                    original,
                },
            );
            self.tick += 1;
            self.items.insert(
                key,
                Entry {
                    picture,
                    used: self.tick,
                },
            );
        }
    }

    fn key(&self, file: &str, large: bool) -> Key {
        Key {
            generation: self.generation,
            file: file.into(),
            large,
        }
    }

    fn request(&mut self, ctx: &Context, dir: &Path, key: &Key, foreground: bool) {
        if self.items.contains_key(key) || self.pending.contains_key(key) {
            return;
        }
        // 已取消但尚未结束的任务也计入上限。上一个当前页仍在解码时，
        // 下一帧只重试最新页面，不为每次方向键输入创建线程。
        let busy = self
            .pending
            .values()
            .filter(|j| j.foreground == foreground)
            .count();
        let capacity = if foreground { 1 } else { 3 };
        if busy >= capacity {
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.pending.insert(
            key.clone(),
            Job {
                foreground,
                cancelled: cancelled.clone(),
            },
        );
        let tx = self.tx.clone();
        let repaint = ctx.clone();
        let root = dir.to_owned();
        let side =
            ctx.input(|i| i.max_texture_side as u32)
                .min(if key.large { LARGE_SIDE } else { 192 });
        let task = key.clone();
        let run = move || {
            let result = (!cancelled.load(Ordering::Relaxed)).then(|| {
                std::panic::catch_unwind(|| load(&root, &task, side))
                    .unwrap_or(Err(Failure::Decoder))
            });
            let _ = tx.send((task, result));
            repaint.request_repaint();
        };
        if foreground {
            if std::thread::Builder::new()
                .name("current-image".into())
                .spawn(run)
                .is_err()
            {
                let _ = self.tx.send((key.clone(), Some(Err(Failure::Decoder))));
                ctx.request_repaint();
            }
        } else {
            rayon::spawn(run);
        }
    }

    fn lookup(&mut self, key: &Key) -> State<'_> {
        self.tick += 1;
        if let Some(entry) = self.items.get_mut(key) {
            entry.used = self.tick;
            return match &entry.picture {
                Ok(picture) => State::Ready(picture),
                Err(error) => State::Failed(*error),
            };
        }
        State::Loading(None)
    }

    pub fn thumbnail(&mut self, ctx: &Context, dir: &Path, file: &str) -> State<'_> {
        let key = self.key(file, false);
        self.request(ctx, dir, &key, false);
        self.lookup(&key)
    }

    pub fn viewer(
        &mut self,
        ctx: &Context,
        dir: &Path,
        file: &str,
        missing: bool,
        neighbors: [Option<&str>; 2],
    ) -> State<'_> {
        if self.focus.as_ref().is_none_or(|(name, _)| name != file) {
            self.focus = Some((file.to_owned(), Instant::now()));
            for (key, job) in &self.pending {
                if key.file != file && !(key.large && neighbors.contains(&Some(key.file.as_str())))
                {
                    job.cancelled.store(true, Ordering::Relaxed);
                }
            }
        }
        let current = self.key(file, true);
        if !missing {
            self.request(ctx, dir, &current, true);
        }
        // 停留后再预读。快速翻页时不为路过的每一张图加载相邻文件。
        let delay =
            Duration::from_millis(120).saturating_sub(self.focus.as_ref().unwrap().1.elapsed());
        if !delay.is_zero() {
            ctx.request_repaint_after(delay);
        } else if missing || self.items.contains_key(&current) {
            // 当前图完成后才预读。按翻页方向依次处理，最多一个后台大图在途。
            // 同时更新已有邻页的使用时间，避免另一张邻图到达时将它淘汰。
            let mut next = None;
            for other in neighbors.into_iter().flatten() {
                let key = self.key(other, true);
                if self.items.contains_key(&key) {
                    self.lookup(&key);
                } else if next.is_none() {
                    next = Some(key);
                }
            }
            if let Some(key) = next
                && !self.pending.keys().any(|k| k.large)
            {
                self.request(ctx, dir, &key, false);
            }
        }
        if missing {
            return State::Failed(Failure::Missing);
        }
        if self.items.contains_key(&current) {
            return self.lookup(&current);
        }
        let small = self.key(file, false);
        // 仅复用同一工程同一路径的已缓存图片，不为过渡画面再解码一次。
        State::Loading(self.items.get(&small).and_then(|e| e.picture.as_ref().ok()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::ColorImage;

    #[test]
    fn old_results_are_dropped_and_large_cache_is_independent() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let send = |cache: &Cache, i, large| {
            cache
                .tx
                .send((
                    cache.key(&format!("{i}.jpg"), large),
                    Some(Err(Failure::Invalid)),
                ))
                .unwrap()
        };
        send(&cache, 9, true);
        cache.clear();
        cache.receive(&ctx);
        assert!(cache.items.is_empty());
        for i in 0..=LARGE_COUNT {
            send(&cache, i, true);
            send(&cache, i, false);
        }
        cache.receive(&ctx);
        assert_eq!(cache.items.len(), LARGE_COUNT * 2 + 1);
        assert!(!cache.items.contains_key(&cache.key("0.jpg", true)));
        assert!(cache.items.contains_key(&cache.key("0.jpg", false)));
    }

    #[test]
    fn busy_thumbnails_do_not_block_current_image_and_fallback_is_path_specific() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut cache = Cache::default();
        for f in ["a.jpg", "b.jpg", "c.jpg"] {
            cache.pending.insert(
                cache.key(f, false),
                Job {
                    foreground: false,
                    cancelled: Arc::default(),
                },
            );
        }
        let file = "album/p.png";
        let small = ColorImage::filled([8, 4], egui::Color32::WHITE);
        cache
            .tx
            .send((
                cache.key(file, false),
                Some(Ok(Loaded {
                    pixels: (small, [800, 400]),
                    desktop: false,
                    stamp: None,
                })),
            ))
            .unwrap();
        cache.receive(&ctx);
        assert!(matches!(
            cache.viewer(&ctx, dir.path(), file, false, [Some("next.png"), None]),
            State::Loading(Some(_))
        ));
        assert!(cache.pending[&cache.key(file, true)].foreground);
        assert!(
            cache.pending[&cache.key("a.jpg", false)]
                .cancelled
                .load(Ordering::Relaxed)
        );
        assert!(matches!(
            cache.viewer(&ctx, dir.path(), "other/p.png", false, [None, None]),
            State::Loading(None)
        ));
        assert!(
            cache.pending[&cache.key(file, true)]
                .cancelled
                .load(Ordering::Relaxed)
        );
        assert_eq!(cache.pending.len(), 4);
        cache.leave_viewer();
        assert!(cache.focus.is_none());
    }
    #[test]
    fn current_page_sharpens_then_preloads_neighbors_and_ignores_late_results() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for f in ["a.png", "b.png", "c.png"] {
            image::RgbImage::new(240, 120).save(root.join(f)).unwrap();
        }
        let mut cache = Cache::default();
        let drain = |cache: &mut Cache| {
            let start = Instant::now();
            while !cache.pending.is_empty() {
                cache.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        cache.thumbnail(&ctx, root, "b.png");
        drain(&mut cache);
        let neighbors = [Some("a.png"), Some("c.png")];
        let State::Loading(Some(small)) = cache.viewer(&ctx, root, "b.png", false, neighbors)
        else {
            panic!()
        };
        assert_eq!(small.texture.size(), [192, 96]);
        assert_eq!(cache.pending.len(), 1);
        drain(&mut cache);
        cache.focus.as_mut().unwrap().1 -= Duration::from_secs(1);
        let State::Ready(large) = cache.viewer(&ctx, root, "b.png", false, neighbors) else {
            panic!()
        };
        assert_eq!(large.texture.size(), [240, 120]);
        assert_eq!(cache.pending.len(), 1);
        assert!(cache.pending.contains_key(&cache.key("a.png", true)));
        drain(&mut cache);
        cache.viewer(&ctx, root, "b.png", false, neighbors);
        assert_eq!(cache.pending.len(), 1);
        assert!(cache.pending.contains_key(&cache.key("c.png", true)));
        cache.leave_viewer();
        drain(&mut cache);
        assert!(cache.items.contains_key(&cache.key("a.png", true)));
        assert!(!cache.items.contains_key(&cache.key("c.png", true)));
        assert!(cache.items.contains_key(&cache.key("b.png", true)));
        cache.clear();
        assert!(matches!(
            cache.viewer(&ctx, root, "b.png", false, [None, None]),
            State::Loading(None)
        ));
        drain(&mut cache);
    }
    #[test]
    fn album_refresh_checks_member_previews_and_leaves_other_tabs_alone() {
        use crate::editor::{Board, subfolders::Dialog};
        use crate::project::{AlbumSource, Item, NamedProject, Project, ProjectKind};
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let member = "missing.jpg";
        let other = "unrelated.jpg";
        let album = Project::album(
            vec![Item::Image {
                file: member.into(),
            }],
            false,
        )
        .unwrap();
        let named = NamedProject::create(
            dir.path(),
            "A",
            ProjectKind::Album(AlbumSource::Directory),
            album,
        )
        .unwrap();
        let mut board = Board::created(named, Default::default());
        let mut cache = Cache::default();
        for path in [member, other] {
            cache
                .tx
                .send((cache.key(path, false), Some(Err(Failure::Invalid))))
                .unwrap();
            cache.pending.insert(
                cache.key(path, true),
                Job {
                    foreground: false,
                    cancelled: Arc::default(),
                },
            );
        }
        cache.receive(&ctx);
        let mut dialog = Dialog::new(&board, Default::default(), true, &cache);
        let start = Instant::now();
        let mut done = false;
        while !done {
            let _ = ctx.run_ui(Default::default(), |ui| {
                done |= dialog.show(ui, &board, Default::default());
            });
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
        dialog.finish(&mut board, &mut cache).unwrap();
        assert!(board.missing.contains(member));
        assert!(!cache.items.contains_key(&cache.key(member, false)));
        assert!(cache.items.contains_key(&cache.key(other, false)));
        assert!(
            cache.pending[&cache.key(member, true)]
                .cancelled
                .load(Ordering::Relaxed)
        );
        assert!(
            !cache.pending[&cache.key(other, true)]
                .cancelled
                .load(Ordering::Relaxed)
        );
    }

    #[test]
    fn refresh_retains_unchanged_textures_and_retries_failed_reads() {
        use crate::editor::{Board, subfolders::Dialog};
        use std::fs;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let ctx = Context::default();
        let mut cache = Cache::default();
        for file in ["same.png", "changed.png", "gone.png"] {
            image::RgbImage::new(80, 40).save(root.join(file)).unwrap();
        }
        fs::write(root.join("bad.png"), []).unwrap();
        let mut board = Board::open(root.into(), Default::default()).unwrap();
        let refresh = |cache: &mut Cache, board: &mut Board| {
            let mut dialog = Dialog::new(board, Default::default(), true, cache);
            let start = Instant::now();
            let mut done = false;
            while !done {
                let _ = ctx.run_ui(Default::default(), |ui| {
                    done |= dialog.show(ui, board, Default::default());
                });
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::yield_now();
            }
            dialog.finish(board, cache).unwrap()
        };
        let populate = |cache: &mut Cache, file, large| {
            let key = cache.key(file, large);
            let decoded = load(root, &key, if large { 3072 } else { 192 });
            cache.tx.send((key, Some(decoded))).unwrap();
            cache.receive(&ctx);
        };
        for file in ["same.png", "changed.png", "gone.png", "bad.png"] {
            populate(&mut cache, file, false);
        }
        for file in ["same.png", "changed.png"] {
            populate(&mut cache, file, true);
        }
        let texture = |cache: &Cache, large| {
            cache.items[&cache.key("same.png", large)]
                .picture
                .as_ref()
                .unwrap()
                .texture
                .id()
        };
        let ids = [texture(&cache, false), texture(&cache, true)];
        let msg = refresh(&mut cache, &mut board);
        assert!(msg.ends_with("kept 5"), "{msg}");
        assert!(!cache.items.contains_key(&cache.key("bad.png", false)));
        fs::remove_file(root.join("gone.png")).unwrap();
        image::RgbImage::new(120, 60)
            .save(root.join("changed.png"))
            .unwrap();
        image::RgbImage::new(50, 30)
            .save(root.join("bad.png"))
            .unwrap();
        assert!(refresh(&mut cache, &mut board).ends_with("kept 2"));
        assert_eq!(ids, [texture(&cache, false), texture(&cache, true)]);
        assert!(board.missing.contains("gone.png"));
        for (file, expected) in [("changed.png", [120, 60]), ("bad.png", [50, 30])] {
            populate(&mut cache, file, false);
            let State::Ready(pic) = cache.lookup(&cache.key(file, false)) else {
                panic!()
            };
            assert_eq!(pic.original, expected);
        }
    }

    #[cfg(unix)]
    #[test]
    fn replacement_preserving_length_and_mtime_and_late_results_are_discarded() {
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let ctx = Context::default();
        let mut cache = Cache::default();
        let file = "photo.bmp";
        let path = root.join(file);
        image::RgbImage::new(32, 32).save(&path).unwrap();
        let meta = path.metadata().unwrap();
        let small = cache.key(file, false);
        let large = cache.key(file, true);
        let send = |cache: &Cache, key: &Key| {
            cache
                .tx
                .send((key.clone(), Some(load(root, key, 192))))
                .unwrap();
        };
        send(&cache, &small);
        cache.receive(&ctx);
        cache.pending.insert(
            large.clone(),
            Job {
                foreground: true,
                cancelled: Arc::default(),
            },
        );
        send(&cache, &large);
        let replacement = root.join("new.bmp");
        image::RgbImage::from_pixel(32, 32, image::Rgb([255, 0, 0]))
            .save(&replacement)
            .unwrap();
        fs::File::open(&replacement)
            .unwrap()
            .set_modified(meta.modified().unwrap())
            .unwrap();
        fs::rename(replacement, &path).unwrap();
        let updated = path.metadata().unwrap();
        assert_eq!(updated.len(), meta.len());
        assert_eq!(updated.modified().unwrap(), meta.modified().unwrap());
        let mut checked = cache.validation();
        checked.check(root, &Default::default()).unwrap();
        assert_eq!(cache.refresh(checked), 0);
        cache.receive(&ctx);
        assert!(cache.items.is_empty() && cache.pending.is_empty());
    }
    #[test]
    fn hover_only_borrows_cached_pixels_and_budget_protects_the_current_page() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        assert!(cache.hover("unknown.png").is_none());
        let push = |cache: &mut Cache, file, large| {
            let size = if large { [16, 8] } else { [4, 2] };
            let pixels = ColorImage::filled(size, egui::Color32::WHITE);
            cache
                .tx
                .send((
                    cache.key(file, large),
                    Some(Ok(Loaded {
                        pixels: (pixels, [160, 80]),
                        stamp: None,
                        desktop: false,
                    })),
                ))
                .unwrap();
            cache.receive(&ctx);
        };
        push(&mut cache, "a.png", false);
        assert_eq!(cache.hover("a.png").unwrap().texture.size(), [4, 2]);
        for file in ["a.png", "b.png", "c.png", "d.png"] {
            push(&mut cache, file, true);
        }
        let tick = cache.tick;
        assert_eq!(cache.hover("a.png").unwrap().texture.size(), [16, 8]);
        assert!(cache.pending.is_empty());
        assert_eq!(cache.tick, tick);
        cache.focus = Some(("a.png".into(), Instant::now()));
        let bytes = 16 * 8 * 4;
        cache.make_room(true, bytes, 3 * bytes);
        assert!(cache.items.contains_key(&cache.key("a.png", true)));
        assert!(cache.items.contains_key(&cache.key("a.png", false)));
        assert!(cache.items.contains_key(&cache.key("d.png", true)));
        assert_eq!(cache.items.len(), 3);
        cache.clear();
        assert!(cache.hover("a.png").is_none());
    }
}
