use crate::state::State;
use moss_core::{BlockKind, new_id};
use rune::{ClipboardContent, Env, Key, KeyEvent, Mods, Runtime, edit::Mark};
use std::path::PathBuf;

fn fixture() -> (State, PathBuf) {
    let path = std::env::temp_dir().join(format!("moss-lists-paste-{}", new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    s.new_page(false, None);
    (s, path)
}

fn runtime(s: State) -> Runtime<State> {
    let mut rt = Runtime::with_text(
        s,
        crate::ui::view,
        (1200., 800.),
        Env::default(),
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.on_key = Some(crate::key);
    rt.frame(0.);
    rt
}

fn press_mods(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.02);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    press_mods(rt, key, Mods::default());
}

#[test]
fn paste_markdown_nested_list_and_qa_creates_real_blocks_and_persists() {
    let (mut s, path) = fixture();
    let page_id = s.tab().unwrap().page.id.clone();
    let block_id = s.tab().unwrap().blocks[0].block.id.clone();
    s.tabs[s.active].blocks[0].edit.focused = true;

    let md = "\
# Interview Questions

1. What is the **launch date**?
   We target *Q2* with `beta` first.
   - Confirm [docs](https://example.com)
2. Who owns rollout?
   - [ ] Finalize checklist
   - [x] Assign owner";

    let content = ClipboardContent::new(md);
    assert!(s.paste_editor_blocks_in(&block_id, false, &content, false, None));

    let blocks = &s.tab().unwrap().blocks;
    assert_eq!(blocks.len(), 7);
    assert_eq!(blocks[0].block.kind, BlockKind::Heading1);
    assert_eq!(blocks[0].edit.text, "Interview Questions");

    assert_eq!(blocks[1].block.kind, BlockKind::NumberedList);
    assert_eq!(blocks[1].block.depth, 0);
    assert_eq!(blocks[1].edit.text, "What is the launch date?");
    assert!(blocks[1].edit.marks().iter().any(|m| m.mark == Mark::Bold));

    // Indented plain answer stays Paragraph at depth 1 (does not become NumberedList).
    assert_eq!(blocks[2].block.kind, BlockKind::Paragraph);
    assert_eq!(blocks[2].block.depth, 1);
    assert_eq!(blocks[2].edit.text, "We target Q2 with beta first.");
    assert!(
        blocks[2]
            .edit
            .marks()
            .iter()
            .any(|m| m.mark == Mark::Italic)
    );
    assert!(blocks[2].edit.marks().iter().any(|m| m.mark == Mark::Code));

    assert_eq!(blocks[3].block.kind, BlockKind::BulletedList);
    assert_eq!(blocks[3].block.depth, 1);
    assert_eq!(blocks[3].edit.text, "Confirm docs");
    assert!(
        blocks[3]
            .edit
            .marks()
            .iter()
            .any(|m| m.mark == Mark::Link("https://example.com".into()))
    );

    assert_eq!(blocks[4].block.kind, BlockKind::NumberedList);
    assert_eq!(blocks[4].block.depth, 0);
    assert_eq!(blocks[4].edit.text, "Who owns rollout?");

    assert_eq!(blocks[5].block.kind, BlockKind::Todo);
    assert_eq!(blocks[5].block.depth, 1);
    assert!(!blocks[5].block.checked);
    assert_eq!(blocks[5].edit.text, "Finalize checklist");

    assert_eq!(blocks[6].block.kind, BlockKind::Todo);
    assert_eq!(blocks[6].block.depth, 1);
    assert!(blocks[6].block.checked);
    assert_eq!(blocks[6].edit.text, "Assign owner");

    // Numbered list stays unbroken: item 1 is 1., item 4 is 2.
    let numbers: Vec<usize> = crate::ui::editor_layout::with_list_numbers(blocks)
        .map(|(_, n)| n)
        .collect();
    assert_eq!(numbers[1], 1);
    assert_eq!(numbers[4], 2);

    // Persisted cleanly to SQLite.
    let saved = s.store.get_blocks(&page_id).unwrap();
    assert_eq!(saved.len(), 7);
    assert_eq!(saved[2].depth, 1);
    assert_eq!(saved[6].checked, true);

    drop(s);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn paste_rich_html_nested_lists_creates_clean_moss_blocks_without_inner_list_paragraphs() {
    let (mut s, path) = fixture();
    let block_id = s.tab().unwrap().blocks[0].block.id.clone();
    s.tabs[s.active].blocks[0].edit.focused = true;

    let html = r#"
        <ol>
            <li>
                <p><strong>First</strong> question?</p>
                <p>Detailed answer paragraph.</p>
                <ul>
                    <li>Sub bullet with <a href="https://moss.test">link</a></li>
                </ul>
            </li>
            <li>Second question?</li>
        </ol>
    "#;
    let content = ClipboardContent::new("First question?\nSecond question?").with_html(html);
    assert!(s.paste_editor_blocks_in(&block_id, false, &content, false, None));

    let blocks = &s.tab().unwrap().blocks;
    assert_eq!(blocks.len(), 4);
    assert_eq!(blocks[0].block.kind, BlockKind::NumberedList);
    assert_eq!(blocks[0].block.depth, 0);
    assert_eq!(blocks[0].edit.text, "First question?");
    assert!(blocks[0].edit.marks().iter().any(|m| m.mark == Mark::Bold));

    assert_eq!(blocks[1].block.kind, BlockKind::Paragraph);
    assert_eq!(blocks[1].block.depth, 1);
    assert_eq!(blocks[1].edit.text, "Detailed answer paragraph.");

    assert_eq!(blocks[2].block.kind, BlockKind::BulletedList);
    assert_eq!(blocks[2].block.depth, 1);
    assert_eq!(blocks[2].edit.text, "Sub bullet with link");
    assert!(
        blocks[2]
            .edit
            .marks()
            .iter()
            .any(|m| m.mark == Mark::Link("https://moss.test".into()))
    );

    assert_eq!(blocks[3].block.kind, BlockKind::NumberedList);
    assert_eq!(blocks[3].block.depth, 0);
    assert_eq!(blocks[3].edit.text, "Second question?");

    // Verify no Rune inner Paragraph::Bullet leaked into any block.
    for b in blocks {
        assert!(
            b.edit
                .blocks()
                .iter()
                .all(|p| matches!(p, rune::edit::Block::Paragraph))
        );
    }

    drop(s);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn paste_plain_lines_into_list_inherits_list_kind_and_depth_and_code_never_splits() {
    let (mut s, path) = fixture();
    {
        let b = &mut s.tabs[s.active].blocks[0];
        b.block.kind = BlockKind::NumberedList;
        b.block.depth = 0;
        b.edit.focused = true;
    }
    let id = s.tab().unwrap().blocks[0].block.id.clone();
    let plain = ClipboardContent::new("Question A\nQuestion B\nQuestion C");
    assert!(s.paste_editor_blocks_in(&id, false, &plain, false, None));

    let blocks = &s.tab().unwrap().blocks;
    assert_eq!(blocks.len(), 3);
    assert!(
        blocks
            .iter()
            .all(|b| b.block.kind == BlockKind::NumberedList)
    );
    assert_eq!(blocks[0].edit.text, "Question A");
    assert_eq!(blocks[1].edit.text, "Question B");
    assert_eq!(blocks[2].edit.text, "Question C");

    // Pasting into a Code block must never split into multiple blocks.
    s.append_editor_block();
    let code_idx = s.tab().unwrap().blocks.len() - 1;
    let code_id = s.tab().unwrap().blocks[code_idx].block.id.clone();
    s.tabs[s.active].blocks[code_idx].block.kind = BlockKind::Code;
    s.tabs[s.active].blocks[code_idx].edit.focused = true;
    let code_clip = ClipboardContent::new("- line 1\n- line 2\n1. line 3");
    assert!(s.paste_editor_blocks_in(&code_id, false, &code_clip, false, None));
    assert_eq!(s.tab().unwrap().blocks.len(), 4);
    assert_eq!(
        s.tab().unwrap().blocks[code_idx].edit.text,
        "- line 1\n- line 2\n1. line 3"
    );

    drop(s);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn paste_splices_into_middle_of_text_and_plain_paste_skips_markdown() {
    let (mut s, path) = fixture();
    let id = s.tab().unwrap().blocks[0].block.id.clone();
    s.tabs[s.active].blocks[0].edit.replace_text("Before After");
    s.tabs[s.active].blocks[0].edit.set_caret(7);
    s.tabs[s.active].blocks[0].edit.focused = true;

    let clip = ClipboardContent::new("- First\n- Second");
    assert!(s.paste_editor_blocks_in(&id, false, &clip, false, None));
    let blocks = &s.tab().unwrap().blocks;
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].edit.text, "Before First");
    assert_eq!(blocks[1].block.kind, BlockKind::BulletedList);
    assert_eq!(blocks[1].edit.text, "SecondAfter");
    assert_eq!(blocks[1].edit.range(), (6, 6));

    // Plain paste (Cmd+Shift+V path) keeps raw "- Raw" without converting to a bullet.
    let (mut s2, path2) = fixture();
    let id2 = s2.tab().unwrap().blocks[0].block.id.clone();
    s2.tabs[s2.active].blocks[0].edit.focused = true;
    let rich = ClipboardContent::new("- Raw one\n- Raw two")
        .with_html("<ul><li><b>Raw one</b></li><li>Raw two</li></ul>");
    assert!(s2.paste_editor_blocks_in(&id2, false, &rich, true, None));
    let b2 = &s2.tab().unwrap().blocks;
    assert_eq!(b2.len(), 2);
    assert_eq!(b2[0].block.kind, BlockKind::Paragraph);
    assert_eq!(b2[0].edit.text, "- Raw one");
    assert!(b2[0].edit.marks().is_empty());
    assert_eq!(b2[1].block.kind, BlockKind::Paragraph);
    assert_eq!(b2[1].edit.text, "- Raw two");

    drop(s);
    drop(s2);
    std::fs::remove_dir_all(path).unwrap();
    std::fs::remove_dir_all(path2).unwrap();
}

#[test]
fn copy_cut_and_paste_selection_round_trip_nested_lists_and_undo_reverts_in_one_step() {
    let (mut s, path) = fixture();
    let id0 = s.tab().unwrap().blocks[0].block.id.clone();
    s.tabs[s.active].blocks[0].edit.focused = true;
    let initial = ClipboardContent::new("1. Q1\n   Answer 1\n   - [x] Done\n2. Q2");
    assert!(s.paste_editor_blocks_in(&id0, false, &initial, false, None));
    assert_eq!(s.tab().unwrap().blocks.len(), 4);

    // One Cmd+Z undoes the entire 4-block paste!
    assert!(s.editor_undo(false, None));
    assert_eq!(s.tab().unwrap().blocks.len(), 1);
    assert!(s.tab().unwrap().blocks[0].edit.text.is_empty());

    // Redo brings all 4 blocks back!
    assert!(s.editor_redo(false, None));
    assert_eq!(s.tab().unwrap().blocks.len(), 4);

    let mut rt = runtime(s);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);

    // Double Cmd+A selects all blocks, then Cmd+X cuts them with structured Markdown + HTML.
    let first_id = rt.state.tab().unwrap().blocks[0].block.id.clone();
    rt.update(|s, tx| {
        for b in &mut s.tabs[s.active].blocks {
            b.edit.focused = b.block.id == first_id;
        }
        let len = s.tabs[s.active].blocks[0].edit.text.len();
        s.tabs[s.active].blocks[0].edit.set_selection(0, len);
        tx.instant();
    });
    rt.frame(0.02);
    press(&mut rt, Key::Command('a'));
    assert_eq!(
        rt.state.editor_selection.as_ref().unwrap().ids.len(),
        4,
        "second Cmd+A must select all blocks"
    );
    press(&mut rt, Key::Command('x'));
    assert_eq!(rt.state.tab().unwrap().blocks.len(), 1);
    assert!(rt.state.tab().unwrap().blocks[0].edit.text.is_empty());
    let copied = clipboard.content().expect("clipboard populated by Cmd+X");
    assert!(copied.text().contains("1. Q1"));
    assert!(copied.text().contains("- [x] Done"));
    assert!(copied.html().is_some());

    // Undo restores all 4 blocks after Cut!
    press(&mut rt, Key::Command('z'));
    assert_eq!(rt.state.tab().unwrap().blocks.len(), 4);
    assert_eq!(
        rt.state.tab().unwrap().blocks[2].block.kind,
        BlockKind::Todo
    );
    assert!(rt.state.tab().unwrap().blocks[2].block.checked);

    // Paste into selection replaces all 4 blocks cleanly with the copied structure.
    let all_ids: Vec<String> = rt
        .state
        .tab()
        .unwrap()
        .blocks
        .iter()
        .map(|b| b.block.id.clone())
        .collect();
    let page_id = rt.state.tab().unwrap().page.id.clone();
    rt.update(move |s, tx| {
        for b in &mut s.tabs[s.active].blocks {
            b.edit.focused = false;
        }
        s.editor_selection = Some(crate::editor_selection::Selection {
            page_id,
            peek: false,
            ids: all_ids,
            start: [0., 0.],
            end: [0., 0.],
            dragging: false,
        });
        tx.blur();
        tx.instant();
    });
    rt.frame(0.02);
    rt.paste_content(copied);
    rt.frame(0.02);
    let blocks = &rt.state.tab().unwrap().blocks;
    assert_eq!(blocks.len(), 4);
    assert_eq!(blocks[0].block.kind, BlockKind::NumberedList);
    assert_eq!(blocks[1].block.kind, BlockKind::Paragraph);
    assert_eq!(blocks[1].block.depth, 1);
    assert_eq!(blocks[2].block.kind, BlockKind::Todo);
    assert_eq!(blocks[2].block.depth, 1);
    assert!(blocks[2].block.checked);
    assert_eq!(blocks[3].block.kind, BlockKind::NumberedList);
    assert_eq!(blocks[3].block.depth, 0);

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn indented_paragraph_answer_keeps_numbering_and_backspace_outdents_first() {
    let (mut s, path) = fixture();
    {
        let b = &mut s.tabs[s.active].blocks[0];
        b.block.kind = BlockKind::NumberedList;
        b.edit.replace_text("Question 1");
        b.edit.set_caret(10);
        b.edit.focused = true;
    }
    let q1_id = s.tab().unwrap().blocks[0].block.id.clone();
    // Enter -> new NumberedList, Tab -> nested NumberedList (depth 1).
    assert!(s.editor_enter(&q1_id));
    let ans_id = s.tab().unwrap().blocks[1].block.id.clone();
    assert!(s.editor_indent_list(&ans_id));
    assert_eq!(s.tab().unwrap().blocks[1].block.depth, 1);

    // Backspace at offset 0 of nested list item outdents first (per confirmed UX choice).
    assert!(s.editor_backspace_in(&ans_id, false, None));
    assert_eq!(
        s.tab().unwrap().blocks[1].block.kind,
        BlockKind::NumberedList
    );
    assert_eq!(s.tab().unwrap().blocks[1].block.depth, 0);

    // Backspace again exits to Paragraph, then Tab indents that Paragraph directly under Q1!
    assert!(s.editor_backspace_in(&ans_id, false, None));
    assert_eq!(s.tab().unwrap().blocks[1].block.kind, BlockKind::Paragraph);
    assert!(s.editor_indent_list(&ans_id));
    assert_eq!(s.tab().unwrap().blocks[1].block.kind, BlockKind::Paragraph);
    assert_eq!(s.tab().unwrap().blocks[1].block.depth, 1);

    // Typing an answer and pressing Enter keeps the second answer paragraph at depth 1.
    s.tabs[s.active].blocks[1]
        .edit
        .replace_text("Answer para 1");
    s.tabs[s.active].blocks[1].edit.set_caret(13);
    assert!(s.editor_enter(&ans_id));
    let ans2_id = s.tab().unwrap().blocks[2].block.id.clone();
    assert_eq!(s.tab().unwrap().blocks[2].block.kind, BlockKind::Paragraph);
    assert_eq!(s.tab().unwrap().blocks[2].block.depth, 1);

    // Pressing Enter on the empty indented paragraph outdents back to depth 0.
    assert!(s.editor_enter(&ans2_id));
    assert_eq!(s.tab().unwrap().blocks[2].block.depth, 0);

    // Now add Question 2 at depth 0: numbering must continue as 2., not reset to 1.!
    s.tabs[s.active].blocks[2].block.kind = BlockKind::NumberedList;
    s.tabs[s.active].blocks[2].edit.replace_text("Question 2");
    let numbers: Vec<usize> = crate::ui::editor_layout::with_list_numbers(&s.tab().unwrap().blocks)
        .map(|(_, n)| n)
        .collect();
    assert_eq!(numbers, vec![1, 0, 2]);

    drop(s);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn toggle_collapse_hides_nested_children_and_arrow_navigation_skips_them() {
    let (mut s, path) = fixture();
    {
        let b = &mut s.tabs[s.active].blocks[0];
        b.block.kind = BlockKind::Toggle;
        b.edit.replace_text("Question 1");
        b.edit.set_caret(10);
        b.edit.focused = true;
    }
    let toggle_id = s.tab().unwrap().blocks[0].block.id.clone();
    // Enter on expanded toggle creates an indented child paragraph at depth 1.
    assert!(s.editor_enter(&toggle_id));
    assert_eq!(s.tab().unwrap().blocks[1].block.depth, 1);
    let child_id = s.tab().unwrap().blocks[1].block.id.clone();
    s.tabs[s.active].blocks[1]
        .edit
        .replace_text("Hidden answer");
    s.append_editor_block();
    let after_id = s.tab().unwrap().blocks[2].block.id.clone();
    s.tabs[s.active].blocks[2].edit.replace_text("After toggle");
    s.save_blocks();

    let mut rt = runtime(s);
    assert!(rt.presented(&format!("block-input-{child_id}")).is_some());

    // Collapse the toggle by clicking its disclosure button.
    let (x, y) = rt.find("toggle-0").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
    assert!(
        rt.presented(&format!("block-input-{child_id}")).is_none(),
        "collapsed toggle must hide nested child"
    );
    assert!(rt.presented(&format!("block-input-{after_id}")).is_some());

    // Pressing Down from the collapsed toggle jumps straight to "After toggle".
    rt.update(|s, tx| {
        for b in &mut s.tabs[s.active].blocks {
            b.edit.focused = b.block.id == toggle_id;
        }
        s.tabs[s.active].blocks[0].edit.set_caret(0);
        tx.instant();
    });
    rt.frame(0.02);
    press(&mut rt, Key::Down);
    assert!(
        rt.state.tab().unwrap().blocks[2].edit.focused,
        "Down arrow must skip collapsed toggle children"
    );

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn start_of_line_shortcuts_batch_cleanup_and_subtree_drag_work_together() {
    let (mut s, path) = fixture();
    // Start-of-line Markdown shortcut converts existing non-empty text in place!
    let id0 = s.tab().unwrap().blocks[0].block.id.clone();
    s.tabs[s.active].blocks[0]
        .edit
        .replace_text("-Existing question");
    s.tabs[s.active].blocks[0].edit.set_caret(1);
    assert!(s.editor_markdown_space(&id0));
    assert_eq!(
        s.tab().unwrap().blocks[0].block.kind,
        BlockKind::BulletedList
    );
    assert_eq!(s.tab().unwrap().blocks[0].edit.text, "Existing question");
    assert_eq!(s.tab().unwrap().blocks[0].edit.range(), (0, 0));

    // Add 2 more blocks for batch operations + subtree move/drag.
    s.append_editor_block();
    s.tabs[s.active].blocks[1].edit.replace_text("Answer A");
    s.tabs[s.active].blocks[1].block.depth = 1;
    s.append_editor_block();
    s.tabs[s.active].blocks[2].block.kind = BlockKind::BulletedList;
    s.tabs[s.active].blocks[2]
        .edit
        .replace_text("Second question");
    s.save_blocks();

    let ids: Vec<String> = s
        .tab()
        .unwrap()
        .blocks
        .iter()
        .map(|b| b.block.id.clone())
        .collect();

    // Moving first list item down via Cmd+Shift+Down carries its indented answer with it!
    assert!(s.editor_move_blocks_vertical(std::slice::from_ref(&ids[0]), false, false, None));
    assert_eq!(s.tab().unwrap().blocks[0].block.id, ids[2]);
    assert_eq!(s.tab().unwrap().blocks[1].block.id, ids[0]);
    assert_eq!(s.tab().unwrap().blocks[2].block.id, ids[1]);
    assert_eq!(s.tab().unwrap().blocks[2].block.depth, 1);

    // Moving a sibling UP over a parent with nested children jumps above the whole subtree!
    assert!(s.editor_move_blocks_vertical(std::slice::from_ref(&ids[0]), true, false, None));
    assert_eq!(s.tab().unwrap().blocks[0].block.id, ids[0]);
    assert_eq!(s.tab().unwrap().blocks[1].block.id, ids[1]);
    assert_eq!(s.tab().unwrap().blocks[2].block.id, ids[2]);
    assert!(s.editor_move_blocks_vertical(std::slice::from_ref(&ids[2]), true, false, None));
    assert_eq!(s.tab().unwrap().blocks[0].block.id, ids[2]);
    assert_eq!(s.tab().unwrap().blocks[1].block.id, ids[0]);
    assert_eq!(s.tab().unwrap().blocks[2].block.id, ids[1]);

    // Dragging parent back above ids[2] moves parent + indented child together.
    assert!(s.move_editor_block(
        &ids[0],
        &crate::editor_drag::Target {
            id: ids[2].clone(),
            side: crate::editor_drag::Side::Before,
        }
    ));
    assert_eq!(s.tab().unwrap().blocks[0].block.id, ids[0]);
    assert_eq!(s.tab().unwrap().blocks[1].block.id, ids[1]);
    assert_eq!(s.tab().unwrap().blocks[2].block.id, ids[2]);

    // Multi-block selection: batch Turn Into Todo + batch Tab indent + Cmd+Z undo.
    let mut rt = runtime(s);
    let page_id = rt.state.tab().unwrap().page.id.clone();
    let sel_ids = vec![ids[0].clone(), ids[2].clone()];
    rt.update(move |s, tx| {
        for b in &mut s.tabs[s.active].blocks {
            b.edit.focused = false;
        }
        s.editor_selection = Some(crate::editor_selection::Selection {
            page_id,
            peek: false,
            ids: sel_ids,
            start: [0., 0.],
            end: [0., 0.],
            dragging: false,
        });
        tx.blur();
        tx.instant();
    });
    rt.frame(0.02);

    // Cmd+Opt+4 converts both selected blocks to Todo in one step.
    press_mods(
        &mut rt,
        Key::Command('4'),
        Mods {
            cmd: true,
            alt: true,
            ..Mods::default()
        },
    );
    assert_eq!(
        rt.state.tab().unwrap().blocks[0].block.kind,
        BlockKind::Todo
    );
    assert_eq!(
        rt.state.tab().unwrap().blocks[2].block.kind,
        BlockKind::Todo
    );
    // Unselected middle answer stays Paragraph at depth 1.
    assert_eq!(
        rt.state.tab().unwrap().blocks[1].block.kind,
        BlockKind::Paragraph
    );
    assert_eq!(rt.state.tab().unwrap().blocks[1].block.depth, 1);

    // Cmd+Z reverts the batch conversion cleanly!
    press(&mut rt, Key::Command('z'));
    assert_eq!(
        rt.state.tab().unwrap().blocks[0].block.kind,
        BlockKind::BulletedList
    );
    assert_eq!(
        rt.state.tab().unwrap().blocks[2].block.kind,
        BlockKind::BulletedList
    );

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn ui_shift_down_batch_turn_into_tab_indent_and_peek_paste_undo_work() {
    let (mut s, path) = fixture();
    s.tabs[s.active].blocks[0].edit.replace_text("Question 1");
    s.append_editor_block();
    s.tabs[s.active].blocks[1].edit.replace_text("Question 2");
    s.append_editor_block();
    s.tabs[s.active].blocks[2].edit.replace_text("Question 3");
    s.save_blocks();

    let mut rt = runtime(s);
    // Focus block 0 at end, press Shift+Down twice to select all 3 blocks.
    let id0 = rt.state.tab().unwrap().blocks[0].block.id.clone();
    rt.update(move |s, tx| {
        for b in &mut s.tabs[s.active].blocks {
            b.edit.focused = b.block.id == id0;
        }
        let end = s.tabs[s.active].blocks[0].edit.text.len();
        s.tabs[s.active].blocks[0].edit.set_caret(end);
        tx.instant();
    });
    rt.frame(0.02);
    press_mods(
        &mut rt,
        Key::Down,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.editor_selection.as_ref().unwrap().ids.len(), 2);
    press_mods(
        &mut rt,
        Key::Down,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.editor_selection.as_ref().unwrap().ids.len(), 3);

    // Open Cmd+/ Turn Into popup on the 3-block selection and pick Numbered list.
    press(&mut rt, Key::Command('/'));
    assert!(rt.state.block_commands.is_some());
    press(&mut rt, Key::Text("numbered".into()));
    press(&mut rt, Key::Enter);
    assert!(rt.state.block_commands.is_none());
    assert!(
        rt.state
            .tab()
            .unwrap()
            .blocks
            .iter()
            .all(|b| b.block.kind == BlockKind::NumberedList)
    );

    // Select items 1 and 2, press Tab to batch-indent them under item 0.
    let page_id = rt.state.tab().unwrap().page.id.clone();
    let sub_ids = vec![
        rt.state.tab().unwrap().blocks[1].block.id.clone(),
        rt.state.tab().unwrap().blocks[2].block.id.clone(),
    ];
    rt.update(move |s, tx| {
        s.editor_selection = Some(crate::editor_selection::Selection {
            page_id,
            peek: false,
            ids: sub_ids,
            start: [0., 0.],
            end: [0., 0.],
            dragging: false,
        });
        tx.blur();
        tx.instant();
    });
    rt.frame(0.02);
    press(&mut rt, Key::Tab);
    assert_eq!(rt.state.tab().unwrap().blocks[0].block.depth, 0);
    assert_eq!(rt.state.tab().unwrap().blocks[1].block.depth, 1);
    assert_eq!(rt.state.tab().unwrap().blocks[2].block.depth, 1);

    // Shift+Tab batch-outdents them back to 0.
    press_mods(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.tab().unwrap().blocks[1].block.depth, 0);
    assert_eq!(rt.state.tab().unwrap().blocks[2].block.depth, 0);

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();

    // Verify full paste + undo also works inside Side Peek.
    let (mut s2, path2) = fixture();
    s2.new_page(true, None);
    let db = s2.tab().unwrap().database.clone().unwrap();
    let rec = s2
        .store
        .create_record(&db.id, "Peek Q&A", &Default::default())
        .unwrap();
    s2.open_database_record(&db.id, &rec.id, "side");
    let peek_block_id = s2.record_peek.as_ref().unwrap().blocks[0].block.id.clone();
    let mut rt2 = runtime(s2);
    let (px, py) = rt2.find(&format!("peek-block-{peek_block_id}")).unwrap();
    rt2.pointer_down(px, py);
    rt2.pointer_up(px, py);
    rt2.frame(0.02);
    rt2.paste_content(ClipboardContent::new("- Peek Q1\n  - Sub\n- Peek Q2"));
    rt2.frame(0.02);
    assert_eq!(rt2.state.record_peek.as_ref().unwrap().blocks.len(), 3);
    assert_eq!(
        rt2.state.record_peek.as_ref().unwrap().blocks[1]
            .block
            .depth,
        1
    );
    press(&mut rt2, Key::Command('z'));
    assert_eq!(rt2.state.record_peek.as_ref().unwrap().blocks.len(), 1);
    assert!(
        rt2.state.record_peek.as_ref().unwrap().blocks[0]
            .edit
            .text
            .is_empty()
    );
    drop(rt2);
    std::fs::remove_dir_all(path2).unwrap();
}
