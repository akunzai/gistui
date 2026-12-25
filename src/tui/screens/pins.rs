//! `Screen::Pins` — key handling, view-model, paint, and palette items colocated in one
//! file (issue #287, Phase 2).

use crate::tui::keys::{apply_list_cursor_nav, NavAction};
use crate::tui::render::hints::{register_footer_hints, register_hints};
use crate::tui::render::list_pane::{
    render_list_pane, ListPaneEmpty, ListPaneVm, RowEmphasis, RowVm,
};
use crate::tui::render::text_fit::PaneTitleVm;
use crate::tui::sync::SyncIntent;
use crate::tui::view_model::ChromeVm;
use crate::tui::{
    AppState, HelpTopic, HitTarget, KeyOutcome, MouseFrame, PaneTarget, RowTarget, Screen,
};
use crossterm::event::KeyCode;
use ratatui::{
    layout::{Constraint, Direction, Layout},
    Frame,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PinsVm {
    pub pane: ListPaneVm,
    pub filtering: bool,
    pub filter_query: crate::tui::text_input::TextInput,
    pub footer_title: String,
    pub footer: String,
    pub footer_colored: bool,
}

pub(crate) const HELP_TOPIC: HelpTopic = HelpTopic::Pins;
const PINS_STATUS_LEGEND: &str =
    "✓ synced · ↑ local changed · ↓ gist changed · ↕ both changed · ✕ missing · ? unknown";

/// `x`: unpin the pin at `index` and keep the cursor on a row that still exists.
///
/// No filesystem rescan: unpin never touches the filesystem, and ranking reads
/// `PinnedMapping` directly — a forced-flat rescan here used to make the local list drift
/// back to cwd-only even while recursive mode was active (issue #409).
pub(crate) fn unpin_at(state: &mut AppState, index: usize) {
    if crate::tui::pin_sync::unpin_at_pin_index(state, index) {
        let len = state.visible_pin_indices().len();
        if let Some(pins) = state.pins_mut() {
            pins.cursor.clamp_len(len);
        }
    }
}

pub(crate) fn help_topic() -> HelpTopic {
    HELP_TOPIC
}

pub(crate) fn wheel_step() -> usize {
    1
}

/// Shared "would this key actually do something" predicate for `Screen::Pins`, mirrored by
/// both [`AppState::handle_key_pins`]'s match-arm guards and `pins_palette_items` so the two
/// can never silently drift (issue #288).
pub(crate) fn pins_guard(state: &AppState, code: KeyCode) -> bool {
    let has_pin = !state.pinned.is_empty() && state.selected_pin_index().is_some();
    match code {
        KeyCode::Enter => {
            has_pin
                && state.selected_pin_index().is_some_and(|idx| {
                    let pin = &state.pinned[idx];
                    crate::tui::keys::diff_pair_previewable(
                        state,
                        &pin.gist_id,
                        &pin.gist_filename,
                        Some(pin.local_path.as_path()),
                    )
                })
        }
        KeyCode::Char('x' | 's' | 'u' | 'd') => has_pin,
        _ => false,
    }
}

impl AppState {
    /// The Sync pair of pin `index`: its local file resolved against the working directory,
    /// and its gist file.
    fn pin_pair(&self, index: usize) -> Option<crate::domain::SyncPair> {
        let m = self.pinned.get(index)?;
        Some(crate::domain::SyncPair {
            local: m.resolve_against(&self.cwd),
            gist: crate::domain::GistFileRef::id_name(&m.gist_id, &m.gist_filename),
        })
    }

    fn pin_sync_request(&mut self, index: usize, intent: SyncIntent) -> KeyOutcome {
        match self.pin_pair(index) {
            Some(pair) => self.sync_request(pair, intent),
            None => KeyOutcome::None,
        }
    }

    pub(crate) fn handle_key_pins(&mut self, code: KeyCode) -> KeyOutcome {
        // One-shot: any key dismisses a lingering sync status; the run_loop IO helper for this
        // key may set a fresh one afterwards (e.g. "already in sync").
        self.status = None;
        // Inline text filter: live-navigate with arrows; Tab is a no-op (single pane).
        if self.pins().is_some_and(|p| p.filtering) {
            let len = self.visible_pin_indices().len();
            if let Some(pins) = self.pins_mut() {
                crate::tui::keys::handle_inline_filter_key(
                    code,
                    &mut pins.cursor,
                    &mut pins.filter_query,
                    &mut pins.filtering,
                    len,
                );
            }
            return KeyOutcome::None;
        }
        match code {
            KeyCode::Char('q') | KeyCode::Esc => self.screen = Screen::List,
            KeyCode::Char('/') => {
                if let Some(pins) = self.pins_mut() {
                    pins.filtering = true;
                }
            }
            KeyCode::Enter if pins_guard(self, code) => {
                let Some(index) = self.selected_pin_index() else {
                    return KeyOutcome::None;
                };
                return self.pin_sync_request(
                    index,
                    SyncIntent::Compare {
                        upload_orientation: false,
                    },
                );
            }
            KeyCode::Char('x') if pins_guard(self, code) => {
                let Some(index) = self.selected_pin_index() else {
                    return KeyOutcome::None;
                };
                return KeyOutcome::UnpinAtPin { index };
            }
            KeyCode::Char('s') if pins_guard(self, code) => {
                let Some(index) = self.selected_pin_index() else {
                    return KeyOutcome::None;
                };
                return self.pin_sync_request(index, SyncIntent::Auto);
            }
            KeyCode::Char('u') if pins_guard(self, code) => {
                let Some(index) = self.selected_pin_index() else {
                    return KeyOutcome::None;
                };
                let Some(pair) = self.pin_pair(index) else {
                    return KeyOutcome::None;
                };
                let replaces = crate::tui::sync::gist_has_file(self, &pair);
                return self.sync_request(pair, SyncIntent::Push { replaces });
            }
            KeyCode::Char('d') if pins_guard(self, code) => {
                let Some(index) = self.selected_pin_index() else {
                    return KeyOutcome::None;
                };
                return self.pin_sync_request(index, SyncIntent::Pull);
            }
            KeyCode::Char('o') => {
                if let Some(pins) = self.pins_mut() {
                    pins.sort = pins.sort.next();
                    pins.cursor.reset();
                }
            }
            KeyCode::Char('?') => self.open_help(),
            _ => {}
        }
        KeyOutcome::None
    }

    /// Highest horizontal-scroll offset for the Pins screen: the selected row as painted.
    fn pins_hscroll_max(&self) -> u16 {
        let idx = self.pins().map(|p| p.cursor.index).unwrap_or(0);
        self.visible_pin_indices()
            .get(idx)
            .map(|&i| {
                let row = pin_row_text(self, i, crate::tui::render::unix_now() as i64);
                crate::tui::text::hscroll_max_for_text(&row)
            })
            .unwrap_or(0)
    }

    /// Arrow / hjkl / page-key navigation for `Screen::Pins`'s list cursor. Precomputes
    /// len/hmax with `&self`, then mutates the cursor (issue #274: cannot hold
    /// `&mut PinsState` from `match &mut self.screen` while calling helpers).
    pub(crate) fn apply_navigation_pins(&mut self, action: NavAction) -> bool {
        let len = self.visible_pin_indices().len();
        let hmax = self.pins_hscroll_max();
        let Some(pins) = self.pins_mut() else {
            return false;
        };
        apply_list_cursor_nav(&mut pins.cursor, action, len, hmax);
        true
    }

    /// Select the clicked row on `Screen::Pins`, moving the list cursor. Returns `true` when
    /// a row was hit.
    pub(crate) fn click_select_pins(&mut self, target: RowTarget) -> bool {
        let Some(idx) = target.list_index() else {
            return false;
        };
        let Some(pins) = self.pins_mut() else {
            return false;
        };
        pins.cursor.select(idx);
        true
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PinLabelParams<'a> {
    pub icon: &'a str,
    pub local_path: &'a std::path::Path,
    pub gist_id: &'a str,
    pub gist_description: Option<&'a str>,
    pub gist_filename: &'a str,
    pub local_age: &'a str,
    pub gist_age: &'a str,
}

/// Builds a single Pins-screen row. The local path is rendered with `display_path`
/// (home → `~`) so it stays readable; the full row is horizontally scrollable. Pure so
/// the path-shortening is unit-testable without a frame.
///
/// The gist description leads the identity (falling back to the filename alone when the gist
/// has none), and the id trails as a fixed-width abbreviation — the full id no longer sits
/// between the local path and filename dominating the row (issue #347).
pub(crate) fn pin_row_label(params: PinLabelParams<'_>) -> String {
    let identity = match params.gist_description.filter(|d| !d.trim().is_empty()) {
        Some(desc) => format!("{desc} / {}", params.gist_filename),
        None => params.gist_filename.to_string(),
    };
    format!(
        "{}  {}  ↔  {}   (local {} · gist {} · #{})",
        params.icon,
        crate::config::display_path(params.local_path),
        identity,
        params.local_age,
        params.gist_age,
        crate::tui::render::short_gist_id(params.gist_id),
    )
}

/// The Pins row for `state.pinned[index]` as painted, with ages measured at `now`. The view
/// model paints it and the scroll cap measures it, so the two cannot disagree (#496).
fn pin_row_text(state: &AppState, index: usize, now: i64) -> String {
    let m = &state.pinned[index];
    let entry = state.cached_pin_sync_entry(index);
    let age = |ts: Option<u64>| {
        ts.map(|t| crate::domain::humanize_age(now - t as i64))
            .unwrap_or_else(|| "?".to_string())
    };
    let local_age = if entry.status == crate::domain::SyncStatus::Missing {
        "missing".to_string()
    } else {
        age(entry.local_ts)
    };
    let gist_description = state.group_by_id(&m.gist_id).map(|g| g.description);
    pin_row_label(PinLabelParams {
        icon: entry.status.icon(),
        local_path: &m.local_path,
        gist_id: &m.gist_id,
        gist_description: gist_description.as_deref(),
        gist_filename: &m.gist_filename,
        local_age: &local_age,
        gist_age: &age(entry.remote_ts),
    })
}

/// Pins body only — usable under Palette-over-Pins as well.
pub(crate) fn build_pins_vm(state: &AppState) -> PinsVm {
    let pins = state.pins().cloned().unwrap_or_default();
    let (footer_title, footer, footer_colored) = if pins.filtering {
        (
            "Filter (↑↓ move · Enter apply · Esc clear)".to_string(),
            format!("/{}_", pins.filter_query),
            false,
        )
    } else {
        let hints = crate::tui::keymap::footer_hints(&state.screen);
        let (footer, colored) = crate::tui::footer_with_status(state.status.as_deref(), &hints);
        (PINS_STATUS_LEGEND.to_string(), footer, colored)
    };

    let visible = state.visible_pin_indices();
    let now = crate::tui::render::unix_now() as i64;

    let (empty, empty_message, rows) = if state.pinned.is_empty() {
        (
            ListPaneEmpty::NoItems,
            Some("  No pinned mappings yet — press p on a local/gist pair to add one".to_string()),
            Vec::new(),
        )
    } else if visible.is_empty() {
        (
            ListPaneEmpty::NoFilterMatch,
            Some("  No pins match the filter".to_string()),
            Vec::new(),
        )
    } else {
        let rows = visible
            .iter()
            .map(|&i| {
                let status = state.cached_pin_sync_entry(i).status;
                RowVm {
                    label: pin_row_text(state, i, now),
                    emphasis: if matches!(
                        status,
                        crate::domain::SyncStatus::Missing | crate::domain::SyncStatus::Conflict
                    ) {
                        RowEmphasis::Danger
                    } else {
                        RowEmphasis::None
                    },
                }
            })
            .collect();
        (ListPaneEmpty::HasRows, None, rows)
    };

    let mut title = format!(
        "Pinned Mappings {}",
        crate::tui::render::count_label(visible.len(), state.pinned.len())
    );
    if !pins.filter_query.is_empty() {
        title.push_str(&format!(" · /{}", pins.filter_query));
    }
    if pins.sort != crate::tui::PinSort::Default {
        title.push_str(&format!(" · sort:{}", pins.sort.label()));
    }

    PinsVm {
        pane: ListPaneVm {
            title: PaneTitleVm::new(title),
            focused: true,
            selected: (!visible.is_empty()).then_some(pins.cursor.index),
            empty,
            empty_message,
            rows,
            hscroll: pins.cursor.hscroll,
            scrollbar: false,
        },
        filtering: pins.filtering,
        filter_query: pins.filter_query.clone(),
        footer_title,
        footer,
        footer_colored,
    }
}

pub(crate) fn render_pins_vm(
    frame: &mut Frame,
    state: &AppState,
    pins: &PinsVm,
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
    // Sync feedback (e.g. "already in sync") is carried in the Pins VM footer (see #72 / #241).
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(crate::tui::render::footer_height(
                &pins.footer,
                area.width,
                &pins.footer_title,
                pins.footer_colored,
            )),
        ])
        .split(area);

    render_list_pane(
        frame,
        chunks[0],
        &pins.pane,
        &state.settings.theme(),
        chrome.mouse_enabled,
        layout,
        PaneTarget::List,
    );

    if pins.filtering {
        crate::tui::render::render_footer_line(
            frame,
            chunks[1],
            &pins.footer_title,
            crate::tui::render::input_line("/", &pins.filter_query, ""),
            &state.settings.theme(),
            layout,
        );
    } else {
        crate::tui::render_footer(
            frame,
            chunks[1],
            &pins.footer_title,
            &pins.footer,
            pins.footer_colored,
            crate::tui::keymap::for_screen(&state.screen),
            &state.settings.theme(),
        );
    }
    if chrome.mouse_enabled {
        if pins.filtering {
            // The hints are the footer's title, above the query being typed.
            let title = ratatui::layout::Rect {
                height: chunks[1].height.min(1),
                ..chunks[1]
            };
            register_hints(frame, layout, title, &["Enter apply", "Esc clear"]);
        } else if pins.footer_colored {
            register_footer_hints(frame, layout, chunks[1], &pins.footer);
        }
        let close = crate::tui::render_close_button(frame, area, &state.settings.theme());
        layout.register(HitTarget::Close, close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::SyncStatus;
    use crate::tui::test_support::{
        pins_mut, pins_ref, pins_state_with_long_home_path, set_pending,
    };
    use crate::tui::*;
    use crossterm::event::KeyCode;
    use std::path::PathBuf;

    #[test]
    fn pins_key_clears_lingering_status_for_one_shot_display() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        state.status = Some("already in sync".into());
        state.handle_key(KeyCode::Up); // any key
        assert_eq!(state.status, None);
    }

    #[test]
    fn confirm_upload_n_cancels_to_diff_return_screen() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        set_pending(
            &mut state,
            PendingAction::Upload(Box::new(crate::tui::UploadDraft::fixture(
                "a",
                "settings.json",
                PathBuf::from("/tmp/settings.json"),
            ))),
        );

        assert_eq!(state.handle_key(KeyCode::Char('n')), KeyOutcome::None);
        assert!(state.pending_action().is_none());
        assert!(
            state.screen.is_pins(),
            "cancelling an upload initiated from Pins must return to Pins, not always List"
        );
    }

    #[test]
    fn pins_screen_sync_keys_emit_outcomes() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        state.pinned = vec![PinnedMapping::fixture("/tmp/a.txt", "g1", "a.txt")];
        assert!(matches!(
            state.handle_key(KeyCode::Char('s')),
            KeyOutcome::Sync(crate::tui::sync::SyncRequest {
                intent: crate::tui::sync::SyncIntent::Auto,
                ..
            })
        ));
        assert!(matches!(
            state.handle_key(KeyCode::Char('u')),
            KeyOutcome::Sync(crate::tui::sync::SyncRequest {
                intent: crate::tui::sync::SyncIntent::Push { .. },
                ..
            })
        ));
        assert!(matches!(
            state.handle_key(KeyCode::Char('d')),
            KeyOutcome::Sync(crate::tui::sync::SyncRequest {
                intent: crate::tui::sync::SyncIntent::Pull,
                ..
            })
        ));
        assert!(matches!(
            state.handle_key(KeyCode::Char('x')),
            KeyOutcome::UnpinAtPin { .. }
        ));
    }

    /// Unpinning the last row leaves the cursor on the new last row, and the config file
    /// loses that pin.
    #[test]
    fn unpinning_the_last_row_moves_the_cursor_up() {
        let dir = tempfile::tempdir().unwrap();
        let a = PinnedMapping::fixture(dir.path().join("a.txt"), "g1", "a.txt");
        let b = PinnedMapping::fixture(dir.path().join("b.txt"), "g1", "b.txt");
        let mut state = crate::tui::test_support::state_with_stored_pin(dir.path(), a.clone());
        state.config_store.pin(&state.cwd, b.key()).unwrap();
        state.pinned = vec![a.clone(), b];
        state.screen = Screen::Pins(Box::default());
        crate::tui::test_support::pins_mut(&mut state).cursor.index = 1;

        unpin_at(&mut state, 1);

        assert_eq!(state.pinned, vec![a.clone()]);
        assert_eq!(
            crate::tui::test_support::pins_mut(&mut state).cursor.index,
            0
        );
        let stored = crate::config::load_config(&dir.path().join("config.toml")).unwrap();
        assert_eq!(stored.pinned, vec![a]);
    }

    #[test]
    fn pins_screen_enter_emits_preview_pin_diff() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        state.pinned = vec![PinnedMapping::fixture("/tmp/a.txt", "g1", "a.txt")];
        let KeyOutcome::Sync(request) = state.handle_key(KeyCode::Enter) else {
            panic!("expected deferred pin diff");
        };
        assert!(request.entry.return_to.is_pins());
        assert_eq!(
            request.intent,
            SyncIntent::Compare {
                upload_orientation: false
            }
        );
        assert_eq!(request.pair.local, std::path::PathBuf::from("/tmp/a.txt"));
    }

    #[test]
    fn pins_screen_enter_is_blocked_for_non_previewable_pair() {
        // Issue #288: `pins_palette_items`'s "Diff pinned pair" already checked previewability,
        // but `handle_key_pins`'s real Enter arm did not — a binary/image pinned pair showed
        // disabled in the palette yet still diffed on a direct keypress. Now shared via
        // `pins_guard`, so the key press is blocked the same way the palette already was.
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        state.pinned = vec![PinnedMapping::fixture("/tmp/logo.png", "g1", "logo.png")];
        assert_eq!(state.handle_key(KeyCode::Enter), KeyOutcome::None);
    }

    #[test]
    fn pins_hscroll_starts_at_zero() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        assert_eq!(pins_ref(&state).cursor.hscroll, 0);
    }

    #[test]
    fn pins_right_scrolls_then_clamps_at_a_bound() {
        let mut state = pins_state_with_long_home_path();
        state.handle_key(KeyCode::Right);
        assert_eq!(
            pins_ref(&state).cursor.hscroll,
            1,
            "Right should advance the scroll"
        );
        // Far past the end clamps to a stable maximum (does not run away).
        for _ in 0..500 {
            state.handle_key(KeyCode::Right);
        }
        let clamped = pins_ref(&state).cursor.hscroll;
        state.handle_key(KeyCode::Right);
        assert_eq!(
            pins_ref(&state).cursor.hscroll,
            clamped,
            "scroll must clamp at its max"
        );
        assert!(clamped > 0, "a long path must be scrollable");
    }

    /// Issue #496: the scroll cap is measured on the row as painted — description, filename,
    /// ages, id — not just the local path, so a long gist description can be scrolled to its
    /// end.
    #[test]
    fn pins_scroll_cap_is_the_painted_row() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        state.pinned = vec![PinnedMapping::fixture("/tmp/a.txt", "g1", "a.txt")];
        state.gist_catalog.owned = vec![GistFile {
            description: "a gist description long enough to run past any terminal width".repeat(3),
            ..GistFile::fixture("g1", "a.txt")
        }];
        state.refresh_pin_sync_cache();
        for _ in 0..1000 {
            state.handle_key(KeyCode::Right);
        }

        let painted = &build_pins_vm(&state).pane.rows[0].label;
        assert_eq!(
            pins_ref(&state).cursor.hscroll,
            crate::tui::text::hscroll_max_for_text(painted)
        );
    }

    #[test]
    fn pins_left_clamps_at_zero() {
        let mut state = pins_state_with_long_home_path();
        state.handle_key(KeyCode::Right);
        state.handle_key(KeyCode::Left);
        state.handle_key(KeyCode::Left);
        assert_eq!(pins_ref(&state).cursor.hscroll, 0);
    }

    #[test]
    fn pins_hscroll_resets_when_selection_moves() {
        let mut state = pins_state_with_long_home_path();
        state
            .pinned
            .push(PinnedMapping::fixture("/tmp/b.txt", "g2", "b.txt"));
        state.handle_key(KeyCode::Right);
        assert!(pins_ref(&state).cursor.hscroll > 0);
        state.handle_key(KeyCode::Down);
        assert_eq!(
            pins_ref(&state).cursor.hscroll,
            0,
            "moving selection resets hscroll"
        );
    }

    fn state_with_pins(rows: &[(&str, &str, &str)]) -> AppState {
        let mut state = initial_state();
        state.cwd = PathBuf::from("/cwd");
        state.screen = Screen::Pins(Box::default());
        state.pinned = rows
            .iter()
            .map(|(lp, id, fname)| PinnedMapping::fixture(PathBuf::from(lp), *id, *fname))
            .collect();
        state
    }

    #[test]
    fn visible_pin_indices_filters_by_path_and_filename() {
        let mut state = state_with_pins(&[
            ("/cwd/.zshrc", "g1", "zshrc"),
            ("/cwd/init.lua", "g2", "init.lua"),
            ("/cwd/notes.md", "g3", "notes.md"),
        ]);
        assert_eq!(state.visible_pin_indices(), vec![0, 1, 2]);

        pins_mut(&mut state).filter_query = "lua".into(); // matches filename of row 1
        assert_eq!(state.visible_pin_indices(), vec![1]);

        pins_mut(&mut state).filter_query = "ZSH".into(); // case-insensitive, matches path of row 0
        assert_eq!(state.visible_pin_indices(), vec![0]);
    }

    #[test]
    fn selected_pin_index_maps_through_filter() {
        let mut state = state_with_pins(&[
            ("/cwd/alpha", "g1", "alpha"),
            ("/cwd/beta", "g2", "beta"),
            ("/cwd/gamma", "g3", "gamma"),
        ]);
        pins_mut(&mut state).filter_query = "gamma".into(); // only row 2 visible
        pins_mut(&mut state).cursor.index = 0; // first (and only) visible row
        assert_eq!(state.selected_pin_index(), Some(2)); // TRUE index, not 0
    }

    #[test]
    fn pins_down_clamps_to_filtered_count() {
        let mut state = state_with_pins(&[
            ("/cwd/a", "g1", "a"),
            ("/cwd/blua", "g2", "blua"),
            ("/cwd/c", "g3", "c"),
        ]);
        pins_mut(&mut state).filter_query = "lua".into(); // 1 visible
        state.handle_key(KeyCode::Down);
        assert_eq!(pins_ref(&state).cursor.index, 0); // clamped to the single filtered row
    }

    #[test]
    fn pins_filter_input_behaviors() {
        let mut state = state_with_pins(&[("/cwd/a", "g1", "a"), ("/cwd/b", "g2", "b")]);
        pins_mut(&mut state).filtering = true;

        // live nav while typing
        state.handle_key(KeyCode::Down);
        assert_eq!(pins_ref(&state).cursor.index, 1);
        assert!(pins_ref(&state).filtering);

        // Tab is a no-op (single pane)
        state.handle_key(KeyCode::Char('a'));
        state.handle_key(KeyCode::Tab);
        assert!(pins_ref(&state).filtering);
        assert_eq!(pins_ref(&state).filter_query, "a");

        // Esc clears + exits
        state.handle_key(KeyCode::Esc);
        assert!(!pins_ref(&state).filtering);
        assert_eq!(pins_ref(&state).filter_query, "");

        // Backspace on empty exits
        pins_mut(&mut state).filtering = true;
        state.handle_key(KeyCode::Backspace);
        assert!(!pins_ref(&state).filtering);

        // Enter keeps query + exits
        pins_mut(&mut state).filtering = true;
        state.handle_key(KeyCode::Char('b'));
        state.handle_key(KeyCode::Enter);
        assert!(!pins_ref(&state).filtering);
        assert_eq!(pins_ref(&state).filter_query, "b");
    }

    #[test]
    fn pins_page_keys_jump_selection() {
        use crossterm::event::KeyModifiers;
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        state.pinned = (0..12)
            .map(|i| {
                PinnedMapping::fixture(
                    PathBuf::from(format!("/cwd/p{i}.txt")),
                    format!("g{i}"),
                    format!("f{i}.txt"),
                )
            })
            .collect();
        state.handle_key_with(KeyCode::Char('f'), KeyModifiers::CONTROL);
        assert_eq!(pins_ref(&state).cursor.index, 10);
        state.handle_key(KeyCode::PageUp);
        assert_eq!(pins_ref(&state).cursor.index, 0);
    }

    #[test]
    fn pins_click_selects_and_double_click_matches_enter() {
        let mut state = state_with_pins(&[("a.txt", "g1", "a.txt"), ("b.txt", "g2", "b.txt")]);
        let hit = PaneHit {
            rect: Rect::new(0, 0, 40, 10),
            offset: 0,
        };
        let mut layout = MouseFrame::default();
        layout.register_pane(PaneTarget::List, hit, 2);
        let out = state.handle_mouse(MouseInput::Click { col: 5, row: 2 }, &layout);
        assert_eq!(out, KeyOutcome::None);
        assert_eq!(pins_ref(&state).cursor.index, 1);
        let mut by_key = state.clone();
        let key_out = by_key.handle_key(KeyCode::Enter);
        let by_mouse = state.handle_mouse(MouseInput::DoubleClick { col: 5, row: 2 }, &layout);
        assert_eq!(by_mouse, key_out);
    }

    /// A click in the pane's blank area (below the rows) does nothing — Pins has no focus
    /// concept to switch, unlike the dual-pane List screen (issue #408).
    #[test]
    fn pins_blank_pane_click_is_a_noop() {
        let mut state = state_with_pins(&[("a.txt", "g1", "a.txt")]);
        pins_mut(&mut state).cursor.select(0);
        let hit = PaneHit {
            rect: Rect::new(0, 0, 40, 10),
            offset: 0,
        };
        let mut layout = MouseFrame::default();
        layout.register_pane(PaneTarget::List, hit, 1);
        // Row 5 is inside the pane rect but past the single rendered row.
        let out = state.handle_mouse(MouseInput::Click { col: 5, row: 5 }, &layout);
        assert_eq!(out, KeyOutcome::None);
        assert_eq!(pins_ref(&state).cursor.index, 0);
    }

    #[test]
    fn palette_esc_returns_to_origin() {
        let mut state = crate::tui::initial_state();
        state.screen = Screen::Pins(Box::default());
        state.open_palette_menu(None);
        assert!(state.screen.is_palette());
        state.handle_key(KeyCode::Esc);
        assert!(state.screen.is_pins());
    }

    #[test]
    fn pin_row_label_shows_home_as_tilde() {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/home/u"));
        let label = pin_row_label(PinLabelParams {
            icon: "✓",
            local_path: &home.join("code/gistui"),
            gist_id: "abc123",
            gist_description: None,
            gist_filename: "notes.txt",
            local_age: "2h",
            gist_age: "3h",
        });
        assert!(
            label.contains("~/code/gistui"),
            "expected ~ home in label, got {label}"
        );
        assert!(!label.contains(home.to_string_lossy().as_ref()));
    }

    /// Issue #347: the gist description leads the identity (before the filename), and the full id
    /// is demoted to a trailing, `#`-prefixed abbreviation rather than sitting between the local
    /// path and the filename.
    #[test]
    fn pin_row_label_leads_with_description_and_abbreviates_id() {
        let label = pin_row_label(PinLabelParams {
            icon: "✓",
            local_path: std::path::Path::new("/tmp/x"),
            gist_id: "abcdef0123456789abcdef0123456789",
            gist_description: Some("My cool gist"),
            gist_filename: "notes.txt",
            local_age: "2h",
            gist_age: "3h",
        });
        assert!(
            label.contains("My cool gist / notes.txt"),
            "description should lead the filename: {label}"
        );
        assert!(
            !label.contains("abcdef0123456789abcdef0123456789"),
            "full id must not appear: {label}"
        );
        assert!(
            label.contains("#abcdef0"),
            "abbreviated id should still be reachable: {label}"
        );
    }

    /// Issue #347: without a known description, the identity falls back to the filename alone
    /// (not a redundant "filename / filename").
    #[test]
    fn pin_row_label_falls_back_to_filename_without_description() {
        let label = pin_row_label(PinLabelParams {
            icon: "✓",
            local_path: std::path::Path::new("/tmp/x"),
            gist_id: "abc123",
            gist_description: None,
            gist_filename: "notes.txt",
            local_age: "2h",
            gist_age: "3h",
        });
        assert!(label.contains("↔  notes.txt "), "got {label}");
        assert!(!label.contains("notes.txt / notes.txt"));
    }

    #[test]
    fn entering_pins_screen_resets_hscroll() {
        let mut state = pins_state_with_long_home_path();
        state.handle_key(KeyCode::Right);
        assert!(pins_ref(&state).cursor.hscroll > 0);
        state.screen = Screen::List;
        state.handle_key(KeyCode::Char('P'));
        assert!(state.screen.is_pins());
        assert_eq!(pins_ref(&state).cursor.hscroll, 0);
    }

    #[test]
    fn pins_vm_reads_cache_not_requiring_disk_for_status() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        state.pinned = vec![PinnedMapping::fixture("notes.txt", "g1", "notes.txt")];
        // Hand-populate cache — builder must not need a real file.
        state.pin_sync_cache = vec![crate::tui::PinSyncCacheEntry {
            status: SyncStatus::InSync,
            local_ts: Some(100),
            remote_ts: Some(100),
        }];
        state.pin_sync_cache_dirty = false;

        let pins = build_pins_vm(&state);
        assert_eq!(pins.pane.empty, ListPaneEmpty::HasRows);
        assert_eq!(pins.pane.rows.len(), 1);
        assert_eq!(pins.pane.rows[0].emphasis, RowEmphasis::None);
        assert!(pins.pane.rows[0].label.contains('✓'));
        assert!(pins.pane.rows[0].label.contains("notes.txt"));
    }

    #[test]
    fn pins_vm_unknown_when_cache_missing() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        state.pinned = vec![PinnedMapping::fixture("a.txt", "g1", "a.txt")];
        state.pin_sync_cache.clear();
        let pins = build_pins_vm(&state);
        assert_eq!(pins.pane.rows[0].emphasis, RowEmphasis::None);
        assert!(pins.pane.rows[0].label.starts_with('?'));
    }

    #[test]
    fn pins_vm_empty_states() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        let pins = build_pins_vm(&state);
        assert_eq!(pins.pane.empty, ListPaneEmpty::NoItems);

        state.pinned = vec![PinnedMapping::fixture("a.txt", "g1", "a.txt")];
        if let Some(p) = state.pins_mut() {
            p.filter_query = crate::tui::TextInput::from("zzz-no-match");
        }
        state.pin_sync_cache = vec![crate::tui::PinSyncCacheEntry::default()];
        let pins = build_pins_vm(&state);
        assert_eq!(pins.pane.empty, ListPaneEmpty::NoFilterMatch);
    }
}
