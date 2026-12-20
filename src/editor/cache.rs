//! 当前大图有独立的解码名额。后台只提交可见缩略图或相邻页面，不积压请求。
use super::decode::{Failure, Pixels, decode};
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

#[derive(Clone, Hash, Eq, PartialEq)]
struct Key {
    file: String,
    large: bool,
    generation: u64,
}

type Decoded = (Key, Option<Result<Pixels, Failure>>);

pub struct Picture {
    pub texture: TextureHandle,
    pub original: [u32; 2],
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

    pub fn receive(&mut self, ctx: &Context) {
        for (key, decoded) in self.rx.try_iter() {
            let job = self.pending.remove(&key);
            let Some(decoded) = decoded else { continue };
            if key.generation != self.generation
                || job.is_some_and(|j| j.cancelled.load(Ordering::Relaxed))
            {
                continue;
            }
            let max = if key.large { 3 } else { 384 };
            if self.items.keys().filter(|k| k.large == key.large).count() >= max
                && let Some(old) = self
                    .items
                    .iter()
                    .filter(|(k, _)| k.large == key.large)
                    .min_by_key(|(_, e)| e.used)
                    .map(|(k, _)| k.clone())
            {
                self.items.remove(&old);
            }
            let picture = decoded.map(|(pixels, original)| Picture {
                texture: ctx.load_texture(&key.file, pixels, TextureOptions::LINEAR),
                original,
            });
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
        let side = ctx
            .input(|i| i.max_texture_side as u32)
            .min(if key.large { 3072 } else { 192 });
        let task = key.clone();
        let run = move || {
            let result = (!cancelled.load(Ordering::Relaxed)).then(|| {
                std::panic::catch_unwind(|| {
                    crate::project::regular_source(&root, &task.file)?;
                    decode(&root.join(&task.file), side)
                })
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
        } else if missing
            || self.items.contains_key(&current)
            || self.pending.contains_key(&current)
        {
            for other in neighbors.into_iter().flatten() {
                self.request(ctx, dir, &self.key(other, true), false);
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
        for i in 0..4 {
            send(&cache, i, true);
            send(&cache, i, false);
        }
        cache.receive(&ctx);
        assert_eq!(cache.items.len(), 7);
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
            .send((cache.key(file, false), Some(Ok((small, [800, 400])))))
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
        assert_eq!(cache.pending.len(), 2);
        cache.leave_viewer();
        drain(&mut cache);
        assert!(!cache.items.contains_key(&cache.key("a.png", true)));
        assert!(cache.items.contains_key(&cache.key("b.png", true)));
        cache.clear();
        assert!(matches!(
            cache.viewer(&ctx, root, "b.png", false, [None, None]),
            State::Loading(None)
        ));
        drain(&mut cache);
    }
}
