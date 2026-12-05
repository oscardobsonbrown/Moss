use super::{
    phosphor,
    theme::{Theme, button, label},
};
use crate::{
    recorder::{RecorderPhase, format_duration_ms},
    state::State,
};
use rune::*;

const SHEET_WIDTH: f32 = 368.;

fn eq_bars(level: f32, active: bool, paused: bool, t: Theme) -> El {
    let color = if active {
        t.error
    } else if paused {
        rune::color::oklch(0.68, 0.14, 75.)
    } else {
        t.faint
    };
    let clamped = level.clamp(0.0, 1.0);
    let h1 = if active {
        (4. + clamped * 9.).min(14.)
    } else {
        4.
    };
    let h2 = if active {
        (5. + clamped * 11.).min(16.)
    } else {
        5.
    };
    let h3 = if active {
        (4. + clamped * 8.).min(13.)
    } else {
        4.
    };
    row()
        .w(16.)
        .h(16.)
        .gap(2.)
        .center()
        .child(el().w(2.5).h(h1).radius(2.).fill(color))
        .child(el().w(2.5).h(h2).radius(2.).fill(color))
        .child(el().w(2.5).h(h3).radius(2.).fill(color))
}

fn pill_text_button(key: impl Into<String>, title: &str, active: bool, t: Theme) -> El {
    row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .h(28.)
        .px(12.)
        .radius(14.)
        .fill(if active { t.selected } else { t.bg })
        .border(1., t.line)
        .hover(t.hover)
        .press(t.selected)
        .center()
        .child(
            text(title)
                .font(TextStyle::new(12.5, 500.).family(Family::Sans))
                .color(t.text),
        )
}

fn pill_icon_circle(
    key: impl Into<String>,
    title: &str,
    icon: &'static Icon,
    filled_red: bool,
    bordered: bool,
    t: Theme,
) -> El {
    let mut r = row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .size(28., 28.)
        .radius(14.)
        .center();
    if filled_red {
        r = r
            .fill(t.error)
            .hover(t.error.alpha(0.88))
            .press(t.error.alpha(0.80))
            .child(rune::icon(icon, 12.).color(Color::WHITE));
    } else if bordered {
        r = r
            .fill(t.bg)
            .border(1., t.line)
            .hover(t.hover)
            .press(t.selected)
            .child(rune::icon(icon, 13.).color(t.text));
    } else {
        r = r
            .hover(t.hover)
            .press(t.selected)
            .child(rune::icon(icon, 14.).color(t.muted));
    }
    r
}

/// Document block (`BlockKind::Audio`) representing a saved recording and its transcript.
/// Behaves like a standard Moss block with drag/actions gutter and opens the overlay Transcript sheet on click.
pub fn audio_block(
    s: &State,
    page_id: &str,
    b: &crate::state::EditableBlock,
    index: usize,
    t: Theme,
    rect: &rune::Live<[f32; 4]>,
) -> El {
    row()
        .key(format!("block-{}", b.block.id))
        .hover_group_shared(format!("block-hover-{}", b.block.id))
        .drawn_rect_into(rect)
        .w_full()
        .min_w(0.)
        .py(2.)
        .gap(6.)
        .child(super::editor::gutter(s, &b.block.id, index, false, 44., t))
        .child(audio_block_card(s, page_id, b, t))
}

/// Compact clickable recording block for side/center record peek views.
pub fn audio_block_peek(s: &State, page_id: &str, b: &crate::state::EditableBlock, t: Theme) -> El {
    audio_block_card(s, page_id, b, t)
}

fn audio_block_card(s: &State, page_id: &str, b: &crate::state::EditableBlock, t: Theme) -> El {
    let rec_id = b.block.config["recording_id"].as_str().map(str::to_owned);
    let duration_ms = b.block.config["duration_ms"].as_u64().unwrap_or(0);
    let segment_count = b.block.config["segment_count"].as_u64();
    let title = if b.block.text.trim().is_empty() {
        "Transcript"
    } else {
        b.block.text.trim()
    };
    let is_open = s.recorder.sheet.open
        && s.recorder.sheet.page_id.as_deref() == Some(page_id)
        && (rec_id.is_none() || s.recorder.sheet.recording_id.as_deref() == rec_id.as_deref());

    let detail = match segment_count {
        Some(0) => "No speech detected".to_owned(),
        Some(1) => "1 line".to_owned(),
        Some(n) => format!("{n} lines"),
        None => String::new(),
    };
    let page_owned = page_id.to_owned();
    let rec_owned = rec_id.clone();

    row()
        .key(format!("audio-block-{}", b.block.id))
        .role("button")
        .label(if is_open {
            format!("Close {title}")
        } else {
            format!("Open {title}")
        })
        .focusable(true)
        .grow(1.)
        .min_w(0.)
        .h(44.)
        .px(12.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .fill(if is_open { t.selected } else { t.sidebar })
        .border(1., if is_open { t.blue } else { t.line })
        .hover(t.hover)
        .press(t.selected)
        .child(rune::icon(&phosphor::MICROPHONE, 16.).color(t.blue))
        .child(
            text(title)
                .font(TextStyle::new(13.5, 500.).family(Family::Sans))
                .color(t.text),
        )
        .child(
            text(format_duration_ms(duration_ms))
                .font(TextStyle::new(12., 400.).family(Family::Mono))
                .color(t.muted),
        )
        .children((!detail.is_empty()).then(|| {
            text(format!("·  {detail}"))
                .font(TextStyle::new(12., 400.).family(Family::Sans))
                .color(t.faint)
        }))
        .child(el().grow(1.))
        .child(
            text(if is_open { "Viewing" } else { "Open" })
                .font(TextStyle::new(12., 500.).family(Family::Sans))
                .color(if is_open { t.blue } else { t.muted }),
        )
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            let already = s.recorder.sheet.open
                && s.recorder.sheet.page_id.as_deref() == Some(page_owned.as_str())
                && (rec_owned.is_none()
                    || s.recorder.sheet.recording_id.as_deref() == rec_owned.as_deref());
            if already {
                s.close_transcript_sheet();
            } else {
                s.open_transcript_sheet(&page_owned, rec_owned.as_deref());
            }
        })
}

/// Conflict guard popover anchored to `•••` when clicking Record on another page during an active session.
pub fn conflict_popup(s: &State, t: Theme) -> Option<El> {
    if !s.recorder.conflict_open {
        return None;
    }
    let owner_title = s
        .recorder
        .session
        .as_ref()
        .map(|sess| sess.owner_page_title.clone())
        .unwrap_or_else(|| "another note".into());
    Some(
        col()
            .key("recorder-conflict-popup")
            .w(260.)
            .padding(8.)
            .gap(4.)
            .fill(t.menu)
            .radius(10.)
            .border(1., t.line)
            .shadow(
                6.,
                20.,
                Color::BLACK.alpha(if t.dark { 0.45 } else { 0.16 }),
            )
            .role("dialog")
            .label("Active recording conflict")
            .focus_group()
            .modal(true, |s: &mut State| s.recorder.conflict_open = false)
            .transition(Transition::opacity())
            .child(
                text(format!(
                    "Recorder is active on \"{owner_title}\". Only one note records at a time."
                ))
                .font(TextStyle::new(12.5, 400.).family(Family::Sans).lh(18.))
                .color(t.muted)
                .wrap()
                .px(6.)
                .py(4.),
            )
            .child(
                button(
                    "recorder-conflict-jump",
                    format!("Jump to {owner_title}"),
                    t,
                )
                .w_full()
                .h(32.)
                .on_press_tx(|s: &mut State, tx| {
                    tx.instant();
                    s.recorder_jump_to_owner();
                }),
            )
            .child(
                row()
                    .key("recorder-conflict-move")
                    .role("button")
                    .label("Stop and start on this note")
                    .focusable(true)
                    .w_full()
                    .h(32.)
                    .px(9.)
                    .radius(4.)
                    .hover(t.hover)
                    .press(t.selected)
                    .center_y()
                    .child(label("Stop & start on this note", t.error))
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.recorder_move_to_current();
                    }),
            )
            .anchored("page-actions", Side::Bottom, Align::End, 6.),
    )
}

/// Full-height right-edge overlay Transcript sheet.
/// Never reflows the page and never pushes the floating bottom recorder pill.
pub fn transcript_sheet(s: &State, t: Theme) -> Option<El> {
    if !s.recorder.sheet.open {
        return None;
    }
    let sheet = &s.recorder.sheet;
    let is_live = s.recorder.session.as_ref().is_some_and(|sess| {
        sheet.page_id.as_deref() == Some(sess.owner_page_id.as_str())
            && sheet.recording_id.is_none()
            && matches!(
                sess.phase,
                RecorderPhase::Recording | RecorderPhase::Paused | RecorderPhase::Processing
            )
    });

    let query = sheet.search.text.trim().to_lowercase();
    let live_session = is_live.then_some(s.recorder.session.as_ref()).flatten();
    let prior_offset = sheet.prior_duration_ms;

    // Memoize the scrollable turn list so 10 Hz pill EQ ticks do not rebuild transcript rows.
    let list_version = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        is_live.hash(&mut h);
        query.hash(&mut h);
        sheet.page_id.hash(&mut h);
        sheet.recording_id.hash(&mut h);
        prior_offset.hash(&mut h);
        sheet.segments.len().hash(&mut h);
        if let Some(first) = sheet.segments.first() {
            first.id.hash(&mut h);
        }
        if let Some(last) = sheet.segments.last() {
            last.id.hash(&mut h);
            last.start_ms.hash(&mut h);
            last.text.len().hash(&mut h);
        }
        if let Some(sess) = live_session {
            sess.live_segments.len().hash(&mut h);
            if let Some(first) = sess.live_segments.first() {
                first.id.hash(&mut h);
            }
            if let Some(last) = sess.live_segments.last() {
                last.id.hash(&mut h);
                last.start_ms.hash(&mut h);
                last.text.len().hash(&mut h);
            }
            sess.live_partial.hash(&mut h);
            sess.status_note.hash(&mut h);
        }
        t.dark.hash(&mut h);
        t.bg.r.to_bits().hash(&mut h);
        t.text_scale.to_bits().hash(&mut h);
        t.scale.to_bits().hash(&mut h);
        h.finish()
    };

    let turn_list = rune::memo("transcript-sheet-list", list_version, || {
        let mut display_turns: Vec<(&str, u64, &str)> = sheet
            .segments
            .iter()
            .map(|seg| (seg.id.as_str(), seg.start_ms, seg.text.as_str()))
            .collect();
        if let Some(sess) = live_session {
            for seg in &sess.live_segments {
                display_turns.push((
                    seg.id.as_str(),
                    seg.start_ms.saturating_add(prior_offset),
                    seg.text.as_str(),
                ));
            }
        }

        let filtered: Vec<_> = display_turns
            .into_iter()
            .filter(|(_, _, txt)| query.is_empty() || txt.to_lowercase().contains(&query))
            .collect();

        let rows = filtered.iter().map(|&(seg_id, start_ms, seg_text)| {
            let quote_seg_id = seg_id.to_owned();
            col()
                .key(format!("tx-seg-{seg_id}"))
                .w_full()
                .padding(8.)
                .gap(5.)
                .radius(7.)
                .hover(t.hover)
                .child(
                    text(format_duration_ms(start_ms))
                        .font(TextStyle::new(11., 400.).family(Family::Mono))
                        .color(t.faint),
                )
                .child(
                    text(seg_text)
                        .font(TextStyle::new(13.5, 400.).family(Family::Sans).lh(20.))
                        .color(t.text)
                        .wrap(),
                )
                .child(
                    row().pt(2.).child(
                        row()
                            .key(format!("tx-quote-{seg_id}"))
                            .role("button")
                            .label("Quote")
                            .focusable(true)
                            .h(22.)
                            .px(7.)
                            .radius(4.)
                            .fill(t.bg)
                            .border(1., t.line)
                            .hover(t.hover)
                            .press(t.selected)
                            .center_y()
                            .child(
                                text("Quote")
                                    .font(TextStyle::new(11., 500.).family(Family::Sans))
                                    .color(t.muted),
                            )
                            .on_press_tx(move |s: &mut State, tx| {
                                tx.instant();
                                s.quote_transcript_segment(&quote_seg_id);
                            }),
                    ),
                )
        });

        let live_partial = live_session
            .and_then(|sess| sess.live_partial.as_ref())
            .filter(|(_, _, partial_text)| {
                query.is_empty() || partial_text.to_lowercase().contains(&query)
            })
            .map(|(_ch, start_ms, partial_text)| {
                col()
                    .key("tx-live-partial")
                    .w_full()
                    .padding(8.)
                    .gap(4.)
                    .radius(7.)
                    .fill(t.sidebar)
                    .child(
                        text(format_duration_ms(start_ms.saturating_add(prior_offset)))
                            .font(TextStyle::new(11., 400.).family(Family::Mono))
                            .color(t.faint),
                    )
                    .child(
                        text(partial_text)
                            .font(TextStyle::new(13.5, 400.).family(Family::Sans).lh(20.))
                            .color(t.muted)
                            .wrap(),
                    )
            });

        let status_banner = live_session
            .and_then(|sess| sess.status_note.as_deref())
            .map(|msg| {
                row()
                    .key("tx-status-note")
                    .w_full()
                    .padding(8.)
                    .radius(6.)
                    .fill(t.sidebar)
                    .border(1., t.line)
                    .child(
                        text(msg)
                            .font(TextStyle::new(12., 400.).family(Family::Sans).lh(17.))
                            .color(t.muted)
                            .wrap(),
                    )
            });

        let empty_notice = (filtered.is_empty() && live_partial.is_none()).then(|| {
            let msg = if is_live {
                "Listening… transcript lines will appear here as people speak."
            } else if !query.is_empty() {
                "No transcript lines match your search."
            } else {
                "No speech detected in this recording."
            };
            text(msg)
                .font(TextStyle::new(12.5, 400.).family(Family::Sans).lh(18.))
                .color(t.faint)
                .wrap()
                .padding(14.)
        });

        col()
            .key("transcript-sheet-scroll")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .px(16.)
            .pt(10.)
            .pb(84.)
            .gap(6.)
            .scroll(ScrollSpec {
                stick_bottom: is_live,
            })
            .children(status_banner)
            .children(empty_notice)
            .children(rows)
            .children(live_partial)
    });

    Some(
        col()
            .key("transcript-overlay-sheet")
            .pin(None, Some(0.), Some(0.), Some(0.))
            .w(SHEET_WIDTH)
            .fill(t.bg)
            .shadow(
                -6.,
                20.,
                Color::BLACK.alpha(if t.dark { 0.36 } else { 0.08 }),
            )
            .role("complementary")
            .label(if is_live {
                "Live Transcript"
            } else {
                "Transcript"
            })
            // Crisp 1 px left divider running full height below the window tab strip
            .child(
                el().w(1.)
                    .h_full()
                    .pin(Some(0.), Some(0.), None, Some(0.))
                    .fill(t.line)
                    .inert(),
            )
            // 42 pt top utility bar aligned with page-toolbar: top-left × close button
            .child(
                row()
                    .w_full()
                    .h(super::PAGE_TOOLBAR_HEIGHT)
                    .px(12.)
                    .center_y()
                    .child(
                        row()
                            .key("transcript-sheet-close")
                            .role("button")
                            .label("Close transcript")
                            .focusable(true)
                            .size(28., 28.)
                            .radius(5.)
                            .hover(t.hover)
                            .press(t.selected)
                            .center()
                            .child(rune::icon(&phosphor::X, 15.).color(t.muted))
                            .on_press_tx(|s: &mut State, tx| {
                                tx.instant();
                                s.close_transcript_sheet();
                            }),
                    )
                    .child(el().grow(1.))
                    .children(live_session.map(|sess| {
                        let (dot_color, badge_text) = match sess.phase {
                            RecorderPhase::Paused => {
                                (rune::color::oklch(0.68, 0.14, 75.), "Paused")
                            }
                            RecorderPhase::Processing => (t.blue, "Processing…"),
                            _ => (t.error, "Live"),
                        };
                        row()
                            .gap(6.)
                            .center_y()
                            .pr(4.)
                            .child(el().size(6., 6.).radius(3.).fill(dot_color))
                            .child(
                                text(badge_text)
                                    .font(TextStyle::new(12., 500.).family(Family::Sans))
                                    .color(t.muted),
                            )
                    }))
                    .children((!is_live && sheet.recording_id.is_some()).then(|| {
                        row()
                            .key("transcript-sheet-delete")
                            .role("button")
                            .label("Delete recording")
                            .focusable(true)
                            .size(28., 28.)
                            .radius(5.)
                            .hover(t.hover)
                            .press(t.selected)
                            .center()
                            .child(rune::icon(&phosphor::TRASH, 15.).color(t.muted))
                            .on_press_tx(|s: &mut State, tx| {
                                tx.instant();
                                s.delete_current_sheet_recording();
                            })
                    })),
            )
            // Generous Notion-style title + search directly below utility bar (no divider between title and search)
            .child(
                col()
                    .w_full()
                    .px(24.)
                    .pt(6.)
                    .pb(14.)
                    .gap(12.)
                    .child(
                        text(if is_live {
                            "Live Transcript"
                        } else {
                            "Transcript"
                        })
                        .font(TextStyle::new(22., 700.).family(Family::Sans).lh(28.))
                        .color(t.text),
                    )
                    .child(
                        super::inputs::field(
                            &sheet.search,
                            "transcript-search-input",
                            "Search transcript…",
                            t,
                        )
                        .label("Search transcript")
                        .on_edit(|s: &mut State| &mut s.recorder.sheet.search),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .px(24.)
                    .child(el().w_full().h(1.).fill(t.line)),
            )
            // Scrollable turn list (memoized against 10 Hz pill EQ ticks)
            .child(turn_list),
    )
}

/// Persistent stationary floating bottom recorder pill.
/// Sits on its own HUD layer centered over the editor pane; never pushed by the Transcript sheet.
pub fn floating_pill(s: &State, t: Theme, sidebar_width: f32, right_inset: f32) -> Option<El> {
    let sess = s.recorder.session.as_ref()?;
    let active_page_id = s.tab().map(|tab| tab.page.id.as_str());
    let is_away = active_page_id != Some(sess.owner_page_id.as_str());
    let drawer_open_here =
        s.recorder.sheet.open && s.recorder.sheet.page_id.as_deref() == Some(&sess.owner_page_id);

    // Plain clickable inline page title ONLY when viewing a different page (no button/pill chrome).
    let away_title = is_away.then(|| {
        row()
            .center_y()
            .gap(8.)
            .child(
                row()
                    .key("recorder-pill-owner-link")
                    .role("link")
                    .label(format!("Return to {}", sess.owner_page_title))
                    .focusable(true)
                    .max_w(160.)
                    .child(
                        text(&sess.owner_page_title)
                            .font(TextStyle::new(12.5, 500.).family(Family::Sans))
                            .color(t.text)
                            .truncate(),
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.recorder_jump_to_owner();
                    }),
            )
            .child(el().w(1.).h(14.).fill(t.line))
    });

    let level = sess.mic_level.max(sess.sys_level);
    let mut pill = row()
        .key("recorder-floating-pill")
        .role("region")
        .label("Audio recorder")
        .h(40.)
        .pl(12.)
        .pr(7.)
        .gap(8.)
        .center_y()
        .radius(20.)
        .fill(t.menu)
        .border(1., t.line)
        .shadow(
            8.,
            26.,
            Color::BLACK.alpha(if t.dark { 0.50 } else { 0.13 }),
        );

    match sess.phase {
        RecorderPhase::Ready => {
            pill = pill
                .child(eq_bars(0.0, false, false, t))
                .children(away_title)
                .child(
                    row()
                        .key("recorder-start-btn")
                        .role("button")
                        .label("Record")
                        .focusable(true)
                        .h(28.)
                        .px(13.)
                        .radius(14.)
                        .fill(t.error)
                        .hover(t.error.alpha(0.88))
                        .press(t.error.alpha(0.80))
                        .center()
                        .child(
                            text("Record")
                                .font(TextStyle::new(12.5, 500.).family(Family::Sans))
                                .color(Color::WHITE),
                        )
                        .on_press_tx(|s: &mut State, tx| {
                            tx.instant();
                            s.recorder_start();
                        }),
                )
                .child(
                    pill_icon_circle(
                        "recorder-dismiss-btn",
                        "Dismiss recorder",
                        &phosphor::X,
                        false,
                        false,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.recorder_dismiss();
                    }),
                );
        }
        RecorderPhase::Recording | RecorderPhase::Paused => {
            let is_paused = sess.phase == RecorderPhase::Paused;
            pill = pill
                .child(eq_bars(level, !is_paused, is_paused, t))
                .children(away_title)
                .child(
                    text(format_duration_ms(sess.elapsed_ms))
                        .font(TextStyle::new(12., 400.).family(Family::Mono))
                        .color(t.muted),
                )
                .child(
                    pill_text_button("recorder-transcript-btn", "Transcript", drawer_open_here, t)
                        .on_press_tx(|s: &mut State, tx| {
                            tx.instant();
                            s.toggle_transcript_sheet();
                        }),
                )
                .child(
                    pill_icon_circle(
                        "recorder-pause-btn",
                        if is_paused { "Resume" } else { "Pause" },
                        if is_paused {
                            &phosphor::PLAY
                        } else {
                            &phosphor::PAUSE
                        },
                        false,
                        true,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.recorder_toggle_pause();
                    }),
                )
                .child(
                    pill_icon_circle("recorder-stop-btn", "Stop", &phosphor::STOP, true, false, t)
                        .on_press_tx(|s: &mut State, tx| {
                            tx.instant();
                            s.recorder_stop();
                        }),
                );
        }
        RecorderPhase::Processing => {
            pill = pill
                .child(rune::icon(&phosphor::WAVEFORM, 15.).color(t.blue))
                .children(away_title)
                .child(
                    text("Transcribing & extracting notes…")
                        .font(TextStyle::new(12.5, 400.).family(Family::Sans))
                        .color(t.muted),
                )
                .child(
                    pill_icon_circle(
                        "recorder-dismiss-btn",
                        "Cancel processing",
                        &phosphor::X,
                        false,
                        false,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.recorder_dismiss();
                    }),
                );
        }
        RecorderPhase::Done => {
            let green = rune::color::oklch(0.62, 0.14, 148.);
            pill = pill
                .child(rune::icon(&phosphor::CHECK, 14.).color(green))
                .children(away_title)
                .child(
                    text("Saved")
                        .font(TextStyle::new(12.5, 500.).family(Family::Sans))
                        .color(t.muted),
                )
                .child(
                    pill_text_button("recorder-transcript-btn", "Transcript", drawer_open_here, t)
                        .on_press_tx(|s: &mut State, tx| {
                            tx.instant();
                            s.toggle_transcript_sheet();
                        }),
                )
                .child(
                    pill_text_button("recorder-again-btn", "Record", false, t).on_press_tx(
                        |s: &mut State, tx| {
                            tx.instant();
                            s.recorder_start();
                        },
                    ),
                )
                .child(
                    pill_icon_circle(
                        "recorder-dismiss-btn",
                        "Dismiss recorder",
                        &phosphor::X,
                        false,
                        false,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.recorder_dismiss();
                    }),
                );
        }
    }

    let error_banner = s.recorder.error.as_ref().map(|msg| {
        row()
            .key("recorder-error-pill")
            .px(10.)
            .py(5.)
            .gap(8.)
            .radius(8.)
            .fill(t.menu)
            .border(1., t.error.alpha(0.5))
            .center_y()
            .child(
                text(msg)
                    .font(TextStyle::new(12., 400.).family(Family::Sans))
                    .color(t.error),
            )
            .child(
                pill_icon_circle(
                    "recorder-err-close",
                    "Dismiss error",
                    &phosphor::X,
                    false,
                    false,
                    t,
                )
                .size(20., 20.)
                .on_press_tx(|s: &mut State, tx| {
                    tx.instant();
                    s.recorder.error = None;
                }),
            )
    });

    // Centered horizontally over the editor pane; never shifted when Transcript sheet opens.
    Some(
        col()
            .key("recorder-hud-layer")
            .pin(Some(sidebar_width), None, Some(right_inset), Some(18.))
            .center()
            .gap(8.)
            .children(error_banner)
            .child(pill),
    )
}
