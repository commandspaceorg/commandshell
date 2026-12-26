use crate::view::RunItem;
use matchmaker::nucleo::ColumnIndexable;
use std::borrow::Cow;

impl ColumnIndexable for RunItem {
    fn get_str(&self, i: usize) -> Cow<'_, str> {
        match i {
            0 => &self.name,
            1 => &self.alias,
            2 => &self.desc,
            _ => unreachable!(),
        }
        .into()
    }
}

pub type MMState<'a> = matchmaker::render::MMState<'a, RunItem, ()>;

pub type Matchmaker = matchmaker::Matchmaker<RunItem, ()>;

// todo: slimmodpane?
#[derive(Debug, Clone)]
pub enum RunPane {
    AllViews,
    AllActions,
    View(String),
}
