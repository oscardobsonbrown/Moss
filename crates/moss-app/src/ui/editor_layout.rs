use super::theme::Theme;
use crate::{
    editor_drag::{self, Side},
    state::{EditableBlock, RecordPeek, State, Tab},
};
use rune::*;
use std::collections::BTreeMap;

pub fn line_edges(cx: &Cx<State>, key: &str, edit: &TextEdit) -> (bool, bool) {
    if !edit.focused {
        return (false, false);
    }
    if let (Some(caret), Some(rect)) = (cx.caret(key), cx.window_layout(key))
        && caret[3] > 0.
        && rect[3] > 0.
    {
        let at_first = caret[1] <= rect[1] + caret[3] * 0.5;
        let at_last = caret[1] + caret[3] >= rect[1] + rect[3] - caret[3] * 0.5;
        return (at_first, at_last);
    }
    let pos = edit.focus.min(edit.text.len());
    let at_first = !edit.text[..pos].contains('\n');
    let at_last = !edit.text[pos..].contains('\n');
    (at_first, at_last)
}

pub fn end_drop_guide(s: &State, page_id: &str, peek: bool, t: Theme) -> Option<El> {
    let block_target = s
        .editor_drag
        .as_ref()
        .filter(|d| d.page_id == page_id && d.peek == peek)
        .and_then(|d| d.target.as_ref())
        .is_some_and(|target| target.id == "@end");
    let file_target = s
        .editor_file_drop
        .as_ref()
        .filter(|d| d.page_id == page_id && d.peek == peek)
        .and_then(|d| d.target.as_ref())
        .is_some_and(|target| target.id == "@end");
    (block_target || file_target).then(|| {
        el().key("editor-block-drop-guide")
            .absolute(0., 0.)
            .w_full()
            .h(3.)
            .fill(t.blue)
            .a11y_hidden()
    })
}

pub const MAX_LIST_DEPTH: u32 = 8;

pub fn is_list_kind(kind: moss_core::BlockKind) -> bool {
    matches!(
        kind,
        moss_core::BlockKind::BulletedList
            | moss_core::BlockKind::NumberedList
            | moss_core::BlockKind::Todo
    )
}

pub fn is_indentable_kind(kind: moss_core::BlockKind) -> bool {
    matches!(
        kind,
        moss_core::BlockKind::BulletedList
            | moss_core::BlockKind::NumberedList
            | moss_core::BlockKind::Todo
            | moss_core::BlockKind::Paragraph
            | moss_core::BlockKind::Quote
            | moss_core::BlockKind::Callout
            | moss_core::BlockKind::Code
            | moss_core::BlockKind::Toggle
    )
}

pub fn can_parent_children(kind: moss_core::BlockKind) -> bool {
    is_list_kind(kind) || kind == moss_core::BlockKind::Toggle
}

pub fn max_child_depth(prev: &moss_core::Block) -> u32 {
    if can_parent_children(prev.kind) {
        (prev.depth + 1).min(MAX_LIST_DEPTH)
    } else if prev.depth > 0 && is_indentable_kind(prev.kind) {
        prev.depth.min(MAX_LIST_DEPTH)
    } else {
        0
    }
}

pub fn visible_block_mask(blocks: &[EditableBlock]) -> Vec<bool> {
    let mut visible = Vec::with_capacity(blocks.len());
    let mut hidden_above_depth: Option<u32> = None;
    for b in blocks {
        if let Some(depth) = hidden_above_depth {
            if b.block.depth > depth {
                visible.push(false);
                continue;
            }
            hidden_above_depth = None;
        }
        visible.push(true);
        if b.block.kind == moss_core::BlockKind::Toggle
            && b.block.config["collapsed"].as_bool().unwrap_or(false)
        {
            hidden_above_depth = Some(b.block.depth);
        }
    }
    visible
}

pub fn list_indent(kind: moss_core::BlockKind, depth: u32, scale: f32) -> f32 {
    if is_indentable_kind(kind) {
        depth.min(MAX_LIST_DEPTH) as f32 * 24. * scale
    } else {
        0.
    }
}

pub fn with_list_numbers(
    blocks: &[EditableBlock],
) -> impl Iterator<Item = (&EditableBlock, usize)> {
    blocks.iter().scan(Vec::<usize>::new(), |counts, block| {
        let depth = block.block.depth.min(MAX_LIST_DEPTH) as usize;
        match block.block.kind {
            moss_core::BlockKind::NumberedList => {
                if counts.len() <= depth {
                    counts.resize(depth + 1, 0);
                } else {
                    counts.truncate(depth + 1);
                }
                counts[depth] += 1;
                Some((block, counts[depth]))
            }
            _ if depth > 0 => {
                counts.truncate(depth);
                Some((block, 0))
            }
            _ => {
                counts.clear();
                Some((block, 0))
            }
        }
    })
}

fn lower_alpha(mut number: usize) -> String {
    if number == 0 {
        return "a".into();
    }
    let mut chars = Vec::new();
    while number > 0 {
        number -= 1;
        chars.push((b'a' + (number % 26) as u8) as char);
        number /= 26;
    }
    chars.reverse();
    chars.into_iter().collect()
}

fn lower_roman(mut number: usize) -> String {
    if number == 0 {
        return "i".into();
    }
    const TABLE: &[(usize, &str)] = &[
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for &(value, symbol) in TABLE {
        while number >= value {
            out.push_str(symbol);
            number -= value;
        }
    }
    out
}

pub fn list_number_label(number: usize, depth: u32) -> String {
    let number = number.max(1);
    match depth % 3 {
        0 => format!("{number}."),
        1 => format!("{}.", lower_alpha(number)),
        _ => format!("{}.", lower_roman(number)),
    }
}

fn numbered_label_width(label: &str, scale: f32) -> f32 {
    let base = 20. * scale;
    let estimated: f32 = label
        .chars()
        .map(|ch| match ch {
            'i' | 'l' | '.' => 4.2,
            'm' | 'w' => 11.5,
            _ => 8.5,
        })
        .sum();
    base.max(((estimated + 3.) * scale).ceil())
}

pub fn list_items(blocks: &[EditableBlock], scale: f32) -> Vec<(usize, f32)> {
    let base = 20. * scale;
    let mut items: Vec<(usize, f32)> = with_list_numbers(blocks)
        .map(|(block, number)| {
            if block.block.kind == moss_core::BlockKind::NumberedList {
                let label = list_number_label(number, block.block.depth);
                (number, numbered_label_width(&label, scale))
            } else {
                (0, base)
            }
        })
        .collect();
    // Keep sibling numbered items at the same depth aligned within each contiguous list.
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let flush = |indices: &mut Vec<usize>, items: &mut [(usize, f32)]| {
        if indices.len() > 1 {
            let max_w = indices.iter().map(|&idx| items[idx].1).fold(base, f32::max);
            for &idx in indices.iter() {
                items[idx].1 = max_w;
            }
        }
        indices.clear();
    };
    for (i, block) in blocks.iter().enumerate() {
        let depth = block.block.depth.min(MAX_LIST_DEPTH) as usize;
        match block.block.kind {
            moss_core::BlockKind::NumberedList => {
                for deeper in runs.iter_mut().skip(depth + 1) {
                    flush(deeper, &mut items);
                }
                if runs.len() <= depth {
                    runs.resize_with(depth + 1, Vec::new);
                } else {
                    runs.truncate(depth + 1);
                }
                runs[depth].push(i);
            }
            _ if depth > 0 => {
                for deeper in runs.iter_mut().skip(depth) {
                    flush(deeper, &mut items);
                }
                runs.truncate(depth);
            }
            _ => {
                for run in runs.iter_mut() {
                    flush(run, &mut items);
                }
                runs.clear();
            }
        }
    }
    for run in runs.iter_mut() {
        flush(run, &mut items);
    }
    items
}

pub fn list_bullet(id: &str, depth: u32, width: f32, line: f32, scale: f32, color: Color) -> El {
    let glyph = match depth % 3 {
        0 => el().size(5.5 * scale, 5.5 * scale).radius(999.).fill(color),
        1 => el()
            .size(5.5 * scale, 5.5 * scale)
            .radius(999.)
            .border(1.25 * scale, color),
        _ => el().size(5. * scale, 5. * scale).fill(color),
    };
    row()
        .key(format!("list-marker-{id}"))
        .size(width, line)
        .center()
        .child(glyph)
}

pub fn list_label(
    id: &str,
    label: impl Into<String>,
    style: TextStyle,
    width: f32,
    color: Color,
) -> El {
    row()
        .key(format!("list-marker-{id}"))
        .size(width, style.line_px())
        .center()
        .child(text(label).font(style).color(color))
}

pub fn selection_box(s: &State, page_id: &str, peek: bool, viewport: &str, t: Theme) -> Option<El> {
    let selection = s.editor_selection.as_ref().filter(|selection| {
        selection.page_id == page_id && selection.peek == peek && selection.dragging
    })?;
    let rect = rune::memo::window_layout_with(viewport, |rect| rect)?;
    let [x, y] = selection.start;
    let [end_x, end_y] = selection.end;
    Some(
        el().key("editor-selection-box")
            .absolute(x.min(end_x) - rect[0], y.min(end_y) - rect[1])
            .size((end_x - x).abs().max(1.), (end_y - y).abs().max(1.))
            .fill(t.blue.alpha(0.12))
            .border(1., t.blue)
            .inert()
            .a11y_hidden()
            .raise(),
    )
}
pub fn decorate(s: &State, id: &str, item: El, t: Theme) -> El {
    let page_id = &s.tab().unwrap().page.id;
    decorate_for(s, page_id, id, item, t, false)
}
pub fn decorate_for(s: &State, page_id: &str, id: &str, item: El, t: Theme, peek: bool) -> El {
    let active = s
        .editor_drag
        .as_ref()
        .filter(|d| d.page_id == page_id && d.peek == peek);
    let moving = active.filter(|d| d.block_ids.iter().any(|moving_id| moving_id == id));
    let target = active
        .and_then(|d| d.target.as_ref())
        .filter(|d| d.id == id)
        .or_else(|| {
            s.editor_file_drop
                .as_ref()
                .filter(|d| d.page_id == page_id && d.peek == peek)
                .and_then(|d| d.target.as_ref())
                .filter(|d| d.id == id)
        });
    let marker = target.map(|target| {
        let line = el()
            .key("editor-block-drop-guide")
            .fill(t.blue)
            .a11y_hidden();
        match target.side {
            Side::Before => line.absolute(0., -2.).w_full().h(3.),
            Side::After => line.pin(Some(0.), None, Some(0.), Some(-2.)).h(3.),
            Side::Left => line.pin(Some(-2.), Some(0.), None, Some(0.)).w(3.),
            Side::Right => line.pin(None, Some(0.), Some(-2.), Some(0.)).w(3.),
        }
    });
    let prefix = if peek { "peek-editor" } else { "editor" };
    let selected = s.editor_selection.as_ref().is_some_and(|selection| {
        selection.page_id == page_id
            && selection.peek == peek
            && selection.ids.iter().any(|selected| selected == id)
            && !(if peek {
                s.record_peek.as_ref().is_some_and(|page| {
                    page.title.focused || page.blocks.iter().any(|block| block.edit.focused)
                })
            } else {
                s.tab().is_some_and(|page| {
                    page.title.focused || page.blocks.iter().any(|block| block.edit.focused)
                })
            })
    });
    let selection_tint = || {
        el().key(format!("{prefix}-block-selection-{id}"))
            .pin(Some(-2.), Some(-1.), Some(-2.), Some(-1.))
            .radius(5.)
            .fill(t.blue.alpha(0.16))
            .inert()
            .a11y_hidden()
    };
    let mut preview = col()
        .key(format!("{prefix}-drag-preview-{id}"))
        .w_full()
        .child(item)
        .children(selected.then(selection_tint));
    let mut slot = col()
        .key(format!("{prefix}-block-slot-{id}"))
        .w_full()
        .min_w(0.);
    if let Some(drag) = moving {
        let shift_y = drag.shift_y.get(id).copied().unwrap_or(0.);
        preview = preview
            .absolute(drag.delta[0], drag.delta[1] + shift_y)
            .opacity(0.7)
            .inert()
            .raise();
        slot = slot.h(0.);
    }
    slot.child(preview)
        .children(marker)
        .children(super::comments::markers(s, page_id, id, peek, t))
}
pub const GRAPH_COLUMN_GAP: f32 = 12.;

fn is_compact_card_kind(kind: moss_core::BlockKind) -> bool {
    matches!(
        kind,
        moss_core::BlockKind::Graph | moss_core::BlockKind::Map
    )
}

/// Returns `true` when `source[block_index]` is a Graph or Map card block sitting
/// directly to the right of a compact (`GRAPH_COLUMN_GAP`) card-only column boundary.
pub fn is_compact_graph_column_block(source: &[EditableBlock], block_index: usize) -> bool {
    let Some(block) = source.get(block_index) else {
        return false;
    };
    if !is_compact_card_kind(block.block.kind) {
        return false;
    }
    let Some((group, col_index)) = editor_drag::column(&block.block) else {
        return false;
    };
    let mut start = block_index;
    while start > 0 {
        let Some((prev_group, _)) = editor_drag::column(&source[start - 1].block) else {
            break;
        };
        if prev_group != group {
            break;
        }
        start -= 1;
    }
    let mut end = block_index + 1;
    while end < source.len() {
        let Some((next_group, _)) = editor_drag::column(&source[end].block) else {
            break;
        };
        if next_group != group {
            break;
        }
        end += 1;
    }
    let mut all_card: BTreeMap<usize, bool> = BTreeMap::new();
    for item in &source[start..end] {
        let Some((_, idx)) = editor_drag::column(&item.block) else {
            continue;
        };
        let is_card = is_compact_card_kind(item.block.kind);
        all_card
            .entry(idx)
            .and_modify(|v| *v &= is_card)
            .or_insert(is_card);
    }
    if all_card.len() < 2 {
        return false;
    }
    let indexes: Vec<_> = all_card.keys().copied().collect();
    let Some(pos) = indexes.iter().position(|&idx| idx == col_index) else {
        return false;
    };
    let Some(&prev_col) = pos.checked_sub(1).and_then(|p| indexes.get(p)) else {
        return false;
    };
    all_card.get(&prev_col).copied().unwrap_or(false)
        && all_card.get(&col_index).copied().unwrap_or(false)
}

pub fn group(s: &State, tab: &Tab, blocks: Vec<Option<El>>, t: Theme) -> Vec<El> {
    group_for(s, &tab.page.id, &tab.blocks, blocks, t, false)
}
pub fn group_peek(s: &State, peek: &RecordPeek, blocks: Vec<Option<El>>, t: Theme) -> Vec<El> {
    group_for(s, &peek.page.id, &peek.blocks, blocks, t, true)
}
fn group_for(
    s: &State,
    page_id: &str,
    source: &[EditableBlock],
    blocks: Vec<Option<El>>,
    t: Theme,
    peek: bool,
) -> Vec<El> {
    let mut out = Vec::new();
    let mut iter = blocks.into_iter().enumerate().peekable();
    while let Some((i, element)) = iter.next() {
        let Some(element) = element else {
            continue;
        };
        let Some((group, index)) = editor_drag::column(&source[i].block) else {
            out.push(element);
            continue;
        };
        let mut columns: BTreeMap<usize, (f32, bool, Vec<El>)> = BTreeMap::new();
        let is_card = is_compact_card_kind(source[i].block.kind);
        let entry = columns.entry(index).or_insert_with(|| {
            (
                editor_drag::column_weight(&source[i].block),
                is_card,
                Vec::new(),
            )
        });
        entry.1 &= is_card;
        entry.2.push(element);
        while let Some((j, _)) = iter.peek() {
            let Some((next_group, next_index)) = editor_drag::column(&source[*j].block) else {
                break;
            };
            if next_group != group {
                break;
            }
            let weight = editor_drag::column_weight(&source[*j].block);
            let next_is_card = is_compact_card_kind(source[*j].block.kind);
            let (_, element) = iter.next().unwrap();
            let Some(element) = element else {
                continue;
            };
            let entry = columns
                .entry(next_index)
                .or_insert_with(|| (weight, next_is_card, Vec::new()));
            entry.1 &= next_is_card;
            entry.2.push(element);
        }
        if columns.len() < 2 {
            out.extend(columns.into_values().flat_map(|(_, _, elements)| elements));
            continue;
        }
        let indexes: Vec<_> = columns.keys().copied().collect();
        let all_graph: BTreeMap<usize, bool> =
            columns.iter().map(|(&idx, &(_, g, _))| (idx, g)).collect();
        let prefix = if peek { "peek-editor" } else { "editor" };
        let mut layout = row()
            .key(format!("{prefix}-column-group-{group}"))
            .w_full()
            .min_w(0.)
            .items_start();
        for (position, (index, (weight, _, children))) in columns.into_iter().enumerate() {
            let weight = s
                .editor_column_resize
                .as_ref()
                .filter(|r| r.page_id == page_id && r.group == group)
                .map(|r| {
                    if r.left == index {
                        r.left_weight
                    } else if r.right == index {
                        r.right_weight
                    } else {
                        weight
                    }
                })
                .unwrap_or(weight);
            layout = layout.child(
                col()
                    .key(format!("{prefix}-column-{group}-{index}"))
                    .w(0.)
                    .grow(weight)
                    .min_w(0.)
                    .gap(4.)
                    .children(children),
            );
            if let Some(&next) = indexes.get(position + 1) {
                let left_width =
                    rune::memo::layout_with(&format!("{prefix}-column-{group}-{index}"), |r| r[2])
                        .unwrap_or(100.);
                let right_width =
                    rune::memo::layout_with(&format!("{prefix}-column-{group}-{next}"), |r| r[2])
                        .unwrap_or(100.);
                let id = group.clone();
                let step_id = group.clone();
                let compact_graph_gap = all_graph.get(&index).copied().unwrap_or(false)
                    && all_graph.get(&next).copied().unwrap_or(false);
                let resize_handle = row()
                    .key(format!("{prefix}-column-resize-{group}-{index}"))
                    .w(8.)
                    .min_h(30.)
                    .self_stretch()
                    .center()
                    .hover_group()
                    .cursor(Cursor::ResizeColumn)
                    .role("separator")
                    .label("Resize columns. Use Left and Right arrows.")
                    .focusable(true)
                    .on_press_tx(|_: &mut State, tx| tx.instant())
                    .on_step(move |s: &mut State, step, tx| {
                        s.step_editor_columns(
                            &step_id,
                            index,
                            next,
                            [left_width, right_width],
                            step,
                            peek,
                        );
                        tx.instant();
                    })
                    .child(el().w(1.).h_full().fill(t.muted).group_opacity(0., 1.))
                    .on_drag(move |s: &mut State, drag, tx| {
                        s.resize_editor_columns(
                            &id,
                            index,
                            next,
                            [left_width, right_width],
                            drag,
                            peek,
                        );
                        tx.instant();
                    });
                let spacer = if compact_graph_gap {
                    row()
                        .w(GRAPH_COLUMN_GAP)
                        .min_h(30.)
                        .self_stretch()
                        .justify_center()
                        .items_start()
                        .child(resize_handle)
                } else {
                    row()
                        .w(60.)
                        .min_h(30.)
                        .self_stretch()
                        .items_start()
                        .child(resize_handle)
                };
                layout = layout.child(spacer);
            }
        }
        out.push(layout);
    }
    out
}
