//! What every full-screen view shares around its body: the top bar, the footer and the close
//! button. A screen describes its footer as a [`FooterVm`] and paints its body into the space
//! left over; sizing, painting and clickable hints cannot then disagree about it (#626).

use super::chrome::{hint_line, input_line, render_close_button, render_top_bar, wrap_line_count};
use super::fit_hints;
use super::hints::{register_footer_hints, register_hints};
use crate::tui::view_model::ChromeVm;
use crate::tui::{keymap, AppState, HitTarget, MouseFrame, TextInput};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    widgets::{Block, Padding, Paragraph, Wrap},
    Frame,
};

/// Rows the body keeps when a long status would otherwise push it out.
const MIN_BODY_ROWS: u16 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FooterVm {
    /// Row above the body; none when empty.
    title: String,
    body: FooterBody,
    /// Hints worth clicking that sit in the title or in prose. [`FooterBody::Hints`] needs none.
    clickable: &'static [&'static str],
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FooterBody {
    /// `·`-separated key hints: coloured, trimmed to one row, clickable.
    Hints(String),
    /// Prose, wrapped so none of it is lost.
    Text(String),
    /// A live text input.
    Input {
        prefix: String,
        input: TextInput,
        suffix: &'static str,
    },
}

impl FooterVm {
    fn new(body: FooterBody) -> Self {
        Self {
            title: String::new(),
            body,
            clickable: &[],
        }
    }

    /// A one-shot status when there is one, else the key hints it stands in for.
    pub(crate) fn status_or_hints(status: Option<&str>, hints: impl Into<String>) -> Self {
        match status {
            Some(message) => Self::text(message),
            None => Self::new(FooterBody::Hints(hints.into())),
        }
    }

    pub(crate) fn text(text: impl Into<String>) -> Self {
        Self::new(FooterBody::Text(text.into()))
    }

    pub(crate) fn input(prefix: impl Into<String>, input: TextInput, suffix: &'static str) -> Self {
        Self::new(FooterBody::Input {
            prefix: prefix.into(),
            input,
            suffix,
        })
    }

    pub(crate) fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    pub(crate) fn with_clickable(mut self, hints: &'static [&'static str]) -> Self {
        self.clickable = hints;
        self
    }

    /// The body as plain text; an input shows its cursor as `_`, the cell it takes when painted.
    fn plain(&self) -> String {
        match &self.body {
            FooterBody::Hints(text) | FooterBody::Text(text) => text.clone(),
            FooterBody::Input {
                prefix,
                input,
                suffix,
            } => format!("{prefix}{input}_{suffix}"),
        }
    }

    /// Rows to reserve at `width`; zero when there is nothing to show.
    fn height(&self, width: u16) -> u16 {
        let text = self.plain();
        let body = match &self.body {
            _ if text.is_empty() => 0,
            FooterBody::Hints(_) => 1,
            _ => wrap_line_count(&text, width.saturating_sub(2)),
        };
        body + u16::from(!self.title.is_empty())
    }

    fn paint(&self, frame: &mut Frame, area: Rect, state: &AppState) {
        let theme = state.settings.theme();
        let para = match &self.body {
            FooterBody::Hints(text) => {
                let text = fit_hints(text, area.width.saturating_sub(2) as usize);
                let bindings = keymap::for_screen(&state.screen);
                Paragraph::new(hint_line(&text, bindings, &theme))
            }
            FooterBody::Text(text) => Paragraph::new(text.clone()),
            FooterBody::Input {
                prefix,
                input,
                suffix,
            } => Paragraph::new(input_line(prefix, input, suffix)),
        };
        let mut block = Block::default()
            .style(theme.base_style())
            .padding(Padding::horizontal(1));
        // ratatui gives even an empty title a row, which would hide a one-row footer.
        if !self.title.is_empty() {
            block = block.title(self.title.clone());
        }
        frame.render_widget(
            para.style(theme.base_style())
                .wrap(Wrap { trim: true })
                .block(block),
            area,
        );
    }

    fn register(&self, frame: &mut Frame, area: Rect, layout: &mut MouseFrame) {
        if let FooterBody::Hints(text) = &self.body {
            register_footer_hints(frame, layout, area, text);
        }
        // Hints in the title must not match the same words typed into the input below it.
        let clickable = if self.title.is_empty() {
            area
        } else {
            Rect {
                height: area.height.min(1),
                ..area
            }
        };
        register_hints(frame, layout, clickable, self.clickable);
    }
}

#[cfg(test)]
impl FooterVm {
    pub(crate) fn contains(&self, needle: &str) -> bool {
        self.plain().contains(needle)
    }

    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    pub(crate) fn is_hints(&self) -> bool {
        matches!(self.body, FooterBody::Hints(_))
    }
}

/// Paint a full-screen view: `body` gets what the top bar and `footer` leave. `close` is off for
/// the List, which has nowhere to close to, and while a modal carries its own button.
pub(crate) fn render_screen_frame(
    frame: &mut Frame,
    state: &AppState,
    chrome: &ChromeVm,
    layout: &mut MouseFrame,
    footer: Option<&FooterVm>,
    close: bool,
    body: impl FnOnce(&mut Frame, Rect, &mut MouseFrame),
) {
    let theme = state.settings.theme();
    let area = frame.area();
    let area = render_top_bar(frame, area, &theme, chrome.mouse_enabled, layout);
    let footer_rows = footer.map_or(0, |f| f.height(area.width));
    let [body_area, footer_area] = Layout::vertical([
        Constraint::Min(MIN_BODY_ROWS),
        Constraint::Length(footer_rows),
    ])
    .areas(area);
    body(frame, body_area, layout);
    if let Some(footer) = footer {
        footer.paint(frame, footer_area, state);
        if chrome.mouse_enabled {
            footer.register(frame, footer_area, layout);
        }
    }
    if close && chrome.mouse_enabled {
        let button = render_close_button(frame, area, &theme);
        layout.register(HitTarget::Close, button);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::render::MINIMAL_HINT;
    use crate::tui::test_support::{
        click_painted, enter_hunk_diff, paint, pins_mut, pins_ref, state_with_two_gists,
    };
    use crate::tui::{initial_state, Screen};
    use crossterm::event::{KeyCode, KeyModifiers};

    #[test]
    fn a_status_replaces_the_hints() {
        let status = FooterVm::status_or_hints(Some("already in sync"), MINIMAL_HINT);
        assert!(!status.is_hints() && status.contains("already in sync"));
        assert!(FooterVm::status_or_hints(None, MINIMAL_HINT).is_hints());
    }

    #[test]
    fn height_fits_the_content() {
        let hints = |text: &str| FooterVm::status_or_hints(None, text);
        assert_eq!(hints("").height(100), 0);
        assert_eq!(hints("aaa bbb ccc").height(9), 1); // hints are trimmed, not wrapped (#342)
        assert_eq!(FooterVm::text("aaa bbb ccc").height(9), 2); // inner width 7
        assert_eq!(FooterVm::text("/x_").with_title("Filter").height(100), 2);
    }

    /// Every screen that reports through the footer shows the whole message, and any key
    /// dismisses it.
    #[test]
    fn a_long_status_is_readable_and_dismissed_by_a_key_on_every_screen() {
        let message = format!("{} reopen before saving", "the file changed ".repeat(6));
        for screen in [
            Screen::List,
            Screen::Pins(Box::default()),
            Screen::Gists(Box::default()),
            Screen::GistDetail(Box::default()),
            Screen::Revisions(Box::default()),
            Screen::Preview(Box::default()),
            Screen::Diff(Box::default()),
            Screen::Config(Box::default()),
        ] {
            let mut state = initial_state();
            state.screen = screen;
            state.set_status(message.as_str());
            let (_, buffer) = paint(&state, 80, 24);
            let text: String = buffer.content().iter().map(|cell| cell.symbol()).collect();
            let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                words(&text).contains(&words(&message)),
                "{:?}",
                state.screen
            );
            for key in [KeyCode::Down, KeyCode::Char('w')] {
                state.set_status(message.as_str());
                state.handle_key(key);
                assert_eq!(state.status, None, "{key:?} on {:?}", state.screen);
            }
        }
    }

    #[test]
    fn a_hint_typed_into_the_filter_does_not_take_the_click_from_the_real_one() {
        let mut state = initial_state();
        state.screen = Screen::Pins(Box::default());
        let pins = pins_mut(&mut state);
        pins.filtering = true;
        "Enter apply"
            .chars()
            .for_each(|c| pins.filter_query.insert(c));
        click_painted(&mut state, "Enter apply"); // the lowest match: the typed text
        assert!(pins_ref(&state).filtering);
    }

    #[test]
    fn footer_hints_behind_the_edit_modal_are_not_clickable() {
        let mut state = state_with_two_gists();
        let gist_id = state.gist_catalog.owned[0].gist_id.clone();
        state.open_gist_detail(gist_id);
        state.editing_description = true;
        click_painted(&mut state, "; Menu");
        assert_eq!(state.description_input.to_string(), "");
    }

    /// No terminal size may crash a screen or what can open over it (#631).
    #[test]
    fn every_screen_paints_at_any_small_size() {
        let mut states = Vec::new();
        for screen in [
            Screen::List,
            Screen::Pins(Box::default()),
            Screen::Gists(Box::default()),
            Screen::Revisions(Box::default()),
            Screen::Preview(Box::default()),
            Screen::Diff(Box::default()),
            Screen::Config(Box::default()),
            Screen::Help(Box::default()),
        ] {
            let mut state = state_with_two_gists();
            state.screen = screen;
            for (key, modifiers) in [
                (KeyCode::Char(';'), KeyModifiers::NONE),
                (KeyCode::Char('p'), KeyModifiers::CONTROL),
            ] {
                let mut over = state.clone();
                over.handle_key_with(key, modifiers);
                states.push(over);
            }
            states.push(state);
        }
        let mut detail = state_with_two_gists();
        detail.open_gist_detail(detail.gist_catalog.owned[0].gist_id.clone());
        states.push(detail.clone());
        detail.editing_description = true;
        states.push(detail);
        let mut hunks = initial_state();
        enter_hunk_diff(&mut hunks, "a\nsame\nb\n", "x\nsame\ny\n");
        states.push(hunks.clone());
        hunks.handle_key(KeyCode::Char(']'));
        hunks.handle_key(KeyCode::Char('s'));
        assert!(hunks.screen.is_confirm());
        states.push(hunks);
        let mut busy = initial_state();
        busy.bg_task_msg = Some("Working…".into());
        states.push(busy);

        for state in &states {
            for (width, height) in (1..=60)
                .step_by(3)
                .map(|w| (w, 24))
                .chain((1..=12).flat_map(|h| [(1, h), (12, h), (34, h), (80, h)]))
            {
                let painted = std::panic::catch_unwind(|| paint(state, width, height));
                assert!(painted.is_ok(), "{width}x{height}: {:?}", state.screen);
            }
        }
    }
}
