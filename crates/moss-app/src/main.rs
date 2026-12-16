mod advanced_properties;
mod archive_transfer;
mod block_commands;
mod board_interaction;
mod board_view;
mod calendar_view;
mod caret;
mod chart_view;
mod child_pages;
mod comments;
mod computed_refresh;
mod dashboard_view;
mod database_properties;
mod database_views;
mod drafts;
mod editor_clipboard;
mod editor_commands;
mod editor_drag;
#[cfg(test)]
mod editor_lists_paste_tests;
mod editor_selection;
mod editor_undo;
mod emoji_catalog;
#[cfg(test)]
mod feature_perf_bench;
mod filter_builder;
mod focus_mode;
mod fonts;
mod graph_block;
mod history;
mod inline_links;
mod live_quotes;
mod local_service;
mod map_block;
mod map_clusters;
mod map_interaction;
mod map_view;
mod page_appearance;
mod page_blocks;
mod page_covers;
mod page_creation;
mod page_open;
mod page_personalization;
mod place_property;
mod property_controls;
mod record_open;
mod recorder;
mod records;
mod relation_titles;
mod rich_text;
mod settings;
mod shared_refresh;
mod sidebar_favorites;
mod sidebar_page_menu;
mod sidebar_reveal;
mod sidebar_section_menu;
mod sidebar_sections;
mod sidebar_tree;
mod simple_table;
mod state;
mod sync;
mod table_columns;
mod table_summaries;
mod table_window;
mod text_colors;
mod ui;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod updater;
mod view_management;
mod workspace_windows;
use rune::*;
use state::State;

fn init() -> State {
    State::open(State::data_path(), None).expect("Could not open Moss data")
}
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.editor_selection_key(event, tx) {
        return true;
    }
    if event.key == Key::Escape && s.recorder.conflict_open {
        s.recorder.conflict_open = false;
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.recorder.sheet.open && s.modal.is_none() {
        s.close_transcript_sheet();
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.editor_column_resize.is_some() {
        s.editor_column_resize = None;
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.editor_drag.is_some() {
        s.editor_drag = None;
        s.editor_drag_cancelled = true;
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.sidebar_sections.page_drag.is_some() {
        s.sidebar_sections.page_drag = None;
        s.sidebar_sections.page_drag_cancelled = true;
        s.sidebar_sections.suppress_page_press = true;
        tx.instant();
        return true;
    }
    if event.key == Key::Escape
        && (s.database_views.dashboard.widget_drag.is_some()
            || s.database_views.dashboard.height_drag.is_some())
    {
        s.database_views.dashboard.widget_drag = None;
        s.database_views.dashboard.height_drag = None;
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.graph_block.height_drag.is_some() {
        s.graph_block.height_drag = None;
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.escape_graph_settings() {
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && (s.map_block.height_drag.is_some() || s.map_block.drag.is_some())
    {
        s.map_block.height_drag = None;
        s.map_block.drag = None;
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.escape_map_settings() {
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.database_views.calendar.schedule.is_some() {
        s.database_views.calendar.schedule = None;
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.place_picker().is_some() {
        s.dismiss_cell_picker();
        tx.instant();
        return true;
    }
    if event.key == Key::Escape {
        let m = &mut s.database_views.map;
        if m.location_editor || m.source_open {
            return false;
        }
        if !m.search_results.is_empty() || m.search_loading || m.search_error.is_some() {
            m.search_changed();
            tx.instant();
            return true;
        }
    }
    if event.key == Key::Escape && s.database_views.map_cluster.is_some() {
        return false;
    }
    if event.key == Key::Escape && s.page_cover.editor.is_some() {
        s.finish_page_cover();
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.block_commands.is_some() {
        s.dismiss_block_commands();
        tx.instant();
        return true;
    }
    if event.key == Key::Escape
        && (s.database_property_editor.is_some()
            || s.metadata_menu.is_some()
            || s.sidebar_page_menu.is_some()
            || s.page_icon_picker.is_some()
            || s.sidebar_section_menu.is_some())
    {
        return false;
    }
    if event.key == Key::Escape
        && s.focus_mode.enabled
        && s.focus_mode.has_reveal()
        && s.modal.is_none()
        && s.sidebar_page_menu.is_none()
        && s.sidebar_section_menu.is_none()
        && s.page_icon_picker.is_none()
    {
        s.dismiss_focus_reveal_by_key();
        tx.instant();
        return true;
    }
    if event.key == Key::Escape
        && s.sidebar_reveal.visible
        && s.modal.is_none()
        && s.sidebar_page_menu.is_none()
        && s.sidebar_section_menu.is_none()
        && s.page_icon_picker.is_none()
    {
        s.dismiss_sidebar_reveal_by_key();
        tx.instant();
        return true;
    }
    if let Key::Command(c) = event.key {
        match c {
            'z' if tx.focused().is_none() && s.modal.is_none() && s.block_commands.is_none() => {
                let peek = s.record_peek.is_some();
                let is_doc = peek
                    || s.tab()
                        .is_some_and(|t| !t.choosing_type && t.database.is_none());
                if is_doc {
                    let handled = if event.mods.shift {
                        s.editor_redo(peek, Some(tx))
                    } else {
                        s.editor_undo(peek, Some(tx))
                    };
                    if handled {
                        tx.instant();
                        return true;
                    }
                }
            }
            'k' | 'p' => {
                tx.instant();
                s.open_search();
                return true;
            }
            't' => {
                tx.instant();
                s.open_new_tab_search();
                return true;
            }
            'n' => {
                tx.instant();
                s.begin_page(None);
                return true;
            }
            'f' if event.mods.shift => {
                tx.instant();
                s.toggle_focus_mode();
                return true;
            }
            'r' if event.mods.shift => {
                tx.instant();
                s.trigger_page_record();
                return true;
            }
            ',' => {
                tx.instant();
                s.open_settings();
                return true;
            }
            'w' => {
                tx.instant();
                s.modal = None;
                if s.tabs.len() > 1 {
                    s.close_tab(s.active);
                } else if s.flush_current() {
                    tx.close_window();
                }
                return true;
            }
            'q' => {
                if s.flush_current() {
                    if s.recorder.model_download.is_some() {
                        s.cancel_whisper_download();
                    }
                    s.recorder_dismiss();
                    tx.quit();
                }
                return true;
            }
            _ => {}
        }
    }
    if tx.focused().is_none() && s.table_selection_key(event) {
        tx.instant();
        return true;
    }
    if event.key == Key::Escape && s.modal.is_none() {
        tx.instant();
        if s.cell_picker.is_some() {
            s.dismiss_cell_picker();
            return true;
        }
        if s.editing_cell.is_some() {
            s.finish_cell(false);
            return true;
        }
        if s.record_peek.is_some() {
            s.close_peek();
            return true;
        }
    }
    if event.key == Key::Escape && s.modal.is_some() {
        tx.instant();
        if s.modal == Some(state::Modal::Settings) {
            if s.settings.delete_workspace_open {
                s.close_delete_workspace_confirm();
            } else if s.settings.dropdown.is_some() {
                s.dismiss_settings_dropdown();
            } else {
                s.close_settings();
            }
        } else if s.modal == Some(state::Modal::CreateWorkspace) {
            if s.settings.create_workspace_icon_open {
                s.toggle_create_workspace_icon_picker();
            } else {
                s.close_create_workspace();
            }
        } else {
            s.modal = None;
        }
        return true;
    }
    false
}
fn poll(s: &mut State, time: f64, tx: &mut Tx) -> bool {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    let updater = s.updates.poll(tx, s.modal == Some(state::Modal::Settings));
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    let updater = false;
    let sync_changed = sync::poll(s, time, tx);
    let history = history::poll(s, time, tx);
    let recorder = recorder::poll(s, time, tx);
    let records = records::poll(s, time, tx);
    let sidebar = sidebar_reveal::poll(s, time, tx);
    let focus = focus_mode::poll(s, time, tx);
    let sidebar_drag = sidebar_sections::poll(s, time, tx);
    let views = database_views::poll(s, time, tx);
    let graphs = graph_block::poll(s, time, tx);
    let maps = map_block::poll(s, time, tx);
    let covers = page_covers::poll(s, time, tx);
    let archives = archive_transfer::poll(s, time, tx);
    let place = place_property::poll(s, tx);
    let appearance = page_appearance::poll(s, time, tx);
    let quotes = live_quotes::poll(s, time);
    updater
        || sync_changed
        || history
        || recorder
        || records
        || sidebar
        || focus
        || sidebar_drag
        || views
        || graphs
        || maps
        || covers
        || archives
        || appearance
        || place
        || quotes
}
fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some((850., 600.)),
        on_key: Some(key),
        poll: Some(poll),
        setup: Some(|s, wake| {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            s.updates.register(wake.clone());
            s.database_views.map.set_waker(wake.clone());
            s.database_views.dashboard.set_waker(wake.clone());
            s.graph_block.set_waker(wake.clone());
            s.map_block.set_waker(wake.clone());
            s.page_cover.set_waker(wake.clone());
            s.live_quotes.set_waker(wake.clone());
            s.recorder.set_waker(wake.clone());
            if let Ok(mut guard) = s.sync.lock() {
                guard.register_waker(wake.clone());
            }
            s.archive_transfer.set_waker(wake);
        }),
        fonts: fonts::all(),
        families: fonts::FAMILIES,
        ..AppSpec::new("Moss", (1440., 900.), init, ui::view)
    }
}
fn save_before_close(s: &mut State, _: &mut Tx) {
    if s.standby {
        return;
    }
    if s.recorder.model_download.is_some() {
        s.cancel_whisper_download();
    }
    s.recorder_dismiss();
    if s.flush_current() {
        s.discard_all_drafts();
    }
    s.save_preferences();
}

fn running_in_app_bundle() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(bundle) = exe.ancestors().nth(3) else {
        return false;
    };
    bundle.extension().and_then(|ext| ext.to_str()) == Some("app")
        && bundle.join("Contents/Info.plist").is_file()
}

fn main() {
    if !running_in_app_bundle() {
        if let Err(error) = rune::set_app_icon(include_bytes!("../assets/Moss.png").to_vec()) {
            eprintln!("Moss could not load its app icon: {error}");
        }
    }
    rune::prewarm_gpu();
    let path = State::data_path();
    moss_audio::cleanup_stale_wavs(path.join("attachments").join("recordings"));
    #[allow(unused_mut)]
    let mut first = match State::open(path.clone(), None) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Moss could not open its local data: {e}");
            std::process::exit(1)
        }
    };
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    let updater = updater::Updater::start(&path, first.prefs.automatic_updates.unwrap_or(true));
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if let Some(updater) = &updater {
        first.updates.client = Some(updater.client.clone());
    }
    let workspaces = first.workspaces.clone();
    let first_id = first.workspace.id.clone();
    let handles = first.handles.clone();
    let standby_handles = first.standby_handles.clone();
    let shared_preferences = first.shared_preferences.clone();
    let local_service = first.local_service.clone();
    let sync = first.sync.clone();
    if let Ok(mut guard) = sync.lock() {
        guard.start_if_configured(&path, &first.store);
    }
    let mcp_enabled = first.prefs.mcp_enabled;
    let mut app = App::new(spec())
        .init(move || first)
        .titlebar(Titlebar::new(ui::CHROME_EDGE))
        .keep_running()
        .font_smoothing(FontSmoothing::Off)
        .on_focus(|s, focused, _| {
            if s.standby {
                if focused {
                    let target = s
                        .shared_preferences
                        .lock()
                        .ok()
                        .map(|p| p.workspace.clone())
                        .filter(|id| !id.is_empty())
                        .or_else(|| {
                            s.store
                                .list_workspaces()
                                .ok()
                                .and_then(|list| list.into_iter().next().map(|w| w.id))
                        });
                    if let Some(id) = target {
                        let _ = s.bind_workspace(&id);
                    }
                }
                return;
            }
            s.caret.set_window_focused(focused);
            if !focused {
                s.close_sidebar_reveal();
                s.close_focus_reveals();
            }
            if focused {
                s.refresh_pages();
                s.refresh_open_child_pages();
                s.save_preferences();
            }
        })
        .on_close(save_before_close);
    handles
        .lock()
        .unwrap()
        .insert(first_id.clone(), app.handle());
    for workspace in workspaces.into_iter().filter(|w| w.id != first_id) {
        match State::open(path.clone(), Some(&workspace.id)) {
            Ok(mut state) => {
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                if let Some(updater) = &updater {
                    state.updates.client = Some(updater.client.clone());
                }
                state.handles = handles.clone();
                state.standby_handles = standby_handles.clone();
                state.shared_preferences = shared_preferences.clone();
                state.local_service = local_service.clone();
                state.sync = sync.clone();
                let id = workspace.id.clone();
                let secondary = App::new(spec())
                    .init(move || state)
                    .titlebar(Titlebar::new(ui::CHROME_EDGE))
                    .keep_running()
                    .windowless()
                    .font_smoothing(FontSmoothing::Off)
                    .on_focus(|s, focused, _| {
                        if s.standby {
                            return;
                        }
                        s.caret.set_window_focused(focused);
                        if !focused {
                            s.close_sidebar_reveal();
                            s.close_focus_reveals();
                        }
                        if focused {
                            s.refresh_pages();
                            s.refresh_open_child_pages();
                            s.save_preferences();
                        }
                    })
                    .on_close(save_before_close);
                let (handle, _) = app.window(WindowSpec::from_app(id.clone(), secondary));
                handles.lock().unwrap().insert(id, handle);
            }
            Err(e) => eprintln!("Could not prepare workspace {}: {e}", workspace.name),
        }
    }
    for slot in 0..workspace_windows::STANDBY_WINDOW_SLOTS {
        match State::open_standby(
            path.clone(),
            shared_preferences.clone(),
            handles.clone(),
            standby_handles.clone(),
            local_service.clone(),
            sync.clone(),
        ) {
            Ok(mut state) => {
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                if let Some(updater) = &updater {
                    state.updates.client = Some(updater.client.clone());
                }
                let standby = App::new(spec())
                    .init(move || state)
                    .titlebar(Titlebar::new(ui::CHROME_EDGE))
                    .keep_running()
                    .windowless()
                    .font_smoothing(FontSmoothing::Off)
                    .on_focus(|s, focused, _| {
                        if s.standby {
                            return;
                        }
                        s.caret.set_window_focused(focused);
                        if !focused {
                            s.close_sidebar_reveal();
                            s.close_focus_reveals();
                        }
                        if focused {
                            s.refresh_pages();
                            s.refresh_open_child_pages();
                            s.save_preferences();
                        }
                    })
                    .on_close(save_before_close);
                let (handle, _) =
                    app.window(WindowSpec::from_app(format!("standby-{slot}"), standby));
                standby_handles.lock().unwrap().push(handle);
            }
            Err(e) => eprintln!("Could not prepare standby workspace window {slot}: {e}"),
        }
    }
    if mcp_enabled {
        match local_service::start(&path, handles.clone()) {
            Ok(service) => *local_service.lock().unwrap() = Some(service),
            Err(error) => {
                eprintln!("Could not start local agent access: {error}");
                app.handle().update(move |s, _| {
                    s.set_mcp_enabled(false);
                    s.error = Some(format!("Could not start local agent access: {error}"));
                });
            }
        }
    }
    app.run();
    drop(local_service.lock().unwrap().take());
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    drop(updater);
}

#[cfg(test)]
mod tests;
