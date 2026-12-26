use matchmaker::{Action as MMAction, message::Event};

use crate::run::{
    action::{RunAction, accept, item_accepts_quits},
    confirm,
    globals::{GLOBAL, PendingAutoAccept, STACK, STORE},
    mm_config::{ALIAS_COL, HEADERS},
    mm_item::MMState,
};

/// Query value produced by a paste into the main picker, so the sync it
/// triggers can skip alias auto-accept.
struct PastedQuery(String);

/// Drop line breaks from pasted text and let matchmaker route the rest to the
/// active overlay input or the picker query.
pub fn paste_handler(content: String, state: &MMState<'_>) -> String {
    let content: String = content
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n'))
        .collect();
    if !content.is_empty() && state.overlay_index().is_none() {
        let expected = state.picker_ui.query.input() + &content;
        STORE::set(PastedQuery(expected));
    }
    content
}

pub fn sync_handler(state: &mut MMState<'_>, _: &Event) {
    let from_paste =
        STORE::with::<PastedQuery, _>(|pasted| pasted.0 == state.picker_ui.query.input())
            .unwrap_or(false);
    if !from_paste {
        STORE::take::<PastedQuery>();
    }

    if STACK::current_view().is_none() {
        return;
    }
    if state.picker_ui.results.hidden_cols().contains(ALIAS_COL) {
        return;
    }
    let Some(item) = state.picker_ui.worker.exact_column_match(HEADERS[1]) else {
        return;
    };
    if item.alias.is_empty() {
        return;
    }
    let alias = item.alias.clone();
    let item = item.clone();
    let exact_count = state
        .picker_ui
        .worker
        .matched_results()
        .filter(|i| i.alias.starts_with(&alias))
        .take(2)
        .count();
    if exact_count != 1 || from_paste {
        return;
    }
    if item_accepts_quits(&item)
        && confirm::guard_bg_exit(
            {
                let item = item.clone();
                move || {
                    STORE::set(PendingAutoAccept(item));
                    GLOBAL::send_action(MMAction::<RunAction>::Custom(RunAction::Accept));
                }
            },
            || {},
        )
    {
        GLOBAL::send_action(MMAction::Overlay(confirm::OVERLAY_INDEX));
        return;
    }
    accept(&item, state);
}
