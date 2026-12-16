use crate::state::{EditableBlock, State};
use moss_core::Block;
use rune::Tx;
use std::time::{Duration, Instant};

const MAX_HISTORY: usize = 100;
const TYPING_COALESCE_WINDOW: Duration = Duration::from_millis(1200);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FocusSnapshot {
    Block {
        id: String,
        anchor: usize,
        focus: usize,
    },
    Selection {
        ids: Vec<String>,
    },
    None,
}

#[derive(Clone)]
pub struct EditorSnapshot {
    pub blocks: Vec<Block>,
    pub focus: FocusSnapshot,
}

#[derive(Default)]
pub struct EditorHistory {
    undo: Vec<EditorSnapshot>,
    redo: Vec<EditorSnapshot>,
    coalesce_block: Option<(String, Instant)>,
}

impl EditorHistory {
    pub fn push(&mut self, snapshot: EditorSnapshot) {
        self.redo.clear();
        self.coalesce_block = None;
        if self
            .undo
            .last()
            .is_some_and(|prev| prev.blocks == snapshot.blocks)
        {
            return;
        }
        self.undo.push(snapshot);
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
    }

    pub fn record_typing(&mut self, block_id: &str, pre_edit_snapshot: EditorSnapshot) {
        let now = Instant::now();
        self.redo.clear();
        if let Some((last_id, last_at)) = &mut self.coalesce_block
            && last_id == block_id
            && now.duration_since(*last_at) <= TYPING_COALESCE_WINDOW
            && !self.undo.is_empty()
        {
            *last_at = now;
            return;
        }
        if self
            .undo
            .last()
            .is_none_or(|prev| prev.blocks != pre_edit_snapshot.blocks)
        {
            self.undo.push(pre_edit_snapshot);
            if self.undo.len() > MAX_HISTORY {
                self.undo.remove(0);
            }
        }
        self.coalesce_block = Some((block_id.to_owned(), now));
    }

    pub fn pop_undo(&mut self, current: EditorSnapshot) -> Option<EditorSnapshot> {
        let target = self.undo.pop()?;
        self.coalesce_block = None;
        self.redo.push(current);
        if self.redo.len() > MAX_HISTORY {
            self.redo.remove(0);
        }
        Some(target)
    }

    pub fn pop_redo(&mut self, current: EditorSnapshot) -> Option<EditorSnapshot> {
        let target = self.redo.pop()?;
        self.coalesce_block = None;
        self.undo.push(current);
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
        Some(target)
    }
}

fn capture_blocks(blocks: &[EditableBlock]) -> Vec<Block> {
    blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut cloned = b.block.clone();
            crate::rich_text::save(&mut cloned, &b.edit);
            cloned.sort_order = i as i64;
            cloned
        })
        .collect()
}

fn clamp_char_boundary(text: &str, mut pos: usize) -> usize {
    pos = pos.min(text.len());
    while pos > 0 && !text.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

impl State {
    fn capture_editor_snapshot(&self, peek: bool) -> Option<EditorSnapshot> {
        let (page_id, _, blocks, _) = self.editor_surface(peek)?;
        let focus = if let Some(focused) = blocks.iter().find(|b| b.edit.focused) {
            FocusSnapshot::Block {
                id: focused.block.id.clone(),
                anchor: focused.edit.anchor,
                focus: focused.edit.focus,
            }
        } else if let Some(sel) = self
            .editor_selection
            .as_ref()
            .filter(|sel| sel.page_id == page_id && sel.peek == peek && !sel.ids.is_empty())
        {
            FocusSnapshot::Selection {
                ids: sel.ids.clone(),
            }
        } else {
            FocusSnapshot::None
        };
        Some(EditorSnapshot {
            blocks: capture_blocks(blocks),
            focus,
        })
    }

    pub fn push_editor_undo(&mut self, peek: bool) {
        let Some(snapshot) = self.capture_editor_snapshot(peek) else {
            return;
        };
        if peek {
            if let Some(p) = self.record_peek.as_mut() {
                p.editor_history.push(snapshot);
            }
        } else if let Some(t) = self.tabs.get_mut(self.active) {
            t.editor_history.push(snapshot);
        }
    }

    pub fn record_editor_typing_undo(&mut self, block_id: &str, peek: bool) {
        let Some(current) = self.capture_editor_snapshot(peek) else {
            return;
        };
        let pre_edit = if peek {
            self.record_peek.as_ref().map(|p| {
                let focus_pos = p
                    .saved_blocks
                    .iter()
                    .find(|b| b.id == block_id)
                    .map_or(0, |b| b.text.len());
                EditorSnapshot {
                    blocks: p.saved_blocks.clone(),
                    focus: FocusSnapshot::Block {
                        id: block_id.to_owned(),
                        anchor: focus_pos,
                        focus: focus_pos,
                    },
                }
            })
        } else {
            self.tab().map(|t| {
                let focus_pos = t
                    .saved_blocks
                    .iter()
                    .find(|b| b.id == block_id)
                    .map_or(0, |b| b.text.len());
                EditorSnapshot {
                    blocks: t.saved_blocks.clone(),
                    focus: FocusSnapshot::Block {
                        id: block_id.to_owned(),
                        anchor: focus_pos,
                        focus: focus_pos,
                    },
                }
            })
        };
        let Some(snapshot) = pre_edit else {
            return;
        };
        // Skip if nothing changed since the last save (e.g. paste/key handler already saved & recorded undo).
        if snapshot.blocks == current.blocks {
            return;
        }
        if peek {
            if let Some(p) = self.record_peek.as_mut() {
                p.editor_history.record_typing(block_id, snapshot);
            }
        } else if let Some(t) = self.tabs.get_mut(self.active) {
            t.editor_history.record_typing(block_id, snapshot);
        }
    }

    fn apply_editor_snapshot(
        &mut self,
        snapshot: EditorSnapshot,
        peek: bool,
        tx: Option<&mut Tx>,
    ) -> bool {
        let mut scroll_target: Option<String> = None;
        let mut next_selection: Option<crate::editor_selection::Selection> = None;
        let mut should_blur = false;
        {
            let Some((page_id, title, blocks, _)) = self.editor_surface_mut(peek) else {
                return false;
            };
            title.focused = false;
            *blocks = snapshot
                .blocks
                .into_iter()
                .map(|block| {
                    let edit = crate::rich_text::load(&block);
                    EditableBlock { block, edit }
                })
                .collect();
            match snapshot.focus {
                FocusSnapshot::Block { id, anchor, focus } => {
                    if let Some(target) = blocks.iter_mut().find(|b| b.block.id == id) {
                        let a = clamp_char_boundary(&target.edit.text, anchor);
                        let f = clamp_char_boundary(&target.edit.text, focus);
                        target.edit.set_selection(a, f);
                        target.edit.focused = true;
                        scroll_target = Some(crate::editor_commands::input_key(&id, peek));
                    } else if let Some(first) = blocks
                        .iter_mut()
                        .find(|b| crate::editor_commands::is_text_block(b.block.kind))
                    {
                        let len = first.edit.text.len();
                        first.edit.set_caret(len);
                        first.edit.focused = true;
                    }
                }
                FocusSnapshot::Selection { ids } => {
                    let valid_ids: Vec<String> = blocks
                        .iter()
                        .filter(|b| ids.contains(&b.block.id))
                        .map(|b| b.block.id.clone())
                        .collect();
                    if !valid_ids.is_empty() {
                        next_selection = Some(crate::editor_selection::Selection {
                            page_id,
                            peek,
                            ids: valid_ids,
                            start: [0., 0.],
                            end: [0., 0.],
                            dragging: false,
                        });
                        should_blur = true;
                    }
                }
                FocusSnapshot::None => {}
            }
        }
        self.editor_selection = next_selection;
        if let Some(tx) = tx {
            if should_blur {
                tx.blur();
            }
            if let Some(key) = scroll_target {
                tx.scroll_into_view(key);
            }
        }
        self.save_editor_blocks(peek);
        true
    }

    pub fn editor_undo(&mut self, peek: bool, tx: Option<&mut Tx>) -> bool {
        let Some(current) = self.capture_editor_snapshot(peek) else {
            return false;
        };
        let target = if peek {
            self.record_peek
                .as_mut()
                .and_then(|p| p.editor_history.pop_undo(current))
        } else {
            self.tabs
                .get_mut(self.active)
                .and_then(|t| t.editor_history.pop_undo(current))
        };
        let Some(snapshot) = target else {
            return false;
        };
        self.apply_editor_snapshot(snapshot, peek, tx)
    }

    pub fn editor_redo(&mut self, peek: bool, tx: Option<&mut Tx>) -> bool {
        let Some(current) = self.capture_editor_snapshot(peek) else {
            return false;
        };
        let target = if peek {
            self.record_peek
                .as_mut()
                .and_then(|p| p.editor_history.pop_redo(current))
        } else {
            self.tabs
                .get_mut(self.active)
                .and_then(|t| t.editor_history.pop_redo(current))
        };
        let Some(snapshot) = target else {
            return false;
        };
        self.apply_editor_snapshot(snapshot, peek, tx)
    }
}
