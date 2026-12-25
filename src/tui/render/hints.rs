//! Makes painted key hints clickable (footers, confirm modals, inline editors).
//!
//! Regions are read back from the painted buffer rather than recomputed from the layout, so a
//! hint that was wrapped, clipped or dropped is simply not clickable; it can never be registered
//! over some other text.

use super::{fit_hints, hint_token};
use crate::tui::screens::confirm::ConfirmKeyVm;
use crate::tui::{HitTarget, MouseFrame};
use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::{buffer::Buffer, layout::Rect, Frame};
use std::ops::Range;

/// Register a one-row `·`-separated footer, trimmed to `area` the way `FooterVm::paint` trims it.
/// Items whose key is in `inert` would do nothing, so they are not click targets either.
pub(crate) fn register_footer_hints(
    frame: &mut Frame,
    layout: &mut MouseFrame,
    area: Rect,
    text: &str,
    inert: &[String],
) {
    let text = fit_hints(text, area.width.saturating_sub(2) as usize);
    let Some((row, start)) = find_painted(frame.buffer_mut(), area, &text) else {
        return;
    };
    let mut at = start;
    for item in text.split('·') {
        let lead = item.len() - item.trim_start().len();
        if !inert.iter().any(|key| key == hint_token(item)) {
            register_item(layout, &row, at + lead, item.trim());
        }
        at += item.len() + '·'.len_utf8();
    }
}

/// Register each of `items` where it is painted inside `area`. The lowest, rightmost match
/// wins: hints follow any user-typed text they share the area with.
pub(crate) fn register_hints(
    frame: &mut Frame,
    layout: &mut MouseFrame,
    area: Rect,
    items: &[&str],
) {
    for item in items {
        if let Some((row, start)) = find_painted(frame.buffer_mut(), area, item) {
            register_item(layout, &row, start, item);
        }
    }
}

/// Register the "Working…" overlay's cancel hint, which only the event loop can act on.
pub(super) fn register_cancel_hint(
    frame: &mut Frame,
    layout: &mut MouseFrame,
    modal: Rect,
    keys: &[ConfirmKeyVm],
) {
    for item in keys.iter().map(ConfirmKeyVm::painted) {
        if let Some((row, start)) = find_painted(frame.buffer_mut(), modal, &item) {
            layout.register(HitTarget::CancelTask, row.rect(start..start + item.len()));
        }
    }
}

fn register_item(layout: &mut MouseFrame, row: &PaintedRow, start: usize, item: &str) {
    for (span, code, modifiers) in hint_keys(item) {
        layout.register(
            HitTarget::Key(code, modifiers),
            row.rect(start + span.start..start + span.end),
        );
    }
}

/// The keys a hint item names, with the byte range of `item` that presses each. A single key
/// owns its label too; alternatives (`n/N hunks`) own just their letter, since the label belongs
/// to both. `Esc/q` is one action. Arrows and prose (`Hunk 1/3`) name no pressable key.
pub(crate) fn hint_keys(item: &str) -> Vec<(Range<usize>, KeyCode, KeyModifiers)> {
    let token = hint_token(item);
    let whole = |code, modifiers| vec![(0..item.len(), code, modifiers)];
    match token {
        "Enter" => return whole(KeyCode::Enter, KeyModifiers::NONE),
        "Esc" | "Esc/q" => return whole(KeyCode::Esc, KeyModifiers::NONE),
        "Tab" => return whole(KeyCode::Tab, KeyModifiers::NONE),
        "Ctrl+p" => return whole(KeyCode::Char('p'), KeyModifiers::CONTROL),
        _ => {}
    }
    match *token.as_bytes() {
        [key] if key.is_ascii_graphic() => whole(KeyCode::Char(key as char), KeyModifiers::NONE),
        [a, b'/', b] if a.is_ascii_graphic() && b.is_ascii_graphic() => vec![
            (0..1, KeyCode::Char(a as char), KeyModifiers::NONE),
            (2..3, KeyCode::Char(b as char), KeyModifiers::NONE),
        ],
        _ => Vec::new(),
    }
}

/// One buffer row as text, with the column each symbol starts at.
struct PaintedRow {
    y: u16,
    text: String,
    /// `(byte offset in text, column)` per symbol, closed by the row's end.
    columns: Vec<(usize, u16)>,
}

impl PaintedRow {
    fn read(buffer: &Buffer, area: Rect, y: u16) -> Self {
        let mut row = Self {
            y,
            text: String::new(),
            columns: Vec::new(),
        };
        let mut x = area.x;
        while x < area.right() {
            let symbol = buffer[(x, y)].symbol();
            row.columns.push((row.text.len(), x));
            row.text.push_str(symbol);
            // A wide symbol leaves a filler cell behind it.
            x += (super::cell_width(symbol) as u16).max(1);
        }
        row.columns.push((row.text.len(), area.right()));
        row
    }

    fn column(&self, byte: usize) -> u16 {
        let i = self.columns.partition_point(|&(start, _)| start < byte);
        self.columns[i.min(self.columns.len() - 1)].1
    }

    fn rect(&self, bytes: Range<usize>) -> Rect {
        let x = self.column(bytes.start);
        Rect::new(x, self.y, self.column(bytes.end).saturating_sub(x), 1)
    }
}

fn find_painted(buffer: &Buffer, area: Rect, text: &str) -> Option<(PaintedRow, usize)> {
    if text.is_empty() {
        return None;
    }
    let area = area.intersection(buffer.area);
    (area.y..area.bottom()).rev().find_map(|y| {
        let row = PaintedRow::read(buffer, area, y);
        let start = row.text.rfind(text)?;
        Some((row, start))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(item: &str) -> Vec<(Range<usize>, KeyCode)> {
        hint_keys(item)
            .into_iter()
            .map(|(span, code, _)| (span, code))
            .collect()
    }

    #[test]
    fn hint_keys_reads_the_leading_token() {
        assert_eq!(codes("d download"), [(0..10, KeyCode::Char('d'))]);
        assert_eq!(codes("/ filter"), [(0..8, KeyCode::Char('/'))]);
        assert_eq!(codes("Esc/q back"), [(0..10, KeyCode::Esc)]);
        assert_eq!(
            codes("n/N hunks"),
            [(0..1, KeyCode::Char('n')), (2..3, KeyCode::Char('N'))]
        );
        assert_eq!(
            hint_keys("Ctrl+p Palette"),
            [(0..14, KeyCode::Char('p'), KeyModifiers::CONTROL)]
        );
        for prose in [
            "↑↓ move",
            "↑↓←→ PgUp/Dn scroll",
            "Hunk 1/3",
            "Files are identical",
            "",
        ] {
            assert_eq!(codes(prose), [], "{prose:?}");
        }
    }

    #[test]
    fn columns_account_for_wide_symbols_before_a_hint() {
        let area = Rect::new(0, 0, 20, 1);
        let mut buffer = Buffer::empty(area);
        buffer.set_string(1, 0, "設定 y  save", ratatui::style::Style::default());
        let (row, start) = find_painted(&buffer, area, "y  save").unwrap();
        assert_eq!(row.rect(start..start + 7), Rect::new(6, 0, 7, 1));
    }

    #[test]
    fn a_clipped_hint_is_not_found() {
        let area = Rect::new(0, 0, 5, 1);
        let mut buffer = Buffer::empty(area);
        buffer.set_string(0, 0, "y  save", ratatui::style::Style::default());
        assert!(find_painted(&buffer, area, "y  save").is_none());
    }
}
