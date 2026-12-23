// SPDX-License-Identifier: Apache-2.0
//! Shared authentication password input (Lucid `PasswordEcho` beads):
//! the editing state ([`LockField`]), its echo-bead dealing/animation
//! math, and the pill painter ([`draw_auth_field`]) used by the Bwliss
//! lockscreen and polkit dialog, and by KitWM's fallback lock state.
//
//! Geometry/durations are passed in as [`AuthFieldMetrics`] (already
//! scaled by the caller's look) and text measuring as a closure in
//! [`AuthFieldSpec`], so this module needs no shell look type.

use std::fmt;

use crate::render::{icon_vcenter, line_height, text_vcenter, with_alpha, FontFamily, Rect, Rgba, Scene, TextAnchor};
use crate::shapes::MaterialShape;
use crate::theme::ThemePalette;

fn js_round(value: f32) -> f32 {
    if value.is_finite() { (value + 0.5).floor() } else { 0.0 }
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn color_alpha(color: Rgba, alpha: f32) -> Rgba {
    with_alpha(color, color[3] * alpha.clamp(0.0, 1.0))
}

fn mix_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn smoothstep(t: f32) -> f32 {
    let c = clamp01(t);
    c * c * (3.0 - 2.0 * c)
}

fn bezier(c: [f32; 4], x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    let mut s = x;
    for _ in 0..18 {
        s = (lo + hi) * 0.5;
        let r = 1.0 - s;
        let bx = 3.0 * c[0] * s * r * r + 3.0 * c[2] * s * s * r + s * s * s;
        if bx < x {
            lo = s;
        } else {
            hi = s;
        }
    }
    let q = 1.0 - s;
    3.0 * c[1] * s * q * q + 3.0 * c[3] * s * s * q + s * s * s
}

const EASE_EMPHASIZED_DECEL: [f32; 4] = [0.05, 0.7, 0.1, 1.0];

/// Hard cap on password length (characters).
pub const MAX_PASSWORD_CHARS: usize = 256;

/// Pre-scaled geometry/duration factors for [`draw_auth_field`]:
/// `dp`/`fs` replicate the caller's `Theme.dp`/`Theme.fs`, `ms` its
/// `Theme.ms`, and `pill` its pill radius, from plain scale factors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuthFieldMetrics {
    /// Multiplier inside `dp(px) = round(px * dp_scale)`.
    pub dp_scale: f32,
    /// Multiplier inside `fs(px) = round(px * fs_scale)`.
    pub fs_scale: f32,
    /// Multiplier inside `ms(v) = round(v * ms_scale)` (motion-scaled).
    pub ms_scale: f32,
    /// Corner-scale factor for pill radii (`min(1)` applied in `pill`).
    pub pill_scale: f32,
}

impl AuthFieldMetrics {
    /// `Theme.dp(px)`.
    pub fn dp(&self, px: f32) -> f32 {
        js_round(px * self.dp_scale)
    }

    /// `Theme.fs(px)`.
    pub fn fs(&self, px: f32) -> f32 {
        js_round(px * self.fs_scale)
    }

    /// `Theme.ms(ms)` (motion-scaled milliseconds).
    pub fn ms(&self, ms: f32) -> f32 {
        js_round(ms * self.ms_scale)
    }

    /// Pill radius for a pill of height `h`.
    pub fn pill(&self, h: f32) -> f32 {
        h * 0.5 * self.pill_scale.min(1.0)
    }
}

/// One password-echo bead (Lucid `PasswordEcho`): a character lands as a
/// random M3 shape, holds, then melts into a dot. Angles are stored in
/// millidegrees so the field stays `Eq`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockBead {
    /// Shape used for drawing.
    pub shape: MaterialShape,
    /// Bead tilt in millidegrees.
    pub tilt_mdeg: i32,
    /// Bead rotation in millidegrees.
    pub turn_mdeg: i32,
    /// Time when the bead entered, in milliseconds.
    pub born_ms: u64,
    /// Delay before the bead animation starts, in milliseconds.
    pub lag_ms: u64,
    /// Time when bead removal began, in milliseconds.
    pub dying_since: Option<u64>,
    /// Glyph shown while dying under reveal.
    pub ghost: Option<char>,
    /// Cleared-whole-field deaths linger briefly before fading.
    pub hold: bool,
    /// Pick (selection) value captured at the last selection change, permille.
    pub pick_from: i32,
}

/// How long a bead holds its dealt shape before melting (authored ms,
/// scaled by `look.ms` at paint time).
pub const BEAD_HOLD_MS: f32 = 1000.0;
/// Melt duration shape → circle (authored ms).
pub const BEAD_MELT_MS: f32 = 450.0;
/// A dying bead is pruned after this real-time window (authored ms).
pub const BEAD_DEATH_MS: f32 = 650.0;

/// Lucid PasswordEcho's deck, in glint shape terms.
pub const BEAD_DECK: [MaterialShape; 15] = [
    MaterialShape::Slanted,
    MaterialShape::Arch,
    MaterialShape::Fan,
    MaterialShape::Arrow,
    MaterialShape::SemiCircle,
    MaterialShape::Triangle,
    MaterialShape::Diamond,
    MaterialShape::ClamShell,
    MaterialShape::Pentagon,
    MaterialShape::Gem,
    MaterialShape::Sunny,
    MaterialShape::VerySunny,
    MaterialShape::Cookie4Sided,
    MaterialShape::Ghostish,
    MaterialShape::SoftBurst,
];

#[derive(Clone, PartialEq, Eq)]
/// Editable text state for a password field.
pub struct LockField {
    /// Text content.
    pub text: String,
    /// Cursor position as a character index.
    pub cursor: usize,
    /// Character index where the selection began.
    pub selection_anchor: Option<usize>,
    /// Hidden echo mode (PasswordEcho beads) when true.
    pub secret: bool,
    /// Whether the latest character is visible.
    pub reveal: bool,
    /// Password-echo beads, synced from `text` by [`Self::sync_beads`].
    pub beads: Vec<LockBead>,
    bead_was: String,
    bead_bag: Vec<MaterialShape>,
    bead_last: Option<MaterialShape>,
    bead_serial: u64,
    bead_reveal: bool,
    /// Time when the latest character became visible, in milliseconds.
    pub reveal_since_ms: u64,
    bead_pick_selection: Option<(usize, usize)>,
    /// Time when the bead was selected, in milliseconds.
    pub pick_since_ms: u64,
    /// Caret blink tracker (reset on focus/edit by the caller).
    pub caret_blink: crate::widgets::CaretBlink,
}

impl Default for LockField {
    fn default() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            selection_anchor: None,
            secret: true,
            reveal: false,
            beads: Vec::new(),
            bead_was: String::new(),
            bead_bag: Vec::new(),
            bead_last: None,
            bead_serial: 0,
            bead_reveal: false,
            reveal_since_ms: 0,
            bead_pick_selection: None,
            pick_since_ms: 0,
            caret_blink: crate::widgets::CaretBlink::new(),
        }
    }
}

impl fmt::Debug for LockField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LockField")
            .field("chars", &self.char_count())
            .field("cursor", &self.cursor)
            .field("secret", &self.secret)
            .field("reveal", &self.reveal)
            .field("selection_anchor", &self.selection_anchor)
            .finish()
    }
}

impl LockField {
    /// Returns the current text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Restarts the caret blink visible at `now_ms` (focus gain / edit).
    pub fn reset_caret_blink(&mut self, now_ms: u64) {
        self.caret_blink.reset(now_ms);
    }

    /// Whether the caret is visible at `now_ms` (pure from the epoch).
    pub fn caret_visible_at(&self, now_ms: u64) -> bool {
        self.caret_blink.visible_at(now_ms)
    }

    /// Notices the blink phase at `now_ms`; true on a flip (repaint).
    pub fn tick_caret(&mut self, now_ms: u64) -> bool {
        self.caret_blink.tick(now_ms)
    }

    /// Returns the number of Unicode characters in the field.
    pub fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    /// Returns whether the field contains no text.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Returns the UTF-8 byte offset for character index `char_idx`.
    pub fn byte_at(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map(|(byte, _)| byte)
            .unwrap_or(self.text.len())
    }

    /// Returns the selected character range, if any.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.selection_anchor?;
        if anchor == self.cursor {
            None
        } else {
            Some((anchor.min(self.cursor), anchor.max(self.cursor)))
        }
    }

    /// Returns the selected text.
    pub fn selected_text(&self) -> String {
        match self.selection() {
            Some((start, end)) => self
                .text
                .chars()
                .skip(start)
                .take(end - start)
                .collect(),
            None => String::new(),
        }
    }

    /// Deletes the selected text and reports whether it changed.
    pub fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection() else {
            self.selection_anchor = None;
            return false;
        };
        let a = self.byte_at(start);
        let b = self.byte_at(end);
        self.text.replace_range(a..b, "");
        self.cursor = start;
        self.selection_anchor = None;
        true
    }

    /// Inserts one character at the cursor.
    pub fn insert_char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        self.delete_selection();
        if self.char_count() >= MAX_PASSWORD_CHARS {
            return false;
        }
        let byte = self.byte_at(self.cursor);
        self.text.insert(byte, ch);
        self.cursor += 1;
        self.selection_anchor = None;
        true
    }

    /// Inserts text at the cursor.
    pub fn insert_text(&mut self, text: &str) -> bool {
        let mut changed = false;
        for ch in text.chars() {
            changed |= self.insert_char(ch);
        }
        changed
    }

    /// Deletes the selection or the character before the cursor.
    pub fn backspace(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let start = self.cursor - 1;
        let a = self.byte_at(start);
        let b = self.byte_at(self.cursor);
        self.text.replace_range(a..b, "");
        self.cursor = start;
        self.selection_anchor = None;
        true
    }

    /// Deletes the selection or the character after the cursor.
    pub fn delete(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor >= self.char_count() {
            return false;
        }
        let a = self.byte_at(self.cursor);
        let b = self.byte_at(self.cursor + 1);
        self.text.replace_range(a..b, "");
        self.selection_anchor = None;
        true
    }

    /// Moves the cursor to a character index; `shift` extends the selection.
    pub fn move_cursor(&mut self, target: usize, shift: bool) -> bool {
        let target = target.min(self.char_count());
        let before = self.cursor;
        if shift {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.cursor);
            }
            self.cursor = target;
            if self.selection_anchor == Some(self.cursor) {
                self.selection_anchor = None;
            }
        } else {
            self.selection_anchor = None;
            self.cursor = target;
        }
        before != self.cursor || self.selection_anchor.is_some()
    }

    /// Moves the cursor left by one character.
    pub fn move_left(&mut self, shift: bool) -> bool {
        let target = self.cursor.saturating_sub(1);
        self.move_cursor(target, shift)
    }

    /// Moves the cursor right by one character.
    pub fn move_right(&mut self, shift: bool) -> bool {
        let target = (self.cursor + 1).min(self.char_count());
        self.move_cursor(target, shift)
    }

    /// Moves the cursor to the start of the text.
    pub fn move_home(&mut self, shift: bool) -> bool {
        self.move_cursor(0, shift)
    }

    /// Moves the cursor to the end of the text.
    pub fn move_end(&mut self, shift: bool) -> bool {
        let len = self.char_count();
        self.move_cursor(len, shift)
    }

    fn word_start_before(&self, mut index: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        index = index.min(chars.len());
        while index > 0 && chars[index - 1].is_whitespace() {
            index -= 1;
        }
        while index > 0 && !chars[index - 1].is_whitespace() {
            index -= 1;
        }
        index
    }

    fn word_end_after(&self, mut index: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        index = index.min(chars.len());
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        while index < chars.len() && !chars[index].is_whitespace() {
            index += 1;
        }
        index
    }

    /// Moves the cursor to the previous word boundary.
    pub fn move_word_left(&mut self, shift: bool) -> bool {
        let target = self.word_start_before(self.cursor);
        self.move_cursor(target, shift)
    }

    /// Moves the cursor to the next word boundary.
    pub fn move_word_right(&mut self, shift: bool) -> bool {
        let target = self.word_end_after(self.cursor);
        self.move_cursor(target, shift)
    }

    /// Deletes text back to the previous word boundary.
    pub fn delete_word_left(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let start = self.word_start_before(self.cursor);
        let a = self.byte_at(start);
        let b = self.byte_at(self.cursor);
        self.text.replace_range(a..b, "");
        self.cursor = start;
        self.selection_anchor = None;
        true
    }

    /// Deletes text up to the next word boundary.
    pub fn delete_word_right(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor >= self.char_count() {
            return false;
        }
        let end = self.word_end_after(self.cursor);
        let a = self.byte_at(self.cursor);
        let b = self.byte_at(end);
        self.text.replace_range(a..b, "");
        self.selection_anchor = None;
        true
    }

    /// Selects all field text.
    pub fn select_all(&mut self) {
        self.selection_anchor = Some(0);
        self.cursor = self.char_count();
    }

    /// Clears the text and selection state.
    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.selection_anchor = None;
    }

    /// True while any bead is popping, holding its shape, melting,
    /// dying, or the reveal/pick crossfades are running.
    pub fn animating(&self, now_ms: u64, m: &AuthFieldMetrics) -> bool {
        if now_ms.saturating_sub(self.reveal_since_ms) < m.ms(250.0) as u64 {
            return true;
        }
        if now_ms.saturating_sub(self.pick_since_ms) < m.ms(560.0) as u64 {
            return true;
        }
        let settle = (m.ms(BEAD_HOLD_MS + BEAD_MELT_MS)) as u64;
        self.beads.iter().any(|bead| match bead.dying_since {
            Some(since) => now_ms.saturating_sub(since) < 900,
            None => now_ms.saturating_sub(bead.born_ms + bead.lag_ms) < settle,
        })
    }

    /// Deals the next bead shape from a shuffled deck (no immediate
    /// repeat across reshuffles), Lucid `PasswordEcho.draw()`.
    fn draw_bead_shape(&mut self) -> MaterialShape {
        if self.bead_bag.is_empty() {
            let mut bag = BEAD_DECK.to_vec();
            // xorshift64* seeded from the serial: deterministic per field.
            let mut state = self
                .bead_serial
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(0x2545_F491_4F6C_DD1D)
                | 1;
            let mut next = move || {
                state ^= state >> 12;
                state ^= state << 25;
                state ^= state >> 27;
                (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as usize
            };
            for i in (1..bag.len()).rev() {
                let j = next() % (i + 1);
                bag.swap(i, j);
            }
            if self.bead_last == bag.last().copied() && bag.len() > 1 {
                let last = bag.len() - 1;
                bag.swap(0, last);
            }
            self.bead_bag = bag;
        }
        let shape = self.bead_bag.pop().unwrap_or(MaterialShape::Circle);
        self.bead_last = Some(shape);
        shape
    }

    fn bead_rand_milli(&mut self, lo: i32, hi: i32) -> i32 {
        self.bead_serial = self
            .bead_serial
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let span = (hi - lo).max(1);
        lo + ((self.bead_serial >> 33) as i32).rem_euclid(span)
    }

    /// Syncs the bead list with `text` for wall-clock `now_ms`: one
    /// contiguous edit per change — removed runs die in place, inserted
    /// runs are dealt fresh shapes (paste staggers 24ms per char, cap 12,
    /// Lucid `PasswordEcho.sync`). Called from the lockscreen tick.
    pub fn sync_beads(&mut self, now_ms: u64) {
        self.beads.retain(|bead| {
            bead.dying_since
                .map_or(true, |since| now_ms.saturating_sub(since) < 900)
        });
        if self.bead_reveal != self.reveal {
            self.bead_reveal = self.reveal;
            self.reveal_since_ms = now_ms;
        }
        let selection = self.selection();
        if selection != self.bead_pick_selection {
            let old = self.bead_pick_selection;
            let mut live_index = 0usize;
            for bead in &mut self.beads {
                if bead.dying_since.is_some() {
                    continue;
                }
                let chosen = old.map_or(false, |(a, b)| live_index >= a && live_index < b);
                bead.pick_from = if chosen { 1000 } else { 0 };
                live_index += 1;
            }
            self.bead_pick_selection = selection;
            self.pick_since_ms = now_ms;
        }
        let was: Vec<char> = self.bead_was.chars().collect();
        let current: Vec<char> = self.text.chars().collect();
        if was == current {
            return;
        }
        let live_positions: Vec<usize> = self
            .beads
            .iter()
            .enumerate()
            .filter(|(_, bead)| bead.dying_since.is_none())
            .map(|(index, _)| index)
            .collect();
        // Desync (beads never built, or pruned mid-edit): bury everything
        // live and deal the whole text fresh, like Lucid's `a = ""` path.
        let desynced = live_positions.len() != was.len();
        let (prefix, suffix) = if desynced {
            (0, 0)
        } else {
            let mut prefix = 0;
            while prefix < was.len().min(current.len()) && was[prefix] == current[prefix] {
                prefix += 1;
            }
            let mut suffix = 0;
            while suffix < was.len() - prefix
                && suffix < current.len() - prefix
                && was[was.len() - 1 - suffix] == current[current.len() - 1 - suffix]
            {
                suffix += 1;
            }
            (prefix, suffix)
        };
        let cut_end = if desynced {
            was.len()
        } else {
            was.len() - suffix
        };
        let cleared_all = current.is_empty();
        for live in prefix..cut_end {
            if let Some(&bead_pos) = live_positions.get(live) {
                let bead = &mut self.beads[bead_pos];
                bead.dying_since = Some(now_ms);
                bead.hold = cleared_all;
                bead.ghost = if self.reveal || self.bead_reveal {
                    was.get(live).copied()
                } else {
                    None
                };
            }
        }
        let added = current.len() - prefix - suffix;
        if added > 0 {
            // Insertion point in bead-vec coordinates: at the live bead
            // `prefix`, or at the end.
            let insert_at = live_positions
                .get(prefix)
                .copied()
                .unwrap_or(self.beads.len());
            let mut fresh: Vec<LockBead> = Vec::with_capacity(added);
            for run in 0..added {
                self.bead_serial += 1;
                let shape = self.draw_bead_shape();
                let tilt_mdeg = self.bead_rand_milli(-45_000, 45_000);
                let turn_mag = self.bead_rand_milli(150_000, 260_000);
                let turn_mdeg = if self.bead_rand_milli(0, 2) == 0 {
                    -turn_mag
                } else {
                    turn_mag
                };
                fresh.push(LockBead {
                    shape,
                    tilt_mdeg,
                    turn_mdeg,
                    born_ms: now_ms,
                    lag_ms: (run.min(12) * 24) as u64,
                    dying_since: None,
                    ghost: None,
                    hold: false,
                    pick_from: 0,
                });
            }
            for (offset, bead) in fresh.into_iter().enumerate() {
                self.beads.insert(insert_at + offset, bead);
            }
        }
        self.bead_was = self.text.clone();
    }
}

/// Returns at most `max_chars` Unicode characters from `text`.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    if max_chars <= 1 {
        return "…".into();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// Shortens `text` with an ellipsis so it fits within `width`.
pub fn elide_to_width(text: &str, width: f32, size: f32) -> String {
    let max_chars = ((width.max(0.0)) / (size.max(1.0) * 0.56)).floor() as usize;
    truncate_chars(text, max_chars)
}

/// Lucid deals a 1.5x shape, then shrinks it by a third as it melts: the
/// settled bead is `dot` (12dp) with a full `gap` (4dp) left between dots.
pub fn bead_dot_diameter(dot: f32, pop: f32, melt: f32) -> f32 {
    dot * 1.5 * pop.max(0.0) * (1.0 - melt.clamp(0.0, 1.0) / 3.0)
}

/// A bead's slot opens as it lands, then closes back to `pitch` once melted.
pub fn bead_slot_width(pitch: f32, grow_u: f32, melt: f32) -> f32 {
    let grow = 0.30 + 0.85 * grow_u.clamp(0.0, 1.0);
    pitch * (1.0 + (grow - 1.0) * (1.0 - melt.clamp(0.0, 1.0)))
}

/// A revealed glyph gets its own advance plus a third of the gap, never a
/// slot narrower than a hidden dot's pitch.
pub fn revealed_slot_width(pitch: f32, gap: f32, advance: f32) -> f32 {
    pitch.max(advance + gap / 3.0)
}

/// Slot widths for a revealed secret and the left shift that keeps its
/// newest characters inside the field when the row overflows.
pub fn revealed_slot_layout(
    chars: &[char],
    pitch: f32,
    gap: f32,
    size: f32,
    text_w: f32,
    measure: &dyn Fn(&str, f32) -> f32,
) -> (Vec<f32>, f32) {
    let widths: Vec<f32> = chars
        .iter()
        .map(|ch| {
            revealed_slot_width(
                pitch,
                gap,
                (measure)(&ch.to_string(), size),
            )
        })
        .collect();
    let total: f32 = widths.iter().sum();
    (widths, (text_w - total).min(0.0))
}
/// Draws a glyph at `(cx, cy)` with the supplied size and color.
pub fn draw_glyph(scene: &mut Scene, cx: f32, cy: f32, glyph: &str, size: f32, color: Rgba) {
    scene.text_anchored(
        cx,
        icon_vcenter(cy, size),
        glyph,
        size,
        400,
        color,
        FontFamily::Icons,
        TextAnchor::Center,
    );
}
fn bead_back_out(t: f32) -> f32 {
    let c1 = 1.70158f32;
    let c3 = c1 + 1.0;
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

/// Current selection ("pick") value for a live bead: sweeps in from the
/// selection start (22ms per bead), releases all at once.
pub fn bead_pick(
    bead: &LockBead,
    live_idx: usize,
    now_ms: u64,
    selection: Option<(usize, usize)>,
    since_ms: u64,
    m: &AuthFieldMetrics,
) -> f32 {
    let chosen = selection.map_or(false, |(a, b)| live_idx >= a && live_idx < b);
    let target = if chosen { 1.0 } else { 0.0 };
    let delay = if chosen {
        selection
            .map(|(a, _)| ((live_idx - a) as f32 * 22.0).min(260.0))
            .unwrap_or(0.0)
    } else {
        0.0
    };
    let elapsed = (now_ms.saturating_sub(since_ms) as f32 - m.ms(delay)).max(0.0);
    let u = clamp01(elapsed / m.ms(300.0).max(1.0));
    let from = bead.pick_from as f32 / 1000.0;
    from + (target - from) * bezier(EASE_EMPHASIZED_DECEL, u)
}

/// Shared password-echo painter used by the lockscreen and polkit dialogs.
#[allow(clippy::too_many_arguments)]
pub fn draw_password_beads_for(
    scene: &mut Scene,
    field: &LockField,
    busy: bool,
    focused: bool,
    caret_visible: bool,
    theme: &ThemePalette,
    m: &AuthFieldMetrics,
    cy: f32,
    text_left: f32,
    text_w: f32,
    now_ms: u64,
    accent: Rgba,
    melt_end: Rgba,
    measure: &dyn Fn(&str, f32) -> f32,
) {
    let dot = m.dp(12.0).max(4.0);
    let gap = m.dp(4.0);
    let pitch = dot + gap;
    let glyph_size = m.fs(15.0).max(11.0);
    let selection = field.selection();
    let wave_period = m.ms(1100.0).max(1.0);
    let wave = (now_ms as f32 % wave_period) / wave_period;
    let shown_u = clamp01(
        now_ms.saturating_sub(field.reveal_since_ms) as f32 / m.ms(250.0).max(1.0),
    );
    let shown = if field.reveal {
        bezier(EASE_EMPHASIZED_DECEL, shown_u)
    } else {
        1.0 - bezier(EASE_EMPHASIZED_DECEL, shown_u)
    };

    // First pass: slot widths (dying slots shut, newborn slots grow,
    // revealed slots open to their glyph's advance).
    let mut slots: Vec<(f32, f32)> = Vec::with_capacity(field.beads.len());
    let mut total_w = 0.0f32;
    let mut live_for_slot = 0usize;
    for bead in &field.beads {
        let age = now_ms.saturating_sub(bead.born_ms + bead.lag_ms) as f32;
        let slot_w = if let Some(since) = bead.dying_since {
            let hold = if bead.hold { m.ms(200.0) } else { 0.0 };
            let shut_u = clamp01(
                (now_ms.saturating_sub(since) as f32 - hold) / m.ms(350.0).max(1.0),
            );
            let face = bead.ghost.map_or(pitch, |ch| {
                revealed_slot_width(
                    pitch,
                    gap,
                    (measure)(&ch.to_string(), glyph_size),
                )
            });
            let lane = pitch + (face - pitch) * shown;
            lane * (1.0 - bezier(EASE_EMPHASIZED_DECEL, shut_u)).max(0.02)
        } else {
            let pop_u = clamp01(age / m.ms(220.0).max(1.0));
            let melt = smoothstep(clamp01(
                (age - m.ms(BEAD_HOLD_MS)) / m.ms(BEAD_MELT_MS).max(1.0),
            ));
            let face = field
                .text
                .chars()
                .nth(live_for_slot)
                .map_or(pitch, |ch| {
                    revealed_slot_width(
                        pitch,
                        gap,
                        (measure)(&ch.to_string(), glyph_size),
                    )
                });
            let lane = pitch + (face - pitch) * shown;
            live_for_slot += 1;
            bead_slot_width(lane, (pop_u * 1.2).min(1.0), melt)
        };
        slots.push((slot_w, age));
        total_w += slot_w;
    }
    let start_x = text_left + (text_w - total_w).min(0.0);

    // Selection band behind a chosen run (fused, round ends).
    let mut cursor_x = start_x;
    let mut band: Option<(f32, f32, f32)> = None;
    {
        let mut live_idx = 0usize;
        for (index, bead) in field.beads.iter().enumerate() {
            let (slot_w, _) = slots[index];
            if bead.dying_since.is_none() {
                let chosen = selection.map_or(false, |(a, b)| live_idx >= a && live_idx < b);
                if chosen {
                    let pick = bead_pick(bead, live_idx, now_ms, selection, field.pick_since_ms, m);
                    let entry = band.get_or_insert((cursor_x, cursor_x + slot_w, pick));
                    entry.1 = cursor_x + slot_w;
                    entry.2 = entry.2.max(pick);
                }
                live_idx += 1;
            }
            cursor_x += slot_w;
        }
    }
    if let Some((x0, x1, pick)) = band {
        if pick > 0.01 {
            let h = dot * 2.0 * (0.55 + 0.45 * pick);
            scene.round_rect(
                x0 - 1.0,
                cy - h * 0.5,
                (x1 - x0 + 2.0).max(1.0),
                h,
                h * 0.5,
                color_alpha(rgba(theme.primary_container, 1.0), pick),
            );
        }
    }

    // Beads.
    let mut cursor_x = start_x;
    let mut live_idx = 0usize;
    for (index, bead) in field.beads.iter().enumerate() {
        let (slot_w, age) = slots[index];
        let cx = cursor_x + slot_w * 0.5;
        cursor_x += slot_w;
        let dying = bead.dying_since;
        let live = dying.is_none();
        let this_live = if live { Some(live_idx) } else { None };
        if live {
            live_idx += 1;
        }
        let pop_u = clamp01(age / m.ms(220.0).max(1.0));
        let pop = bead_back_out(pop_u).max(0.0);
        let lit = clamp01(age / m.ms(200.0).max(1.0));
        let melt = smoothstep(clamp01(
            (age - m.ms(BEAD_HOLD_MS)) / m.ms(BEAD_MELT_MS).max(1.0),
        ));
        let twist_u = clamp01(age / m.ms(900.0).max(1.0));
        let twist_e = (twist_u * std::f32::consts::FRAC_PI_2).sin();
        let rotation = bead.tilt_mdeg as f32 / 1000.0
            + bead.turn_mdeg as f32 / 1000.0 * twist_e;
        let (gone, alpha_gone) = if let Some(since) = dying {
            let hold = if bead.hold { m.ms(200.0) } else { 0.0 };
            let gone_u = clamp01(
                (now_ms.saturating_sub(since) as f32 - hold) / m.ms(250.0).max(1.0),
            );
            (gone_u, 1.0 - gone_u)
        } else {
            (0.0, 1.0)
        };
        let bob_norm = if busy && live {
            let phase = (wave - this_live.unwrap_or(0) as f32 * 0.09) * std::f32::consts::TAU;
            phase.sin().max(0.0).powi(2)
        } else {
            0.0
        };
        let bob = bob_norm * m.dp(3.0);
        let pick = this_live.map_or(0.0, |idx| {
            bead_pick(bead, idx, now_ms, selection, field.pick_since_ms, m)
        });
        let mut ink = mix_rgba(accent, melt_end, melt);
        if pick > 0.01 {
            ink = mix_rgba(ink, rgba(theme.on_primary_container, 1.0), pick);
        }
        let alpha = lit * alpha_gone * (1.0 - shown);
        if alpha > 0.003 {
            let fs = (bead_dot_diameter(dot, pop, melt)
                * (1.0 - gone * 0.5)
                * (1.0 - shown * 0.5)
                * (1.0 + bob_norm * 0.25))
                .max(0.5);
            let (to_shape, to_prog) = if pick >= 0.5 {
                (MaterialShape::Square, pick)
            } else {
                (MaterialShape::Circle, melt)
            };
            scene.shape_morph_rotated(
                cx - fs * 0.5,
                cy - bob - fs * 0.5,
                fs,
                fs,
                bead.shape,
                to_shape,
                to_prog,
                rotation,
                color_alpha(ink, alpha),
            );
            if pick > 0.01 && pick < 0.5 {
                scene.shape_morph_rotated(
                    cx - fs * 0.5,
                    cy - bob - fs * 0.5,
                    fs,
                    fs,
                    MaterialShape::Circle,
                    MaterialShape::Square,
                    pick,
                    rotation,
                    color_alpha(ink, alpha * pick),
                );
            }
        }
        if shown > 0.003 {
            let glyph = match this_live {
                Some(idx) => field.text.chars().nth(idx),
                None => bead.ghost,
            };
            if let Some(ch) = glyph {
                let glyph_alpha = lit * alpha_gone * shown;
                let left = cx - glyph_size * 0.5;
                let right = cx + glyph_size * 0.5;
                if glyph_alpha > 0.003 && right >= text_left && left <= text_left + text_w {
                    scene.text_anchored(
                        cx,
                        text_vcenter(cy - bob, glyph_size),
                        ch.to_string(),
                        glyph_size,
                        420,
                        color_alpha(ink, glyph_alpha),
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                    if let Some(text) = scene.texts.last_mut() {
                        let edge = m.dp(12.0);
                        if total_w > text_w + 0.5 {
                            if left < text_left {
                                text.fade_left = Some((0.0, edge));
                            }
                            if right > text_left + text_w {
                                text.fade_right = Some((glyph_size - edge, glyph_size));
                            }
                        }
                    }
                }
            }
        }
    }
    if focused && caret_visible {
        let cursor = field.cursor.min(field.char_count());
        let mut caret_x = start_x;
        let mut live = 0usize;
        for (index, bead) in field.beads.iter().enumerate() {
            if bead.dying_since.is_none() {
                if live == cursor {
                    break;
                }
                live += 1;
            }
            caret_x += slots[index].0;
        }
        let caret_x =
            caret_x.clamp(text_left, (text_left + text_w - m.dp(2.0).max(1.0)).max(text_left));
        scene.rect(
            caret_x,
            cy - line_height(glyph_size) * 0.5,
            m.dp(2.0).max(1.0),
            line_height(glyph_size),
            color_alpha(accent, if busy { 0.4 } else { 1.0 }),
        );
    }
}

/// Colours for [`draw_auth_field`], resolved by the caller from the active
/// theme so polkit can keep its own success tone.
#[derive(Clone, Copy, Debug)]
pub struct AuthFieldColors {
    /// Accent color in RGBA order.
    pub accent: Rgba,
    /// Foreground color for the accent role.
    pub on_accent: Rgba,
    /// Color for valid field feedback.
    pub success: Rgba,
    /// Foreground color for valid field feedback.
    pub on_success: Rgba,
    /// Error color.
    pub error: Rgba,
    /// Text content.
    pub text: Rgba,
    /// Color for supporting field text.
    pub subtext: Rgba,
    /// Highest surface container color.
    pub surface_highest: Rgba,
    /// Outline color in RGBA order.
    pub outline: Rgba,
}

/// Optional submit button inside the pill.
#[derive(Clone, Copy, Debug)]
pub struct AuthFieldSubmit {
    /// Whether the current value can be submitted.
    pub can_submit: bool,
}

/// State driving one input pill frame.
pub struct AuthFieldSpec<'a> {
    /// Text state displayed by the control.
    pub field: &'a LockField,
    /// Current animation time in milliseconds.
    pub now_ms: u64,
    /// Placeholder shown when the field is empty.
    pub placeholder: &'a str,
    /// Glyph drawn before the field text.
    pub leading_glyph: &'a str,
    /// Whether the item has keyboard focus.
    pub focused: bool,
    /// Whether the field value passed validation.
    pub good: bool,
    /// Whether the field value failed validation.
    pub bad: bool,
    /// Whether a submission is in progress.
    pub busy: bool,
    /// Whether the placeholder is visible.
    pub show_placeholder: bool,
    /// `Some(revealed)` shows the eye button in that state.
    pub eye: Option<bool>,
    /// Bounds of the submit control, when present.
    pub submit: Option<AuthFieldSubmit>,
    /// Pre-scaled geometry/duration factors (caller's look).
    pub metrics: AuthFieldMetrics,
    /// Text measuring: `(text, size) -> advance width`, supplied by the
    /// caller (the shell's shaped-font measure; KitWM's own layout).
    pub measure: &'a dyn Fn(&str, f32) -> f32,
    /// When the successful state began (ms clock of `now_ms`); drives
    /// the icon morph + success-text slide-in. `None` with `good`
    /// snaps straight to the settled success state.
    pub good_since_ms: Option<u64>,
    /// Text slid in on success (e.g. "Authenticated"); empty hides it
    /// (the field just empties, icons still morph).
    pub success_text: &'a str,
}

/// Hit geometry produced by [`draw_auth_field`].
#[derive(Clone, Copy, Debug)]
pub struct AuthFieldLayout {
    /// Bounds of the input field.
    pub pill: Rect,
    /// Bounds of the reveal control, when present.
    pub eye: Option<Rect>,
    /// Bounds of the submit control, when present.
    pub submit: Option<Rect>,
}

/// Paints the shared lockscreen/polkit password input box inside `pill`.
#[allow(clippy::too_many_arguments)]
pub fn draw_auth_field(
    scene: &mut Scene,
    pill: Rect,
    spec: &AuthFieldSpec<'_>,
    colors: &AuthFieldColors,
    theme: &ThemePalette,
) -> AuthFieldLayout {
    let field = spec.field;
    let m = &spec.metrics;
    let caret_visible = field.caret_visible_at(spec.now_ms);
    let pill_radius = m.pill(pill.h);
    let pill_fill = if spec.good {
        color_alpha(colors.success, 0.16)
    } else if spec.bad {
        color_alpha(colors.error, 0.14)
    } else {
        colors.surface_highest
    };
    let bordered = spec.focused || spec.bad || spec.good;
    let border_color = if spec.good {
        colors.success
    } else if spec.bad {
        colors.error
    } else {
        colors.accent
    };
    if bordered {
        scene.outlined_round_rect(
            pill.x,
            pill.y,
            pill.w,
            pill.h,
            pill_radius,
            2.0,
            pill_fill,
            border_color,
        );
    } else {
        scene.round_rect(pill.x, pill.y, pill.w, pill.h, pill_radius, pill_fill);
    }

    // Success morph progress: eased 0..1 since the good state began.
    let success_t = match (spec.good, spec.good_since_ms) {
        (true, Some(since)) => bezier(
            EASE_EMPHASIZED_DECEL,
            clamp01(
                spec.now_ms.saturating_sub(since) as f32 / m.ms(420.0).max(1.0),
            ),
        ),
        (true, None) => 1.0,
        (false, _) => 0.0,
    };

    // Leading glyph: on success the password/lock glyph slides up and
    // fades while the check slides in from below.
    let leading_size = m.dp(20.0);
    let leading_color = if spec.good {
        colors.success
    } else if spec.bad {
        colors.error
    } else if spec.focused {
        colors.accent
    } else {
        colors.subtext
    };
    let leading_cx = pill.x + m.dp(20.0) + leading_size * 0.5;
    if spec.good && success_t < 1.0 {
        let travel = leading_size * 0.7;
        let base_color = if spec.bad {
            colors.error
        } else if spec.focused {
            colors.accent
        } else {
            colors.subtext
        };
        draw_glyph(
            scene,
            leading_cx,
            pill.cy() - travel * success_t,
            spec.leading_glyph,
            leading_size,
            color_alpha(base_color, 1.0 - success_t),
        );
        draw_glyph(
            scene,
            leading_cx,
            pill.cy() + travel * (1.0 - success_t),
            "check",
            leading_size,
            color_alpha(colors.success, success_t),
        );
    } else {
        draw_glyph(
            scene,
            leading_cx,
            pill.cy(),
            if spec.good { "check" } else { spec.leading_glyph },
            leading_size,
            leading_color,
        );
    }

    // Trailing buttons: submit stays at the right edge, eye sits to its left.
    let submit = spec.submit.map(|_| {
        let d = m.dp(44.0);
        Rect {
            x: pill.right() - m.dp(6.0) - d,
            y: pill.cy() - d * 0.5,
            w: d,
            h: d,
        }
    });
    let eye = if spec.good { None } else { spec.eye }.map(|_| {
        let d = m.dp(40.0);
        let right = submit
            .map(|r| r.x - m.dp(2.0))
            .unwrap_or(pill.right() - m.dp(6.0));
        Rect {
            x: right - d,
            y: pill.cy() - d * 0.5,
            w: d,
            h: d,
        }
    });
    let trailing_left = eye
        .map(|r| r.x)
        .or_else(|| submit.map(|r| r.x))
        .unwrap_or(pill.right() - m.dp(18.0));
    let text_left = pill.x + m.dp(20.0) + leading_size + m.dp(14.0);
    let text_right = if eye.is_some() || submit.is_some() {
        trailing_left - m.dp(10.0)
    } else {
        trailing_left
    };
    let text_w = (text_right - text_left).max(1.0);
    let field_size = m.fs(15.0).max(11.0);
    let field_color = if spec.good {
        colors.success
    } else if spec.bad {
        colors.error
    } else {
        colors.text
    };

    if spec.good {
        // Success: field content gives way to the success text sliding
        // in from the right (empty text just clears the field).
        if !spec.success_text.is_empty() {
            let size = field_size;
            scene.text(
                text_left + (1.0 - success_t) * m.dp(10.0),
                text_vcenter(pill.cy(), size),
                elide_to_width(spec.success_text, text_w, size),
                size,
                560,
                color_alpha(colors.success, success_t),
                FontFamily::Sans,
            );
        }
    } else if field.is_empty() {
        if spec.show_placeholder {
            let size = field_size.min(pill.h * 0.4);
            let placeholder_alpha = if spec.focused { 0.9 } else { 0.6 }
                * if spec.busy { 0.6 } else { 1.0 };
            scene.text(
                text_left,
                text_vcenter(pill.cy(), size),
                elide_to_width(spec.placeholder, text_w, size),
                size,
                420,
                color_alpha(colors.subtext, placeholder_alpha),
                FontFamily::Sans,
            );
            if spec.focused && caret_visible {
                scene.rect(
                    text_left,
                    pill.cy() - line_height(field_size) * 0.5,
                    m.dp(2.0).max(1.0),
                    line_height(field_size),
                    color_alpha(colors.accent, 1.0),
                );
            }
        }
    } else if field.secret {
        let live_beads = field
            .beads
            .iter()
            .filter(|bead| bead.dying_since.is_none())
            .count();
        if live_beads == field.char_count() && !field.beads.is_empty() {
            draw_password_beads_for(
                scene,
                field,
                spec.busy,
                spec.focused,
                caret_visible,
                theme,
                m,
                pill.cy(),
                text_left,
                text_w,
                spec.now_ms,
                colors.accent,
                field_color,
                spec.measure,
            );
        } else if field.reveal {
            let size = field_size;
            let dot_d = bead_dot_diameter(m.dp(12.0).max(4.0), 1.0, 1.0).max(2.0);
            let gap = m.dp(4.0);
            let chars: Vec<char> = field.text.chars().collect();
            let (widths, shift) = revealed_slot_layout(&chars, dot_d + gap, gap, size, text_w, spec.measure);
            let cursor = field.cursor.min(chars.len());
            if let Some((sel_start, sel_end)) = field.selection() {
                let a = sel_start.min(chars.len());
                let b = sel_end.min(chars.len());
                if b > a {
                    let x0 = (text_left + shift + widths[..a].iter().sum::<f32>())
                        .clamp(text_left, text_left + text_w);
                    let x1 = (text_left + shift + widths[..b].iter().sum::<f32>())
                        .clamp(text_left, text_left + text_w);
                    if x1 - x0 > 0.5 {
                        scene.round_rect(
                            x0,
                            pill.cy() - line_height(size) * 0.5,
                            x1 - x0,
                            line_height(size),
                            4.0,
                            color_alpha(colors.accent, 0.25),
                        );
                    }
                }
            }
            let mut x = text_left + shift;
            let mut caret_x = x;
            for (i, ch) in chars.iter().enumerate() {
                if i == cursor {
                    caret_x = x;
                }
                let slot = widths[i];
                let cx = x + slot * 0.5;
                x += slot;
                if cx + size * 0.5 < text_left || cx - size * 0.5 > text_left + text_w {
                    continue;
                }
                scene.text_anchored(
                    cx,
                    text_vcenter(pill.cy(), size),
                    ch.to_string(),
                    size,
                    420,
                    field_color,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                if let Some(text) = scene.texts.last_mut() {
                    let edge = m.dp(12.0);
                    if shift < 0.0 {
                        if cx - size * 0.5 < text_left {
                            text.fade_left = Some((0.0, edge));
                        }
                        if cx + size * 0.5 > text_left + text_w {
                            text.fade_right = Some((size - edge, size));
                        }
                    }
                }
            }
            if spec.focused && caret_visible {
                let caret_x = caret_x.clamp(text_left, text_right - m.dp(2.0).max(1.0));
                scene.rect(
                    caret_x,
                    pill.cy() - line_height(size) * 0.5,
                    m.dp(2.0).max(1.0),
                    line_height(size),
                    color_alpha(colors.accent, if spec.busy { 0.4 } else { 1.0 }),
                );
            }
        } else {
            let dot_d = bead_dot_diameter(m.dp(12.0).max(4.0), 1.0, 1.0).max(2.0);
            let gap = m.dp(4.0);
            let spacing_dot = dot_d + gap;
            let max_dots = ((text_w + m.dp(4.0)) / spacing_dot).floor().max(1.0) as usize;
            let count = field.char_count();
            let selection = field.selection();
            let shown = count.min(max_dots);
            let skip = count - shown;
            for visible_index in 0..shown {
                let i = skip + visible_index;
                let cx = text_left + dot_d * 0.5 + visible_index as f32 * spacing_dot;
                let color = if selection.is_some_and(|(a, b)| i >= a && i < b) {
                    colors.accent
                } else {
                    color_alpha(colors.text, 1.0)
                };
                scene.circle(cx, pill.cy(), dot_d * 0.5, color);
            }
            if spec.focused && caret_visible {
                let cursor = field.cursor.min(count);
                let visible_cursor = cursor.saturating_sub(skip).min(shown);
                let caret_x = (text_left + visible_cursor as f32 * spacing_dot)
                    .clamp(text_left, text_right - m.dp(2.0));
                scene.rect(
                    caret_x,
                    pill.cy() - line_height(field_size) * 0.5,
                    m.dp(2.0).max(1.0),
                    line_height(field_size),
                    color_alpha(colors.accent, if spec.busy { 0.4 } else { 1.0 }),
                );
            }
        }
    } else {
        // Normal echo (PAM asked for visible text, or the eye is toggled).
        let size = field_size;
        let text = field.text();
        if let Some((sel_start, sel_end)) = field.selection() {
            let a = field.byte_at(sel_start);
            let b = field.byte_at(sel_end);
            let sx = (text_left + (spec.measure)(&text[..a], size))
                .clamp(text_left, text_left + text_w);
            let ex = (text_left + (spec.measure)(&text[..b], size))
                .clamp(text_left, text_left + text_w);
            if ex - sx > 0.5 {
                scene.round_rect(
                    sx,
                    pill.cy() - line_height(size) * 0.5,
                    ex - sx,
                    line_height(size),
                    4.0,
                    color_alpha(colors.accent, 0.25),
                );
            }
        }
        let visible = elide_to_width(text, text_w - m.dp(4.0), size);
        scene.text(
            text_left,
            text_vcenter(pill.cy(), size),
            visible,
            size,
            420,
            field_color,
            FontFamily::Sans,
        );
        if spec.focused && caret_visible {
            let cursor = field.cursor.min(field.char_count());
            let byte = field.byte_at(cursor);
            let cursor_x = (text_left
                + (spec.measure)(&text[..byte], size))
                .clamp(text_left, text_right - m.dp(2.0).max(0.0));
            scene.rect(
                cursor_x,
                pill.cy() - line_height(size) * 0.5,
                m.dp(2.0).max(1.0),
                line_height(size),
                color_alpha(colors.accent, if spec.busy { 0.4 } else { 1.0 }),
            );
        }
    }

    if let (Some(eye_rect), Some(revealed)) = (eye, spec.eye) {
        let glyph = if revealed {
            "visibility_off"
        } else {
            "visibility"
        };
        draw_glyph(
            scene,
            eye_rect.cx(),
            eye_rect.cy(),
            glyph,
            m.dp(19.0),
            colors.subtext,
        );
    }

    if let (Some(submit_rect), Some(submit_spec)) = (submit, spec.submit) {
        let can_submit = submit_spec.can_submit;
        let submit_fill = if spec.good {
            colors.success
        } else if can_submit || spec.busy {
            colors.accent
        } else {
            color_alpha(colors.outline, 0.35)
        };
        scene.round_rect(
            submit_rect.x,
            submit_rect.y,
            submit_rect.w,
            submit_rect.h,
            m.pill(submit_rect.w),
            submit_fill,
        );
        if spec.busy {
            let dots = 8usize;
            let radius = m.dp(7.0);
            let phase = (spec.now_ms / 90) % dots as u64;
            let spinner_color = if can_submit {
                colors.on_accent
            } else {
                color_alpha(colors.subtext, 0.8)
            };
            for i in 0..dots {
                let angle = std::f32::consts::TAU * i as f32 / dots as f32;
                let cx = submit_rect.cx() + angle.cos() * radius;
                let cy_s = submit_rect.cy() + angle.sin() * radius;
                let a = if (i as u64 + phase) % 3 == 0 {
                    1.0
                } else {
                    0.35
                };
                scene.circle(
                    cx,
                    cy_s,
                    m.dp(1.6).max(1.0),
                    color_alpha(spinner_color, a),
                );
            }
        } else {
            if spec.good && success_t < 1.0 {
                // Arrow slides out downward as the check settles in.
                let size = m.dp(20.0);
                let travel = size * 0.6;
                draw_glyph(
                    scene,
                    submit_rect.cx(),
                    submit_rect.cy() + travel * success_t,
                    "arrow_forward",
                    size,
                    color_alpha(colors.on_accent, 1.0 - success_t),
                );
                draw_glyph(
                    scene,
                    submit_rect.cx(),
                    submit_rect.cy() - travel * (1.0 - success_t),
                    "check",
                    size,
                    color_alpha(colors.on_success, success_t),
                );
            } else {
                let glyph = if spec.good { "check" } else { "arrow_forward" };
                let color = if spec.good {
                    colors.on_success
                } else if can_submit {
                    colors.on_accent
                } else {
                    color_alpha(colors.subtext, 0.6)
                };
                draw_glyph(
                    scene,
                    submit_rect.cx(),
                    submit_rect.cy(),
                    glyph,
                    m.dp(20.0),
                    color,
                );
            }
        }
    }

    AuthFieldLayout {
        pill,
        eye,
        submit,
    }
}
