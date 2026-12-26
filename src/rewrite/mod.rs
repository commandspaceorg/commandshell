//! Rewriting source files and executables, and emitting postprocessor addenda.

mod generate;
mod post;
mod sources;

pub use post::{
    Marker, MarkerRef, PostResolution, Unresolved, resolve_action_postprocessors,
    validate_postprocessors, warn_unresolved_postprocessors,
};
pub use sources::{rewrite_bin, rewrite_source};
