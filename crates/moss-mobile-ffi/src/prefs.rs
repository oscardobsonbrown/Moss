use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomSection {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub page_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalPerson {
    pub id: String,
    pub name: String,
    pub email: String,
    pub role: String,
    pub color: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DatabaseTemplate {
    pub id: String,
    pub database_id: String,
    pub name: String,
    pub icon: String,
    pub values: BTreeMap<String, Value>,
    pub body_blocks: Vec<TemplateBlock>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TemplateBlock {
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalAutomation {
    pub id: String,
    pub database_id: String,
    pub name: String,
    pub trigger: String,
    pub action: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MobilePrefs {
    pub active_workspace_id: Option<String>,
    pub theme: String, // "system" | "light" | "dark"
    pub start_week_on_monday: bool,
    pub reminder_notifications: bool,
    pub comment_notifications: bool,
    pub favorites: BTreeMap<String, Vec<String>>,
    pub recents: BTreeMap<String, Vec<String>>,
    /// Keyed by "<workspace_id>:<section_key>", value None = All, Some(n) = 5|10|15|20
    pub section_limits: BTreeMap<String, Option<usize>>,
    pub collapsed_sections: BTreeSet<String>,
    /// Keyed by "<workspace_id>:<section_key>" — hides section from Home without deleting pages.
    pub hidden_sections: BTreeSet<String>,
    pub custom_sections: Vec<CustomSection>,
    pub locked_pages: BTreeSet<String>,
    pub people: Vec<LocalPerson>,
    pub templates: Vec<DatabaseTemplate>,
    pub automations: Vec<LocalAutomation>,
}

impl Default for MobilePrefs {
    fn default() -> Self {
        Self {
            active_workspace_id: None,
            theme: "system".into(),
            start_week_on_monday: true,
            reminder_notifications: true,
            comment_notifications: true,
            favorites: BTreeMap::new(),
            recents: BTreeMap::new(),
            section_limits: BTreeMap::new(),
            collapsed_sections: BTreeSet::new(),
            hidden_sections: BTreeSet::new(),
            custom_sections: Vec::new(),
            locked_pages: BTreeSet::new(),
            people: vec![
                LocalPerson {
                    id: "person-owner".into(),
                    name: "Oscar".into(),
                    email: "oscar@local".into(),
                    role: "Owner".into(),
                    color: "blue".into(),
                },
                LocalPerson {
                    id: "person-alex".into(),
                    name: "Alex Chen".into(),
                    email: "alex@local".into(),
                    role: "Design".into(),
                    color: "purple".into(),
                },
                LocalPerson {
                    id: "person-maya".into(),
                    name: "Maya Patel".into(),
                    email: "maya@local".into(),
                    role: "Engineering".into(),
                    color: "green".into(),
                },
            ],
            templates: Vec::new(),
            automations: Vec::new(),
        }
    }
}

impl MobilePrefs {
    pub fn file_path(data_dir: &Path) -> PathBuf {
        data_dir.join("mobile_prefs.json")
    }

    pub fn load(data_dir: &Path) -> Self {
        let path = Self::file_path(data_dir);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let path = Self::file_path(data_dir);
        let tmp = data_dir.join("mobile_prefs.json.tmp");
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn record_visit(&mut self, workspace_id: &str, page_id: &str) {
        let list = self.recents.entry(workspace_id.to_owned()).or_default();
        list.retain(|id| id != page_id);
        list.insert(0, page_id.to_owned());
        if list.len() > 25 {
            list.truncate(25);
        }
    }

    pub fn toggle_favorite(&mut self, workspace_id: &str, page_id: &str) -> bool {
        let list = self.favorites.entry(workspace_id.to_owned()).or_default();
        if let Some(pos) = list.iter().position(|id| id == page_id) {
            list.remove(pos);
            false
        } else {
            list.push(page_id.to_owned());
            true
        }
    }

    pub fn is_favorite(&self, workspace_id: &str, page_id: &str) -> bool {
        self.favorites
            .get(workspace_id)
            .is_some_and(|list| list.iter().any(|id| id == page_id))
    }

    pub fn section_limit(&self, workspace_id: &str, section: &str) -> Option<usize> {
        let key = format!("{workspace_id}:{section}");
        self.section_limits.get(&key).copied().unwrap_or(Some(10))
    }

    pub fn set_section_limit(&mut self, workspace_id: &str, section: &str, limit: Option<usize>) {
        let key = format!("{workspace_id}:{section}");
        self.section_limits.insert(key, limit);
    }

    pub fn set_section_hidden(&mut self, workspace_id: &str, section: &str, hidden: bool) {
        let key = format!("{workspace_id}:{section}");
        if hidden {
            self.hidden_sections.insert(key);
        } else {
            self.hidden_sections.remove(&key);
        }
    }

    pub fn hidden_sections_for(&self, workspace_id: &str) -> Vec<String> {
        let prefix = format!("{workspace_id}:");
        self.hidden_sections
            .iter()
            .filter_map(|k| k.strip_prefix(&prefix).map(ToOwned::to_owned))
            .collect()
    }

    pub fn remove_page_refs(&mut self, page_id: &str) {
        for list in self.favorites.values_mut() {
            list.retain(|id| id != page_id);
        }
        for list in self.recents.values_mut() {
            list.retain(|id| id != page_id);
        }
        for section in &mut self.custom_sections {
            section.page_ids.retain(|id| id != page_id);
        }
        self.locked_pages.remove(page_id);
    }
}
