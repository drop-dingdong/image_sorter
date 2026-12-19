//! 可见卡片按需提交任务。未完成的任务也计入上限，快速滚动不会堆积解码请求。
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::mpsc,
};

#[derive(Clone, Hash, Eq, PartialEq)]
struct Key {
    file: String,
    large: bool,
    generation: u64,
}

type Pixels = (ColorImage, [u32; 2]);
type Decoded = (Key, Option<Pixels>);

pub struct Picture {
    pub texture: TextureHandle,
    pub original: [u32; 2],
}

#[derive(Clone, Copy)]
pub enum State<'a> {
    Loading,
    Failed,
    Ready(&'a Picture),
}

struct Entry {
    picture: Option<Picture>,
    used: u64,
}

pub struct Cache {
    items: HashMap<Key, Entry>,
    pending: HashSet<Key>,
    tx: mpsc::Sender<Decoded>,
    rx: mpsc::Receiver<Decoded>,
    generation: u64,
    tick: u64,
}

impl Default for Cache {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            items: HashMap::new(),
            pending: HashSet::new(),
            tx,
            rx,
            generation: 0,
            tick: 0,
        }
    }
}

fn decode(path: &Path, side: u32) -> Option<Pixels> {
    let mut reader = image::ImageReader::open(path).ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let original = [img.width(), img.height()];
    let pixels = if img.width().max(img.height()) > side {
        img.thumbnail(side, side)
    } else {
        img
    }
    .into_rgba8();
    Some((
        ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            &pixels,
        ),
        original,
    ))
}

impl Cache {
    pub fn clear(&mut self) {
        self.items.clear();
        self.generation += 1;
    }

    pub fn receive(&mut self, ctx: &Context) {
        for (key, decoded) in self.rx.try_iter() {
            self.pending.remove(&key);
            if key.generation != self.generation {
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

    pub fn get(&mut self, ctx: &Context, dir: &Path, file: &str, large: bool) -> State<'_> {
        self.tick += 1;
        let key = Key {
            generation: self.generation,
            file: file.into(),
            large,
        };
        if let Some(entry) = self.items.get_mut(&key) {
            entry.used = self.tick;
            return entry.picture.as_ref().map_or(State::Failed, State::Ready);
        }
        if self.pending.len() < 3 && self.pending.insert(key.clone()) {
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            let root = dir.to_owned();
            let limit = if large { 3072 } else { 192 };
            let side = limit.min(ctx.input(|i| i.max_texture_side) as u32);
            rayon::spawn(move || {
                let decoded = std::panic::catch_unwind(|| {
                    crate::project::regular_source(&root, &key.file).ok()?;
                    decode(&root.join(&key.file), side)
                })
                .ok()
                .flatten();
                let _ = tx.send((key, decoded));
                ctx.request_repaint();
            });
        }
        State::Loading
    }
}

#[test]
fn thumbnail_is_bounded_and_distinct_from_viewer() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("wide.png");
    image::RgbImage::new(768, 384).save(&path).unwrap();
    let (thumbnail, original) = decode(&path, 192).unwrap();
    assert_eq!(original, [768, 384]);
    assert_eq!(thumbnail.size, [192, 96]);
    assert_eq!(decode(&path, 3072).unwrap().0.size, [768, 384]);
    std::fs::write(&path, []).unwrap();
    assert!(decode(&path, 192).is_none());
}

#[test]
fn old_results_are_dropped_and_large_cache_is_independent() {
    let ctx = Context::default();
    let mut cache = Cache::default();
    let key = |i, large, generation| Key {
        file: format!("{}.jpg", i),
        large,
        generation,
    };
    cache.tx.send((key(0, true, 0), None)).unwrap();
    cache.clear();
    cache.receive(&ctx);
    assert!(cache.items.is_empty());
    for i in 0..4 {
        cache.tx.send((key(i, true, 1), None)).unwrap();
        cache.tx.send((key(i, false, 1), None)).unwrap();
    }
    cache.receive(&ctx);
    assert_eq!(cache.items.len(), 7);
    assert!(!cache.items.contains_key(&key(0, true, 1)));
    assert!(cache.items.contains_key(&key(0, false, 1)));
}
