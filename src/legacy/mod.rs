//! 旧版复制重命名界面，独立于排序工程及其编辑器。
pub mod app;
pub mod asset;
pub mod dir;
pub mod image_item;
pub mod input_panel;
mod loader;
pub mod main_struct;
pub mod mix_item;
pub mod related_struct;
pub mod scroll_drag_panel;
pub mod self_trait;
pub mod show_panel;
pub mod test_text;

pub use asset::{load_dir_icon, load_save_icon};
pub use image_item::{ImageItem, rename_inner_layer};
pub use loader::{load_image, thread_load_image};
pub use main_struct::MainStruct;
pub use scroll_drag_panel::FixedDispSizeScrollArea;
pub use show_panel::DataShow;
pub use test_text::TextItemPos;

use egui::{
    Align, Align2, Color32, FontId, FontSelection, Id, Painter, Rect, RichText, Style, Vec2,
    text::LayoutJob,
};
use rand::distributions::Alphanumeric;
use rand::{Rng, thread_rng};
use related_struct::Position;
use self_trait::{DragItem, IntoContent, PosItem};

use std::mem;

// 一般函数

// 随机生成给定长度的ascii字符串，用于对新产生的group随机命名
pub fn random_alphanumeric_string(length: usize) -> String {
    thread_rng()
        .sample_iter(&Alphanumeric)
        .take(length)
        .map(char::from)
        .collect()
}

// 和ui有关，但不需要ui输入的函数

// 如果一个rect需要移动一个shift_vec，那么得到的rect为
fn rect_shift(rect: Rect, shift_vec: Vec2) -> Rect {
    Rect::from_center_size(rect.center() + shift_vec, rect.size())
}

// 需要ui运行的时候参与的函数

fn display_size_with_special_fontid(string: &str, font_id: FontId, ctx: &egui::Context) -> Vec2 {
    ctx.fonts_mut(|fonts| fonts.layout_no_wrap(string.to_string(), font_id, Color32::BLACK))
        .rect
        .size()
}
// 仅返回宽度
fn display_len_with_special_fontid(string: &str, font_id: FontId, ctx: &egui::Context) -> f32 {
    display_size_with_special_fontid(string, font_id, ctx).x
}
// 在给定rect居中显示rich_text
fn rect_richtext(
    ui: &mut egui::Ui,
    rect: Rect,
    rich_text: RichText,
    font: FontSelection,
    color: Color32,
) {
    let painter = ui.painter_at(rect);
    painter_richtext(painter, rect, rich_text, font, color);
}
// 在给定painter中，居中显示rich_text
fn painter_richtext(
    painter: Painter,
    rect: Rect,
    rich_text: RichText,
    font: FontSelection,
    color: Color32,
) {
    let mut layout_job = LayoutJob::default();
    rich_text.append_to(&mut layout_job, &Style::default(), font, Align::Center);
    let galley = painter.layout_job(layout_job);
    let rect = Align2::CENTER_CENTER.anchor_size(rect.center(), galley.size());
    painter.galley(rect.min, galley, color);
}

// 泛型方法

// vec: ..., (beg_item. beg_pos), (beg_next_item, beg_next_pos), ..., (last_end_item, last_end_pos), (end_item, end_pos), ...
// 作用后
// vec: ..., (beg_item. end_pos), (beg_next_item, beg_pos), ..., (last_end_item, llast_end_pos), (end_item, last_end_pos), ...
fn rotate_one_pos<T: PosItem>(vec: &mut Vec<T>, beg_idx: usize, end_idx: usize) {
    let end_rect = shift_one_pos(vec, beg_idx, end_idx);
    vec[beg_idx].update_item_rect(end_rect);
}
// vec: ..., (beg_item. beg_pos), (beg_next_item, beg_next_pos), ..., (last_end_item, last_end_pos), (end_item, end_pos), ...
// 作用后
// vec: ..., (beg_item. beg_pos), (beg_next_item, beg_pos), ..., (last_end_item, llast_end_pos), (end_item, last_end_pos), ...
// 同时返回end_pos
fn shift_one_pos<T: PosItem>(vec: &mut Vec<T>, mut beg_idx: usize, mut end_idx: usize) -> Rect {
    // 实现的目标，beg_idx 的rect移动到下一个指标的rect上。 下一个指标的方向依赖于end_idx和beg_idx的关系。并最终将end_idx的item_rect返回
    let len = vec.len();
    if len == 0 {
        panic!("显然，如果使用该函数，必须要求输入vec长度非零");
    }
    beg_idx = beg_idx.min(len - 1);
    end_idx = end_idx.min(len - 1);
    let res = vec[end_idx].item_rect();
    if beg_idx < end_idx {
        for i in ((beg_idx + 1)..=end_idx).rev() {
            let rect = vec[i - 1].item_rect();
            vec[i].update_item_rect(rect);
        }
    } else if beg_idx > end_idx {
        for i in end_idx..=(beg_idx - 1) {
            let rect = vec[i + 1].item_rect();
            vec[i].update_item_rect(rect);
        }
    };
    res
}
// Vec<impl PosItem>中移除一个item，同时保证余下的item位置合规。
fn vec_remove_item<T: PosItem>(vec: &mut Vec<T>, remove_idx: usize) -> T {
    let len = vec.len();
    if len == 0 {
        panic!("试图从长度为零的vec中删除一个元素");
    }
    if remove_idx >= len {
        panic!("试图删去一个index过大的item");
    }
    shift_one_pos(vec, remove_idx, len - 1);
    vec.remove(remove_idx)
}
// 拖拽指标为drag_idx的item，释放时探测对应的item指标为target，释放时drag的rect与target rect的关系为position
// drag_idx一定合法，target_idx和position由于是计算出的，不一定合法
fn vec_process_with_id_output<T: DragItem + Default + IntoContent>(
    vec: &mut Vec<T>,
    drag_idx: usize,
    mut target_idx: usize,
    mut position: Position,
    merge_used: &T::MergeUsed,
) -> Option<(Id, Id)> {
    let len = vec.len();
    if len == 0 {
        panic!("禁止对空数组进行操作");
    }
    if target_idx >= len {
        target_idx = len - 1;
        position = Position::Behind;
    }
    if position == Position::Before && drag_idx < target_idx {
        target_idx -= 1;
        position = Position::Behind;
    }
    if position == Position::Behind && drag_idx > target_idx {
        target_idx += 1;
        position = Position::Before;
    }
    if position == Position::Middle
        && !<T as IntoContent>::merge_able(&vec[drag_idx], &vec[target_idx])
    {
        if drag_idx > target_idx {
            position = Position::Behind
        } else {
            position = Position::Before
        }
    }
    if drag_idx == target_idx {
        return None;
    }
    match position {
        Position::Middle => {
            shift_one_pos(vec, drag_idx, len - 1);
            let drag_item = vec.remove(drag_idx);
            if target_idx > drag_idx {
                target_idx -= 1;
            }
            let target_item = mem::take(&mut vec[target_idx]);
            let id0 = drag_item.id();
            let id1 = target_item.id();
            vec[target_idx] = target_item.merge(drag_item, merge_used);
            Some((id0, id1))
        }
        _ => {
            rotate_one_pos(vec, drag_idx, target_idx);
            if drag_idx < target_idx {
                vec[drag_idx..=target_idx].rotate_left(1);
            } else {
                vec[target_idx..=drag_idx].rotate_right(1);
            }
            None
        }
    }
}
