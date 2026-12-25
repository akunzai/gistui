//! Shared fixtures for the `tui` test suites. Test-only: every screen module's
//! `mod tests` builds its `AppState` from here instead of re-deriving one.

use super::*;
use std::path::PathBuf;

pub(super) fn gist_file_ref(gist_id: &str, filename: &str) -> GistFileRef {
    GistFileRef::new(gist_id, filename, None)
}

/// Test helper: mutable HelpState when on Help (creates empty Help if needed).
pub(super) fn help_mut(state: &mut AppState) -> &mut HelpState {
    if !state.screen.is_help() {
        state.screen = Screen::Help(Box::default());
    }
    match &mut state.screen {
        Screen::Help(h) => h.as_mut(),
        _ => unreachable!(),
    }
}

pub(super) fn help_ref(state: &AppState) -> &HelpState {
    state.help().expect("expected Screen::Help")
}

pub(super) fn revision_ref(state: &AppState) -> &RevisionState {
    state.revision().expect("expected Screen::Revisions")
}

pub(super) fn pins_mut(state: &mut AppState) -> &mut PinsState {
    if !state.screen.is_pins() {
        state.screen = Screen::Pins(Box::default());
    }
    state.pins_mut().expect("expected Screen::Pins")
}

pub(super) fn pins_ref(state: &AppState) -> &PinsState {
    state.pins().expect("expected Screen::Pins")
}

pub(super) fn gists_mut(state: &mut AppState) -> &mut GistsManagerState {
    if !state.screen.is_gists() {
        state.screen = Screen::Gists(Box::default());
    }
    state.gist_manager_mut().expect("expected Screen::Gists")
}

pub(super) fn detail_mut(state: &mut AppState) -> &mut DetailState {
    if !state.screen.is_gist_detail() {
        state.screen = Screen::GistDetail(Box::default());
    }
    state.detail_mut().expect("expected Screen::GistDetail")
}

/// Open Confirm with the given action (keeps existing body text when already on Diff/Confirm).
/// Mirrors production `enter_confirm`/`enter_confirm_from_diff` for synchronous tests.
pub(super) fn set_pending(state: &mut AppState, action: PendingAction) {
    if state.screen.is_confirm() {
        if let Some(c) = state.confirm_mut() {
            c.action = action;
        }
        return;
    }
    if state.screen.is_diff() {
        state.enter_confirm_from_diff(action);
        return;
    }
    state.enter_confirm(action, String::new());
}

pub(super) fn set_diff_body(state: &mut AppState, text: impl Into<String>) {
    let text = text.into();
    if matches!(state.screen, Screen::Diff(_) | Screen::Confirm(_)) {
        if let Some(body) = state.scroll_body_mut() {
            body.text = text;
            return;
        }
    }
    // Ensure a Diff payload exists for tests that set body before navigating.
    state.screen = Screen::Diff(Box::new(DiffState {
        body: ScrollBody {
            text,
            ..ScrollBody::default()
        },
        ..DiffState::default()
    }));
}

/// Open a sync Diff as production does (#524): `local` against gist `g1`'s file of the same
/// name, `remote` being the fetched gist side.
pub(super) fn enter_sync_diff(
    state: &mut AppState,
    text: String,
    _remote: String,
    local: std::path::PathBuf,
) {
    let filename = local
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    state.status = None;
    state.enter(Screen::Diff(Box::new(DiffState {
        body: ScrollBody {
            text,
            ..ScrollBody::default()
        },
        merge_dimensions: None,
        identical: false,
        kind: crate::tui::DiffKind::Sync {
            pair: crate::domain::SyncPair {
                local,
                gist: crate::domain::GistFileRef::id_name("g1", filename),
            },
            upload_orientation: false,
        },
        merge: None,
    })));
}

/// A synthetic paired hunk diff for pure screen tests; no filesystem reads.
pub(super) fn enter_hunk_diff(state: &mut AppState, local: &str, gist: &str) {
    state.gist_catalog.owned = vec![GistFile::fixture("g1", "config.toml")];
    enter_sync_diff(state, String::new(), gist.into(), "/tmp/config.toml".into());
    let policy = state.settings.sync_policy();
    let diff = state.diff_mut().unwrap();
    diff.set_merge(crate::merge::Merge::new(
        Some(local.into()),
        gist.into(),
        policy,
    ));
}

/// Open a read-only revision Diff, as the Revisions screen does.
pub(super) fn enter_revision_diff(state: &mut AppState, text: String) {
    state.status = None;
    state.enter(Screen::Diff(Box::new(DiffState {
        body: ScrollBody {
            text,
            ..ScrollBody::default()
        },
        ..DiffState::default()
    })));
}

pub(super) fn set_diff_scroll(state: &mut AppState, scroll: u16) {
    if matches!(state.screen, Screen::Diff(_) | Screen::Confirm(_)) {
        if let Some(body) = state.scroll_body_mut() {
            body.scroll = scroll;
            return;
        }
    }
    state.screen = Screen::Diff(Box::new(DiffState {
        body: ScrollBody {
            scroll,
            ..ScrollBody::default()
        },
        ..DiffState::default()
    }));
}

pub(super) fn state_with_gists() -> AppState {
    let mut state = initial_state();
    state.gist_catalog.owned = vec![
        GistFile {
            description: "demo".into(),
            updated_at: "2026-06-10T00:00:00Z".into(),
            created_at: "2026-06-01T00:00:00Z".into(),
            ..GistFile::fixture("g1", "a.txt")
        },
        GistFile {
            description: "demo".into(),
            updated_at: "2026-06-10T00:00:00Z".into(),
            created_at: "2026-06-01T00:00:00Z".into(),
            ..GistFile::fixture("g1", "b.txt")
        },
    ];
    gists_mut(&mut state).cursor.index = 0;
    state
}

pub(super) fn state_with_local_paths(paths: &[&str]) -> AppState {
    let mut state = initial_state();
    state.cwd = PathBuf::from("/cwd");
    state.locals = paths
        .iter()
        .map(|p| LocalCandidate {
            path: PathBuf::from(p),
            modified: None,
        })
        .collect();
    state
}

pub(super) fn list_state_with_matches() -> AppState {
    let mut state = initial_state();
    state.locals = vec![
        LocalCandidate {
            path: std::path::PathBuf::from("/cwd/settings.json"),
            modified: None,
        },
        LocalCandidate {
            path: std::path::PathBuf::from("/cwd/other.txt"),
            modified: None,
        },
    ];
    state.gist_catalog.owned = vec![
        GistFile {
            description: "Zed".into(),
            public: true,
            updated_at: "x".into(),
            created_at: "x".into(),
            ..GistFile::fixture("a", "settings.json")
        },
        GistFile {
            description: "misc".into(),
            public: true,
            updated_at: "x".into(),
            created_at: "x".into(),
            ..GistFile::fixture("b", "zzz.txt")
        },
    ];
    state.local_cursor.index = 0;
    state.gist_cursor.index = 0;
    state
}

pub(super) fn state_with_two_gists() -> AppState {
    let mut state = initial_state();
    state.gist_catalog.owned = vec![
        GistFile {
            description: "My Ghostty config".into(),
            public: true,
            updated_at: "x".into(),
            created_at: "x".into(),
            ..GistFile::fixture("a", "config.ghostty")
        },
        GistFile {
            description: "SSH config".into(),
            updated_at: "x".into(),
            created_at: "x".into(),
            ..GistFile::fixture("b", "ssh_config")
        },
    ];
    state.focus = FocusPane::Gist;
    state
}

pub(super) fn state_with_selection() -> AppState {
    let mut state = initial_state();
    state.locals = vec![LocalCandidate {
        path: PathBuf::from("/tmp/settings.json"),
        modified: None,
    }];
    state.gist_catalog.owned = vec![GistFile {
        description: "settings".into(),
        updated_at: "x".into(),
        created_at: "x".into(),
        ..GistFile::fixture("a", "settings.json")
    }];
    state.focus = FocusPane::Gist;
    state
}

/// A state rooted at `dir` whose pins, in memory and in `dir/config.toml` (its
/// [`crate::config_store::ConfigStore`]), are just `mapping` — for tests of a path that writes
/// the config (issue #509).
pub(super) fn state_with_stored_pin(dir: &std::path::Path, mapping: PinnedMapping) -> AppState {
    let path = dir.join("config.toml");
    let mut config = crate::config::AppConfig::default();
    config.pinned.push(mapping.clone());
    crate::config::save_config(&path, &config).unwrap();
    let mut state = initial_state();
    state.cwd = dir.to_path_buf();
    state.pinned = vec![mapping];
    state.config_store = crate::config_store::ConfigStore::at(path);
    state
}

pub(super) fn state_ready_to_create() -> AppState {
    let mut state = initial_state();
    state.locals = vec![LocalCandidate {
        path: PathBuf::from("/tmp/config.toml"),
        modified: None,
    }];
    state
}

pub(super) fn pins_state_with_long_home_path() -> AppState {
    let mut state = initial_state();
    state.screen = Screen::Pins(Box::default());
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/home/u"));
    state.pinned = vec![PinnedMapping::fixture(
        home.join("code/very/deeply/nested/project/config.json"),
        "g1",
        "config.json",
    )];
    pins_mut(&mut state).cursor.index = 0;
    state
}

/// A runner for a test that must not reach `gh`: it has no scripted output, so any call
/// fails instead of spawning a real process (issue #511).
pub(super) fn no_runner() -> super::bg::SharedRunner {
    std::sync::Arc::new(crate::actions::test_support::SeqRunner::new(Vec::new()))
}

/// An idle [`Jobs`] for tests that call into `dispatch`'s routing layer (issue #421).
///
/// `Jobs::startup`'s `fetch_gists` flag is what keeps `GistRefresh::new` from calling
/// `start` — pass `false` and no thread is spawned, so a test can hand a real `Jobs` to
/// `route_outcome` and still assert that an arm returned early without starting work.
pub(super) fn idle_jobs() -> super::bg::Jobs {
    super::bg::Jobs::startup(None, false, &crate::domain::GistCatalog::default())
}

/// A [`Jobs`] registry whose action adapter records job specs and drops their closures.
/// This reaches dispatch's spawn arms without starting threads or invoking `gh` (#422).
pub(super) fn recording_jobs() -> (super::bg::Jobs, super::bg::RecordedActionJobs) {
    super::bg::Jobs::recording(&crate::domain::GistCatalog::default())
}

/// Paint one full frame, hover and overlays included, as the event loop does.
pub(super) fn paint(
    state: &AppState,
    width: u16,
    height: u16,
) -> (MouseFrame, ratatui::buffer::Buffer) {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    let mut layout = MouseFrame::default();
    let mut feedback = render::RenderFeedback::default();
    terminal
        .draw(|frame| render::render(frame, state, &mut layout, &mut feedback))
        .unwrap();
    (layout, terminal.backend().buffer().clone())
}

/// Where `text` is painted: the lowest row holding it, and its first column there. Rows are
/// assumed to hold only single-width symbols up to the match.
pub(super) fn painted_at(buffer: &ratatui::buffer::Buffer, text: &str) -> (u16, u16) {
    (0..buffer.area.height)
        .rev()
        .find_map(|y| {
            let row: String = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            let byte = row.find(text)?;
            Some((row[..byte].chars().count() as u16, y))
        })
        .unwrap_or_else(|| panic!("{text:?} is not painted"))
}

/// Paint at 140x30 and single-click the first cell of `text`.
pub(super) fn click_painted(state: &mut AppState, text: &str) -> KeyOutcome {
    let (layout, buffer) = paint(state, 140, 30);
    let (col, row) = painted_at(&buffer, text);
    state.handle_mouse(MouseInput::Click { col, row }, &layout)
}

/// A loaded Comments tab whose oldest page so far is `oldest_page`.
pub(super) fn loaded_comments(
    comments: Vec<crate::domain::GistComment>,
    oldest_page: u32,
) -> Comments {
    Comments::Loaded(CommentThread {
        total: comments.len() as u32,
        comments,
        oldest_page,
    })
}
