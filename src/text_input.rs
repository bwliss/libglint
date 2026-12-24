// SPDX-License-Identifier: Apache-2.0
//! Reusable single-line text-input editing state shared by every Glint
//! consumer (settings search, font filter, widget sheet, launcher, Files).
//!
//! The edit model is deliberately renderer- and platform-free: callers own
//! the pointer/keyboard events and the clipboard, this type owns the text,
//! caret (`cursor`), selection anchor and the editing operations (typing,
//! deletion, movement, word select, clipboard shortcuts, undo). All indices
//! are byte offsets on `char` boundaries. Painters draw the selection with
//! [`TextEdit::selection`] and the caret with
//! [`TextEdit::caret_x`](TextEdit::caret_x) (or `widgets::text_caret`).

/// Undo/redo stacks for a [`TextEdit`], storable separately when callers
/// persist only text/cursor/anchor between events. Carries the caret
/// blink tracker so reconstructed edits keep blink phase.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEditHistory {
    undo: Vec<(String, usize, usize)>,
    redo: Vec<(String, usize, usize)>,
    blink: crate::widgets::CaretBlink,
}

impl TextEditHistory {
    /// Restarts the caret blink visible at `now_ms`.
    pub fn reset_blink(&mut self, now_ms: u64) {
        self.blink.reset(now_ms);
    }

    /// Whether the caret is visible at `now_ms` (pure from the epoch).
    pub fn blink_visible_at(&self, now_ms: u64) -> bool {
        self.blink.visible_at(now_ms)
    }

    /// Notices the blink phase at `now_ms`; true on a flip (repaint).
    pub fn tick_blink(&mut self, now_ms: u64) -> bool {
        self.blink.tick(now_ms)
    }
}

/// Editing state for one single-line text field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEdit {
    text: String,
    /// Caret position (byte index, on a char boundary).
    cursor: usize,
    /// Selection anchor (byte index). Selection is `anchor..cursor`.
    anchor: usize,
    history: Vec<(String, usize, usize)>,
    redo: Vec<(String, usize, usize)>,
    blink: crate::widgets::CaretBlink,
}

impl TextEdit {
    /// An empty field with the caret at the start.
    pub fn new() -> Self {
        Self::default()
    }

    /// A field pre-filled with `text`, caret at the end, nothing selected.
    pub fn with_text(text: impl Into<String>) -> Self {
        let text = text.into();
        let cursor = text.len();
        Self {
            text,
            cursor,
            anchor: cursor,
            history: Vec::new(),
            redo: Vec::new(),
            blink: crate::widgets::CaretBlink::new(),
        }
    }

    /// Builds an edit state from existing storage (callers that keep the
    /// string separately can round-trip through [`TextEdit::from_parts`]/[`TextEdit::into_parts`]).
    pub fn from_parts(text: String, cursor: usize, anchor: usize) -> Self {
        let mut edit = Self {
            text,
            cursor: 0,
            anchor: 0,
            history: Vec::new(),
            redo: Vec::new(),
            blink: crate::widgets::CaretBlink::new(),
        };
        edit.cursor = edit.clamp_index(cursor);
        edit.anchor = edit.clamp_index(anchor);
        edit
    }

    /// Builds an edit state from storage plus its persisted undo/redo stacks.
    pub fn from_parts_with_history(
        text: String,
        cursor: usize,
        anchor: usize,
        history: TextEditHistory,
    ) -> Self {
        let mut edit = Self::from_parts(text, cursor, anchor);
        edit.history = history.undo;
        edit.redo = history.redo;
        edit.blink = history.blink;
        edit
    }

    /// Snapshot of the undo/redo stacks to store alongside text/cursor/anchor.
    pub fn history(&self) -> TextEditHistory {
        TextEditHistory {
            undo: self.history.clone(),
            redo: self.redo.clone(),
            blink: self.blink,
        }
    }

    /// Restarts the caret blink visible at `now_ms` (focus gain, clicks).
    pub fn reset_blink(&mut self, now_ms: u64) {
        self.blink.reset(now_ms);
    }

    /// Whether the caret is visible at `now_ms` (pure; always in track
    /// with the last reset, edited or not).
    pub fn caret_visible_at(&self, now_ms: u64) -> bool {
        self.blink.visible_at(now_ms)
    }

    /// Notices the blink phase at `now_ms`; true on a flip (repaint).
    pub fn tick_caret(&mut self, now_ms: u64) -> bool {
        self.blink.tick(now_ms)
    }

    /// Applies one key at wall-clock `now_ms`, restarting the caret
    /// blink whenever the key is handled — the timed counterpart of
    /// [`Self::apply_key`] that keeps the caret in track after edits.
    pub fn apply_key_at(
        &mut self,
        key: &TextInputKey,
        shift: bool,
        ctrl: bool,
        now_ms: u64,
    ) -> TextEditOutcome {
        let outcome = self.apply_key(key, shift, ctrl);
        if outcome.handled {
            self.blink.reset(now_ms);
        }
        outcome
    }

    /// Returns whether an earlier edit can be restored.
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    /// Returns whether a later edit can be restored.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Clears undo and redo history.
    pub fn clear_history(&mut self) {
        self.history.clear();
        self.redo.clear();
    }

    /// Splits back into `(text, cursor, anchor)` storage.
    pub fn into_parts(self) -> (String, usize, usize) {
        (self.text, self.cursor, self.anchor)
    }

    /// Returns the current text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the cursor position as a character index.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Returns the selection anchor as a character index.
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// Selected byte range `(start, end)`, `start <= end`; empty when the
    /// caret is collapsed.
    pub fn selection(&self) -> (usize, usize) {
        (self.anchor.min(self.cursor), self.anchor.max(self.cursor))
    }

    /// Returns whether a text range is selected.
    pub fn has_selection(&self) -> bool {
        self.anchor != self.cursor
    }

    /// Returns the selected text.
    pub fn selected_text(&self) -> &str {
        let (start, end) = self.selection();
        &self.text[start..end]
    }

    /// Returns whether the text is empty.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn clamp_index(&self, index: usize) -> usize {
        let mut index = index.min(self.text.len());
        while index > 0 && !self.text.is_char_boundary(index) {
            index -= 1;
        }
        index
    }

    fn push_history(&mut self) {
        self.history
            .push((self.text.clone(), self.cursor, self.anchor));
        if self.history.len() > 100 {
            self.history.remove(0);
        }
        self.redo.clear();
    }

    /// Replaces the text (e.g. a filter reset), keeping the caret clamped
    /// inside the new text and collapsing the selection to it.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.clamp_index(self.cursor);
        self.anchor = self.cursor;
        self.history.clear();
        self.redo.clear();
    }

    /// Moves the caret to `index` (clamped to a boundary). With `extend`
    /// the anchor stays put, growing/shrinking the selection; otherwise the
    /// selection collapses onto the caret.
    pub fn set_cursor(&mut self, index: usize, extend: bool) {
        self.cursor = self.clamp_index(index);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    /// Selects the full text.
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    /// Clears the current selection.
    pub fn clear_selection(&mut self) {
        self.anchor = self.cursor;
    }

    fn prev_char(&self, mut index: usize) -> usize {
        index = self.clamp_index(index);
        if index == 0 {
            return 0;
        }
        match self.text[..index].char_indices().next_back() {
            Some((start, _)) => start,
            None => 0,
        }
    }

    fn next_char(&self, index: usize) -> usize {
        let index = self.clamp_index(index);
        match self.text[index..].chars().next() {
            Some(ch) => index + ch.len_utf8(),
            None => self.text.len(),
        }
    }

    /// Word-start boundary at or before `index` (skips whitespace first,
    /// then the word itself), for Ctrl+Left / double-click.
    fn word_start_before(&self, index: usize) -> usize {
        let index = self.clamp_index(index);
        let mut pos = index;
        while pos > 0 {
            let prev = self.prev_char(pos);
            if self.text[prev..pos].chars().all(char::is_whitespace) {
                pos = prev;
            } else {
                break;
            }
        }
        while pos > 0 {
            let prev = self.prev_char(pos);
            if self.text[prev..pos].chars().all(|ch| !ch.is_whitespace()) {
                pos = prev;
            } else {
                break;
            }
        }
        pos
    }

    /// Word-end boundary at or after `index`, for Ctrl+Right.
    fn word_end_after(&self, index: usize) -> usize {
        let index = self.clamp_index(index);
        let mut pos = index;
        while pos < self.text.len() {
            let next = self.next_char(pos);
            if self.text[pos..next].chars().all(char::is_whitespace) {
                pos = next;
            } else {
                break;
            }
        }
        while pos < self.text.len() {
            let next = self.next_char(pos);
            if self.text[pos..next].chars().all(|ch| !ch.is_whitespace()) {
                pos = next;
            } else {
                break;
            }
        }
        pos
    }

    /// Moves the caret one char (or one word with `word`) left/right.
    /// Without `extend`, a selection collapses to its near edge first, like
    /// native text fields.
    pub fn move_cursor(&mut self, direction: i32, extend: bool, word: bool) {
        if !extend && self.has_selection() && !word {
            let (start, end) = self.selection();
            self.cursor = if direction < 0 { start } else { end };
            self.anchor = self.cursor;
            return;
        }
        let target = if word {
            if direction < 0 {
                self.word_start_before(self.cursor)
            } else {
                self.word_end_after(self.cursor)
            }
        } else if direction < 0 {
            self.prev_char(self.cursor)
        } else {
            self.next_char(self.cursor)
        };
        self.set_cursor(target, extend);
    }

    /// Moves the cursor to the start; `extend` keeps the selection anchor.
    pub fn home(&mut self, extend: bool) {
        self.anchor = if extend { self.anchor } else { 0 };
        self.cursor = 0;
        if !extend {
            self.anchor = 0;
        }
    }

    /// Moves the cursor to the end; `extend` keeps the selection anchor.
    pub fn end(&mut self, extend: bool) {
        let end = self.text.len();
        if !extend {
            self.anchor = end;
        }
        self.cursor = end;
    }

    /// Selects the word touching byte `index` (double-click). Empty range
    /// when the index sits on whitespace with no word adjacent on the left.
    pub fn select_word_at(&mut self, index: usize) {
        let (start, end) = word_range_at(&self.text, self.clamp_index(index));
        self.anchor = start;
        self.cursor = end;
    }

    /// Inserts `text` (control characters filtered out), replacing any
    /// selection. Returns whether the text changed.
    pub fn insert_text(&mut self, text: &str) -> bool {
        let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
        self.insert_text_raw(&cleaned)
    }

    /// Inserts `text` verbatim (including newlines), replacing any
    /// selection. Used by multi-line callers such as the Notes widget;
    /// single-line callers should use [`Self::insert_text`].
    pub fn insert_text_raw(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.push_history();
        let (start, end) = self.selection();
        self.text.replace_range(start..end, text);
        self.cursor = start + text.len();
        self.anchor = self.cursor;
        true
    }

    /// Deletes the selection, or the char before the caret. Returns whether
    /// the text changed.
    pub fn backspace(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        if self.cursor == 0 {
            return false;
        }
        self.push_history();
        let prev = self.prev_char(self.cursor);
        self.text.replace_range(prev..self.cursor, "");
        self.cursor = prev;
        self.anchor = self.cursor;
        true
    }

    /// Deletes one word before the caret (Ctrl+Backspace), or the
    /// selection when there is one. Returns whether the text changed.
    pub fn delete_word_left(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        if self.cursor == 0 {
            return false;
        }
        let start = self.word_start_before(self.cursor);
        if start == self.cursor {
            return false;
        }
        self.push_history();
        self.text.replace_range(start..self.cursor, "");
        self.cursor = start;
        self.anchor = start;
        true
    }

    /// Deletes one word after the caret (Ctrl+Delete), or the selection
    /// when there is one. Returns whether the text changed.
    pub fn delete_word_right(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        if self.cursor >= self.text.len() {
            return false;
        }
        let end = self.word_end_after(self.cursor);
        if end == self.cursor {
            return false;
        }
        self.push_history();
        self.text.replace_range(self.cursor..end, "");
        self.anchor = self.cursor;
        true
    }

    /// Deletes the selection, or the char after the caret. Returns whether
    /// the text changed.
    pub fn delete(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        if self.cursor >= self.text.len() {
            return false;
        }
        self.push_history();
        let next = self.next_char(self.cursor);
        self.text.replace_range(self.cursor..next, "");
        self.anchor = self.cursor;
        true
    }

    /// Deletes the current selection. Returns whether the text changed.
    pub fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        self.push_history();
        let (start, end) = self.selection();
        self.text.replace_range(start..end, "");
        self.cursor = start;
        self.anchor = start;
        true
    }

    /// Undoes the last edit. Returns whether anything was restored.
    pub fn undo(&mut self) -> bool {
        match self.history.pop() {
            Some((text, cursor, anchor)) => {
                self.redo
                    .push((self.text.clone(), self.cursor, self.anchor));
                if self.redo.len() > 100 {
                    self.redo.remove(0);
                }
                self.text = text;
                self.cursor = self.clamp_index(cursor);
                self.anchor = self.clamp_index(anchor);
                true
            }
            None => false,
        }
    }

    /// Re-applies the last undone edit. Returns whether anything changed.
    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some((text, cursor, anchor)) => {
                self.history
                    .push((self.text.clone(), self.cursor, self.anchor));
                if self.history.len() > 100 {
                    self.history.remove(0);
                }
                self.text = text;
                self.cursor = self.clamp_index(cursor);
                self.anchor = self.clamp_index(anchor);
                true
            }
            None => false,
        }
    }

    /// X-pixel offset of the caret from the text start, measured with
    /// `measure` (e.g. `|s| full_text_width(s, size, 0.0)`).
    pub fn caret_x(&self, measure: impl Fn(&str) -> f32) -> f32 {
        measure(&self.text[..self.cursor])
    }

    /// Places the caret at the char boundary nearest pixel offset `x`
    /// (used for click-to-caret and drag selection). With `extend` the
    /// anchor is kept. Returns the new caret index.
    pub fn place_cursor_at_x(
        &mut self,
        x: f32,
        extend: bool,
        measure: impl Fn(&str) -> f32,
    ) -> usize {
        let index = index_for_x(&self.text, x, &measure);
        self.set_cursor(index, extend);
        self.cursor
    }

    /// Applies one keyboard edit. `ctrl` turns a character insert into the
    /// usual shortcuts (A select-all, C copy, X cut, V paste-requested,
    /// Z undo, Y redo-as-undo is not modelled) and Left/Right into word
    /// movement. Clipboard I/O stays with the caller: `copy`/`cut` carry
    /// the string to write to the clipboard; `paste_requested` asks the
    /// caller to read the clipboard and feed it back via [`TextEdit::insert_text`]
    /// (or [`apply_paste`](Self::apply_paste)).
    pub fn apply_key(&mut self, key: &TextInputKey, shift: bool, ctrl: bool) -> TextEditOutcome {
        let mut outcome = TextEditOutcome::default();
        match key {
            TextInputKey::Insert(text) if ctrl => {
                let mut chars = text.chars();
                if let (Some(ch), None) = (chars.next(), chars.next()) {
                    match ch.to_ascii_lowercase() {
                        'a' => {
                            self.select_all();
                            outcome.handled = true;
                            return outcome;
                        }
                        'c' => {
                            if self.has_selection() {
                                outcome.copy = Some(self.selected_text().to_owned());
                            }
                            outcome.handled = true;
                            return outcome;
                        }
                        'x' => {
                            if self.has_selection() {
                                outcome.copy = Some(self.selected_text().to_owned());
                                outcome.changed = self.delete_selection();
                            }
                            outcome.handled = true;
                            return outcome;
                        }
                        'v' => {
                            outcome.paste_requested = true;
                            outcome.handled = true;
                            return outcome;
                        }
                        'z' => {
                            outcome.changed = if shift { self.redo() } else { self.undo() };
                            outcome.handled = true;
                            return outcome;
                        }
                        'y' => {
                            outcome.changed = self.redo();
                            outcome.handled = true;
                            return outcome;
                        }
                        _ => {}
                    }
                }
                // Unknown Ctrl+letter must never leak into the field as text.
                outcome.handled = true;
            }
            TextInputKey::Insert(text) => {
                outcome.changed = self.insert_text(text);
                outcome.handled = outcome.changed;
            }
            TextInputKey::Backspace => {
                outcome.changed = if ctrl {
                    self.delete_word_left()
                } else {
                    self.backspace()
                };
                outcome.handled = true;
            }
            TextInputKey::Delete => {
                outcome.changed = if ctrl {
                    self.delete_word_right()
                } else {
                    self.delete()
                };
                outcome.handled = true;
            }
            TextInputKey::Left => {
                self.move_cursor(-1, shift, ctrl);
                outcome.handled = true;
            }
            TextInputKey::Right => {
                self.move_cursor(1, shift, ctrl);
                outcome.handled = true;
            }
            TextInputKey::Home => {
                self.home(shift);
                outcome.handled = true;
            }
            TextInputKey::End => {
                self.end(shift);
                outcome.handled = true;
            }
        }
        outcome
    }

    /// Pastes clipboard `text` at the caret (replacing the selection).
    pub fn apply_paste(&mut self, text: &str) -> bool {
        self.insert_text(text)
    }
}

/// One keystroke for [`TextEdit::apply_key`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextInputKey {
    /// Printable text (already layout-decoded by the caller).
    Insert(String),
    /// Delete the character before the cursor.
    Backspace,
    /// Delete the character after the cursor.
    Delete,
    /// Move the cursor left.
    Left,
    /// Move the cursor right.
    Right,
    /// Move to the start of the text.
    Home,
    /// Move to the end of the text.
    End,
}

/// Result of [`TextEdit::apply_key`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEditOutcome {
    /// The keypress was consumed by the field (even when nothing changed,
    /// e.g. Backspace at position 0 — callers should still not fall through
    /// to page shortcuts).
    pub handled: bool,
    /// Text or selection changed; repaint (and reset the caret blink).
    pub changed: bool,
    /// String the caller should write to the system clipboard (Ctrl+C/X).
    pub copy: Option<String>,
    /// The caller should read the clipboard and call `apply_paste`.
    pub paste_requested: bool,
}

/// Byte range of the word touching `index` in `text`: expands left and
/// right over non-whitespace. When `index` is on whitespace, the word to
/// its left wins (matching double-click behaviour in most toolkits).
pub fn word_range_at(text: &str, index: usize) -> (usize, usize) {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    let is_word = |start: usize, end: usize| -> bool {
        !text[start..end].is_empty() && text[start..end].chars().all(|ch| !ch.is_whitespace())
    };
    // Grow from the char at `index`; if that char is whitespace, try the
    // one before it.
    let probe = |from: usize| -> (usize, usize) {
        let mut start = from;
        while start > 0 {
            let prev = text[..start]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
            if is_word(prev, start) {
                start = prev;
            } else {
                break;
            }
        }
        let mut end = from;
        while end < text.len() {
            let next = text[end..]
                .chars()
                .next()
                .map(|ch| end + ch.len_utf8())
                .unwrap_or(text.len());
            if is_word(end, next) {
                end = next;
            } else {
                break;
            }
        }
        (start, end)
    };
    let (start, end) = probe(index);
    if start < end {
        return (start, end);
    }
    if index > 0 {
        let prev = text[..index]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0);
        return probe(prev);
    }
    (index, index)
}

/// Char-boundary index nearest pixel offset `x` in `text`, measured with
/// `measure` (prefix widths). Clicks before the first glyph land at 0,
/// clicks past the end at `text.len()`.
pub fn index_for_x(text: &str, x: f32, measure: &impl Fn(&str) -> f32) -> usize {
    if text.is_empty() || x <= 0.0 {
        return 0;
    }
    let mut best = text.len();
    let mut best_distance = f32::INFINITY;
    for (index, _) in text.char_indices() {
        let distance = (measure(&text[..index]) - x).abs();
        if distance < best_distance {
            best_distance = distance;
            best = index;
        }
    }
    let end_distance = (measure(text) - x).abs();
    if end_distance < best_distance {
        best = text.len();
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> f32 {
        s.chars().count() as f32 * 10.0
    }

    #[test]
    fn typing_backspace_delete_and_selection() {
        let mut e = TextEdit::new();
        assert!(
            e.apply_key(&TextInputKey::Insert("hél".into()), false, false)
                .changed
        );
        assert!(
            e.apply_key(&TextInputKey::Insert("lo".into()), false, false)
                .changed
        );
        assert_eq!(e.text(), "héllo");
        assert_eq!(e.cursor(), "héllo".len());
        assert!(e.apply_key(&TextInputKey::Backspace, false, false).changed);
        assert_eq!(e.text(), "héll");
        assert!(e.apply_key(&TextInputKey::Home, false, false).handled);
        assert_eq!(e.cursor(), 0);
        assert!(e.apply_key(&TextInputKey::Delete, false, false).changed);
        assert_eq!(e.text(), "éll");
        // Shift+Right selects, typing replaces.
        e.apply_key(&TextInputKey::Right, true, false);
        assert!(e.has_selection());
        assert_eq!(e.selected_text(), "é");
        assert!(
            e.apply_key(&TextInputKey::Insert("a".into()), false, false)
                .changed
        );
        assert_eq!(e.text(), "all");
        assert!(!e.has_selection());
        // Backspace at start is handled but unchanged.
        e.set_cursor(0, false);
        let out = e.apply_key(&TextInputKey::Backspace, false, false);
        assert!(out.handled && !out.changed);
    }

    #[test]
    fn ctrl_shortcuts_copy_cut_paste_undo() {
        let mut e = TextEdit::with_text("hello world");
        let out = e.apply_key(&TextInputKey::Insert("a".into()), false, true);
        assert!(out.handled && !out.copy.is_some());
        assert_eq!(e.selection(), (0, "hello world".len()));
        let out = e.apply_key(&TextInputKey::Insert("c".into()), false, true);
        assert_eq!(out.copy.as_deref(), Some("hello world"));
        assert!(!out.changed);
        let out = e.apply_key(&TextInputKey::Insert("x".into()), false, true);
        assert_eq!(out.copy.as_deref(), Some("hello world"));
        assert!(out.changed && e.is_empty());
        let out = e.apply_key(&TextInputKey::Insert("v".into()), false, true);
        assert!(out.paste_requested);
        assert!(e.apply_paste("pasted"));
        assert_eq!(e.text(), "pasted");
        let out = e.apply_key(&TextInputKey::Insert("z".into()), false, true);
        assert!(out.changed);
        assert_eq!(e.text(), "");
    }

    #[test]
    fn word_movement_and_double_click() {
        let mut e = TextEdit::with_text("foo bar  baz");
        e.apply_key(&TextInputKey::Left, false, true);
        assert_eq!(e.cursor(), "foo bar  ".len());
        e.apply_key(&TextInputKey::Left, false, true);
        assert_eq!(e.cursor(), "foo ".len());
        e.apply_key(&TextInputKey::Right, false, true);
        assert_eq!(e.cursor(), "foo bar".len());
        e.select_word_at(5);
        assert_eq!(e.selected_text(), "bar");
        assert_eq!(word_range_at("foo bar", 3), (0, 3));
        assert_eq!(word_range_at("foo bar", 7), (4, 7));
        e.apply_key(&TextInputKey::End, true, false);
        assert_eq!(e.selection().0, 4);
    }

    #[test]
    fn click_places_caret_and_selection_x() {
        let mut e = TextEdit::with_text("abcd");
        assert_eq!(e.place_cursor_at_x(24.0, false, w), 2);
        assert_eq!(e.caret_x(w), 20.0);
        assert_eq!(e.place_cursor_at_x(10_000.0, false, w), 4);
        assert_eq!(e.place_cursor_at_x(-50.0, false, w), 0);
        e.place_cursor_at_x(30.0, true, w);
        assert_eq!(e.selection(), (0, 3));
    }

    #[test]
    fn word_delete_redo_and_shift_shortcuts() {
        let mut e = TextEdit::with_text("alpha beta  gamma");
        // Ctrl+Backspace removes the word touching the caret.
        assert!(e.apply_key(&TextInputKey::Backspace, false, true).changed);
        assert_eq!(e.text(), "alpha beta  ");
        assert_eq!(e.cursor(), "alpha beta  ".len());
        // Ctrl+Delete removes the word after the caret.
        e.set_cursor(6, false);
        assert!(e.apply_key(&TextInputKey::Delete, false, true).changed);
        assert_eq!(e.text(), "alpha   ");
        // Undo restores the deleted word, redo removes it again.
        assert!(
            e.apply_key(&TextInputKey::Insert("z".into()), false, true)
                .changed
        );
        assert_eq!(e.text(), "alpha beta  ");
        assert!(
            e.apply_key(&TextInputKey::Insert("z".into()), true, true)
                .changed
        );
        assert_eq!(e.text(), "alpha   ");
        let mut r = TextEdit::with_text("one two");
        assert!(
            r.apply_key(&TextInputKey::Insert("a".into()), false, true)
                .handled
        );
        assert_eq!(r.selected_text(), "one two");
        assert!(
            r.apply_key(&TextInputKey::Insert("x".into()), false, true)
                .changed
        );
        assert!(r.is_empty());
        assert!(
            r.apply_key(&TextInputKey::Insert("z".into()), false, true)
                .changed
        );
        assert_eq!(r.text(), "one two");
        assert!(
            r.apply_key(&TextInputKey::Insert("z".into()), true, true)
                .changed
        );
        assert!(r.is_empty());
        assert!(
            r.apply_key(&TextInputKey::Insert("z".into()), false, true)
                .changed
        );
        assert_eq!(r.text(), "one two");
        assert!(
            r.apply_key(&TextInputKey::Insert("y".into()), false, true)
                .changed
        );
        assert!(r.is_empty());
        // Ctrl+Shift+Left selects a word.
        let mut w = TextEdit::with_text("foo bar baz");
        w.apply_key(&TextInputKey::Left, true, true);
        assert_eq!(w.selected_text(), "baz");
        // Unknown ctrl chords are consumed without inserting control text.
        let out = w.apply_key(&TextInputKey::Insert("q".into()), false, true);
        assert!(out.handled && !out.changed);
        assert_eq!(w.text(), "foo bar baz");
    }

    #[test]
    fn raw_insert_preserves_newlines_while_insert_filters_control() {
        let mut e = TextEdit::with_text("ab");
        e.set_cursor(1, false);
        assert!(e.insert_text_raw("x\ny"));
        assert_eq!(e.text(), "ax\nyb");
        assert_eq!(e.cursor(), "ax\ny".len());
        let mut single = TextEdit::new();
        assert!(single.insert_text("x\ny"));
        assert_eq!(single.text(), "xy");
    }

    #[test]
    fn history_persists_across_parts_round_trip() {
        let mut edit = TextEdit::with_text("abc");
        assert!(edit.insert_text("d"));
        let history = edit.history();
        assert!(history.clone() != TextEditHistory::default());
        let (text, cursor, anchor) = edit.into_parts();
        let mut stored = TextEdit::from_parts_with_history(text, cursor, anchor, history.clone());
        assert!(stored.can_undo());
        assert!(stored.undo());
        assert_eq!(stored.text(), "abc");
        assert!(stored.can_redo());
        let history = stored.history();
        let (text, cursor, anchor) = stored.into_parts();
        let mut again = TextEdit::from_parts_with_history(text, cursor, anchor, history);
        assert!(again.redo());
        assert_eq!(again.text(), "abcd");
        assert!(!again.can_redo());
    }

    #[test]
    fn parts_round_trip_and_clamping() {
        let e = TextEdit::from_parts("héllo".into(), 999, 2);
        // 2 is inside 'é' (bytes 1..3) -> clamps back to 1.
        assert_eq!(e.anchor(), 1);
        assert_eq!(e.cursor(), "héllo".len());
        let (text, cursor, anchor) = e.into_parts();
        assert_eq!((text.as_str(), cursor, anchor), ("héllo", 6, 1));
    }
}
