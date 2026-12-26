mod advanced_properties;
mod archive;
pub mod block_rank;
pub mod board;
mod board_copy;
mod board_settings;
pub mod buttons;
mod calculation;
pub mod calendar;
pub mod comments;
pub mod finance_template;
pub mod history;
mod image_blocks;
mod imported_links;
pub mod number_format;
pub mod record_layout;
pub mod recordings;
pub use buttons::{ButtonAction, ButtonConfig, ButtonOutcome};
pub use calculation::calculation_error;
pub use finance_template::LiveQuoteTarget;
pub use number_format::{NumberFormat, NumberFormatSpec, format_number_value};
pub mod chart;
mod child_page_blocks;
pub mod dashboard;
pub mod formula;
pub mod graph;
pub mod map;
pub mod map_block;
pub mod model;
mod navigation;
pub mod page_covers;
mod page_icons;
mod page_titles;
mod previews;
mod properties;
mod property_type_change;
pub use properties::{
    AUTO_OPTION_COLORS, DATE_FORMATS, OPTION_COLORS, PropertyOption, auto_option_color,
    default_status_option_color, is_valid_date_format, is_valid_option_color, option_name,
    property_options, resolved_option_color,
};
pub use property_type_change::{is_type_change_lossy, property_type_convertible};
mod record_icons;
mod record_pages;
mod record_paging;
mod record_snapshots;
mod record_values;
mod record_windows;
mod relations;
pub mod rollup;
mod schema;
mod search;
mod seeds;
pub mod simple_table;
mod store;
mod summaries;
pub mod sync_support;
mod view_config;
mod view_management;
mod view_query;
mod workspace_prefs;

pub use archive::ArchiveError;
pub use model::*;
pub use navigation::{BreadcrumbItem, PageChild, PageChildren, PageCursor, PagePosition};
pub use page_covers::{MAX_IMAGE_BYTES, ValidatedImage, read_cover_image_bytes};
pub use page_icons::{
    CUSTOM_ICON_PREFIX, custom_icon_asset, format_custom_icon, prepare_icon_image_from_file,
};
pub use record_icons::{RecordPageAppearance, blocks_have_content};
pub use record_paging::{PageDirection, RecordCursor};
pub use record_windows::{RecordWindow, RecordWindowState};
pub use relations::IncomingRelation;
pub use rusqlite::InterruptHandle;
pub use store::Store;

#[cfg(test)]
mod perf_bench;
#[cfg(test)]
mod store_tests;

#[cfg(test)]
mod navigation_tests;

#[cfg(test)]
mod atomic_edits_tests;

#[derive(Debug, thiserror::Error, PartialEq)]
#[error("{0}")]
pub struct EngineError(pub String);

pub(crate) fn error(message: impl Into<String>) -> EngineError {
    EngineError(message.into())
}

#[cfg(test)]
mod calculation_tests;

pub use map::{MapBounds, MapPoint, MapPoints, PlaceValue};
