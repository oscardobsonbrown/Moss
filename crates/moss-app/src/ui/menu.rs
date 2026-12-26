use super::theme::Theme;
use rune::*;

pub const WIDTH: f32 = 288.;
pub const RADIUS: f32 = 10.;
pub const PADDING: f32 = 5.;
pub const ROW_HEIGHT: f32 = 32.;

pub use super::phosphor::{
    ARROW_CLOCKWISE as RETRY, ARROW_LEFT as BACK, CARET_RIGHT as CHEVRON, CHECK, EYE,
    EYE_SLASH as EYE_OFF, X as CLOSE,
};

pub fn catalog_icon(name: &str, fallback: &'static Icon) -> &'static Icon {
    super::view_icons::catalog_icon(name).unwrap_or(fallback)
}

pub fn surface(key: impl Into<String>, width: f32, t: Theme) -> El {
    col()
        .key(key)
        .w(width)
        .padding(PADDING)
        .gap(1.)
        .fill(t.menu)
        .radius(RADIUS)
        .border(1., t.line)
        .shadow(
            8.,
            28.,
            Color::BLACK.alpha(if t.dark { 0.42 } else { 0.14 }),
        )
}

pub fn section(title: impl Into<String>, first: bool, t: Theme) -> El {
    text(title)
        .font(TextStyle::new(11.5, 500.).family(Family::Sans).lh(16.))
        .color(t.muted)
        .px(8.)
        .pt(if first { 4. } else { 7. })
        .pb(3.)
}

pub fn divider(t: Theme) -> El {
    el().w_full().h(1.).fill(t.line).my(4.)
}

pub fn shortcut(hint: impl Into<String>, t: Theme) -> El {
    text(hint)
        .font(TextStyle::new(11., 400.).family(Family::Mono).lh(16.))
        .color(t.faint)
}

pub fn badge(label: impl Into<String>, t: Theme) -> El {
    let fill = if t.dark {
        Color::WHITE.alpha(0.075)
    } else {
        Color::BLACK.alpha(0.06)
    };
    row().h(18.).px(6.).center().radius(4.).fill(fill).child(
        text(label)
            .font(TextStyle::new(11., 500.).family(Family::Sans).lh(14.))
            .color(t.muted),
    )
}

pub fn footer_meta(lines: &[String], t: Theme) -> El {
    col()
        .w_full()
        .px(8.)
        .pt(5.)
        .pb(4.)
        .gap(2.)
        .children(lines.iter().map(|line| {
            text(line)
                .font(TextStyle::new(11.5, 400.).family(Family::Sans).lh(15.))
                .color(t.faint)
        }))
}

pub fn icon_slot(key: impl Into<String>, icon: El) -> El {
    row().key(key).size(20., 20.).center().child(icon)
}

pub fn row_item(key: impl Into<String>, name: &str, icon: El, t: Theme) -> El {
    let key = key.into();
    row()
        .key(key.clone())
        .w_full()
        .h(ROW_HEIGHT)
        .px(10.)
        .gap(8.)
        .center_y()
        .radius(6.)
        .hover(super::sidebar_actions::row_hover(t))
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .press(super::sidebar_actions::row_press(t))
        .role("button")
        .label(name)
        .focusable(true)
        .child(icon_slot(format!("{key}-icon"), icon))
        .child(
            text(name)
                .key(format!("{key}-label"))
                .font(TextStyle::new(13.5, 400.).family(Family::Sans).lh(19.))
                .color(t.text)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
}

pub fn danger_row_item(key: impl Into<String>, name: &str, icon: &'static Icon, t: Theme) -> El {
    let hover = t.error.alpha(if t.dark { 0.14 } else { 0.08 });
    let press = t.error.alpha(if t.dark { 0.22 } else { 0.14 });
    row_item(
        key,
        name,
        rune::icon(icon, 16.).color(t.error),
        Theme { text: t.error, ..t },
    )
    .hover(hover)
    .press(press)
}

pub fn end(key: impl Into<String>, mark: Option<&'static Icon>, t: Theme) -> El {
    icon_slot(
        key,
        mark.map_or_else(el, |icon| rune::icon(icon, 15.).color(t.muted)),
    )
}

pub fn search_input_row(input: El, t: Theme) -> El {
    el().w_full().px(3.).pt(3.).pb(4.).child(
        el().w_full().child(input).child(
            row()
                .size(28., 30.)
                .center()
                .absolute(0., 0.)
                .child(rune::icon(&super::phosphor::MAGNIFYING_GLASS, 14.).color(t.muted)),
        ),
    )
}
