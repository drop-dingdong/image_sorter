//! 地址草稿只负责选择下一次 Open 的目标。工作区始终使用 Board::dir。
use super::scan_job::ScanJob;
use crate::project::ScanProgress;
use egui::{
    Align, Area, Button, Color32, FontId, Frame, Id, Key, Modifiers, Order, Rect, ScrollArea,
    TextEdit, Ui, pos2,
    text::{CCursor, CCursorRange},
    text_edit::{TextEditOutput, TextEditState},
    vec2,
};
use std::{
    fs,
    path::{self, Path},
    time::Duration,
};

const ROW: f32 = 24.;
const ROWS: usize = 8;
const HINT_SPACE: i8 = 64;
const REFRESH: f64 = 3.;

// Windows 盘符尚未输入完整时，不能把它当作启动目录下一个不存在的文件夹。
fn drive_prefix(text: &str) -> bool {
    matches!(text.as_bytes(), [letter] | [letter, b':'] if letter.is_ascii_alphabetic())
}

fn split(text: &str) -> (&str, &str) {
    let end = text.rfind(path::is_separator).map_or(0, |i| i + 1);
    text.split_at(end)
}

fn directories(parent: &str, progress: &ScanProgress) -> Result<Vec<String>, String> {
    let root = if parent.is_empty() { "." } else { parent };
    let mut names = Vec::new();
    for entry in fs::read_dir(root).map_err(|e| format!("Cannot read folder: {e}"))? {
        progress.check().map_err(|e| e.to_string())?;
        let Ok(entry) = entry else { continue };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if (kind.is_dir() || kind.is_symlink() && entry.path().is_dir())
            && let Ok(name) = entry.file_name().into_string()
            && !name.contains(['\n', '\r'])
        {
            names.push(name);
        }
    }
    names.sort_unstable();
    Ok(names)
}

// 同一父目录内每次键入只需二分查找，候选列表直接借用连续的匹配区间。
fn matching<'a>(names: &'a [String], prefix: &str) -> &'a [String] {
    let start = names.partition_point(|s| s.as_str() < prefix);
    let len = names[start..].partition_point(|s| s.starts_with(prefix));
    &names[start..start + len]
}

#[derive(Default)]
struct Listing {
    parent: String,
    result: Option<Result<Vec<String>, String>>,
    job: Option<ScanJob<Vec<String>>>,
    due: f64,
}

impl Listing {
    fn update(&mut self, ui: &Ui, parent: &str, force: bool) {
        let now = ui.input(|i| i.time);
        if self.parent != parent {
            // 丢弃旧接收端会取消扫描，晚到的结果不会覆盖新地址。
            *self = Self {
                parent: parent.into(),
                due: now + 0.08,
                ..Default::default()
            };
        }
        if force {
            self.due = now;
        }
        if let Some(result) = self.job.as_ref().and_then(ScanJob::poll) {
            self.job = None;
            self.result = Some(result);
            self.due = now + REFRESH;
        }
        if self.job.is_none() && now >= self.due {
            let path = self.parent.clone();
            match ScanJob::spawn(move |progress| directories(&path, progress)) {
                Ok(job) => self.job = Some(job),
                Err(e) => {
                    self.result = Some(Err(e.to_string()));
                    self.due = now + REFRESH;
                }
            }
        }
        let delay = if self.job.is_some() {
            0.025
        } else {
            self.due - now
        };
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(delay.max(0.)));
    }
}

#[derive(Default)]
pub(super) struct Address {
    // 即使没有改字，点击菜单或开始拖动也可能让输入框在操作完成前失焦。
    // 记录这次编辑，直到确认、取消或实际修改工程后重置文本选区。
    pub(super) editing: bool,
    listing: Listing,
    choice: Choice,
    hidden: bool,
    // 校验结果属于地址文本，失焦或收起弹层时仍然有效。
    invalid: bool,
    popup: Option<Rect>,
    reset_field: bool,
    reserve_hint: bool,
}

#[derive(Default)]
struct Choice {
    // 保留名称，后台刷新插入新目录时不会悄悄改选其他项。
    selected: Option<String>,
    waiting_tab: bool,
    scroll_y: f32,
    previous_index: Option<usize>,
}

impl Choice {
    fn clear(&mut self) {
        *self = Self::default();
    }

    fn navigate(&mut self, matches: &[String], keys: &Keys) -> Option<usize> {
        let index = self
            .selected
            .as_ref()
            .and_then(|s| matches.binary_search(s).ok());
        let next = if keys.down {
            Some(index.map_or(0, |i| (i + 1).min(matches.len() - 1)))
        } else if keys.up {
            Some(index.map_or(matches.len() - 1, |i| i.saturating_sub(1)))
        } else {
            index
        };
        if next != index || next.is_none() {
            self.selected = next.map(|i| matches[i].clone());
        }
        next
    }
}

struct Keys {
    up: bool,
    down: bool,
    tab: bool,
    enter: bool,
    refresh: bool,
    escape: bool,
}

impl Keys {
    // 先消费补全按键，左右方向键和文本编辑快捷键交给 TextEdit。
    fn read(ui: &Ui, id: Id) -> Self {
        let focused = ui.is_enabled() && ui.memory(|m| m.has_focus(id));
        let key = |k| focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        Self {
            up: key(Key::ArrowUp),
            down: key(Key::ArrowDown),
            tab: key(Key::Tab),
            enter: key(Key::Enter),
            refresh: key(Key::F5),
            escape: ui.is_enabled()
                && ui.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id))
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)),
        }
    }
}

fn font() -> FontId {
    FontId::proportional(16.)
}

impl Address {
    pub(super) fn reset(&mut self) {
        *self = Self {
            reset_field: true,
            ..Default::default()
        };
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        text: &mut String,
        current: Option<&Path>,
        width: f32,
        shortcut: bool,
    ) -> bool {
        let id = Id::new("project-dir");
        if std::mem::take(&mut self.reset_field) {
            TextEditState::default().store(ui.ctx(), id);
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        let select_all = shortcut
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::L));
        if select_all {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let keys = Keys::read(ui, id);
        let popup = self.popup.take();
        if keys.escape {
            if popup.is_some() {
                self.hidden = true;
                self.choice.clear();
                ui.memory_mut(|m| m.request_focus(id));
            } else {
                if let Some(dir) = current {
                    *text = dir.display().to_string();
                }
                ui.memory_mut(|m| m.surrender_focus(id));
                self.reset();
            }
        }

        let mut margin = egui::Margin::symmetric(5, 3);
        // 过长的路径会随光标滚动到输入框右缘。给行内提示预留一小段可见空间。
        let reserved = std::mem::take(&mut self.reserve_hint);
        if reserved && !keys.escape && ui.memory(|m| m.has_focus(id)) {
            margin.right += HINT_SPACE;
        }
        let mut field = TextEdit::singleline(text)
            .id(id)
            .font(font())
            .background_color(Color32::WHITE)
            .text_color(Color32::from_gray(40))
            .desired_width(width)
            .margin(margin)
            .vertical_align(Align::Center)
            .return_key(None)
            .show(ui);
        // 点击弹层属于路径编辑，不能让输入框在鼠标松开前先收起候选。
        let in_popup = ui.input(|i| {
            i.pointer.interact_pos().is_some_and(|p| {
                popup.is_some_and(|r| r.contains(p))
                    && (i.pointer.any_down() || i.pointer.any_released())
            })
        });
        if in_popup && ui.is_enabled() {
            field.response.request_focus();
        }
        if select_all {
            field
                .state
                .cursor
                .set_char_range(Some(CCursorRange::select_all(&field.galley)));
            field.state.clone().store(ui.ctx(), id);
        }

        let focused = ui.is_enabled() && field.response.has_focus();
        self.editing |= focused;
        let mut open = false;
        if field.response.changed() {
            self.invalid = false;
        }
        if !focused {
            self.choice.clear();
            self.listing = Listing::default();
        } else {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
            if field.response.changed()
                || select_all
                || keys.refresh
                || field.response.gained_focus() && !in_popup && !keys.escape
            {
                self.choice.clear();
                self.hidden = false;
            }
            if keys.up || keys.down || keys.tab {
                self.hidden = false;
            }
            // 灰字只是建议，直接 Enter 打开原文。只有显式选择才接受候选。
            if keys.enter && self.choice.selected.is_none() && !text.is_empty() {
                open = true;
                field.response.surrender_focus();
                self.reset_field = true;
            } else if !self.hidden && !text.is_empty() {
                self.suggest(ui, text, &mut field, &keys, in_popup);
            }
        }
        if reserved != self.reserve_hint {
            ui.ctx().request_repaint();
        }
        let response = field.response.response;
        let draft = current.filter(|p| p.as_os_str() != text.as_str());
        let stroke = if self.invalid {
            Color32::RED
        } else if draft.is_some() {
            Color32::from_rgb(201, 111, 0)
        } else if focused {
            Color32::from_rgb(25, 96, 163)
        } else {
            Color32::from_gray(154)
        };
        // 向外加粗，保持输入内容和相邻按钮的位置不变。
        let extra = if self.invalid || draft.is_some() || focused {
            1.
        } else {
            0.
        };
        ui.painter().rect_stroke(
            response.rect.expand(extra),
            3.,
            (1. + extra, stroke),
            egui::StrokeKind::Inside,
        );
        if self.popup.is_none() {
            response.on_hover_ui(|ui| {
                if !text.is_empty() {
                    ui.label(text.as_str());
                }
                if let Some(path) = draft {
                    ui.label(format!("Not opened. Current folder: {}", path.display()));
                }
                ui.label(super::help::shortcut(
                    "Ctrl+L · Edit folder   Tab · Complete   Enter · Open",
                ));
            });
        }
        open
    }

    fn suggest(
        &mut self,
        ui: &Ui,
        text: &mut String,
        field: &mut TextEditOutput,
        keys: &Keys,
        in_popup: bool,
    ) {
        let drive = cfg!(windows) && drive_prefix(text);
        if drive && text.ends_with(':') {
            // C: 表示该盘的当前目录，不能自动补成根目录。Enter / Open 仍提交原文。
            self.listing = Listing::default();
            self.choice.clear();
            self.invalid = false;
            return;
        }
        let (parent, prefix) = split(text);
        // 鼠标按下到松开之间保持当前列表，防止新增文件夹挤走正在点击的目标。
        if !in_popup {
            self.listing.update(
                ui,
                parent,
                keys.refresh || keys.tab && self.listing.result.is_none(),
            );
        }
        self.choice.waiting_tab |= keys.tab;
        let Some(result) = self.listing.result.as_ref() else {
            return;
        };
        // 重新聚焦时，等新结果到达后再更新边框，避免等待期间闪回草稿色。
        self.invalid = false;
        let matches = matching(result.as_deref().unwrap_or_default(), prefix);
        let anchor = field.galley_pos.x
            + field
                .galley
                .pos_from_cursor(CCursor::new(parent.chars().count()))
                .left();
        let origin = pos2(
            anchor.max(field.text_clip_rect.left()),
            field.response.rect.bottom() + 2.,
        );
        if matches.is_empty() {
            self.choice.clear();
            // 单个字母仍可匹配普通相对目录，仅压下盘符输入中的临时警告。
            if drive {
                return;
            }
            let warning = match result {
                Err(e) => e.as_str(),
                Ok(_) if matches!(prefix, "" | "." | "..") => return,
                Ok(_) => "No matching folder",
            };
            self.invalid = true;
            self.popup = Some(warning_popup(ui, origin, warning));
            return;
        }
        let index = self.choice.navigate(matches, keys);
        let separator = parent.chars().next_back().unwrap_or(path::MAIN_SEPARATOR);
        let accept = self.choice.waiting_tab || keys.enter && index.is_some();
        let target = if accept {
            index.unwrap_or(0)
        } else {
            let suggested = &matches[index.unwrap_or(0)];
            let cursor = field.state.cursor.char_range();
            if cursor.is_some_and(|c| {
                c.is_empty() && c.primary.index == egui::text::CharIndex(text.chars().count())
            }) {
                let suffix = format!("{}{separator}", &suggested[prefix.len()..]);
                let end = field.galley_pos + vec2(field.galley.size().x + 1., 0.);
                // text_clip_rect 可能止于已输入文字的末尾，补全需要使用整个输入框的内边界。
                let clip = field.response.rect.shrink2(vec2(5., 2.));
                self.reserve_hint = field.galley.size().x + f32::from(HINT_SPACE) > clip.width();
                ui.painter_at(clip).text(
                    end,
                    egui::Align2::LEFT_TOP,
                    suffix,
                    font(),
                    Color32::GRAY,
                );
            }
            let reveal = keys.up || keys.down || self.choice.previous_index != index;
            self.choice.previous_index = index;
            let (area, clicked) = suggestions(
                ui,
                origin,
                matches,
                index,
                reveal,
                &mut self.choice.scroll_y,
            );
            self.popup = Some(area);
            let Some(i) = clicked else {
                return;
            };
            i
        };

        *text = format!("{parent}{}{separator}", matches[target]);
        field.response.request_focus();
        field
            .state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(text.chars().count()))));
        field.state.clone().store(ui.ctx(), field.response.id);
        self.choice.clear();
        self.popup = None;
        ui.ctx().request_repaint();
    }
}

fn warning_popup(ui: &Ui, origin: egui::Pos2, warning: &str) -> Rect {
    Area::new("folder-error".into())
        .order(Order::Foreground)
        .fixed_pos(origin)
        .movable(false)
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(320.);
                ui.colored_label(Color32::DARK_RED, warning);
            });
        })
        .response
        .rect
}

fn suggestions(
    ui: &Ui,
    origin: egui::Pos2,
    matches: &[String],
    index: Option<usize>,
    reveal: bool,
    scroll_y: &mut f32,
) -> (Rect, Option<usize>) {
    let frame = Frame::popup(ui.style());
    let inset = frame.total_margin().left + ui.spacing().button_padding.x;
    let origin = origin - vec2(inset, 0.);
    let width = 300_f32
        .min(ui.ctx().content_rect().right() - origin.x - 16.)
        .max(156.);
    let height = ROW * ROWS.min(matches.len()) as f32;
    let mut clicked = None;
    let area = Area::new("folder-completions".into())
        .order(Order::Foreground)
        .movable(false)
        .fixed_pos(origin)
        .default_size(vec2(width, height) + frame.total_margin().sum())
        .show(ui.ctx(), |ui| {
            frame.show(ui, |ui| {
                ui.set_width(width);
                // Area 记住上一次的大小。每一帧都按本次候选数重新分配完整行高。
                ui.set_height(height);
                ui.spacing_mut().item_spacing.y = 0.;
                // 以上一帧实际滚动位置为准。方向键只移动超出视口的部分。
                if reveal && let Some(i) = index {
                    let top = ROW * i as f32;
                    *scroll_y = scroll_y.clamp(top + ROW - height, top);
                }
                let scroll = ScrollArea::vertical()
                    .id_salt("folder-rows")
                    .content_margin(0)
                    .min_scrolled_height(height)
                    .max_height(height)
                    .auto_shrink([false, false])
                    .vertical_scroll_offset(scroll_y.min(ROW * matches.len() as f32 - height));
                let output = scroll.show_viewport(ui, |ui, viewport| {
                    ui.set_height(ROW * matches.len() as f32);
                    let first = (viewport.top() / ROW).floor() as usize;
                    let end = (viewport.bottom() / ROW).ceil() as usize;
                    ui.add_space(ROW * first as f32);
                    for (i, name) in matches.iter().enumerate().take(end).skip(first) {
                        // 外层按屏幕行保持 ID，内层按钮区分候选，避免滚动时误点或出现调试红框。
                        ui.scope(|ui| {
                            ui.skip_ahead_auto_ids(i);
                            let label = format!("{name}{}", path::MAIN_SEPARATOR);
                            if ui
                                .add(
                                    Button::selectable(index == Some(i), &label)
                                        .min_size(vec2(ui.available_width(), ROW))
                                        .truncate(),
                                )
                                .on_hover_text(label)
                                .clicked()
                            {
                                clicked = Some(i);
                            }
                        });
                    }
                });
                *scroll_y = output.state.offset.y;
            });
        });
    (area.response.rect, clicked)
}

#[test]
fn only_an_initial_ascii_letter_with_optional_colon_is_a_drive_prefix() {
    for input in ["C", "z", "A:", "d:"] {
        assert!(drive_prefix(input));
    }
    for input in [
        "",
        "1",
        "中",
        "C:/",
        r"C:\",
        "C:album",
        "AB",
        "./a",
        "foo/C:",
        r"\\server",
    ] {
        assert!(!drive_prefix(input), "{input}");
    }
}
