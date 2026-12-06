//! Shared motion tokens for Moss, following Emil Kowalski's design engineering
//! principles and Moss's motion policy (D10, D43–D45, D107):
//! - Keep UI transitions snappy (< 200 ms) with faster exits than enters and zero bounce.
//! - Anchor popovers to their trigger origin (`scale(0.96)` + opacity, never from `scale(0)`).
//! - Keep centered modals scaling subtly from center (`scale(0.97)` + opacity).
//! - Keep keyboard-triggered actions and database view switches instant (`Tx::instant()`).
//! - Under Reduce Motion, Rune automatically drops scale and travel while keeping opacity fades.

use rune::*;

/// Popovers, dropdowns, menus, and pickers: 150 ms enter, 115 ms exit, zero bounce.
pub const POPOVER: SpringPair = SpringPair::new(Spring::new(0.15, 0.0), Spring::new(0.115, 0.0));

/// Centered modals, dialogs, and peeks: 180 ms enter, 135 ms exit, zero bounce.
pub const MODAL: SpringPair = SpringPair::new(Spring::new(0.18, 0.0), Spring::new(0.135, 0.0));

/// Focus view edge chrome (tabs bar, sidebar drawer): 175 ms enter, 130 ms exit, zero bounce.
pub const CHROME: SpringPair = SpringPair::new(Spring::new(0.175, 0.0), Spring::new(0.13, 0.0));

/// Seamless in-place fade (e.g. borderless Focus view `•••`): 140 ms enter, 105 ms exit.
pub const FADE: SpringPair = SpringPair::new(Spring::new(0.14, 0.0), Spring::new(0.105, 0.0));

/// Collapsed sidebar expand/contract and synchronized icon/label transitions: 170 ms, zero bounce.
pub const SIDEBAR: Spring = Spring::new(0.17, 0.0);

/// Pointer-triggered active tab indicator: 130 ms, zero bounce (content switches instantly).
pub const TAB_INDICATOR: Spring = Spring::new(0.13, 0.0);

/// Table column reorder settle: 160 ms, zero bounce.
pub const REORDER: Spring = Spring::new(0.16, 0.0);

/// Origin-aware popover transition (`scale(0.96)` + `opacity(0)`) anchored at the trigger edge.
pub fn popover(side: Side, align: Align) -> Transition {
    let a = match align {
        Align::Start => 0.0,
        Align::Center => 0.5,
        Align::End => 1.0,
    };
    let anchor = match side {
        Side::Bottom => Vec2::new(a, 0.0),
        Side::Top => Vec2::new(a, 1.0),
        Side::Right => Vec2::new(0.0, a),
        Side::Left => Vec2::new(1.0, a),
    };
    Transition::scale_anchor(0.96, anchor).springs(POPOVER)
}

/// Centered modal dialog transition (`scale(0.97)` + `opacity(0)` from center).
pub fn modal() -> Transition {
    Transition::scale(0.97).springs(MODAL)
}

/// Modal backdrop scrim fade synchronized with [`modal`].
pub fn scrim() -> Transition {
    Transition::opacity().springs(MODAL)
}

/// Focus view edge chrome sliding cleanly from an edge with fade.
pub fn chrome_slide(edge: Edge) -> Transition {
    Transition::move_edge(edge)
        .combined(Transition::opacity())
        .springs(CHROME)
}

/// Pure opacity fade for seamless controls that resolve directly from the background.
pub fn fade() -> Transition {
    Transition::opacity().springs(FADE)
}

/// Floating toast / bottom HUD transition (subtle 8 pt rise + fade, asymmetric exit).
pub fn toast() -> Transition {
    Transition::offset(0., 8.)
        .combined(Transition::opacity())
        .springs(MODAL)
}
