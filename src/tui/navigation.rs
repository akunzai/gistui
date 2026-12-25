//! Which screen is up and what lies behind it.
//!
//! The history is not only the way back: payload accessors (`detail()`, `sync_pair()`, …) read a
//! parked screen as current context, so an entry that outlives its screen makes keys act on it
//! (#625). [`NavStack`] is therefore opaque outside this module; a transition picks one of the
//! methods below instead of assigning `screen` and remembering the stack.

use super::{AppState, Screen};

/// The screens parked behind the live one, oldest first. Only this module can touch its entries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NavStack(Vec<Screen>);

#[cfg(test)]
impl NavStack {
    pub(crate) fn last(&self) -> Option<&Screen> {
        self.0.last()
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One-shot return path for a screen opened by background work.
///
/// Moving this value through the job closure keeps the transition's origin attached to the
/// work that captured it. Dropping a failed, cancelled, or superseded job leaves navigation
/// untouched.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct DeferredEntry {
    pub(crate) return_to: Screen,
    replaces_current: bool,
}

impl AppState {
    /// The screen the user is on, looking through an open Palette: it is painted behind the
    /// overlay and must not change because one opened.
    pub(super) fn screen_under_palette(&self) -> &Screen {
        match &self.screen {
            Screen::Palette(p) => &p.origin_screen,
            screen => screen,
        }
    }

    /// Finds the nearest screen (current, then Palette's origin if the overlay is open, then
    /// `nav_stack` from most to least recent) matching `tag` (issue #271). Replaces the
    /// hand-nested "walk return_screen" chains each payload accessor used to write for itself —
    /// a payload's return path no longer lives on its own struct, so there's nothing left to
    /// walk except the shared history.
    pub(super) fn find_screen(&self, tag: fn(&Screen) -> bool) -> Option<&Screen> {
        std::iter::once(self.screen_under_palette())
            .chain(self.nav_stack.0.iter().rev())
            .find(|s| tag(s))
    }

    pub(super) fn find_screen_mut(&mut self, tag: fn(&Screen) -> bool) -> Option<&mut Screen> {
        let start = match &mut self.screen {
            Screen::Palette(p) => &mut p.origin_screen,
            s => s,
        };
        std::iter::once(start)
            .chain(self.nav_stack.0.iter_mut().rev())
            .find(|s| tag(s))
    }

    /// Navigate to `new_screen`, remembering how to get back (issue #271).
    pub fn enter(&mut self, new_screen: Screen) {
        let live = std::mem::replace(&mut self.screen, new_screen);
        self.nav_stack.0.push(live);
    }

    /// Capture the current screen as the return path for background work.
    pub(crate) fn defer_entry(&self) -> DeferredEntry {
        DeferredEntry {
            return_to: self.screen.clone(),
            replaces_current: false,
        }
    }

    /// Capture the current screen's parent so an async refresh replaces, rather than stacks,
    /// the live screen.
    pub(crate) fn defer_replacement(&self) -> Option<DeferredEntry> {
        self.nav_stack
            .0
            .last()
            .cloned()
            .map(|return_to| DeferredEntry {
                return_to,
                replaces_current: true,
            })
    }

    /// Complete a deferred transition atomically. The live screen at completion is discarded;
    /// Back returns to the screen captured when the work started.
    pub(crate) fn open_deferred(&mut self, entry: DeferredEntry, new_screen: Screen) {
        self.status = None;
        self.screen = new_screen;
        if entry.replaces_current {
            self.nav_stack.0.pop();
        }
        self.nav_stack.0.push(entry.return_to);
    }

    /// Leave the current screen, restoring whatever [`Self::enter`] pushed for it. With nothing
    /// parked the screen was top-level, so this lands on [`Screen::List`].
    pub fn leave(&mut self) {
        self.screen = self.nav_stack.0.pop().unwrap_or_default();
    }

    /// Open a top-level screen (Pins, Gists): reachable from anywhere, always left for the List,
    /// so whatever was open is abandoned rather than parked.
    pub(super) fn enter_top_level(&mut self, new_screen: Screen) {
        self.nav_stack.0.clear();
        self.screen = new_screen;
    }

    /// Leave screens until one matching `tag` is live, or the List is reached.
    pub(super) fn leave_to(&mut self, tag: fn(&Screen) -> bool) {
        while !tag(&self.screen) && !self.nav_stack.0.is_empty() {
            self.leave();
        }
    }

    /// Run `f` on every parked screen, for a setting that changes what they show.
    pub(super) fn for_each_parked(&mut self, f: impl FnMut(&mut Screen)) {
        self.nav_stack.0.iter_mut().for_each(f);
    }

    pub fn back_to_list(&mut self) {
        self.screen = Screen::List;
        // A hard reset, not a `leave()` — nothing on the stack corresponds to List, so discard
        // it rather than let stale entries resurface on some later, unrelated `leave()`.
        self.nav_stack.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::test_support::{click_painted, enter_sync_diff};
    use crate::tui::{initial_state, FocusPane, GistFile, KeyOutcome};
    use crossterm::event::KeyCode;

    #[test]
    fn deferred_entry_returns_to_the_screen_captured_before_work_started() {
        let mut state = initial_state();
        state.screen = Screen::Gists(Box::default());
        let entry = state.defer_entry();
        state.screen = Screen::Help(Box::default());

        state.open_deferred(entry, Screen::Preview(Box::default()));
        state.leave();

        assert!(state.screen.is_gists());
        assert!(state.nav_stack.is_empty());
    }

    #[test]
    fn dropping_deferred_entry_does_not_touch_navigation() {
        let mut state = initial_state();
        state.screen = Screen::Gists(Box::default());
        let entry = state.defer_entry();

        drop(entry);

        assert!(state.screen.is_gists());
        assert!(state.nav_stack.is_empty());
    }

    #[test]
    fn deferred_replacement_keeps_the_current_screens_parent() {
        let mut state = initial_state();
        state.screen = Screen::Gists(Box::default());
        state.enter(Screen::Preview(Box::default()));
        let entry = state.defer_replacement().unwrap();

        state.open_deferred(entry, Screen::Preview(Box::default()));
        state.leave();

        assert!(state.screen.is_gists());
        assert!(state.nav_stack.is_empty());
    }

    fn select_gist(state: &mut AppState, gist_id: &str) {
        for i in 0..state.gist_catalog.owned.len() {
            state.gist_cursor.select(i);
            if state.selected_gist().unwrap().file.gist_id == gist_id {
                return;
            }
        }
        panic!("{gist_id} is not listed");
    }

    /// A List over the gists `a` and `b`, Gist pane focused.
    fn on_list() -> AppState {
        let mut state = initial_state();
        state.gist_catalog.owned = vec![
            GistFile::fixture("a", "a.txt"),
            GistFile::fixture("b", "b.txt"),
        ];
        state.focus = FocusPane::Gist;
        state
    }

    #[test]
    fn list_acts_on_its_selection_after_a_detail_was_abandoned() {
        for top_level in ["(P)ins", "(g)ists"] {
            let mut state = on_list();
            select_gist(&mut state, "b");
            state.handle_key(KeyCode::Char('g'));
            state.handle_key(KeyCode::Enter);
            assert_eq!(state.detail().unwrap().gist_id.as_deref(), Some("b"));
            click_painted(&mut state, "(?)Help");
            click_painted(&mut state, top_level);
            state.handle_key(KeyCode::Char('q'));
            assert_eq!(state.screen, Screen::List);

            select_gist(&mut state, "a");
            assert_eq!(
                state.handle_key(KeyCode::Char('y')),
                KeyOutcome::CopyGistUrl {
                    gist_id: "a".into()
                },
                "left through {top_level}"
            );
            assert_eq!(state.context_gist_id().as_deref(), Some("a"));
        }
    }

    #[test]
    fn list_forgets_the_sync_pair_of_an_abandoned_diff() {
        let mut state = on_list();
        enter_sync_diff(&mut state, "x".into(), String::new(), "/tmp/a.txt".into());
        click_painted(&mut state, "(?)Help");
        click_painted(&mut state, "(P)ins");
        assert_eq!(state.sync_pair(), None);
        state.handle_key(KeyCode::Char('q'));
        assert_eq!(state.screen, Screen::List);
        assert!(state.nav_stack.is_empty());
    }

    /// A download over a missing local file has no Confirm step; when its write fails there is
    /// nothing to cancel, and the Diff has to stay up.
    #[test]
    fn cancelling_to_a_diff_without_a_confirm_keeps_the_diff() {
        let mut state = on_list();
        enter_sync_diff(&mut state, "x".into(), String::new(), "/tmp/a.txt".into());
        let before = state.screen.clone();
        state.cancel_confirm_to_diff();
        assert_eq!(state.screen, before);
        assert_eq!(state.nav_stack.last(), Some(&Screen::List));
    }
}
