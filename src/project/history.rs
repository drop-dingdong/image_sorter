//! 撤销栈仅保存排列和分组。图片路径在一个工程的所有步骤中只登记一次。
//! 使用追加式索引。缺失文件仍在工程里，切换工作目录时整张表随 Board 一起释放。
use super::{Group, Insertions, Item, Project, ProjectKind, ScanOptions, ScanPlan};
use indexmap::IndexSet;
use std::sync::{Arc, Weak};

#[derive(Default)]
pub(crate) struct Paths(IndexSet<String>);

impl Paths {
    fn id(&mut self, file: &str) -> usize {
        self.0
            .get_index_of(file)
            .unwrap_or_else(|| self.0.insert_full(file.to_owned()).0)
    }

    fn items(&mut self, items: &[Item]) -> Vec<Node> {
        items
            .iter()
            .map(|item| match item {
                Item::Image { file } => Node::Image(self.id(file)),
                Item::Group(g) => Node::Group(Arc::new(Folder {
                    name: g.name.clone(),
                    children: self.items(&g.children),
                })),
            })
            .collect()
    }

    fn expand(&self, nodes: &[Node]) -> Vec<Item> {
        nodes
            .iter()
            .map(|node| match node {
                Node::Image(id) => Item::Image {
                    file: self.0[*id].clone(),
                },
                Node::Group(g) => Item::Group(Group {
                    name: g.name.clone(),
                    children: self.expand(&g.children),
                }),
            })
            .collect()
    }

    fn matches(&self, nodes: &[Node], items: &[Item]) -> bool {
        nodes.len() == items.len()
            && nodes
                .iter()
                .zip(items)
                .all(|(node, item)| match (node, item) {
                    (Node::Image(id), Item::Image { file }) => self.0[*id] == *file,
                    (Node::Group(a), Item::Group(b)) => {
                        a.name == b.name && self.matches(&a.children, &b.children)
                    }
                    _ => false,
                })
    }

    pub fn additions(&mut self, plan: &ScanPlan) -> Additions {
        Additions {
            groups: self.items(&plan.groups),
            singles: self.items(&plan.singles),
            excluded: plan.excluded.iter().map(|file| self.id(file)).collect(),
            last_pending: None,
            last_excluded: None,
        }
    }
}

#[derive(Clone)]
enum Node {
    Image(usize),
    Group(Arc<Folder>),
}

struct Folder {
    name: String,
    children: Vec<Node>,
}

pub(crate) struct Additions {
    groups: Vec<Node>,
    singles: Vec<Node>,
    excluded: Vec<usize>,
    last_pending: Option<Update<Node>>,
    last_excluded: Option<Update<usize>>,
}

// 同一次扫描里，相邻历史步骤共享的面板只插入一次，避免刷新把共享数据拆成 40 份。
struct Update<N> {
    before: Arc<Vec<N>>,
    after: Arc<Vec<N>>,
}

// 连续编辑其它面板时共享已压缩的排列。弱引用不延长原面板的寿命。
// Project 通过 Arc::make_mut 写入，旧弱引用永远不会指向修改后的内容。
struct List<T, N> {
    source: Weak<Vec<T>>,
    data: Arc<Vec<N>>,
}

impl<T, N> List<T, N> {
    fn capture(
        source: &Arc<Vec<T>>,
        previous: Option<&Self>,
        pack: impl FnOnce() -> Vec<N>,
    ) -> Self {
        let source = Arc::downgrade(source);
        let data = match previous {
            Some(old) if old.source.ptr_eq(&source) => old.data.clone(),
            _ => Arc::new(pack()),
        };
        Self { source, data }
    }

    fn restore(&self, expand: impl FnOnce(&[N]) -> Vec<T>) -> Arc<Vec<T>> {
        self.source
            .upgrade()
            .unwrap_or_else(|| Arc::new(expand(&self.data)))
    }

    fn extend(&mut self, previous: &mut Option<Update<N>>, insertions: &[(usize, &[N])])
    where
        N: Clone,
    {
        let count = insertions
            .iter()
            .map(|(_, added)| added.len())
            .sum::<usize>();
        if count == 0 {
            return;
        }
        self.source = Weak::new();
        if let Some(update) = previous
            && Arc::ptr_eq(&update.before, &self.data)
        {
            self.data = update.after.clone();
            return;
        }
        let shared = (Arc::strong_count(&self.data) > 1).then(|| self.data.clone());
        let data = Arc::make_mut(&mut self.data);
        data.reserve_exact(count);
        for &(at, added) in insertions {
            if !added.is_empty() {
                data.splice(at..at, added.iter().cloned());
            }
        }
        if let Some(before) = shared {
            *previous = Some(Update {
                before,
                after: self.data.clone(),
            });
        }
    }
}

pub(crate) struct Order {
    recursion: Option<ScanOptions>,
    extended: bool,
    // 版本 6 由归档清单决定，只有无归档的重复排列才需单独记住版本 5。
    version_five: bool,
    ordered: List<Item, Node>,
    pending: List<Item, Node>,
    excluded: List<String, usize>,
    archived: List<String, usize>,
}

impl Order {
    pub fn capture(p: &Project, paths: &mut Paths, previous: Option<&Self>) -> Self {
        Self {
            recursion: p.recursion,
            extended: p.version == 4,
            version_five: p.version == 5,
            ordered: List::capture(&p.ordered, previous.map(|s| &s.ordered), || {
                paths.items(p.ordered())
            }),
            pending: List::capture(&p.pending, previous.map(|s| &s.pending), || {
                paths.items(p.pending())
            }),
            excluded: List::capture(&p.excluded, previous.map(|s| &s.excluded), || {
                p.excluded().iter().map(|f| paths.id(f)).collect()
            }),
            archived: List::capture(&p.archived, previous.map(|s| &s.archived), || {
                p.archived().iter().map(|f| paths.id(f)).collect()
            }),
        }
    }

    pub fn matches(&self, p: &Project, paths: &Paths) -> bool {
        paths.matches(&self.ordered.data, p.ordered())
            && paths.matches(&self.pending.data, p.pending())
            && self
                .excluded
                .data
                .iter()
                .map(|id| &paths.0[*id])
                .eq(p.excluded())
            && self
                .archived
                .data
                .iter()
                .map(|id| &paths.0[*id])
                .eq(p.archived())
    }

    pub fn swap(&mut self, p: &mut Project, paths: &mut Paths, kind: ProjectKind) {
        let current = Self::capture(p, paths, Some(self));
        p.ordered = self.ordered.restore(|nodes| paths.expand(nodes));
        p.pending = self.pending.restore(|nodes| paths.expand(nodes));
        p.excluded = self
            .excluded
            .restore(|ids| ids.iter().map(|id| paths.0[*id].clone()).collect());
        p.archived = self
            .archived
            .restore(|ids| ids.iter().map(|id| paths.0[*id].clone()).collect());
        // 根工程的扫描设置独立于编辑。相册不能调整扫描深度，但第一次加入子目录成员
        // 可能引入 recursion 路径标记，撤销和重做必须连同该标记一起还原。
        if matches!(kind, ProjectKind::Album(_)) {
            p.recursion = self.recursion;
        }
        p.version = if self.version_five {
            5
        } else {
            p.record_version(self.extended)
        };
        *self = current;
    }

    pub fn apply(&mut self, plan: &ScanPlan, added: &mut Additions) -> Insertions {
        self.extended |= plan.extended;
        let prefix = self
            .pending
            .data
            .iter()
            .take_while(|n| matches!(n, Node::Group(_)))
            .count();
        let positions = plan.positions(prefix, self.pending.data.len());
        self.pending.extend(
            &mut added.last_pending,
            &[
                (positions[0].0, &added.groups),
                (positions[1].0, &added.singles),
            ],
        );
        self.excluded.extend(
            &mut added.last_excluded,
            &[(self.excluded.data.len(), &added.excluded)],
        );
        positions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Panel;

    #[test]
    fn one_refresh_keeps_shared_lists_shared_and_drops_stale_sources() {
        let p = Project::from_json(
            br#"{"version":1,"ordered":[],"pending":["a.jpg"],"excluded":["b.jpg"]}"#,
        )
        .unwrap();
        let mut paths = Paths::default();
        let mut a = Order::capture(&p, &mut paths, None);
        let mut b = Order::capture(&p, &mut paths, Some(&a));
        let mut plan = ScanPlan::default();
        plan.singles.push(Item::Image {
            file: "c.jpg".into(),
        });
        plan.excluded.push("d.jpg".into());
        let mut added = paths.additions(&plan);
        let mut refreshed = p.clone();
        let positions = plan.apply(&mut refreshed);
        assert_eq!(a.apply(&plan, &mut added), positions);
        assert_eq!(b.apply(&plan, &mut added), positions);
        assert!(Arc::ptr_eq(&a.pending.data, &b.pending.data));
        assert!(Arc::ptr_eq(&a.excluded.data, &b.excluded.data));
        let mut target = p.clone();
        a.swap(&mut target, &mut paths, ProjectKind::Root);
        assert_eq!(target, refreshed);
        assert!(b.matches(&target, &paths));
        assert_eq!(p.pending().len(), 1);
    }

    #[test]
    fn unchanged_panels_share_storage_and_edited_panels_restore_from_indices() {
        let mut p = Project::from_json(br#"{"version":1,"ordered":[{"type":"image","file":"a.jpg"}],"pending":["b.jpg","c.jpg"],"excluded":["d.jpg"]}"#).unwrap();
        let base = p.clone();
        let mut paths = Paths::default();
        let first = Order::capture(&p, &mut paths, None);
        p.group(&[], 0..1, "one".into()).unwrap();
        assert!(!Arc::ptr_eq(&base.ordered, &p.ordered));
        assert!(Arc::ptr_eq(&base.pending, &p.pending));
        assert!(Arc::ptr_eq(&base.excluded, &p.excluded));
        let mut second = Order::capture(&p, &mut paths, Some(&first));
        assert!(Arc::ptr_eq(&first.pending.data, &second.pending.data));
        assert!(Arc::ptr_eq(&first.excluded.data, &second.excluded.data));
        p.move_item(Panel::Ordered(&[]), 0, Panel::Pending, 0)
            .unwrap();
        assert!(second.ordered.source.upgrade().is_none());
        let staged = p.clone();
        p.export_pattern = Some("x2".into());
        second.swap(&mut p, &mut paths, ProjectKind::Root);
        assert_eq!(p.version, 1);
        assert_eq!(p.export_pattern.as_deref(), Some("x2"));
        assert!(matches!(&p.ordered()[0], Item::Group(g) if g.name=="one"));
        assert!(second.matches(&staged, &paths));
        second.swap(&mut p, &mut paths, ProjectKind::Root);
        assert!(p.same_order(&staged));
        assert_eq!(p.version, 2);
        assert_eq!(paths.0.len(), 4);
        assert!(first.matches(&base, &paths));
        assert_eq!(
            Project::from_json(&serde_json::to_vec(&p).unwrap()).unwrap(),
            p
        );
    }
}
