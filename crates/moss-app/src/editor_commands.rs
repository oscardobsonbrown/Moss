use crate::state::{EditableBlock, State};
use moss_core::{Block, BlockKind, Page};
use rune::{Key, TextEdit, Tx, edit::MarkRange};
use std::collections::BTreeMap;

pub fn is_text_block(kind: BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Paragraph
            | BlockKind::Heading1
            | BlockKind::Heading2
            | BlockKind::Heading3
            | BlockKind::BulletedList
            | BlockKind::NumberedList
            | BlockKind::Todo
            | BlockKind::Toggle
            | BlockKind::Quote
            | BlockKind::Callout
            | BlockKind::Code
    )
}

pub(crate) fn input_key(block_id: &str, peek: bool) -> String {
    if peek {
        format!("peek-block-{block_id}")
    } else {
        format!("block-input-{block_id}")
    }
}

fn char_column_on_line(text: &str, byte_offset: usize) -> usize {
    let offset = byte_offset.min(text.len());
    let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    text[line_start..offset].chars().count()
}

fn byte_for_column(line: &str, col: usize) -> usize {
    line.char_indices()
        .nth(col)
        .map_or(line.len(), |(idx, _)| idx)
}

fn merge_blocks(target: &mut EditableBlock, source: &EditableBlock) -> usize {
    crate::text_colors::sync(&mut target.block, &target.edit);
    let mut source_block = source.block.clone();
    crate::text_colors::sync(&mut source_block, &source.edit);
    let join_offset = target.edit.text.len();
    if source.edit.text.is_empty() {
        target.edit.focused = true;
        target.edit.set_caret(join_offset);
        return join_offset;
    }
    let combined_text = format!("{}{}", target.edit.text, source.edit.text);
    let mut marks = target.edit.marks().to_vec();
    marks.extend(
        source
            .edit
            .marks()
            .iter()
            .map(|m| MarkRange::new(m.start + join_offset..m.end + join_offset, m.mark.clone())),
    );
    let mut paragraphs = target.edit.blocks().to_vec();
    let target_lines = target.edit.text.bytes().filter(|&b| b == b'\n').count() + 1;
    let source_blocks = source.edit.blocks();
    if source_blocks.len() > 1 {
        paragraphs.extend_from_slice(&source_blocks[1..]);
    }
    let mut soft_breaks = target.edit.soft_breaks().to_vec();
    for &sb in source.edit.soft_breaks() {
        if sb > 0 {
            soft_breaks.push(sb + (target_lines - 1) as u32);
        }
    }
    let mut merged =
        TextEdit::from_parts(&combined_text, marks, paragraphs).with_soft_breaks(soft_breaks);
    merged.set_caret(join_offset);
    merged.focused = true;
    target.edit = merged;
    target.block.text = combined_text;
    crate::text_colors::append_runs(&mut target.block, &source_block, join_offset);
    join_offset
}

impl State {
    pub(crate) fn editor_surface(
        &self,
        peek: bool,
    ) -> Option<(&str, &TextEdit, &[EditableBlock], &BTreeMap<String, Page>)> {
        if peek {
            let p = self.record_peek.as_ref()?;
            Some((&p.page.id, &p.title, &p.blocks, &p.page_links))
        } else {
            let t = self.tab()?;
            Some((&t.page.id, &t.title, &t.blocks, &t.page_links))
        }
    }

    pub(crate) fn editor_surface_mut(
        &mut self,
        peek: bool,
    ) -> Option<(
        String,
        &mut TextEdit,
        &mut Vec<EditableBlock>,
        &mut BTreeMap<String, Page>,
    )> {
        if peek {
            let p = self.record_peek.as_mut()?;
            Some((
                p.page.id.clone(),
                &mut p.title,
                &mut p.blocks,
                &mut p.page_links,
            ))
        } else {
            let t = self.tabs.get_mut(self.active)?;
            Some((
                t.page.id.clone(),
                &mut t.title,
                &mut t.blocks,
                &mut t.page_links,
            ))
        }
    }

    pub(crate) fn editor_page_id(&self, peek: bool) -> Option<String> {
        self.editor_surface(peek).map(|(id, _, _, _)| id.to_owned())
    }

    pub(crate) fn editor_blocks_mut(&mut self, peek: bool) -> Option<&mut Vec<EditableBlock>> {
        self.editor_surface_mut(peek)
            .map(|(_, _, blocks, _)| blocks)
    }

    pub(crate) fn editor_blocks_mut_for_page(
        &mut self,
        page_id: &str,
        peek: bool,
    ) -> Option<&mut Vec<EditableBlock>> {
        self.editor_surface_mut(peek)
            .filter(|(id, _, _, _)| id == page_id)
            .map(|(_, _, blocks, _)| blocks)
    }

    pub(crate) fn editor_blocks_dirty(&self, peek: bool) -> bool {
        if peek {
            self.record_peek.as_ref().is_some_and(|p| p.dirty_blocks)
        } else {
            self.tab().is_some_and(|t| t.dirty_blocks)
        }
    }

    pub(crate) fn save_editor_blocks(&mut self, peek: bool) {
        if peek {
            self.save_peek_blocks();
        } else {
            self.save_blocks();
        }
    }

    fn select_single_block(
        &mut self,
        page_id: String,
        peek: bool,
        id: String,
        tx: Option<&mut Tx>,
    ) {
        self.editor_selection = Some(crate::editor_selection::Selection {
            page_id,
            peek,
            ids: vec![id.clone()],
            start: [0., 0.],
            end: [0., 0.],
            dragging: false,
        });
        if let Some(tx) = tx {
            tx.blur();
            tx.scroll_into_view(if peek {
                format!("peek-drag-block-{id}")
            } else {
                format!("block-{id}")
            });
        }
    }

    pub(crate) fn focus_editor_title(&mut self, peek: bool, at_end: bool) {
        self.editor_selection = None;
        let Some((_, title, blocks, _)) = self.editor_surface_mut(peek) else {
            return;
        };
        for block in blocks.iter_mut() {
            block.edit.focused = false;
        }
        title.set_caret(if at_end { title.text.len() } else { 0 });
        title.focused = true;
    }

    pub(crate) fn focus_block_index(
        &mut self,
        index: usize,
        caret: Option<usize>,
        peek: bool,
        tx: Option<&mut Tx>,
    ) -> Option<String> {
        let (page_id, id, is_text) = {
            let (page_id, title, blocks, _) = self.editor_surface_mut(peek)?;
            if index >= blocks.len() {
                return None;
            }
            title.focused = false;
            for block in blocks.iter_mut() {
                block.edit.focused = false;
            }
            let block = &mut blocks[index];
            let id = block.block.id.clone();
            let is_text = is_text_block(block.block.kind);
            if is_text {
                let pos = caret
                    .unwrap_or(block.edit.text.len())
                    .min(block.edit.text.len());
                block.edit.set_caret(pos);
                block.edit.focused = true;
            }
            (page_id, id, is_text)
        };
        if is_text {
            self.editor_selection = None;
            if let Some(tx) = tx {
                tx.scroll_into_view(input_key(&id, peek));
            }
        } else {
            self.select_single_block(page_id, peek, id.clone(), tx);
        }
        Some(id)
    }

    pub(crate) fn focus_after_removal(
        &mut self,
        removed_index: usize,
        peek: bool,
        tx: Option<&mut Tx>,
    ) -> Option<String> {
        let (target_index, caret_end) = {
            let (_, _, blocks, _) = self.editor_surface(peek)?;
            let clamped = removed_index.min(blocks.len());
            if let Some(prev) = (0..clamped)
                .rev()
                .find(|&i| is_text_block(blocks[i].block.kind))
            {
                (Some(prev), true)
            } else {
                (
                    (clamped..blocks.len()).find(|&i| is_text_block(blocks[i].block.kind)),
                    false,
                )
            }
        };
        let index = match target_index {
            Some(index) => index,
            None => {
                let (page_id, _, blocks, _) = self.editor_surface_mut(peek)?;
                blocks.push(EditableBlock {
                    block: Block::paragraph(&page_id, "", blocks.len() as i64),
                    edit: TextEdit::new("").rich(),
                });
                blocks.len() - 1
            }
        };
        self.focus_block_index(index, (!caret_end).then_some(0), peek, tx)
    }

    pub fn add_block_in(&mut self, after: usize, peek: bool) {
        self.add_block_in_inner(after, peek, true);
    }

    pub(crate) fn add_block_in_inner(&mut self, after: usize, peek: bool, record_undo: bool) {
        if record_undo {
            self.push_editor_undo(peek);
        }
        let Some((page_id, _, blocks, _)) = self.editor_surface_mut(peek) else {
            return;
        };
        if blocks.is_empty() {
            blocks.push(EditableBlock {
                block: Block::paragraph(&page_id, "", 0),
                edit: TextEdit::new("").rich(),
            });
        }
        let after = after.min(blocks.len() - 1);
        let edit = &mut blocks[after].edit;
        let (start, end) = edit.range();
        let mut suffix = edit.clone();
        suffix.set_selection(0, end);
        suffix.insert("");
        suffix.clear_history();
        edit.set_selection(start, edit.text.len());
        edit.insert("");
        edit.focused = false;
        suffix.set_caret(0);
        suffix.focused = true;
        let source_kind = blocks[after].block.kind;
        let source_depth = blocks[after].block.depth;
        let source_collapsed = blocks[after].block.config["collapsed"]
            .as_bool()
            .unwrap_or(false);
        let mut block = Block::paragraph(&page_id, &suffix.text, after as i64 + 1);
        crate::text_colors::copy_suffix(&blocks[after].block, &mut block, end);
        crate::editor_drag::copy_column(&blocks[after].block, &mut block);
        let mut insert_at = after + 1;
        if crate::ui::editor_layout::is_list_kind(source_kind) {
            block.kind = source_kind;
            block.depth = source_depth;
        } else if source_kind == BlockKind::Toggle {
            if source_collapsed {
                insert_at = subtree_end(blocks, after);
                block.depth = source_depth;
            } else if !blocks[after].edit.text.is_empty() && suffix.text.is_empty() {
                block.depth = (source_depth + 1).min(crate::ui::editor_layout::MAX_LIST_DEPTH);
            } else {
                block.depth = source_depth;
            }
        } else if crate::ui::editor_layout::is_indentable_kind(source_kind) && source_depth > 0 {
            block.depth = source_depth;
        }
        blocks.insert(
            insert_at,
            EditableBlock {
                block,
                edit: suffix,
            },
        );
        self.save_editor_blocks(peek);
    }

    pub fn toggle_todo(&mut self, block_id: &str, peek: bool) {
        let was_dirty = self.editor_blocks_dirty(peek);
        let Some((page_id, checked)) =
            self.editor_surface_mut(peek)
                .and_then(|(page_id, _, blocks, _)| {
                    let block = blocks
                        .iter_mut()
                        .find(|b| b.block.id == block_id && b.block.kind == BlockKind::Todo)?;
                    block.block.checked = !block.block.checked;
                    Some((page_id, block.block.checked))
                })
        else {
            return;
        };
        if was_dirty {
            self.save_editor_blocks(peek);
            return;
        }
        if let Err(error) = self.store.set_todo_checked(&page_id, block_id, checked) {
            if peek {
                self.record_peek.as_mut().unwrap().dirty_blocks = true;
            } else {
                self.tabs[self.active].dirty_blocks = true;
            }
            self.error = Some(format!(
                "Changes are not saved. Keep this page open and try again: {error}"
            ));
            return;
        }
        for page in &mut self.tabs {
            if page.page.id == page_id && !page.dirty_blocks {
                if let Some(block) = page.blocks.iter_mut().find(|b| b.block.id == block_id) {
                    block.block.checked = checked;
                }
                if let Some(block) = page.saved_blocks.iter_mut().find(|b| b.id == block_id) {
                    block.checked = checked;
                }
            }
        }
        if let Some(page) = self
            .record_peek
            .as_mut()
            .filter(|p| p.page.id == page_id && !p.dirty_blocks)
        {
            if let Some(block) = page.blocks.iter_mut().find(|b| b.block.id == block_id) {
                block.block.checked = checked;
            }
            if let Some(block) = page.saved_blocks.iter_mut().find(|b| b.id == block_id) {
                block.checked = checked;
            }
        }
        self.keep_draft_for_page(&page_id);
    }

    #[cfg(test)]
    pub fn editor_backspace_empty(&mut self, block_id: &str) -> bool {
        self.editor_surface(false)
            .and_then(|(_, _, blocks, _)| blocks.iter().find(|b| b.block.id == block_id))
            .is_some_and(|b| b.edit.text.is_empty())
            && self.editor_backspace_in(block_id, false, None)
    }

    pub fn editor_backspace_in(&mut self, block_id: &str, peek: bool, tx: Option<&mut Tx>) -> bool {
        let can_handle = self.editor_surface(peek).is_some_and(|(_, _, blocks, _)| {
            let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
                return false;
            };
            if blocks[index].edit.preedit.is_some() || blocks[index].edit.range() != (0, 0) {
                return false;
            }
            if blocks[index].block.kind == BlockKind::Divider
                || (blocks[index].block.kind == BlockKind::Code
                    && !blocks[index].edit.text.is_empty()
                    && blocks[index].block.depth == 0)
            {
                return false;
            }
            blocks[index].block.depth > 0
                || blocks[index].block.kind != BlockKind::Paragraph
                || index > 0
        });
        if !can_handle {
            return false;
        }
        self.push_editor_undo(peek);
        let Some((page_id, _, blocks, _)) = self.editor_surface_mut(peek) else {
            return false;
        };
        let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
            return false;
        };
        // Outdent first on any indented block (list item or indented paragraph/quote/callout/code/toggle).
        if crate::ui::editor_layout::is_indentable_kind(blocks[index].block.kind)
            && blocks[index].block.depth > 0
        {
            blocks[index].block.depth -= 1;
            self.save_editor_blocks(peek);
            return true;
        }
        if blocks[index].block.kind != BlockKind::Paragraph {
            blocks[index].block.kind = BlockKind::Paragraph;
            blocks[index].block.checked = false;
            blocks[index].block.depth = 0;
            self.save_editor_blocks(peek);
            return true;
        }
        if index == 0 {
            return false;
        }
        let visible = crate::ui::editor_layout::visible_block_mask(blocks);
        let Some(prev_index) = (0..index).rev().find(|&i| visible[i]) else {
            return false;
        };
        let prev_kind = blocks[prev_index].block.kind;
        if prev_kind == BlockKind::Divider {
            blocks.remove(prev_index);
            let edit = &mut blocks[index - 1].edit;
            edit.focused = true;
            edit.set_caret(0);
            crate::editor_drag::normalize(blocks);
            self.save_editor_blocks(peek);
            return true;
        }
        if is_text_block(prev_kind) {
            let current = blocks.remove(index);
            merge_blocks(&mut blocks[prev_index], &current);
            let target_id = blocks[prev_index].block.id.clone();
            crate::editor_drag::normalize(blocks);
            self.save_editor_blocks(peek);
            if let Some(tx) = tx {
                tx.scroll_into_view(input_key(&target_id, peek));
            }
            return true;
        }
        let prev_id = blocks[prev_index].block.id.clone();
        if blocks[index].edit.text.is_empty() {
            blocks.remove(index);
            crate::editor_drag::normalize(blocks);
            self.save_editor_blocks(peek);
        } else {
            blocks[index].edit.focused = false;
        }
        self.select_single_block(page_id, peek, prev_id, tx);
        true
    }

    pub fn editor_delete_in(&mut self, block_id: &str, peek: bool, tx: Option<&mut Tx>) -> bool {
        let should_handle = self.editor_surface(peek).is_some_and(|(_, _, blocks, _)| {
            let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
                return false;
            };
            if blocks[index].edit.preedit.is_some()
                || blocks[index].edit.anchor != blocks[index].edit.focus
            {
                return false;
            }
            if blocks[index].edit.text.is_empty() {
                return blocks.len() > 1
                    || !matches!(
                        blocks[index].block.kind,
                        BlockKind::Paragraph | BlockKind::Divider
                    );
            }
            blocks[index].edit.focus == blocks[index].edit.text.len() && index + 1 < blocks.len()
        });
        if !should_handle {
            return false;
        }
        self.push_editor_undo(peek);
        let Some((page_id, _, blocks, _)) = self.editor_surface_mut(peek) else {
            return false;
        };
        let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
            return false;
        };
        if blocks[index].edit.preedit.is_some()
            || blocks[index].edit.anchor != blocks[index].edit.focus
        {
            return false;
        }
        if blocks[index].edit.text.is_empty() {
            if blocks.len() == 1 {
                if !matches!(
                    blocks[index].block.kind,
                    BlockKind::Paragraph | BlockKind::Divider
                ) {
                    blocks[index].block.kind = BlockKind::Paragraph;
                    blocks[index].block.checked = false;
                    blocks[index].block.depth = 0;
                    self.save_editor_blocks(peek);
                    return true;
                }
                return false;
            }
            blocks.remove(index);
            crate::editor_drag::normalize(blocks);
            self.focus_after_removal(index, peek, tx);
            self.save_editor_blocks(peek);
            return true;
        }
        if blocks[index].edit.focus != blocks[index].edit.text.len() || index + 1 >= blocks.len() {
            return false;
        }
        let visible = crate::ui::editor_layout::visible_block_mask(blocks);
        let Some(next_index) = ((index + 1)..blocks.len()).find(|&i| visible[i]) else {
            return false;
        };
        let next_kind = blocks[next_index].block.kind;
        if next_kind == BlockKind::Divider {
            blocks.remove(next_index);
            crate::editor_drag::normalize(blocks);
            self.save_editor_blocks(peek);
            return true;
        }
        if is_text_block(next_kind) {
            let next = blocks.remove(next_index);
            merge_blocks(&mut blocks[index], &next);
            crate::editor_drag::normalize(blocks);
            self.save_editor_blocks(peek);
            return true;
        }
        let next_id = blocks[next_index].block.id.clone();
        blocks[index].edit.focused = false;
        self.select_single_block(page_id, peek, next_id, tx);
        true
    }

    pub fn editor_escape_select_block(&mut self, block_id: &str, peek: bool, tx: &mut Tx) -> bool {
        if self.block_commands.is_some() || self.modal.is_some() {
            return false;
        }
        let Some((page_id, _, blocks, _)) = self.editor_surface_mut(peek) else {
            return false;
        };
        let Some(block) = blocks.iter_mut().find(|b| b.block.id == block_id) else {
            return false;
        };
        if block.edit.preedit.is_some() {
            return false;
        }
        block.edit.focused = false;
        self.select_single_block(page_id, peek, block_id.to_owned(), Some(tx));
        tx.instant();
        true
    }

    pub fn editor_arrow_key(
        &mut self,
        block_id: &str,
        peek: bool,
        key: Key,
        at_first_line: bool,
        at_last_line: bool,
        tx: &mut Tx,
    ) -> bool {
        let Some((_, _, blocks, _)) = self.editor_surface(peek) else {
            return false;
        };
        let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
            return false;
        };
        let edit = &blocks[index].edit;
        if edit.preedit.is_some() || edit.anchor != edit.focus {
            return false;
        }
        let (focus, len, col) = (
            edit.focus,
            edit.text.len(),
            char_column_on_line(&edit.text, edit.focus),
        );
        let visible = crate::ui::editor_layout::visible_block_mask(blocks);
        let prev_vis = (0..index).rev().find(|&i| visible[i]);
        let next_vis = ((index + 1)..blocks.len()).find(|&i| visible[i]);
        match key {
            Key::Left if focus == 0 => {
                if let Some(prev) = prev_vis {
                    self.focus_block_index(prev, None, peek, Some(tx));
                } else {
                    self.focus_editor_title(peek, true);
                }
            }
            Key::Right if focus == len => {
                if let Some(next) = next_vis {
                    self.focus_block_index(next, Some(0), peek, Some(tx));
                } else {
                    return false;
                }
            }
            Key::Up if at_first_line => {
                if let Some(prev_idx) = prev_vis {
                    let prev = &blocks[prev_idx];
                    let caret = is_text_block(prev.block.kind).then(|| {
                        let last = prev.edit.text.rfind('\n').map_or(0, |i| i + 1);
                        last + byte_for_column(&prev.edit.text[last..], col)
                    });
                    self.focus_block_index(prev_idx, caret, peek, Some(tx));
                } else {
                    self.focus_editor_title(peek, true);
                }
            }
            Key::Down if at_last_line => {
                if let Some(next_idx) = next_vis {
                    let next = &blocks[next_idx];
                    let caret = if is_text_block(next.block.kind) {
                        let end = next.edit.text.find('\n').unwrap_or(next.edit.text.len());
                        Some(byte_for_column(&next.edit.text[..end], col))
                    } else {
                        Some(0)
                    };
                    self.focus_block_index(next_idx, caret, peek, Some(tx));
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        tx.instant();
        true
    }

    pub fn editor_title_arrow_key(
        &mut self,
        peek: bool,
        key: Key,
        at_last_line: bool,
        tx: &mut Tx,
    ) -> bool {
        let Some((_, title, blocks, _)) = self.editor_surface(peek) else {
            return false;
        };
        if blocks.is_empty() || title.preedit.is_some() || title.anchor != title.focus {
            return false;
        }
        if !matches!(
            key,
            Key::Down if at_last_line
        ) && !(key == Key::Right && title.focus == title.text.len())
        {
            return false;
        }
        self.focus_block_index(0, Some(0), peek, Some(tx));
        tx.instant();
        true
    }

    pub fn append_editor_block(&mut self) {
        self.append_editor_block_in(false);
    }

    pub fn append_editor_block_in(&mut self, peek: bool) {
        self.editor_selection = None;
        let Some((page_id, title, blocks, _)) = self.editor_surface_mut(peek) else {
            return;
        };
        title.focused = false;
        for block in blocks.iter_mut() {
            block.edit.focused = false;
        }
        if let Some(last) = blocks
            .last_mut()
            .filter(|block| block.block.kind == BlockKind::Paragraph && block.edit.text.is_empty())
        {
            last.edit.focused = true;
            last.edit.set_caret(0);
            return;
        }
        let mut edit = TextEdit::new("").rich();
        edit.focused = true;
        let block = Block::paragraph(&page_id, "", blocks.len() as i64);
        blocks.push(EditableBlock { block, edit });
        self.save_editor_blocks(peek);
    }

    /// Handle Enter in the named editor block. Code blocks keep their own Enter behavior.
    #[cfg(test)]
    pub fn editor_enter(&mut self, block_id: &str) -> bool {
        self.editor_enter_in(block_id, false)
    }

    pub fn editor_enter_in(&mut self, block_id: &str, peek: bool) -> bool {
        let Some((index, kind, depth, is_empty)) =
            self.editor_surface(peek).and_then(|(_, _, blocks, _)| {
                let i = blocks.iter().position(|b| b.block.id == block_id)?;
                Some((
                    i,
                    blocks[i].block.kind,
                    blocks[i].block.depth,
                    blocks[i].edit.text.is_empty(),
                ))
            })
        else {
            return false;
        };
        if matches!(kind, BlockKind::Code | BlockKind::Divider) {
            return false;
        }
        if is_empty
            && (crate::ui::editor_layout::is_list_kind(kind)
                || (kind == BlockKind::Paragraph && depth > 0))
        {
            self.push_editor_undo(peek);
            if let Some(blocks) = self.editor_blocks_mut(peek)
                && let Some(block) = blocks.get_mut(index)
            {
                if block.block.depth > 0 {
                    block.block.depth -= 1;
                } else {
                    block.block.kind = BlockKind::Paragraph;
                    block.block.checked = false;
                }
            }
            self.save_editor_blocks(peek);
        } else {
            self.add_block_in_inner(index, peek, true);
        }
        true
    }

    #[cfg(test)]
    pub fn editor_indent_list(&mut self, block_id: &str) -> bool {
        self.editor_indent_list_in(block_id, false)
    }

    #[cfg(test)]
    pub fn editor_outdent_list(&mut self, block_id: &str) -> bool {
        self.editor_outdent_list_in(block_id, false)
    }

    pub fn editor_indent_list_in(&mut self, block_id: &str, peek: bool) -> bool {
        let can_indent = self.editor_surface(peek).is_some_and(|(_, _, blocks, _)| {
            let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
                return false;
            };
            if !crate::ui::editor_layout::is_indentable_kind(blocks[index].block.kind) || index == 0
            {
                return false;
            }
            let max_depth = crate::ui::editor_layout::max_child_depth(&blocks[index - 1].block);
            blocks[index].block.depth < max_depth
        });
        if !can_indent {
            return false;
        }
        self.push_editor_undo(peek);
        let Some(blocks) = self.editor_blocks_mut(peek) else {
            return false;
        };
        let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
            return false;
        };
        let old_depth = blocks[index].block.depth;
        blocks[index].block.depth = old_depth + 1;
        for child in blocks.iter_mut().skip(index + 1) {
            if !crate::ui::editor_layout::is_indentable_kind(child.block.kind)
                || child.block.depth <= old_depth
            {
                break;
            }
            child.block.depth =
                (child.block.depth + 1).min(crate::ui::editor_layout::MAX_LIST_DEPTH);
        }
        self.save_editor_blocks(peek);
        true
    }

    pub fn editor_outdent_list_in(&mut self, block_id: &str, peek: bool) -> bool {
        let can_outdent = self.editor_surface(peek).is_some_and(|(_, _, blocks, _)| {
            let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
                return false;
            };
            crate::ui::editor_layout::is_indentable_kind(blocks[index].block.kind)
                && blocks[index].block.depth > 0
        });
        if !can_outdent {
            return false;
        }
        self.push_editor_undo(peek);
        let Some(blocks) = self.editor_blocks_mut(peek) else {
            return false;
        };
        let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
            return false;
        };
        let old_depth = blocks[index].block.depth;
        blocks[index].block.depth = old_depth - 1;
        for child in blocks.iter_mut().skip(index + 1) {
            if !crate::ui::editor_layout::is_indentable_kind(child.block.kind)
                || child.block.depth <= old_depth
            {
                break;
            }
            child.block.depth = child.block.depth.saturating_sub(1);
        }
        self.save_editor_blocks(peek);
        true
    }

    /// Call before a single typed space, so pastes cannot trigger a shortcut.
    #[cfg(test)]
    pub fn editor_markdown_space(&mut self, block_id: &str) -> bool {
        self.editor_markdown_space_in(block_id, false)
    }

    pub fn editor_markdown_space_in(&mut self, block_id: &str, peek: bool) -> bool {
        let matched = self.editor_surface(peek).and_then(|(_, _, blocks, _)| {
            let index = blocks.iter().position(|b| b.block.id == block_id)?;
            let block = &blocks[index];
            if block.block.kind != BlockKind::Paragraph || block.edit.text.contains('\n') {
                return None;
            }
            let (start, end) = block.edit.range();
            if start != end || end == 0 {
                return None;
            }
            let prefix = &block.edit.text[..end];
            let kind = match prefix {
                "#" => BlockKind::Heading1,
                "##" => BlockKind::Heading2,
                "###" => BlockKind::Heading3,
                "-" | "*" | "+" => BlockKind::BulletedList,
                "1." | "a." | "i." => BlockKind::NumberedList,
                "[]" | "[ ]" => BlockKind::Todo,
                ">" => BlockKind::Toggle,
                "\"" => BlockKind::Quote,
                "---" if end == block.edit.text.len() => BlockKind::Divider,
                _ if is_numeric_list_prefix(prefix) => BlockKind::NumberedList,
                _ => return None,
            };
            Some((index, end, kind))
        });
        let Some((index, end, kind)) = matched else {
            return false;
        };
        self.push_editor_undo(peek);
        let Some(blocks) = self.editor_blocks_mut(peek) else {
            return false;
        };
        let block = &mut blocks[index];
        block.edit.set_selection(0, end);
        block.edit.insert("");
        block.edit.set_caret(0);
        block.block.kind = kind;
        block.block.checked = false;
        if !crate::ui::editor_layout::is_indentable_kind(kind) {
            block.block.depth = 0;
        }
        if kind == BlockKind::Divider {
            self.add_block_in_inner(index, peek, false);
        } else {
            self.save_editor_blocks(peek);
        }
        true
    }

    pub fn editor_markdown_divider(&mut self, block_id: &str, peek: bool) -> bool {
        let matched = self.editor_surface(peek).and_then(|(_, _, blocks, _)| {
            let index = blocks.iter().position(|b| b.block.id == block_id)?;
            let block = &blocks[index];
            (block.block.kind == BlockKind::Paragraph
                && block.edit.text == "--"
                && block.edit.range() == (2, 2)
                && block.edit.preedit.is_none())
            .then_some(index)
        });
        let Some(index) = matched else {
            return false;
        };
        self.push_editor_undo(peek);
        let Some(blocks) = self.editor_blocks_mut(peek) else {
            return false;
        };
        let block = &mut blocks[index];
        block.edit.set_selection(0, 2);
        block.edit.insert("");
        block.block.kind = BlockKind::Divider;
        block.block.depth = 0;
        self.add_block_in_inner(index, peek, false);
        true
    }

    pub fn editor_indent_blocks(&mut self, ids: &[String], outdent: bool, peek: bool) -> bool {
        if ids.is_empty() {
            return false;
        }
        let target_indices: Vec<usize> = self
            .editor_surface(peek)
            .map(|(_, _, blocks, _)| {
                blocks
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| ids.contains(&b.block.id))
                    .map(|(i, _)| i)
                    .collect()
            })
            .unwrap_or_default();
        if target_indices.is_empty() {
            return false;
        }
        let Some(blocks_ref) = self.editor_surface(peek).map(|(_, _, b, _)| b) else {
            return false;
        };
        let would_change = if outdent {
            target_indices.iter().any(|&i| {
                crate::ui::editor_layout::is_indentable_kind(blocks_ref[i].block.kind)
                    && blocks_ref[i].block.depth > 0
            })
        } else {
            target_indices.iter().any(|&i| {
                i > 0
                    && crate::ui::editor_layout::is_indentable_kind(blocks_ref[i].block.kind)
                    && blocks_ref[i].block.depth < crate::ui::editor_layout::MAX_LIST_DEPTH
            })
        };
        if !would_change {
            return false;
        }
        self.push_editor_undo(peek);
        let Some(blocks) = self.editor_blocks_mut(peek) else {
            return false;
        };
        let mut changed = false;
        for &i in &target_indices {
            if !crate::ui::editor_layout::is_indentable_kind(blocks[i].block.kind) {
                continue;
            }
            if outdent {
                if blocks[i].block.depth > 0 {
                    blocks[i].block.depth -= 1;
                    changed = true;
                }
            } else if i > 0 {
                let max_depth = crate::ui::editor_layout::max_child_depth(&blocks[i - 1].block);
                if blocks[i].block.depth < max_depth {
                    blocks[i].block.depth += 1;
                    changed = true;
                }
            }
        }
        if changed {
            self.save_editor_blocks(peek);
        }
        changed
    }

    pub fn editor_quick_convert(&mut self, ids: &[String], kind: BlockKind, peek: bool) -> bool {
        if ids.is_empty() || !is_text_block(kind) {
            return false;
        }
        let any_convertible = self.editor_surface(peek).is_some_and(|(_, _, blocks, _)| {
            blocks
                .iter()
                .any(|b| ids.contains(&b.block.id) && is_text_block(b.block.kind))
        });
        if !any_convertible {
            return false;
        }
        self.push_editor_undo(peek);
        let Some(blocks) = self.editor_blocks_mut(peek) else {
            return false;
        };
        for b in blocks.iter_mut() {
            if ids.contains(&b.block.id) && is_text_block(b.block.kind) {
                b.block.checked &= b.block.kind == BlockKind::Todo && kind == BlockKind::Todo;
                b.block.kind = kind;
                if !crate::ui::editor_layout::is_indentable_kind(kind) {
                    b.block.depth = 0;
                }
            }
        }
        self.save_editor_blocks(peek);
        true
    }

    pub fn editor_move_blocks_vertical(
        &mut self,
        ids: &[String],
        up: bool,
        peek: bool,
        tx: Option<&mut Tx>,
    ) -> bool {
        if ids.is_empty() {
            return false;
        }
        let range = self.editor_surface(peek).and_then(|(_, _, blocks, _)| {
            let first = blocks.iter().position(|b| ids.contains(&b.block.id))?;
            let last = blocks.iter().rposition(|b| ids.contains(&b.block.id))?;
            let end = subtree_end(blocks, last).max(last + 1);
            let visible = crate::ui::editor_layout::visible_block_mask(blocks);
            if up {
                if first == 0 {
                    return None;
                }
                let root_depth = blocks[first].block.depth;
                let mut prev = (0..first).rev().find(|&i| visible[i])?;
                while prev > 0 && blocks[prev].block.depth > root_depth {
                    prev -= 1;
                }
                Some((first, end, prev))
            } else {
                if end >= blocks.len() {
                    return None;
                }
                let next_end = subtree_end(blocks, end).max(end + 1);
                Some((first, end, next_end))
            }
        });
        let Some((start, end, dest)) = range else {
            return false;
        };
        self.push_editor_undo(peek);
        let Some(blocks) = self.editor_blocks_mut(peek) else {
            return false;
        };
        let moved: Vec<EditableBlock> = blocks.drain(start..end).collect();
        let insert_at = if up {
            dest
        } else {
            dest.saturating_sub(end - start).min(blocks.len())
        };
        let focus_id = moved
            .iter()
            .find(|b| b.edit.focused)
            .map(|b| b.block.id.clone());
        blocks.splice(insert_at..insert_at, moved);
        // Clamp moved root depth to valid max depth at new position.
        if insert_at < blocks.len()
            && crate::ui::editor_layout::is_indentable_kind(blocks[insert_at].block.kind)
        {
            let max_depth = if insert_at == 0 {
                0
            } else {
                crate::ui::editor_layout::max_child_depth(&blocks[insert_at - 1].block)
            };
            if blocks[insert_at].block.depth > max_depth {
                let delta = blocks[insert_at].block.depth - max_depth;
                let moved_len = end - start;
                let slice_end = (insert_at + moved_len).min(blocks.len());
                for b in &mut blocks[insert_at..slice_end] {
                    b.block.depth = b.block.depth.saturating_sub(delta);
                }
            }
        }
        crate::editor_drag::normalize(blocks);
        self.save_editor_blocks(peek);
        if let (Some(tx), Some(id)) = (tx, focus_id) {
            tx.scroll_into_view(input_key(&id, peek));
        }
        true
    }

    pub fn editor_duplicate_blocks(
        &mut self,
        ids: &[String],
        peek: bool,
        tx: Option<&mut Tx>,
    ) -> bool {
        if ids.is_empty() {
            return false;
        }
        let range = self.editor_surface(peek).and_then(|(_, _, blocks, _)| {
            let first = blocks.iter().position(|b| ids.contains(&b.block.id))?;
            let last = blocks.iter().rposition(|b| ids.contains(&b.block.id))?;
            let end = subtree_end(blocks, last).max(last + 1);
            if blocks[first..end]
                .iter()
                .any(|b| b.block.kind == BlockKind::Audio)
            {
                return None;
            }
            Some((first, end))
        });
        let Some((start, end)) = range else {
            return false;
        };
        self.push_editor_undo(peek);
        let Some((page_id, _, blocks, _)) = self.editor_surface_mut(peek) else {
            return false;
        };
        let was_focused = blocks.iter().any(|b| b.edit.focused);
        for b in blocks.iter_mut() {
            b.edit.focused = false;
        }
        let copies: Vec<EditableBlock> = blocks[start..end]
            .iter()
            .map(|b| {
                let mut block = b.block.clone();
                block.id = moss_core::new_id();
                let mut edit = b.edit.clone();
                edit.clear_history();
                edit.focused = false;
                EditableBlock { block, edit }
            })
            .collect();
        let copy_ids: Vec<String> = copies.iter().map(|b| b.block.id.clone()).collect();
        blocks.splice(end..end, copies);
        if was_focused && copy_ids.len() == 1 && is_text_block(blocks[end].block.kind) {
            let len = blocks[end].edit.text.len();
            blocks[end].edit.set_caret(len);
            blocks[end].edit.focused = true;
            let focus_id = blocks[end].block.id.clone();
            self.editor_selection = None;
            self.save_editor_blocks(peek);
            if let Some(tx) = tx {
                tx.scroll_into_view(input_key(&focus_id, peek));
            }
        } else {
            self.editor_selection = Some(crate::editor_selection::Selection {
                page_id,
                peek,
                ids: copy_ids,
                start: [0., 0.],
                end: [0., 0.],
                dragging: false,
            });
            if let Some(tx) = tx {
                tx.blur();
            }
            self.save_editor_blocks(peek);
        }
        true
    }

    pub fn editor_select_all_blocks(&mut self, peek: bool, tx: &mut Tx) -> bool {
        let Some((page_id, title, blocks, _)) = self.editor_surface_mut(peek) else {
            return false;
        };
        if blocks.is_empty() {
            return false;
        }
        title.focused = false;
        let ids: Vec<String> = blocks
            .iter_mut()
            .map(|b| {
                b.edit.focused = false;
                b.block.id.clone()
            })
            .collect();
        self.editor_selection = Some(crate::editor_selection::Selection {
            page_id,
            peek,
            ids,
            start: [0., 0.],
            end: [0., 0.],
            dragging: false,
        });
        tx.blur();
        tx.instant();
        true
    }

    pub fn editor_extend_selection_from_block(
        &mut self,
        block_id: &str,
        down: bool,
        peek: bool,
        tx: &mut Tx,
    ) -> bool {
        let Some((page_id, title, blocks, _)) = self.editor_surface_mut(peek) else {
            return false;
        };
        let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
            return false;
        };
        let visible = crate::ui::editor_layout::visible_block_mask(blocks);
        let neighbor = if down {
            ((index + 1)..blocks.len()).find(|&i| visible[i])
        } else {
            (0..index).rev().find(|&i| visible[i])
        };
        let Some(neighbor) = neighbor else {
            return false;
        };
        title.focused = false;
        for b in blocks.iter_mut() {
            b.edit.focused = false;
        }
        let (lo, hi) = (index.min(neighbor), index.max(neighbor));
        let ids: Vec<String> = blocks[lo..=hi]
            .iter()
            .enumerate()
            .filter(|(offset, _)| visible[lo + offset])
            .map(|(_, b)| b.block.id.clone())
            .collect();
        self.editor_selection = Some(crate::editor_selection::Selection {
            page_id,
            peek,
            ids,
            start: [0., 0.],
            end: [0., 0.],
            dragging: false,
        });
        tx.blur();
        tx.instant();
        true
    }
}

pub(crate) fn subtree_end(blocks: &[EditableBlock], start: usize) -> usize {
    let Some(root) = blocks.get(start) else {
        return start;
    };
    if !crate::ui::editor_layout::is_indentable_kind(root.block.kind) {
        return start + 1;
    }
    let root_depth = root.block.depth;
    let root_col = crate::editor_drag::column(&root.block);
    let mut end = start + 1;
    while end < blocks.len() {
        let b = &blocks[end];
        if !crate::ui::editor_layout::is_indentable_kind(b.block.kind)
            || b.block.depth <= root_depth
            || crate::editor_drag::column(&b.block) != root_col
        {
            break;
        }
        end += 1;
    }
    end
}

fn is_numeric_list_prefix(prefix: &str) -> bool {
    let Some(digits) = prefix.strip_suffix('.') else {
        return false;
    };
    !digits.is_empty() && digits.len() <= 6 && digits.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
#[path = "editor_commands_tests.rs"]
mod tests;
