//! Utils for transforming and displaying strings

use std::fmt;

use crate::{
    compile::{
        actions::{Action, ActionKey, ActionType},
        views::View,
    },
    errors::is_allowed::{INTERNAL_VIEW_SEP, VIEW_SEP},
};

impl fmt::Display for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.id.replace(INTERNAL_VIEW_SEP, VIEW_SEP);
        write!(f, "{}", name)
    }
}
impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.id)
    }
}
impl fmt::Display for ActionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            ActionType::Lib => write!(f, "_{}", self.1),
            ActionType::Normal => write!(f, "{}", self.1),
        }
    }
}
