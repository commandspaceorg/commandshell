mod load;
mod start;

pub mod action;
pub mod bg_tasks;
pub mod confirm;
pub mod globals;
pub mod help;
pub mod input_bar;
pub mod labels;
pub mod menus;
pub mod mm_config;
pub mod mm_item;
pub mod preview;
pub mod source;
pub mod theme;

pub use start::start;
mod handlers;

use std::time::Duration;

/// Window within which a second click on the same target counts as a double click.
pub(crate) const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(400);
