use crate::state::{Modal, State};
use rune::Tx;
use std::time::Duration;

pub const GRACE: f64 = 0.12;
pub const TOP_TRIGGER: f32 = 24.;
pub const LEFT_TRIGGER: f32 = 18.;
pub const ACTIONS_TRIGGER_W: f32 = 88.;
pub const ACTIONS_TRIGGER_H: f32 = 64.;
const ACTIONS_KEEP_W: f32 = 128.;

#[derive(Default)]
pub struct FocusMode {
    pub enabled: bool,
    pub tabs_visible: bool,
    pub actions_visible: bool,
    pub sidebar_visible: bool,
    pub tabs_keyboard_open: bool,
    pub actions_keyboard_open: bool,
    pub sidebar_keyboard_open: bool,
    tabs_hover: bool,
    actions_hover: bool,
    sidebar_hover: bool,
    pointer_in_tabs: bool,
    pointer_in_actions: bool,
    pointer_in_left: bool,
    last_pointer: Option<(f32, f32)>,
    last_window_width: f32,
    tabs_leave_since: Option<f64>,
    actions_leave_since: Option<f64>,
    sidebar_leave_since: Option<f64>,
    suppress_tabs_until_leave: bool,
    suppress_actions_until_leave: bool,
    suppress_sidebar_until_leave: bool,
}

impl FocusMode {
    pub fn has_reveal(&self) -> bool {
        self.tabs_visible || self.actions_visible || self.sidebar_visible
    }
}

fn in_actions_trigger(x: f32, y: f32, window_width: f32) -> bool {
    window_width > 0. && x >= (window_width - ACTIONS_TRIGGER_W).max(0.) && y <= ACTIONS_TRIGGER_H
}

fn in_tabs_trigger(x: f32, y: f32, window_width: f32) -> bool {
    y <= TOP_TRIGGER && !in_actions_trigger(x, y, window_width)
}

fn in_left_trigger(x: f32, y: f32) -> bool {
    x <= LEFT_TRIGGER && y >= crate::ui::CHROME_EDGE
}

impl State {
    pub fn set_focus_mode(&mut self, enabled: bool) {
        if self.focus_mode.enabled == enabled {
            return;
        }
        self.close_sidebar_reveal();
        if matches!(self.modal, Some(Modal::PageActions | Modal::Appearance)) {
            self.modal = None;
            self.page_appearance = Default::default();
        }
        self.presence_open = None;
        let last = self.focus_mode.last_pointer;
        let window_width = self.focus_mode.last_window_width;
        if enabled {
            self.comments.open = false;
            self.history.open = false;
            let suppress_tabs = last.is_some_and(|(x, y)| in_tabs_trigger(x, y, window_width));
            let suppress_actions =
                last.is_some_and(|(x, y)| in_actions_trigger(x, y, window_width));
            let suppress_left = last.is_some_and(|(x, y)| in_left_trigger(x, y));
            self.focus_mode = FocusMode {
                enabled: true,
                last_pointer: last,
                last_window_width: window_width,
                suppress_tabs_until_leave: suppress_tabs,
                suppress_actions_until_leave: suppress_actions,
                suppress_sidebar_until_leave: suppress_left,
                ..Default::default()
            };
        } else {
            self.focus_mode = FocusMode {
                enabled: false,
                last_pointer: last,
                last_window_width: window_width,
                ..Default::default()
            };
        }
    }

    pub fn toggle_focus_mode(&mut self) {
        self.set_focus_mode(!self.focus_mode.enabled);
    }

    pub fn close_focus_reveals(&mut self) {
        self.focus_mode.tabs_visible = false;
        self.focus_mode.actions_visible = false;
        self.focus_mode.sidebar_visible = false;
        self.focus_mode.tabs_keyboard_open = false;
        self.focus_mode.actions_keyboard_open = false;
        self.focus_mode.sidebar_keyboard_open = false;
        self.focus_mode.tabs_hover = false;
        self.focus_mode.actions_hover = false;
        self.focus_mode.sidebar_hover = false;
        self.focus_mode.tabs_leave_since = None;
        self.focus_mode.actions_leave_since = None;
        self.focus_mode.sidebar_leave_since = None;
    }

    pub fn dismiss_focus_reveal_by_key(&mut self) {
        let last = self.focus_mode.last_pointer;
        let window_width = self.focus_mode.last_window_width;
        let suppress_tabs = last.is_some_and(|(x, y)| in_tabs_trigger(x, y, window_width));
        let suppress_actions = last.is_some_and(|(x, y)| in_actions_trigger(x, y, window_width));
        let suppress_left = last.is_some_and(|(x, y)| in_left_trigger(x, y));
        self.close_focus_reveals();
        self.focus_mode.suppress_tabs_until_leave = suppress_tabs;
        self.focus_mode.suppress_actions_until_leave = suppress_actions;
        self.focus_mode.suppress_sidebar_until_leave = suppress_left;
    }

    pub fn open_focus_tabs_for_keyboard(&mut self) {
        if self.focus_mode.enabled {
            self.focus_mode.tabs_visible = true;
            self.focus_mode.tabs_keyboard_open = true;
            self.focus_mode.tabs_leave_since = None;
            self.focus_mode.suppress_tabs_until_leave = false;
        }
    }

    pub fn open_focus_actions_for_keyboard(&mut self) {
        if self.focus_mode.enabled {
            self.focus_mode.actions_visible = true;
            self.focus_mode.actions_keyboard_open = true;
            self.focus_mode.actions_leave_since = None;
            self.focus_mode.suppress_actions_until_leave = false;
        }
    }

    pub fn open_focus_sidebar_for_keyboard(&mut self) {
        if self.focus_mode.enabled {
            self.focus_mode.sidebar_visible = true;
            self.focus_mode.sidebar_keyboard_open = true;
            self.focus_mode.sidebar_leave_since = None;
            self.focus_mode.suppress_sidebar_until_leave = false;
        }
    }

    pub fn focus_actions_protected(&self) -> bool {
        matches!(self.modal, Some(Modal::PageActions | Modal::Appearance))
            || self.presence_open.is_some()
            || self.recorder.conflict_open
            || self
                .page_icon_picker
                .as_ref()
                .is_some_and(|picker| picker.anchor == "page-actions")
            || self
                .page_cover
                .editor
                .as_ref()
                .is_some_and(|editor| editor.anchor == "page-actions")
    }

    pub fn focus_sidebar_protected(&self) -> bool {
        self.sidebar_page_menu.is_some()
            || self.sidebar_section_menu.is_some()
            || matches!(self.modal, Some(Modal::Workspace | Modal::Search))
            || self
                .page_icon_picker
                .as_ref()
                .is_some_and(|picker| picker.anchor != "page-actions")
    }

    pub fn focus_tabs_hover(&mut self, inside: bool, tx: &mut Tx) {
        if !self.focus_mode.enabled {
            return;
        }
        self.focus_mode.tabs_hover = inside;
        if inside {
            self.focus_mode.tabs_leave_since = None;
            tx.live_only();
        } else {
            self.focus_mode.pointer_in_tabs = false;
            if self.focus_mode.tabs_visible {
                tx.wake_after(Duration::ZERO);
            }
            tx.live_only();
        }
    }

    pub fn focus_actions_hover(&mut self, inside: bool, tx: &mut Tx) {
        if !self.focus_mode.enabled {
            return;
        }
        self.focus_mode.actions_hover = inside;
        if inside {
            self.focus_mode.actions_leave_since = None;
            tx.live_only();
        } else {
            self.focus_mode.pointer_in_actions = false;
            if self.focus_mode.actions_visible {
                tx.wake_after(Duration::ZERO);
            }
            tx.live_only();
        }
    }

    pub fn focus_sidebar_hover(&mut self, inside: bool, tx: &mut Tx) {
        if !self.focus_mode.enabled {
            return;
        }
        self.focus_mode.sidebar_hover = inside;
        if inside {
            self.focus_mode.sidebar_leave_since = None;
            tx.live_only();
        } else {
            self.focus_mode.pointer_in_left = false;
            if self.focus_mode.sidebar_visible {
                tx.wake_after(Duration::ZERO);
            }
            tx.live_only();
        }
    }

    pub fn focus_pointer_move(
        &mut self,
        x: f32,
        y: f32,
        sidebar_width: f32,
        window_width: f32,
        tx: &mut Tx,
    ) -> bool {
        self.focus_mode.last_pointer = Some((x, y));
        self.focus_mode.last_window_width = window_width;
        if !self.focus_mode.enabled {
            return false;
        }
        let tabs_trigger = in_tabs_trigger(x, y, window_width);
        let tabs_bounds = y <= crate::ui::CHROME_EDGE;
        let actions_trigger = in_actions_trigger(x, y, window_width);
        let actions_bounds = window_width > 0.
            && x >= (window_width - ACTIONS_KEEP_W).max(0.)
            && y <= ACTIONS_TRIGGER_H;
        let left_trigger = in_left_trigger(x, y);
        let sidebar_bounds = x <= sidebar_width;

        if !tabs_trigger {
            self.focus_mode.suppress_tabs_until_leave = false;
        }
        if !actions_trigger {
            self.focus_mode.suppress_actions_until_leave = false;
        }
        if !left_trigger {
            self.focus_mode.suppress_sidebar_until_leave = false;
        }

        let tabs_was_visible = self.focus_mode.tabs_visible;
        let actions_was_visible = self.focus_mode.actions_visible;
        let sidebar_was_visible = self.focus_mode.sidebar_visible;
        let actions_protected = self.focus_actions_protected();
        let sidebar_protected = self.focus_sidebar_protected();

        self.focus_mode.pointer_in_tabs = if tabs_was_visible {
            tabs_bounds
        } else {
            tabs_trigger
        };
        self.focus_mode.pointer_in_actions = if actions_was_visible {
            actions_bounds
        } else {
            actions_trigger
        };
        self.focus_mode.pointer_in_left = if sidebar_was_visible {
            sidebar_bounds
        } else {
            left_trigger
        };

        let mut changed = false;

        if tabs_trigger
            && !self.focus_mode.suppress_tabs_until_leave
            && !(sidebar_was_visible && sidebar_bounds)
            && !(actions_was_visible && actions_bounds)
        {
            if !self.focus_mode.tabs_visible {
                self.focus_mode.tabs_visible = true;
                self.focus_mode.pointer_in_tabs = true;
                changed = true;
                if self.focus_mode.sidebar_visible && !sidebar_protected {
                    self.focus_mode.sidebar_visible = false;
                    self.focus_mode.sidebar_hover = false;
                    self.focus_mode.sidebar_keyboard_open = false;
                    self.focus_mode.sidebar_leave_since = None;
                }
                if self.focus_mode.actions_visible && !actions_protected {
                    self.focus_mode.actions_visible = false;
                    self.focus_mode.actions_hover = false;
                    self.focus_mode.actions_keyboard_open = false;
                    self.focus_mode.actions_leave_since = None;
                }
            }
            self.focus_mode.tabs_leave_since = None;
        }

        if actions_trigger
            && !self.focus_mode.suppress_actions_until_leave
            && !(tabs_was_visible && tabs_bounds)
            && !(sidebar_was_visible && sidebar_bounds)
        {
            if !self.focus_mode.actions_visible {
                self.focus_mode.actions_visible = true;
                self.focus_mode.pointer_in_actions = true;
                changed = true;
                if self.focus_mode.tabs_visible {
                    self.focus_mode.tabs_visible = false;
                    self.focus_mode.tabs_hover = false;
                    self.focus_mode.tabs_keyboard_open = false;
                    self.focus_mode.tabs_leave_since = None;
                }
                if self.focus_mode.sidebar_visible && !sidebar_protected {
                    self.focus_mode.sidebar_visible = false;
                    self.focus_mode.sidebar_hover = false;
                    self.focus_mode.sidebar_keyboard_open = false;
                    self.focus_mode.sidebar_leave_since = None;
                }
            }
            self.focus_mode.actions_leave_since = None;
        }

        if left_trigger
            && !self.focus_mode.suppress_sidebar_until_leave
            && !(self.focus_mode.tabs_visible && tabs_bounds)
        {
            if !self.focus_mode.sidebar_visible {
                self.focus_mode.sidebar_visible = true;
                self.focus_mode.pointer_in_left = true;
                changed = true;
                if self.focus_mode.tabs_visible {
                    self.focus_mode.tabs_visible = false;
                    self.focus_mode.tabs_hover = false;
                    self.focus_mode.tabs_keyboard_open = false;
                    self.focus_mode.tabs_leave_since = None;
                }
                if self.focus_mode.actions_visible && !actions_protected {
                    self.focus_mode.actions_visible = false;
                    self.focus_mode.actions_hover = false;
                    self.focus_mode.actions_keyboard_open = false;
                    self.focus_mode.actions_leave_since = None;
                }
            }
            self.focus_mode.sidebar_leave_since = None;
        }

        if self.focus_mode.tabs_visible
            && !self.focus_mode.pointer_in_tabs
            && !self.focus_mode.tabs_hover
            && !self.focus_mode.tabs_keyboard_open
        {
            tx.wake_after(Duration::ZERO);
        }
        if self.focus_mode.actions_visible
            && !self.focus_mode.pointer_in_actions
            && !self.focus_mode.actions_hover
            && !self.focus_mode.actions_keyboard_open
        {
            tx.wake_after(Duration::ZERO);
        }
        if self.focus_mode.sidebar_visible
            && !self.focus_mode.pointer_in_left
            && !self.focus_mode.sidebar_hover
            && !self.focus_mode.sidebar_keyboard_open
        {
            tx.wake_after(Duration::ZERO);
        }

        changed
    }
}

pub fn poll(s: &mut State, time: f64, tx: &mut Tx) -> bool {
    if !s.focus_mode.enabled {
        if s.focus_mode.has_reveal() {
            s.close_focus_reveals();
            return true;
        }
        return false;
    }
    let mut changed = false;

    if s.focus_mode.tabs_visible {
        let active = s.focus_mode.pointer_in_tabs
            || s.focus_mode.tabs_hover
            || s.focus_mode.tabs_keyboard_open;
        if active {
            s.focus_mode.tabs_leave_since = None;
        } else {
            let since = *s.focus_mode.tabs_leave_since.get_or_insert(time);
            let remaining = GRACE - (time - since);
            if remaining > 0. {
                tx.wake_after(Duration::from_secs_f64(remaining));
            } else {
                s.focus_mode.tabs_visible = false;
                s.focus_mode.tabs_hover = false;
                s.focus_mode.tabs_keyboard_open = false;
                s.focus_mode.tabs_leave_since = None;
                tx.animated();
                changed = true;
            }
        }
    }

    if s.focus_mode.actions_visible {
        let protected = s.focus_actions_protected();
        let active = s.focus_mode.pointer_in_actions
            || s.focus_mode.actions_hover
            || s.focus_mode.actions_keyboard_open
            || protected;
        if active {
            s.focus_mode.actions_leave_since = None;
            if protected {
                tx.wake_after(Duration::from_secs_f64(GRACE));
            }
        } else {
            let since = *s.focus_mode.actions_leave_since.get_or_insert(time);
            let remaining = GRACE - (time - since);
            if remaining > 0. {
                tx.wake_after(Duration::from_secs_f64(remaining));
            } else {
                s.focus_mode.actions_visible = false;
                s.focus_mode.actions_hover = false;
                s.focus_mode.actions_keyboard_open = false;
                s.focus_mode.actions_leave_since = None;
                tx.animated();
                changed = true;
            }
        }
    }

    if s.focus_mode.sidebar_visible {
        let protected = s.focus_sidebar_protected();
        let active = s.focus_mode.pointer_in_left
            || s.focus_mode.sidebar_hover
            || s.focus_mode.sidebar_keyboard_open
            || protected;
        if active {
            s.focus_mode.sidebar_leave_since = None;
            if protected {
                tx.wake_after(Duration::from_secs_f64(GRACE));
            }
        } else {
            let since = *s.focus_mode.sidebar_leave_since.get_or_insert(time);
            let remaining = GRACE - (time - since);
            if remaining > 0. {
                tx.wake_after(Duration::from_secs_f64(remaining));
            } else {
                s.focus_mode.sidebar_visible = false;
                s.focus_mode.sidebar_hover = false;
                s.focus_mode.sidebar_keyboard_open = false;
                s.focus_mode.sidebar_leave_since = None;
                tx.animated();
                changed = true;
            }
        }
    }

    changed
}
