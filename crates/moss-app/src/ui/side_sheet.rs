use super::theme::Theme;
use rune::*;

pub const DEFAULT_WIDTH: f32 = 368.;

/// Shared full-height right-edge overlay sheet surface used by Transcript and Side Peek.
/// Layers above page and database content without reflowing the sidebar, content pane,
/// or floating bottom controls.
pub fn sheet(
    key: impl Into<String>,
    width: f32,
    top_inset: f32,
    right_inset: f32,
    divider_key: Option<&str>,
    label: impl Into<String>,
    t: Theme,
    children: impl IntoIterator<Item = El>,
) -> El {
    let mut divider = el()
        .w(1.)
        .h_full()
        .pin(Some(0.), Some(0.), None, Some(0.))
        .fill(t.line)
        .inert();
    if let Some(dkey) = divider_key {
        divider = divider.key(dkey);
    }
    col()
        .key(key)
        .instant_changes()
        .opacity_motion(Anim::INSTANT)
        .pin(None, Some(top_inset), Some(right_inset), Some(0.))
        .w(width)
        .fill(t.bg)
        .shadow(
            -6.,
            20.,
            Color::BLACK.alpha(if t.dark { 0.36 } else { 0.08 }),
        )
        .role("complementary")
        .label(label)
        .children(children)
        // Paint the crisp 1 px left border above inner content (e.g. page covers).
        .child(divider)
}
