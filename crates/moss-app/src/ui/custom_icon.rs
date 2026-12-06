use super::{phosphor, theme::Theme};
use crate::state::State;
use rune::{Color, El, el};

pub fn render_asset(s: &State, asset: &str, size: f32, radius: f32, t: Theme) -> El {
    if let Some(image) = s.page_cover.images.get(asset) {
        if let Some([w, h]) = image.size() {
            let scale = (size / w.max(1) as f32).max(size / h.max(1) as f32);
            let iw = w as f32 * scale;
            let ih = h as f32 * scale;
            return el()
                .size(size, size)
                .radius(radius)
                .clip_rounded(radius)
                .child(
                    el().absolute((size - iw) / 2., (size - ih) / 2.)
                        .size(iw, ih)
                        .pixels(image.pixels()),
                );
        }
    }
    el().size(size, size)
        .center()
        .child(rune::icon(&phosphor::IMAGES_SQUARE, (size * 0.85).clamp(12., 32.)).color(t.muted))
}

pub fn render(s: &State, icon: &str, size: f32, color: Color, t: Theme) -> El {
    if let Some(asset) = moss_core::custom_icon_asset(icon) {
        return render_asset(s, asset, size, (size * 0.16).clamp(3., 8.), t);
    }
    super::theme::sized_label(icon, size, color)
}

pub fn memo_state(s: &State, icon: &str) -> u8 {
    match moss_core::custom_icon_asset(icon) {
        None => 0,
        Some(asset) => match s.page_cover.images.get(asset) {
            Some(image) if image.size().is_some() => 2,
            Some(_) => 1,
            None => 0,
        },
    }
}

pub fn a11y_label(icon: &str) -> String {
    if moss_core::custom_icon_asset(icon).is_some() {
        "Custom page icon".into()
    } else {
        format!("Page icon {icon}")
    }
}
