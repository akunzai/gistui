//! `Screen::Gists` — key handling, view-model, paint, and palette items colocated in one
//! file (issue #287, Phase 2).

use crate::tui::keys::{apply_list_cursor_nav, NavAction};
use crate::tui::render::hints::{register_footer_hints, register_hints};
use crate::tui::render::list_pane::{
    render_list_pane, ListPaneEmpty, ListPaneVm, RowEmphasis, RowVm,
};
use crate::tui::render::text_fit::PaneTitleVm;
use crate::tui::render::{MARK_FORK, MARK_STARRED};
use crate::tui::view_model::ChromeVm;
use crate::tui::{
    AppState, HelpTopic, HitTarget, KeyOutcome, MouseFrame, PaneTarget, RowTarget, Screen,
};
use crossterm::event::KeyCode;
use ratatui::{
    layout::{Constraint, Direction, Layout},
    Frame,
};

/// Gist-manager list presentation (#250).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GistsVm {
    pub pane: ListPaneVm,
    pub filtering: bool,
    pub filter_query: crate::tui::text_input::TextInput,
    pub footer_title: String,
    pub footer: String,
    pub footer_colored: bool,
}

pub(crate) const HELP_TOPIC: HelpTopic = HelpTopic::GistManager;

pub(crate) fn help_topic() -> HelpTopic {
    HELP_TOPIC
}

pub(crate) fn wheel_step() -> usize {
    1
}

/// Shared "would this key actually do something" predicate for `Screen::Gists`, mirrored by
/// both [`AppState::handle_key_gists`]'s match-arm guards and `gists_palette_items` so the two
/// can never silently drift (issue #288).
pub(crate) fn gists_guard(state: &AppState, code: KeyCode) -> bool {
    let has_sel = state.gist_manager().map(|g| g.cursor.index).unwrap_or(0)
        < state.visible_gist_groups().len();
    match code {
        KeyCode::Enter | KeyCode::Char('o' | 'y' | 'H' | '*') => has_sel,
        KeyCode::Char('R') => !state.loading,
        _ => false,
    }
}

impl AppState {
    pub(crate) fn handle_key_gists(&mut self, code: KeyCode) -> KeyOutcome {
        self.status = None;
        // Inline text filter: live-navigate with arrows; Tab is a no-op (single pane).
        if self.gist_manager().is_some_and(|g| g.filtering) {
            let len = self.visible_gist_groups().len();
            if let Some(gm) = self.gist_manager_mut() {
                crate::tui::keys::handle_inline_filter_key(
                    code,
                    &mut gm.cursor,
                    &mut gm.filter_query,
                    &mut gm.filtering,
                    len,
                );
            }
            return KeyOutcome::None;
        }
        match code {
            KeyCode::Char('q') | KeyCode::Esc => self.screen = Screen::List,
            KeyCode::Char('/') => {
                if let Some(gm) = self.gist_manager_mut() {
                    gm.filtering = true;
                }
            }
            KeyCode::Char('s') => {
                if let Some(gm) = self.gist_manager_mut() {
                    gm.sort = gm.sort.next();
                    gm.cursor.reset();
                }
            }
            KeyCode::Char('v') => {
                if let Some(gm) = self.gist_manager_mut() {
                    gm.type_filter = gm.type_filter.next();
                    gm.cursor.reset();
                }
            }
            // Not gated through `gists_guard`: `star_toggle_intent` already has its own
            // complete "select a gist first" message for the no-selection case.
            KeyCode::Char('*') => return self.star_toggle_intent(),
            KeyCode::Enter if gists_guard(self, code) => {
                let Some(group) = self.selected_group() else {
                    return KeyOutcome::None;
                };
                let gist_id = group.id.clone();
                self.open_gist_detail(gist_id);
            }
            KeyCode::Char('R') if gists_guard(self, code) => self.refresh_gist_list(),
            KeyCode::Char('o') if gists_guard(self, code) => {
                let Some(gist_id) = self.context_gist_id() else {
                    return KeyOutcome::None;
                };
                return KeyOutcome::OpenBrowser { gist_id };
            }
            KeyCode::Char('y') if gists_guard(self, code) => {
                let Some(gist_id) = self.context_gist_id() else {
                    return KeyOutcome::None;
                };
                return KeyOutcome::CopyGistUrl { gist_id };
            }
            KeyCode::Char('H') if gists_guard(self, code) => {
                if self.open_revisions() {
                    if let Some(gist_id) = self.revision().and_then(|r| r.gist_id.clone()) {
                        return KeyOutcome::Revision(
                            crate::tui::gist_revision::RevisionRequest::FetchHistory { gist_id },
                        );
                    }
                }
            }
            KeyCode::Char('?') => self.open_help(),
            _ => {}
        }
        KeyOutcome::None
    }

    /// Highest horizontal-scroll offset for the Gist manager: the selected row as painted
    /// (issue #341 caps to the selected row, not the longest).
    fn gists_hscroll_max(&self) -> u16 {
        let idx = self.gist_manager().map(|g| g.cursor.index).unwrap_or(0);
        self.visible_gist_groups()
            .get(idx)
            .map(|g| {
                let row = gist_group_row_text(self, g, crate::tui::render::unix_now());
                crate::tui::text::hscroll_max_for_text(&row)
            })
            .unwrap_or(0)
    }

    /// Arrow / hjkl / page-key navigation for `Screen::Gists`'s list cursor. Precomputes
    /// len/hmax with `&self`, then mutates the cursor (issue #274: cannot hold
    /// `&mut GistsManagerState` from `match &mut self.screen` while calling helpers).
    pub(crate) fn apply_navigation_gists(&mut self, action: NavAction) -> bool {
        let len = self.visible_gist_groups().len();
        let hmax = self.gists_hscroll_max();
        let Some(gm) = self.gist_manager_mut() else {
            return false;
        };
        apply_list_cursor_nav(&mut gm.cursor, action, len, hmax);
        true
    }

    /// Select the clicked row on `Screen::Gists`, moving the list cursor. Returns `true` when
    /// a row was hit.
    pub(crate) fn click_select_gists(&mut self, target: RowTarget) -> bool {
        let Some(idx) = target.list_index() else {
            return false;
        };
        let Some(gm) = self.gist_manager_mut() else {
            return false;
        };
        gm.cursor.select(idx);
        true
    }
}

/// Gists manager body — usable under Palette-over-Gists as well.
/// The Gist manager row for `g` as painted, with its age measured at `now`. The view model
/// paints it and the scroll cap measures it, so the two cannot disagree (#496).
fn gist_group_row_text(state: &AppState, g: &crate::domain::GistGroup, now: u64) -> String {
    crate::tui::render::gist_group_row_label(
        g,
        now,
        state.gist_manager().map(|gm| gm.sort).unwrap_or_default(),
        state.gist_counts(&g.id),
        state.gist_is_starred(&g.id),
        state.gist_catalog.user_login.as_deref(),
    )
}

pub(crate) fn build_gists_vm(state: &AppState) -> GistsVm {
    let gm = state.gist_manager().cloned().unwrap_or_default();
    let (footer_title, footer, footer_colored) = if gm.filtering {
        (
            "Filter (↑↓ move · Enter apply · Esc clear)".to_string(),
            format!("/{}_", gm.filter_query),
            false,
        )
    } else {
        let hints = crate::tui::keymap::footer_hints(&state.screen);
        let (footer, colored) = crate::tui::footer_with_status(state.status.as_deref(), &hints);
        (String::new(), footer, colored)
    };

    let groups = state.visible_gist_groups();
    let total_groups = state.gist_groups().len();
    let now = crate::tui::render::unix_now();

    let (empty, empty_message, rows) = if groups.is_empty() {
        if total_groups == 0 {
            (
                ListPaneEmpty::NoItems,
                Some("  No gists found".into()),
                Vec::new(),
            )
        } else {
            (
                ListPaneEmpty::NoFilterMatch,
                Some("  No gists match the filter".into()),
                Vec::new(),
            )
        }
    } else {
        let rows = groups
            .iter()
            .map(|g| RowVm {
                emphasis: RowEmphasis::None,
                label: gist_group_row_text(state, g, now),
            })
            .collect();
        (ListPaneEmpty::HasRows, None, rows)
    };

    let mut title = format!(
        "Gists {}  ·  sort:{}  ·  type:{}  ·  {MARK_STARRED} {}  ·  {MARK_FORK} {}",
        crate::tui::render::count_label(groups.len(), total_groups),
        gm.sort.label(),
        gm.type_filter.label(),
        state.starred_gist_count(),
        state.owned_fork_gist_count()
    );
    if !gm.filter_query.is_empty() {
        title.push_str(&format!("  ·  /{}", gm.filter_query));
    }

    GistsVm {
        pane: ListPaneVm {
            title: PaneTitleVm::new(title),
            focused: true,
            selected: (!groups.is_empty()).then_some(gm.cursor.index),
            empty,
            empty_message,
            rows,
            hscroll: gm.cursor.hscroll,
            scrollbar: false,
        },
        filtering: gm.filtering,
        filter_query: gm.filter_query.clone(),
        footer_title,
        footer,
        footer_colored,
    }
}

pub(crate) fn render_gists_vm(
    frame: &mut Frame,
    state: &AppState,
    gists: &GistsVm,
    chrome: &ChromeVm,
    layout: &mut MouseFrame,
) {
    let area = frame.area();
    let area = crate::tui::render_top_bar(
        frame,
        area,
        &state.settings.theme(),
        chrome.mouse_enabled,
        layout,
    );
    // Footer: filter input while filtering, else status or hints (see #72 / #250).
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(crate::tui::render::footer_height(
                &gists.footer,
                area.width,
                &gists.footer_title,
                gists.footer_colored,
            )),
        ])
        .split(area);

    render_list_pane(
        frame,
        chunks[0],
        &gists.pane,
        &state.settings.theme(),
        chrome.mouse_enabled,
        layout,
        PaneTarget::List,
    );

    if gists.filtering {
        crate::tui::render::render_footer_line(
            frame,
            chunks[1],
            &gists.footer_title,
            crate::tui::render::input_line("/", &gists.filter_query, ""),
            &state.settings.theme(),
            layout,
        );
    } else {
        crate::tui::render_footer(
            frame,
            chunks[1],
            &gists.footer_title,
            &gists.footer,
            gists.footer_colored,
            crate::tui::keymap::for_screen(&state.screen),
            &state.settings.theme(),
        );
    }
    if chrome.mouse_enabled {
        if gists.filtering {
            // The hints are the footer's title, above the query being typed.
            let title = ratatui::layout::Rect {
                height: chunks[1].height.min(1),
                ..chunks[1]
            };
            register_hints(frame, layout, title, &["Enter apply", "Esc clear"]);
        } else if gists.footer_colored {
            register_footer_hints(frame, layout, chunks[1], &gists.footer);
        }
        let close = crate::tui::render_close_button(frame, area, &state.settings.theme());
        layout.register(HitTarget::Close, close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::render::list_pane::ListPaneEmpty;
    use crate::tui::test_support::{gists_mut, state_with_gists, state_with_two_gists};
    use crate::tui::*;
    use crossterm::event::KeyCode;

    fn gists_ref(state: &AppState) -> &GistsManagerState {
        state.gist_manager().expect("expected Screen::Gists")
    }

    /// Issue #496: the scroll cap is measured on the row as painted, counts and all.
    /// Issue #614: `R` in the Gist manager re-reads the gist list, even with none loaded.
    #[test]
    fn r_in_the_gist_manager_refreshes_the_gist_list() {
        let mut state = initial_state();
        state.screen = Screen::Gists(Box::default());
        state.handle_key(KeyCode::Char('R'));
        assert!(state.gist_list_stale);
    }

    #[test]
    fn gists_scroll_cap_is_the_painted_row() {
        let mut state = initial_state();
        state.gist_catalog.owned = vec![GistFile {
            description: "a gist description long enough to run past any terminal width".repeat(3),
            ..GistFile::fixture("g1", "a.txt")
        }];
        state.gist_catalog.comment_counts.insert("g1".into(), 12);
        state.gist_catalog.star_counts.insert("g1".into(), 345);
        state.screen = Screen::Gists(Box::default());
        for _ in 0..1000 {
            state.handle_key(KeyCode::Right);
        }

        let painted = &build_gists_vm(&state).pane.rows[0].label;
        assert!(painted.contains("345"), "{painted}");
        assert_eq!(
            gists_ref(&state).cursor.hscroll,
            crate::tui::text::hscroll_max_for_text(painted)
        );
    }

    #[test]
    fn enter_on_gist_opens_detail() {
        let mut state = state_with_gists();
        state.screen = Screen::Gists(Box::default());
        let gist_id = state.selected_group().expect("a selected gist").id;
        assert_eq!(state.handle_key(KeyCode::Enter), KeyOutcome::None);
        assert_eq!(
            state.detail().and_then(|d| d.gist_id.clone()),
            Some(gist_id)
        );
    }

    #[test]
    fn context_gist_id_uses_group_cursor_on_gists_screen() {
        let mut state = state_with_gists();
        state.screen = Screen::Gists(Box::default());
        gists_mut(&mut state).cursor.index = 0;
        assert_eq!(
            state.context_gist_id(),
            state.selected_group().map(|g| g.id)
        );
    }

    #[test]
    fn o_in_gist_view_opens_browser() {
        let mut state = state_with_two_gists();
        state.screen = Screen::Gists(Box::default());
        assert!(matches!(
            state.handle_key(KeyCode::Char('o')),
            KeyOutcome::OpenBrowser { .. }
        ));
    }

    /// The manager sorts by update time, so a refresh that lands after a sync moves the
    /// synced gist to the top; the highlight has to move with it.
    #[test]
    fn a_catalog_refresh_keeps_the_manager_on_the_same_gist() {
        let mut state = state_with_two_gists();
        state.gist_catalog.owned[0].updated_at = "2026-01-02T00:00:00Z".into();
        state.gist_catalog.owned[1].updated_at = "2026-01-01T00:00:00Z".into();
        state.screen = Screen::Gists(Box::default());
        gists_mut(&mut state).cursor.select(1);
        assert_eq!(state.selected_group().unwrap().id, "b");

        let mut catalog = state.gist_catalog.clone();
        catalog.owned[1].updated_at = "2026-01-03T00:00:00Z".into();
        state.replace_gist_catalog(catalog);

        assert_eq!(state.selected_group().unwrap().id, "b");
        assert_eq!(gists_ref(&state).cursor.index, 0);
    }

    /// A selected gist that the refresh no longer returns leaves the cursor clamped in place.
    #[test]
    fn a_catalog_refresh_clamps_the_manager_when_its_gist_is_gone() {
        let mut state = state_with_two_gists();
        state.screen = Screen::Gists(Box::default());
        gists_mut(&mut state).cursor.select(1);

        let mut catalog = state.gist_catalog.clone();
        catalog.owned.truncate(1);
        state.replace_gist_catalog(catalog);

        assert_eq!(gists_ref(&state).cursor.index, 0);
    }

    #[test]
    fn g_opens_gist_view_landing_on_the_selected_files_gist() {
        let mut state = state_with_two_gists();
        // Select the second gist's row in the main (file) list, then jump to the
        // gist-level view; it should land on that same gist.
        state.gist_cursor.index = 1;
        assert_eq!(state.handle_key(KeyCode::Char('g')), KeyOutcome::None);
        assert!(state.screen.is_gists());
        assert_eq!(gists_ref(&state).cursor.index, 1);
        assert_eq!(state.selected_group().unwrap().id, "b");
    }

    #[test]
    fn gist_view_v_cycles_visibility_filter() {
        // state_with_two_gists: gist "a" is public, gist "b" is secret.
        let mut state = state_with_two_gists();
        state.screen = Screen::Gists(Box::default());
        assert_eq!(state.visible_gist_groups().len(), 2);

        state.handle_key(KeyCode::Char('v')); // -> public
        let vis = state.visible_gist_groups();
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].id, "a");

        state.handle_key(KeyCode::Char('v')); // -> secret
        let vis = state.visible_gist_groups();
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].id, "b");

        state.handle_key(KeyCode::Char('v')); // -> starred (empty source)
        assert_eq!(state.visible_gist_groups().len(), 0);

        state.handle_key(KeyCode::Char('v')); // -> forked (none here)
        assert_eq!(state.visible_gist_groups().len(), 0);

        state.handle_key(KeyCode::Char('v')); // -> all
        assert_eq!(state.visible_gist_groups().len(), 2);
    }

    #[test]
    fn gist_view_filter_narrows_then_esc_clears() {
        let mut state = state_with_two_gists();
        state.screen = Screen::Gists(Box::default());
        state.handle_key(KeyCode::Char('/'));
        assert!(gists_ref(&state).filtering);
        for c in "ssh".chars() {
            state.handle_key(KeyCode::Char(c));
        }
        let vis = state.visible_gist_groups();
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].id, "b"); // "SSH config"

        state.handle_key(KeyCode::Esc);
        assert!(!gists_ref(&state).filtering);
        assert!(gists_ref(&state).filter_query.is_empty());
        assert_eq!(state.visible_gist_groups().len(), 2);
    }

    #[test]
    fn gist_view_s_cycles_sort_updated_then_created() {
        let mut state = initial_state();
        state.screen = Screen::Gists(Box::default());
        state.gist_catalog.owned = vec![
            GistFile {
                description: "x".into(),
                updated_at: "2026-01-01T00:00:00Z".into(),
                created_at: "2026-12-01T00:00:00Z".into(),
                ..GistFile::fixture("old-upd", "f")
            },
            GistFile {
                description: "y".into(),
                updated_at: "2026-06-01T00:00:00Z".into(),
                created_at: "2026-02-01T00:00:00Z".into(),
                ..GistFile::fixture("new-upd", "g")
            },
        ];
        // Default: sort by updated (newest first).
        assert_eq!(gists_ref(&state).sort, GistGroupSort::Updated);
        assert_eq!(state.visible_gist_groups()[0].id, "new-upd");
        // s -> sort by created (newest created first).
        state.handle_key(KeyCode::Char('s'));
        assert_eq!(gists_ref(&state).sort, GistGroupSort::Created);
        assert_eq!(state.visible_gist_groups()[0].id, "old-upd");
    }

    #[test]
    fn gist_view_left_right_scrolls_horizontally() {
        let mut state = state_with_two_gists();
        state.screen = Screen::Gists(Box::default());
        assert_eq!(gists_ref(&state).cursor.hscroll, 0);
        state.handle_key(KeyCode::Right);
        assert_eq!(gists_ref(&state).cursor.hscroll, 1);
        state.handle_key(KeyCode::Left);
        assert_eq!(gists_ref(&state).cursor.hscroll, 0);
        // Left at the origin saturates at 0.
        state.handle_key(KeyCode::Left);
        assert_eq!(gists_ref(&state).cursor.hscroll, 0);
    }

    fn gists_screen_state() -> AppState {
        let mut state = initial_state();
        state.gist_catalog.owned = vec![
            GistFile {
                description: "alpha".into(),
                updated_at: "2026-06-10T00:00:00Z".into(),
                created_at: "2026-06-01T00:00:00Z".into(),
                ..GistFile::fixture("g1", "a.txt")
            },
            GistFile {
                description: "beta".into(),
                updated_at: "2026-06-10T00:00:00Z".into(),
                created_at: "2026-06-01T00:00:00Z".into(),
                ..GistFile::fixture("g2", "b.txt")
            },
        ];
        state.screen = Screen::Gists(Box::default());
        state
    }

    #[test]
    fn gists_filter_navigates_while_typing() {
        let mut state = gists_screen_state();
        gists_mut(&mut state).filtering = true;

        state.handle_key(KeyCode::Down);
        assert_eq!(gists_ref(&state).cursor.index, 1);
        assert!(gists_ref(&state).filtering);
        state.handle_key(KeyCode::Up);
        assert_eq!(gists_ref(&state).cursor.index, 0);
    }

    #[test]
    fn gists_filter_empty_backspace_exits() {
        let mut state = gists_screen_state();
        gists_mut(&mut state).filtering = true;

        state.handle_key(KeyCode::Char('a'));
        state.handle_key(KeyCode::Backspace); // empty again, still filtering
        assert!(gists_ref(&state).filtering);
        state.handle_key(KeyCode::Backspace); // empty -> exit
        assert!(!gists_ref(&state).filtering);
    }

    #[test]
    fn gists_filter_tab_is_noop() {
        let mut state = gists_screen_state();
        gists_mut(&mut state).filtering = true;
        state.handle_key(KeyCode::Char('a'));

        state.handle_key(KeyCode::Tab);
        assert!(gists_ref(&state).filtering); // still typing
        assert_eq!(gists_ref(&state).filter_query, "a"); // unchanged
    }

    #[test]
    fn gists_page_keys_jump_selection() {
        let mut state = initial_state();
        state.screen = Screen::Gists(Box::default());
        state.gist_catalog.owned = (0..12)
            .map(|i| GistFile {
                description: format!("gist {i}"),
                public: true,
                updated_at: "x".into(),
                created_at: "x".into(),
                ..GistFile::fixture(format!("g{i}"), "a.txt")
            })
            .collect();
        state.handle_key(KeyCode::PageDown);
        assert_eq!(gists_ref(&state).cursor.index, 10);
        state.handle_key(KeyCode::PageDown);
        assert_eq!(gists_ref(&state).cursor.index, 11);
    }

    #[test]
    fn fork_key_ignored_on_list_and_gist_manager() {
        let mut state = initial_state();
        state.gist_catalog.user_login = Some("me".into());
        state.gist_catalog.starred = vec![GistFile {
            description: "x".into(),
            public: true,
            updated_at: "x".into(),
            created_at: "x".into(),
            owner_login: "other".into(),
            ..GistFile::fixture("foreign", "a.txt")
        }];
        state.gist_type_filter = GistTypeFilter::Starred;
        state.gist_cursor.index = 0;
        assert_eq!(state.handle_key(KeyCode::Char('F')), KeyOutcome::None);

        state.screen = Screen::Gists(Box::default());
        gists_mut(&mut state).type_filter = GistTypeFilter::Starred;
        gists_mut(&mut state).cursor.index = 0;
        assert_eq!(state.handle_key(KeyCode::Char('F')), KeyOutcome::None);
    }

    #[test]
    fn gists_click_selects_and_double_click_matches_enter() {
        let mut state = gists_screen_state(); // 2 groups, Screen::Gists
        gists_mut(&mut state).cursor.index = 0;
        let hit = PaneHit {
            rect: Rect::new(0, 0, 40, 10),
            offset: 0,
        };
        let mut layout = MouseFrame::default();
        layout.register_pane(PaneTarget::List, hit, 2);
        // Row 2 is the 2nd content row (border at row 0) -> idx 1.
        let out = state.handle_mouse(MouseInput::Click { col: 5, row: 2 }, &layout);
        assert_eq!(out, KeyOutcome::None);
        assert_eq!(gists_ref(&state).cursor.index, 1);
        // Double-click activates the same row, exactly as Enter would.
        let mut by_key = state.clone();
        let key_out = by_key.handle_key(KeyCode::Enter);
        let by_mouse = state.handle_mouse(MouseInput::DoubleClick { col: 5, row: 2 }, &layout);
        assert_eq!(by_mouse, key_out);
        assert_eq!(state.screen, by_key.screen);
        assert!(state.screen.is_gist_detail());
    }

    /// A click in the pane's blank area does nothing (issue #408).
    #[test]
    fn gists_blank_pane_click_is_a_noop() {
        let mut state = gists_screen_state();
        gists_mut(&mut state).cursor.index = 0;
        let hit = PaneHit {
            rect: Rect::new(0, 0, 40, 10),
            offset: 0,
        };
        let mut layout = MouseFrame::default();
        layout.register_pane(PaneTarget::List, hit, 2);
        let out = state.handle_mouse(MouseInput::Click { col: 5, row: 8 }, &layout);
        assert_eq!(out, KeyOutcome::None);
        assert_eq!(gists_ref(&state).cursor.index, 0);
    }

    #[test]
    fn gist_view_q_returns_to_list() {
        let mut state = state_with_two_gists();
        state.screen = Screen::Gists(Box::default());
        state.handle_key(KeyCode::Char('q'));
        assert_eq!(state.screen, Screen::List);
    }

    #[test]
    fn gists_vm_empty_and_rows() {
        use crate::domain::GistFile;

        let mut state = initial_state();
        state.screen = Screen::Gists(Box::default());
        let g = build_gists_vm(&state);
        assert_eq!(g.pane.empty, ListPaneEmpty::NoItems);
        assert!(g
            .pane
            .empty_message
            .as_deref()
            .unwrap_or("")
            .contains("No gists found"));
        assert!(g.pane.title.segments[0].contains("Gists"));

        state.gist_catalog.owned = vec![
            GistFile {
                description: "alpha".into(),
                ..GistFile::fixture("g1", "a.txt")
            },
            GistFile {
                description: "beta".into(),
                ..GistFile::fixture("g2", "b.txt")
            },
        ];
        state.gist_catalog.starred_ids.insert("g1".into());
        state.gist_catalog.comment_counts.insert("g1".into(), 2);
        let g = build_gists_vm(&state);
        assert_eq!(g.pane.empty, ListPaneEmpty::HasRows);
        assert_eq!(g.pane.rows.len(), 2);
        let starred = g
            .pane
            .rows
            .iter()
            .find(|r| r.label.contains("alpha"))
            .expect("g1's row");
        assert!(
            starred.label.contains('★') || starred.label.contains("g1"),
            "row: {}",
            starred.label
        );
        assert!(starred.label.contains("comment") || starred.label.contains("g1"));
    }

    #[test]
    fn gists_vm_filter_miss_and_status_footer() {
        use crate::domain::GistFile;

        let mut state = initial_state();
        state.screen = Screen::Gists(Box::default());
        state.gist_catalog.owned = vec![GistFile::fixture("g1", "a.txt")];
        if let Some(gm) = state.gist_manager_mut() {
            gm.filter_query = crate::tui::TextInput::from("zzz-nope");
        }
        let g = build_gists_vm(&state);
        assert_eq!(g.pane.empty, ListPaneEmpty::NoFilterMatch);

        if let Some(gm) = state.gist_manager_mut() {
            gm.filter_query = crate::tui::TextInput::default();
        }
        state.status = Some("Compacted g1".into());
        let g = build_gists_vm(&state);
        assert!(!g.footer_colored);
        assert!(g.footer.contains("Compacted"));
    }
}
