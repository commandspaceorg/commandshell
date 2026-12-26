//! Right-click context menus for the results list and preview pane.
//!
//! [`ActionMenuOverlay`] offers concrete execution, alias, split, hide, and
//! paging actions for the highlighted item. [`PreviewMenuOverlay`] is a
//! checkbox-style lens switcher that stays open while toggling lenses.

mod action;
mod preview;
mod shared;

pub use action::ActionMenuOverlay;
pub use preview::PreviewMenuOverlay;

/// Index of [`ActionMenuOverlay`] in [`matchmaker::PickOptions::overlays`].
pub const ACTION_MENU_OVERLAY_INDEX: usize = 2;

/// Index of [`PreviewMenuOverlay`] in [`matchmaker::PickOptions::overlays`].
pub const PREVIEW_MENU_OVERLAY_INDEX: usize = 3;
