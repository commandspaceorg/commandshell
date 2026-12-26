use crate::errors::is_allowed::{INTERNAL_VIEW_SEP, VIEW_SEP};
use cba::define_restricted_wrapper;
use std::fmt;

define_restricted_wrapper!(
    #[derive(std::hash::Hash, serde::Deserialize, serde::Serialize, Eq, PartialOrd, Ord, Clone)]
    Id: String = String::new()
);

impl Id {
    pub fn new(s: String) -> Self {
        Self(s)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.0.replace(INTERNAL_VIEW_SEP, VIEW_SEP);
        write!(f, "{s}")
    }
}
