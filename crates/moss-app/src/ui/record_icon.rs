use super::{custom_icon, icons, theme::Theme};
use crate::state::{State, Tab};
use moss_core::Record;
use rune::*;

pub fn view(s: &State, tab: &Tab, record: &Record, key: impl Into<String>, t: Theme) -> El {
    let custom = tab
        .record_icons
        .get(&record.id)
        .map(String::as_str)
        .unwrap_or("");
    let has_content = tab
        .record_has_content
        .get(&record.id)
        .copied()
        .unwrap_or(false);
    appearance(s, custom, has_content, key, t)
}

pub fn appearance(
    s: &State,
    custom: &str,
    has_content: bool,
    key: impl Into<String>,
    t: Theme,
) -> El {
    let (label, icon) = if custom.is_empty() {
        let icon = if has_content {
            &icons::PAGE_CONTENT
        } else {
            &icons::PAGE_BLANK
        };
        (
            if has_content {
                "Page with content"
            } else {
                "Empty page"
            }
            .to_owned(),
            rune::icon(icon, 16.).color(t.muted),
        )
    } else {
        (
            custom_icon::a11y_label(custom),
            custom_icon::render(s, custom, 16., t.text, t),
        )
    };
    row()
        .key(key)
        .size(16., 16.)
        .center()
        .role("img")
        .label(label)
        .child(icon)
}

pub fn title_button(
    s: &State,
    tab: &Tab,
    record: &Record,
    index: usize,
    key: String,
    prefix: &str,
    t: Theme,
) -> El {
    let title = if record.title.is_empty() {
        "Untitled"
    } else {
        &record.title
    };
    row()
        .key(key)
        .h(30.)
        .px(9.)
        .gap(6.)
        .center_y()
        .radius(4.)
        .hover(t.hover)
        .press(t.selected)
        .role("button")
        .label(title)
        .focusable(true)
        .child(view(
            s,
            tab,
            record,
            format!("record-icon-{prefix}-{index}"),
            t,
        ))
        .child(t.label(title, t.text).min_w(0.).grow(1.).truncate())
        .on_press_tx(move |s: &mut crate::state::State, tx| {
            s.open_record(index);
            tx.instant();
        })
}
