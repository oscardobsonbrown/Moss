use crate::{emoji_catalog, state::State};
use rune::TextEdit;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageIconTab {
    #[default]
    Emoji,
    Custom,
}

pub struct PageIconPicker {
    pub page_id: String,
    pub generation: u64,
    pub expected_icon: String,
    pub anchor: String,
    pub tab: PageIconTab,
    pub selected: usize,
    pub category: Option<&'static str>,
    pub page: usize,
    pub loading: bool,
    pub custom_icons: Vec<String>,
    pub error: Option<String>,
}
impl State {
    pub(crate) fn collect_custom_icon_assets(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for icon in &self.recent_page_icons {
            if let Some(asset) = moss_core::custom_icon_asset(icon) {
                if seen.insert(asset.to_owned()) {
                    out.push(asset.to_owned());
                }
            }
        }
        if let Ok(stored) = self.store.list_custom_icon_assets(&self.workspace.id, 24) {
            for asset in stored {
                if seen.insert(asset.clone()) {
                    out.push(asset);
                }
            }
        }
        out.truncate(24);
        out
    }

    pub fn open_page_icon_picker(&mut self, page_id: &str, anchor: &str) {
        self.open_page_icon_picker_with_options(page_id, anchor, false);
    }

    pub fn open_page_icon_picker_keeping_menu(&mut self, page_id: &str, anchor: &str) {
        self.open_page_icon_picker_with_options(page_id, anchor, true);
    }

    fn open_page_icon_picker_with_options(
        &mut self,
        page_id: &str,
        anchor: &str,
        keep_sidebar_menu: bool,
    ) {
        if self
            .page_icon_picker
            .as_ref()
            .is_some_and(|picker| picker.error.is_some())
        {
            return;
        }
        let page = match self.store.get_page(page_id) {
            Ok(Some(page))
                if page.workspace_id == self.workspace.id && page.deleted_at.is_none() =>
            {
                page
            }
            Ok(_) => {
                self.error = Some("Page was not found.".into());
                return;
            }
            Err(error) => {
                self.error = Some(format!("Page icon is not loaded: {error}"));
                return;
            }
        };
        let generation = self.page_cover.next_generation();
        let custom_icons = self.collect_custom_icon_assets();
        self.page_icon_search = TextEdit::new("");
        self.page_icon_search.focused = true;
        if !keep_sidebar_menu {
            self.sidebar_page_menu = None;
        }
        self.page_icon_picker = Some(PageIconPicker {
            page_id: page.id,
            generation,
            expected_icon: page.icon,
            anchor: anchor.into(),
            tab: PageIconTab::Emoji,
            selected: 0,
            category: None,
            page: 0,
            loading: false,
            custom_icons,
            error: None,
        });
    }
    pub fn set_page_icon_tab(&mut self, tab: PageIconTab) {
        if let Some(picker) = &mut self.page_icon_picker {
            picker.tab = tab;
            picker.error = None;
            self.page_icon_search.focused = tab == PageIconTab::Emoji;
        }
    }
    pub fn upload_page_icon(&mut self, page_id: &str, generation: u64, path: PathBuf) {
        let Some(picker) = self.page_icon_picker.as_ref() else {
            return;
        };
        if picker.page_id != page_id || picker.generation != generation || picker.loading {
            return;
        }
        let expected_icon = picker.expected_icon.clone();
        if let Err(error) = self.spawn_page_icon_upload(page_id, generation, expected_icon, path) {
            if let Some(picker) = &mut self.page_icon_picker {
                picker.error = Some(error);
            }
        } else if let Some(picker) = &mut self.page_icon_picker {
            picker.loading = true;
            picker.error = None;
        }
    }
    pub fn dismiss_page_icon_picker(&mut self) {
        if self
            .page_icon_picker
            .as_ref()
            .is_some_and(|picker| picker.error.is_none())
        {
            self.page_icon_picker = None;
        }
    }
    pub fn reload_page_icon_picker(&mut self) {
        let Some(picker) = self.page_icon_picker.as_ref() else {
            return;
        };
        match self.store.get_page(&picker.page_id) {
            Ok(Some(page))
                if page.workspace_id == self.workspace.id && page.deleted_at.is_none() =>
            {
                let picker = self.page_icon_picker.as_mut().unwrap();
                picker.expected_icon = page.icon;
                picker.loading = false;
                picker.error = None;
            }
            Ok(_) => {
                self.page_icon_picker.as_mut().unwrap().error = Some("Page was not found.".into())
            }
            Err(error) => {
                self.page_icon_picker.as_mut().unwrap().error =
                    Some(format!("Page icon is not loaded: {error}"))
            }
        }
    }
    pub fn choose_page_icon(&mut self, icon: &str) {
        let Some(picker) = self.page_icon_picker.as_ref() else {
            return;
        };
        let result = self.store.set_page_icon_if_unchanged(
            &self.workspace.id,
            &picker.page_id,
            &picker.expected_icon,
            icon,
        );
        match result {
            Ok(page) => {
                if !icon.is_empty() {
                    self.recent_page_icons.retain(|item| item != icon);
                    self.recent_page_icons.insert(0, icon.into());
                    self.recent_page_icons.truncate(12);
                }
                self.page_icon_picker = None;
                self.propagate_page_icon(page);
            }
            Err(error) => {
                if let Some(picker) = &mut self.page_icon_picker {
                    picker.loading = false;
                    picker.error = Some(format!("Page icon is not saved: {error}"));
                }
            }
        }
    }
    pub fn choose_random_page_icon(&mut self) {
        let all = emoji_catalog::matches("", None);
        if all.is_empty() {
            return;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        self.choose_page_icon(all[seed % all.len()].glyph);
    }
    pub fn submit_page_icon_search(&mut self) {
        let Some(picker) = self.page_icon_picker.as_ref() else {
            return;
        };
        let results = emoji_catalog::matches(&self.page_icon_search.text, picker.category);
        if let Some(item) = self.page_icon_picker.as_ref().and_then(|picker| {
            results.get(picker.page * emoji_catalog::PAGE_SIZE + picker.selected)
        }) {
            self.choose_page_icon(item.glyph);
        }
    }
}

#[cfg(test)]
#[path = "page_personalization_tests.rs"]
mod tests;
