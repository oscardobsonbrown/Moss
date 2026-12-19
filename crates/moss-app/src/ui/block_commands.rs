use super::{
    menu, phosphor,
    theme::{Theme, button},
};
use crate::{block_commands::BlockCommandMode, state::State};
use moss_core::BlockKind;
use rune::*;

fn icon(kind: BlockKind) -> &'static Icon {
    match kind {
        BlockKind::Paragraph => &phosphor::TEXT_T,
        BlockKind::Heading1 => &phosphor::TEXT_H_ONE,
        BlockKind::Heading2 => &phosphor::TEXT_H_TWO,
        BlockKind::Heading3 => &phosphor::TEXT_H_THREE,
        BlockKind::Todo => &phosphor::LIST_CHECKS,
        BlockKind::BulletedList => &phosphor::LIST_BULLETS,
        BlockKind::NumberedList => &phosphor::LIST_NUMBERS,
        BlockKind::Toggle => &phosphor::CARET_RIGHT,
        BlockKind::Quote => &phosphor::QUOTES,
        BlockKind::Callout => &phosphor::LIGHTBULB,
        BlockKind::Code => &phosphor::CODE,
        BlockKind::Divider => &phosphor::MINUS,
        BlockKind::ChildPage => &phosphor::FILE,
        BlockKind::SimpleTable => &phosphor::TABLE,
        BlockKind::Graph => &phosphor::CHART_BAR,
        BlockKind::Map => &phosphor::MAP_PIN,
        BlockKind::Image => &phosphor::IMAGES_SQUARE,
        BlockKind::Audio => &phosphor::MICROPHONE,
        BlockKind::Bookmark => &phosphor::LINK,
        _ => &phosphor::TEXT_T,
    }
}

fn block_description(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Paragraph => "Start writing with plain text",
        BlockKind::Heading1 => "Big section heading",
        BlockKind::Heading2 => "Medium section heading",
        BlockKind::Heading3 => "Small section heading",
        BlockKind::Todo => "Track tasks with checkboxes",
        BlockKind::BulletedList => "Create a simple bulleted list",
        BlockKind::NumberedList => "Create a list with numbering",
        BlockKind::Toggle => "Hide and show nested content",
        BlockKind::Quote => "Capture a quote or excerpt",
        BlockKind::Callout => "Make important notes stand out",
        BlockKind::Code => "Write a formatted code snippet",
        BlockKind::Divider => "Visually divide blocks",
        BlockKind::ChildPage => "Embed a subpage inside this page",
        BlockKind::SimpleTable => "Lightweight inline grid",
        BlockKind::Graph => "Inline chart from local data",
        BlockKind::Map => "Pin saved locations offline",
        BlockKind::Image => "Upload or embed a local image",
        BlockKind::Audio => "Record or attach local audio",
        BlockKind::Bookmark => "Save a link card",
        _ => "Insert block",
    }
}

fn block_markdown_shortcut(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Heading1 => "#",
        BlockKind::Heading2 => "##",
        BlockKind::Heading3 => "###",
        BlockKind::Todo => "[]",
        BlockKind::BulletedList => "-",
        BlockKind::NumberedList => "1.",
        BlockKind::Toggle => ">",
        BlockKind::Quote => "\"",
        BlockKind::Code => "```",
        BlockKind::Divider => "---",
        _ => "",
    }
}

fn block_category(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::SimpleTable
        | BlockKind::Graph
        | BlockKind::Map
        | BlockKind::Image
        | BlockKind::Audio
        | BlockKind::Bookmark => "Data & media",
        _ => "Basic blocks",
    }
}

pub fn popup(s: &State, t: Theme) -> Option<El> {
    let current = s.block_commands.as_ref()?;
    if current.link_picker {
        return Some(link_picker(s, t));
    }
    if let BlockCommandMode::Color { selection } = current.mode {
        return super::editor_colors::popup(s, current, selection, t);
    }
    let results = s.block_command_matches();
    let anchor = current.anchor.clone();
    let change = current.mode == BlockCommandMode::Change;
    let turn_into = matches!(
        current.mode,
        BlockCommandMode::Change | BlockCommandMode::TextType
    );
    let empty = results.is_empty();
    let input = super::inputs::menu_search(
        &s.block_command_search,
        "block-command-search",
        if turn_into {
            "Filter block types…"
        } else {
            "Filter blocks…"
        },
        t,
    )
    .label("Search block commands")
    .on_edit(|s: &mut State| &mut s.block_command_search)
    .on_input_change(|s: &mut State, tx| {
        if let Some(menu) = &mut s.block_commands {
            menu.selected = 0;
        }
        tx.instant();
    })
    .on_input_key(|s: &mut State, event, tx| match event.key {
        Key::Escape => {
            s.dismiss_block_commands();
            tx.instant();
            true
        }
        Key::Up | Key::Down => {
            let count = s.block_command_matches().len();
            if let Some(menu) = &mut s.block_commands {
                menu.selected = if event.key == Key::Up {
                    menu.selected.saturating_sub(1)
                } else {
                    menu.selected.saturating_add(1).min(count.saturating_sub(1))
                };
                tx.scroll_into_view(format!("block-command-option-{}", menu.selected));
            }
            tx.instant();
            true
        }
        _ => false,
    })
    .on_submit(|s: &mut State, tx| {
        s.submit_block_command();
        tx.instant();
    });

    let tile_bg = if t.dark {
        Color::WHITE.alpha(0.06)
    } else {
        Color::BLACK.alpha(0.05)
    };
    let mut list_body = col().w_full().gap(1.);
    if empty {
        list_body = list_body.child(
            text("No matching blocks")
                .font(TextStyle::new(12.5, 400.).family(Family::Sans).lh(17.))
                .color(t.faint)
                .px(8.)
                .py(12.),
        );
    } else if turn_into {
        list_body = list_body.child(menu::section("Turn into", true, t));
        for (index, (kind, name)) in results.into_iter().enumerate() {
            let selected = current.selected == index;
            let md = block_markdown_shortcut(kind);
            list_body = list_body.child(
                menu::row_item(
                    format!("block-kind-{name}"),
                    name,
                    rune::icon(icon(kind), 16.).color(t.muted),
                    t,
                )
                .fill(if selected {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    row()
                        .key(format!("block-command-option-{index}"))
                        .center_y()
                        .children((!md.is_empty()).then(|| menu::badge(md, t))),
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.apply_block_command(kind);
                    tx.instant();
                }),
            );
        }
    } else {
        let mut last_cat: Option<&'static str> = None;
        for (index, (kind, name)) in results.into_iter().enumerate() {
            let cat = block_category(kind);
            if last_cat != Some(cat) {
                if last_cat.is_some() {
                    list_body = list_body.child(menu::divider(t));
                }
                list_body = list_body.child(menu::section(cat, last_cat.is_none(), t));
                last_cat = Some(cat);
            }
            let selected = current.selected == index;
            let md = block_markdown_shortcut(kind);
            list_body = list_body.child(
                row()
                    .key(format!("block-kind-{name}"))
                    .w_full()
                    .h(42.)
                    .px(8.)
                    .gap(10.)
                    .center_y()
                    .radius(6.)
                    .fill(if selected {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(super::sidebar_actions::row_hover(t))
                    .hover_motion(Anim::INSTANT, Anim::INSTANT)
                    .press(super::sidebar_actions::row_press(t))
                    .role("button")
                    .label(name)
                    .focusable(true)
                    .child(
                        row()
                            .size(28., 28.)
                            .center()
                            .radius(6.)
                            .fill(tile_bg)
                            .border(1., t.line)
                            .child(rune::icon(icon(kind), 15.).color(t.text)),
                    )
                    .child(
                        col()
                            .grow(1.)
                            .min_w(0.)
                            .gap(1.)
                            .child(
                                text(name)
                                    .font(TextStyle::new(13., 450.).family(Family::Sans).lh(16.))
                                    .color(t.text)
                                    .truncate(),
                            )
                            .child(
                                text(block_description(kind))
                                    .font(TextStyle::new(11., 400.).family(Family::Sans).lh(14.))
                                    .color(t.faint)
                                    .truncate(),
                            ),
                    )
                    .child(
                        row()
                            .key(format!("block-command-option-{index}"))
                            .center_y()
                            .children((!md.is_empty()).then(|| menu::badge(md, t))),
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.apply_block_command(kind);
                        tx.instant();
                    }),
            );
        }
    }

    let list = col()
        .w_full()
        .min_h(0.)
        .max_h(if change { 160. } else { 320. })
        .shrink()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(list_body);

    Some(
        menu::surface("block-commands", if turn_into { 268. } else { 296. }, t)
            .max_h(480.)
            .role("dialog")
            .label("Block commands")
            .focus_group()
            .modal(true, |s: &mut State| s.dismiss_block_commands())
            .transition(super::motion::popover(Side::Bottom, Align::Start))
            .child(menu::search_input_row(input, t))
            .child(list)
            .children(
                (current.mode == BlockCommandMode::Change
                    && current.error.is_none()
                    && super::editor_colors::can_color(s, current))
                .then(|| {
                    col().w_full().child(menu::divider(t)).child(
                        menu::row_item(
                            "block-color",
                            "Color",
                            rune::icon(menu::catalog_icon("palette", &phosphor::CIRCLE_HALF), 16.)
                                .color(t.muted),
                            t,
                        )
                        .child(menu::end(
                            "block-color-arrow",
                            Some(&phosphor::CARET_RIGHT),
                            t,
                        ))
                        .on_press(|s: &mut State| {
                            if let Some(menu) = &mut s.block_commands {
                                menu.mode = BlockCommandMode::Color { selection: None };
                            }
                        }),
                    )
                }),
            )
            .children(
                (current.mode == BlockCommandMode::Change && current.error.is_none()).then(|| {
                    let page = current.page_id.clone();
                    let block = current.block_id.clone();
                    let peek = current.peek;
                    menu::row_item(
                        "comment-block",
                        "Add comment",
                        rune::icon(
                            menu::catalog_icon("chat-circle", &phosphor::DOTS_THREE),
                            16.,
                        )
                        .color(t.muted),
                        t,
                    )
                    .on_press(move |s: &mut State| s.comment_for_block(&page, &block, peek))
                }),
            )
            .children(
                (current.mode == BlockCommandMode::Change && current.error.is_none()).then(|| {
                    let page = current.page_id.clone();
                    let block = current.block_id.clone();
                    menu::row_item(
                        "block-show-changes",
                        "Show changes",
                        rune::icon(&phosphor::CLOCK_COUNTER_CLOCKWISE, 16.).color(t.muted),
                        t,
                    )
                    .on_press(move |s: &mut State| {
                        s.block_commands = None;
                        s.open_item_history(&page, &block, None);
                    })
                }),
            )
            .children((change && current.error.is_none()).then(|| {
                let is_audio = if current.peek {
                    s.record_peek
                        .as_ref()
                        .filter(|p| p.page.id == current.page_id)
                        .and_then(|p| p.blocks.iter().find(|b| b.block.id == current.block_id))
                } else {
                    s.tabs
                        .iter()
                        .find(|tab| tab.page.id == current.page_id)
                        .and_then(|tab| tab.blocks.iter().find(|b| b.block.id == current.block_id))
                }
                .is_some_and(|b| b.block.kind == BlockKind::Audio);
                col()
                    .w_full()
                    .gap(1.)
                    .child(menu::divider(t))
                    .children((!is_audio).then(|| {
                        menu::row_item(
                            "duplicate-block",
                            "Duplicate",
                            rune::icon(&phosphor::COPY, 16.).color(t.muted),
                            t,
                        )
                        .on_press_tx(|s: &mut State, tx| {
                            s.block_command_action(true);
                            tx.instant();
                        })
                    }))
                    .child(
                        menu::danger_row_item("delete-block", "Delete", &phosphor::TRASH, t)
                            .on_press_tx(|s: &mut State, tx| {
                                s.block_command_action(false);
                                tx.instant();
                            }),
                    )
            }))
            .children(current.error.as_ref().map(|error| {
                col()
                    .w_full()
                    .gap(4.)
                    .px(6.)
                    .py(4.)
                    .child(t.label(error, t.error).wrap())
                    .child(
                        button("block-command-retry", "Retry", t)
                            .on_press(|s: &mut State| s.retry_block_command()),
                    )
                    .child(
                        button("block-command-keep-draft", "Keep draft and close", t)
                            .on_press(|s: &mut State| s.keep_block_command_draft()),
                    )
            }))
            .child(menu::divider(t))
            .child(
                row()
                    .w_full()
                    .px(8.)
                    .pt(2.)
                    .pb(3.)
                    .center_y()
                    .child(
                        text("Type to filter")
                            .font(TextStyle::new(11., 400.).family(Family::Sans))
                            .color(t.faint)
                            .grow(1.),
                    )
                    .child(menu::shortcut("↑ ↓ · ↵ · Esc", t)),
            )
            .anchored_fit(anchor, Side::Bottom, Align::Start, 4.),
    )
}

fn link_picker(s: &State, t: Theme) -> El {
    let current = s.block_commands.as_ref().unwrap();
    let anchor = current.anchor.clone();
    let active =
        if matches!(current.mode, BlockCommandMode::TextLink { .. }) && current.error.is_none() {
            let blocks = if current.peek {
                s.record_peek
                    .as_ref()
                    .filter(|p| p.page.id == current.page_id)
                    .map(|p| &p.blocks)
            } else {
                s.tab()
                    .filter(|t| t.page.id == current.page_id)
                    .map(|t| &t.blocks)
            };
            blocks
                .and_then(|blocks| blocks.iter().find(|b| b.block.id == current.block_id))
                .and_then(|block| block.edit.active_link())
        } else {
            None
        };
    let input = super::inputs::menu_search(
        &s.block_command_search,
        "block-link-search",
        "Search pages or paste a URL…",
        t,
    )
    .label("Search pages or enter a website")
    .on_edit(|s: &mut State| &mut s.block_command_search)
    .on_input_change(|s: &mut State, tx| {
        s.refresh_block_link_results();
        tx.instant();
    })
    .on_input_key(|s: &mut State, event, tx| match event.key {
        Key::Escape => {
            s.dismiss_block_commands();
            tx.instant();
            true
        }
        Key::Up | Key::Down => {
            let count = s.block_link_count();
            if let Some(menu) = &mut s.block_commands {
                menu.selected = if event.key == Key::Up {
                    menu.selected.saturating_sub(1)
                } else {
                    menu.selected.saturating_add(1).min(count.saturating_sub(1))
                };
            }
            tx.instant();
            true
        }
        _ => false,
    })
    .on_submit(|s: &mut State, tx| {
        s.submit_block_link();
        tx.instant();
    });
    let rows = current.link_results.iter().enumerate().map(|(i, hit)| {
        let id = hit.page_id.clone();
        let icon = if !hit.icon.is_empty() {
            super::custom_icon::render(s, &hit.icon, 16., t.text, t)
        } else {
            rune::icon(&phosphor::FILE, 16.).color(t.muted)
        };
        menu::row_item(format!("link-page-{id}"), &hit.title, icon, t)
            .fill(if current.selected == i {
                t.selected
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| s.insert_block_link(Some(id.clone()), None))
    });
    let url = s.block_command_search.text.trim().to_owned();
    let website = (url.starts_with("http://") || url.starts_with("https://")).then(|| {
        menu::row_item(
            "link-website",
            &url,
            rune::icon(&phosphor::LINK, 16.).color(t.muted),
            t,
        )
        .fill(if current.selected == current.link_results.len() {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .on_press(move |s: &mut State| s.insert_block_link(None, Some(url.clone())))
    });
    menu::surface("block-link-picker", 320., t)
        .max_h(400.)
        .role("dialog")
        .label("Link to page or website")
        .focus_group()
        .focus_return(format!(
            "{}{}",
            if current.peek {
                "peek-block-"
            } else {
                "block-input-"
            },
            current.block_id
        ))
        .modal(true, |s: &mut State| s.dismiss_block_commands())
        .child(menu::search_input_row(input, t))
        .children(active.map(|url| {
            let (url, peek) = (url.to_owned(), current.peek);
            col()
                .w_full()
                .gap(1.)
                .child(
                    menu::row_item(
                        "block-open-text-link",
                        "Open link",
                        rune::icon(&phosphor::ARROW_UP_RIGHT, 16.).color(t.muted),
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.dismiss_block_commands();
                        if peek {
                            s.open_peek_inline_link(&url, tx);
                        } else {
                            s.open_inline_link(&url, tx);
                        }
                    }),
                )
                .child(
                    menu::row_item(
                        "block-remove-text-link",
                        "Remove link",
                        rune::icon(&phosphor::LINK, 16.).color(t.muted),
                        t,
                    )
                    .on_press(|s: &mut State| s.apply_text_link(None)),
                )
                .child(menu::divider(t))
        }))
        .child(menu::section("Pages", true, t))
        .child(
            col()
                .w_full()
                .min_h(0.)
                .max_h(280.)
                .shrink()
                .gap(1.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .children(rows)
                .children(website),
        )
        .children(current.error.as_ref().map(|error| {
            col()
                .w_full()
                .gap(4.)
                .px(6.)
                .py(4.)
                .child(t.label(error, t.error).wrap())
                .child(
                    button("block-link-retry", "Retry", t)
                        .on_press(|s: &mut State| s.retry_block_command()),
                )
                .child(
                    button("block-link-keep-draft", "Keep draft and close", t)
                        .on_press(|s: &mut State| s.keep_block_command_draft()),
                )
        }))
        .anchored_fit(anchor, Side::Bottom, Align::Start, 4.)
}
