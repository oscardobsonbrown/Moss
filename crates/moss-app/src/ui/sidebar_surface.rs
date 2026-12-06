use super::{CHROME_EDGE, COLLAPSED_SIDEBAR_WIDTH, theme::Theme};
use crate::state::State;
use rune::*;

pub fn view(s: &State, cx: &Cx<State>, t: Theme, width: f32) -> Option<El> {
    if s.focus_mode.enabled {
        if !s.focus_mode.sidebar_visible {
            return None;
        }
        let insets = cx.chrome_insets();
        let header = row()
            .key("focus-sidebar-header")
            .w_full()
            .h(CHROME_EDGE)
            .pl(insets.leading + 8.)
            .pr(8.)
            .window_drag()
            .center_y()
            .child(el().grow(1.))
            .child(super::shell::compose_button("focus-sidebar-compose", t));
        let surface = col()
            .key("sidebar-surface")
            .pin(Some(0.), Some(0.), None, Some(0.))
            .w(width)
            .min_h(0.)
            .fill(t.sidebar)
            .box_shadow(Shadow {
                x: 4.,
                y: 0.,
                blur: 20.,
                color: Color::BLACK.alpha(if t.dark { 0.36 } else { 0.10 }),
                ..Shadow::default()
            })
            .transition(super::motion::chrome_slide(Edge::Leading))
            .on_hover_change(|s: &mut State, inside, tx| {
                s.focus_sidebar_hover(inside, tx);
            })
            .on_press_tx(|_: &mut State, tx| tx.live_only())
            .on_key(|s: &mut State, event, tx| {
                if event.key == Key::Escape {
                    if s.focus_mode.enabled
                        && s.focus_mode.sidebar_visible
                        && s.sidebar_page_menu.is_none()
                        && s.sidebar_section_menu.is_none()
                        && s.page_icon_picker.is_none()
                        && s.modal.is_none()
                    {
                        s.dismiss_focus_reveal_by_key();
                        tx.instant();
                        return true;
                    }
                } else if s.focus_mode.enabled && s.focus_mode.sidebar_visible {
                    s.open_focus_sidebar_for_keyboard();
                }
                false
            })
            .child(header)
            .child(super::shell::sidebar(s, t, width).grow(1.).min_h(0.))
            .child(
                el().w(1.)
                    .h_full()
                    .pin(None, Some(0.), Some(0.), Some(0.))
                    .fill(t.line)
                    .inert(),
            );
        return Some(if s.focus_mode.sidebar_keyboard_open {
            surface.modal(true, |s: &mut State| s.dismiss_focus_reveal_by_key())
        } else {
            surface
        });
    }

    let compact = s.sidebar_compact();
    let surface = col()
        .key("sidebar-surface")
        .pin(Some(0.), Some(CHROME_EDGE), None, Some(0.))
        .w(if compact {
            COLLAPSED_SIDEBAR_WIDTH
        } else {
            width
        })
        .min_h(0.)
        .motion(super::motion::SIDEBAR)
        .fill(t.sidebar)
        .clip_corners([0., 0., 0., 0.])
        .on_hover_change(|s: &mut State, inside, tx| {
            s.sidebar_reveal_hover(inside, tx);
            if inside && s.sidebar_collapsed() {
                tx.animated();
            }
        })
        .on_key(|s: &mut State, event, tx| {
            if event.key == Key::Escape {
                if s.sidebar_collapsed()
                    && s.sidebar_reveal.visible
                    && s.sidebar_page_menu.is_none()
                    && s.sidebar_section_menu.is_none()
                    && s.page_icon_picker.is_none()
                    && s.modal.is_none()
                {
                    s.dismiss_sidebar_reveal_by_key();
                    tx.instant();
                    return true;
                }
            } else if s.sidebar_collapsed() && s.sidebar_reveal.visible {
                s.open_sidebar_reveal_for_keyboard();
            }
            false
        })
        .child(super::shell::sidebar(s, t, width));
    Some(if s.sidebar_reveal.keyboard_open {
        surface.modal(true, |s: &mut State| s.dismiss_sidebar_reveal_by_key())
    } else {
        surface
    })
}
