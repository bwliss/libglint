// SPDX-License-Identifier: Apache-2.0
//! Shared modal surfaces and motion, including Open With and confirmation dialogs.

use std::sync::Arc;

use crate::desktop_widgets::fit_text;
use crate::icons::IconAsset;
use crate::render::{icon_vcenter, text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor};
use crate::theme::ThemePalette;
use crate::views::{paint_dialog_surface, paint_scrim, DialogStyle};
use crate::widgets::{self, ControlState, Elevation, MenuEnterTween};

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

/// Card/scrim styling for a modal dialog popup. Sizes are logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalDialogStyle {
    /// Card corner radius.
    pub radius: f32,
    /// Card glass alpha multiplier (`0..=1`).
    pub glass_alpha: f32,
    /// Scrim opacity at full progress (`0..=1`).
    pub scrim_alpha: f32,
    /// Card elevation shadow.
    pub elevation: Elevation,
    /// Preferred card width; clamped to the viewport minus 48.
    pub width: f32,
    /// Inner padding on all sides.
    pub pad: f32,
}

impl ModalDialogStyle {
    /// Standard glass modal style (Lucid AuthCard / Lumen dialog).
    pub fn glass(radius: f32, glass_alpha: f32) -> Self {
        Self {
            radius,
            glass_alpha,
            scrim_alpha: 0.55,
            elevation: Elevation::Medium,
            width: 420.0,
            pad: 24.0,
        }
    }
}

impl Default for ModalDialogStyle {
    fn default() -> Self {
        Self::glass(28.0, 1.0)
    }
}

/// Keyboard input mapped by [`ModalDialogPopup::key_outcome`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalKey {
    /// Dismiss.
    Escape,
    /// Confirm.
    Enter,
    /// Space (toggle/activate for content widgets).
    Space,
}

/// What a modal key press decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalOutcome {
    /// Not handled by the dialog.
    Unhandled,
    /// Dismiss without confirming.
    Cancel,
    /// Confirm the dialog's primary action.
    Confirm,
}

/// Centered card rect for `content_h` inside `viewport`, width clamped
/// to the style width and the viewport minus 48 on each axis.
pub fn modal_card_rect(viewport: Rect, content_h: f32, style: &ModalDialogStyle) -> Rect {
    let w = style.width.min((viewport.w - 48.0).max(120.0)).max(120.0);
    let h = content_h.max(80.0).min((viewport.h - 32.0).max(80.0));
    Rect::new(
        viewport.x + (viewport.w - w) * 0.5,
        viewport.y + (viewport.h - h) * 0.5,
        w,
        h,
    )
}

/// Paints only the dimmed full-viewport scrim at `progress` (`0..=1`).
pub fn paint_modal_backdrop(
    scene: &mut Scene,
    viewport: Rect,
    theme: &ThemePalette,
    style: &ModalDialogStyle,
    progress: f32,
) {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.0005 || viewport.w <= 0.0 || viewport.h <= 0.0 {
        return;
    }
    paint_scrim(scene, viewport, theme, style.scrim_alpha * p, 0.8);
}

/// Paints the modal card surface (shadow, glass fill, outline) scaled
/// about its centre by `scale` (Lucid dialogs enter from 0.94).
pub fn paint_modal_card(
    scene: &mut Scene,
    card: Rect,
    theme: &ThemePalette,
    style: &ModalDialogStyle,
    alpha: f32,
    scale: f32,
) {
    if card.w <= 0.0 || card.h <= 0.0 || alpha <= 0.0005 {
        return;
    }
    let scaled = widgets::menu_scaled_rect(card, (card.cx(), card.cy()), scale);
    paint_dialog_surface(
        scene,
        scaled,
        theme,
        &DialogStyle {
            radius: style.radius.min(card.w.min(card.h) * 0.5),
            glass_alpha: style.glass_alpha * alpha.clamp(0.0, 1.0),
            elevation: style.elevation,
            outline_width: 1.0,
            outline_alpha: 0.5 * alpha.clamp(0.0, 1.0),
        },
    );
}

/// Applies the user's motion preference to elapsed seconds.
pub fn modal_dt(dt: f32, scale: f32, reduced: bool) -> f32 {
    if reduced || !scale.is_finite() || scale <= 0.01 {
        f32::INFINITY
    } else {
        dt / scale
    }
}

/// Steps a dialog's visibility using elapsed seconds. Pass infinity to snap.
pub fn advance_modal(progress: f32, open: bool, dt: f32) -> f32 {
    let step = dt.max(0.0) / if open { 0.240 } else { 0.150 };
    if open {
        (progress + step).min(1.0)
    } else {
        (progress - step).max(0.0)
    }
}

/// A dialog frame with independent scrim and card motion.
#[derive(Clone, Copy, Debug)]
pub struct ModalFrame {
    /// Opacity multiplier for the stationary scrim.
    pub scrim: f32,
    /// Opacity multiplier for the complete card.
    pub alpha: f32,
    /// Current scale around the card center.
    pub scale: f32,
    offset_y: f32,
}

impl ModalFrame {
    /// Samples the motion at a visibility from closed (0) to open (1).
    pub fn new(progress: f32) -> Self {
        let t = progress.clamp(0.0, 1.0);
        let remaining = 1.0 - t;
        let fade = (t / 0.8).min(1.0);
        Self {
            scrim: t * (2.0 - t),
            alpha: fade * fade * (3.0 - 2.0 * fade),
            scale: 1.0 - 0.035 * remaining.powi(2),
            offset_y: 10.0 * remaining.powi(2),
        }
    }

    /// Moves a hit region with the card.
    pub fn rect(self, rect: Rect, card: Rect) -> Rect {
        let mut rect = widgets::menu_scaled_rect(rect, (card.cx(), card.cy()), self.scale);
        rect.y += self.offset_y;
        rect
    }

    /// Moves and fades the complete card, including its controls and shadow.
    pub fn paint(self, scene: &mut Scene, content: &Scene, card: Rect) {
        scene.append_scaled_transformed(
            content,
            (card.cx(), card.cy()),
            self.scale,
            (0.0, self.offset_y),
            self.alpha,
        );
    }
}

/// The shared modal dialog popup: backdrop + card + enter tween.
#[derive(Clone, Debug)]
pub struct ModalDialogPopup {
    style: ModalDialogStyle,
    enter: MenuEnterTween,
}

impl Default for ModalDialogPopup {
    fn default() -> Self {
        Self::new(ModalDialogStyle::default())
    }
}

impl ModalDialogPopup {
    /// Creates a popup with the given style, settled closed.
    pub fn new(style: ModalDialogStyle) -> Self {
        Self {
            style,
            enter: MenuEnterTween::new(),
        }
    }

    /// The style this popup paints with.
    pub fn style(&self) -> &ModalDialogStyle {
        &self.style
    }

    /// Snaps motion (reduced-motion users) or animates the next open.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.enter.reduced_motion = reduced;
    }

    /// Starts the enter tween (call when the dialog opens).
    pub fn open(&mut self) {
        self.enter.open();
    }

    /// Advances the enter tween; true while animating.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.enter.advance(dt)
    }

    /// Whether the enter tween is still running.
    pub fn is_animating(&self) -> bool {
        self.enter.is_animating()
    }

    /// Current `(alpha, scale)` enter transform.
    pub fn transform(&self) -> (f32, f32) {
        self.enter.transform()
    }

    /// Paints the dimmed backdrop for `viewport` at the current tween.
    pub fn paint_backdrop(&self, scene: &mut Scene, viewport: Rect, theme: &ThemePalette) {
        let (alpha, _) = self.enter.transform();
        paint_modal_backdrop(scene, viewport, theme, &self.style, alpha);
    }

    /// Paints the card surface at `card` at the current tween.
    pub fn paint_card(&self, scene: &mut Scene, card: Rect, theme: &ThemePalette) {
        let (alpha, scale) = self.enter.transform();
        paint_modal_card(scene, card, theme, &self.style, alpha, scale);
    }

    /// Maps a key to a dialog outcome; Enter confirms only when enabled.
    pub fn key_outcome(&self, key: ModalKey, confirm_enabled: bool) -> ModalOutcome {
        match key {
            ModalKey::Escape => ModalOutcome::Cancel,
            ModalKey::Enter if confirm_enabled => ModalOutcome::Confirm,
            _ => ModalOutcome::Unhandled,
        }
    }

    /// Paints a headline title + optional subtext block at `x`/`top`.
    /// Returns the y below the block (including the trailing gap).
    pub fn paint_title(
        &self,
        scene: &mut Scene,
        x: f32,
        top: f32,
        max_w: f32,
        title: &str,
        subtitle: &str,
        title_size: f32,
        subtitle_size: f32,
        theme: &ThemePalette,
        alpha: f32,
    ) -> f32 {
        let mut y = top;
        let shown = fit_text(title, title_size, 650, max_w.max(1.0));
        scene.text(
            x,
            text_vcenter(y + title_size * 0.66, title_size),
            shown,
            title_size,
            650,
            rgba(theme.on_surface, alpha),
            FontFamily::Sans,
        );
        y += title_size * crate::render::LINE_HEIGHT_FACTOR;
        if !subtitle.is_empty() {
            y += 6.0;
            let shown = fit_text(subtitle, subtitle_size, 450, max_w.max(1.0));
            scene.text(
                x,
                text_vcenter(y + subtitle_size * 0.66, subtitle_size),
                shown,
                subtitle_size,
                450,
                rgba(theme.on_surface_variant, alpha),
                FontFamily::Sans,
            );
            y += subtitle_size * crate::render::LINE_HEIGHT_FACTOR;
        }
        y + 16.0
    }
}

// ---------------------------------------------------------------------------
// Open With
// ---------------------------------------------------------------------------

/// One app row in [`OpenWith`]. The host owns discovery and launching;
/// `id` is handed back untouched on confirm.
#[derive(Clone, Debug)]
pub struct OpenWithApp<'a> {
    /// Opaque host identifier (desktop file id).
    pub id: &'a str,
    /// Display name.
    pub name: &'a str,
    /// Raster app icon, if the host resolved one.
    pub icon: Option<Arc<IconAsset>>,
    /// Fallback Material glyph when there is no raster icon.
    pub glyph: &'static str,
    /// Whether this is the current default for the type.
    pub default: bool,
}

/// Selection/hover state for [`paint_open_with`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OpenWithState {
    /// Picked app index.
    pub picked: usize,
    /// "Always use it for this kind of file" checked.
    pub always: bool,
    /// Hovered app row.
    pub hover: Option<usize>,
    /// Hovered always-checkbox row.
    pub hover_always: bool,
    /// Hovered Open button.
    pub hover_confirm: bool,
    /// Hovered Cancel button.
    pub hover_cancel: bool,
    /// Continuous pick position animated toward `picked` (selection pill slide).
    pub pick_pos: f32,
    /// Animated always-checkbox progress `0..=1` toward `always`.
    pub always_t: f32,
    /// Hover progress `0..=1` for the hovered row.
    pub hover_t: f32,
    /// List scroll offset in rows (animated by the host toward its target).
    pub scroll_rows: f32,
    /// App-list scrollbar hover progress.
    pub scrollbar_hover_t: f32,
    /// App-list scrollbar press progress.
    pub scrollbar_press_t: f32,
}

/// Keyboard input for [`OpenWithState::handle_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenWithKey {
    /// Move the pick up.
    Up,
    /// Move the pick down.
    Down,
    /// Pick the first app.
    Home,
    /// Pick the last app.
    End,
    /// Confirm.
    Enter,
    /// Cancel.
    Escape,
    /// Toggle the always checkbox.
    Space,
    /// Type-ahead first letter.
    Char(char),
}

impl OpenWithState {
    /// Applies a key; movement keys wrap around the app list.
    pub fn handle_key(&mut self, key: OpenWithKey, apps: &[OpenWithApp<'_>]) -> ModalOutcome {
        let count = apps.len();
        match key {
            OpenWithKey::Escape => ModalOutcome::Cancel,
            OpenWithKey::Enter => {
                if count > 0 && self.picked < count {
                    ModalOutcome::Confirm
                } else {
                    ModalOutcome::Unhandled
                }
            }
            OpenWithKey::Space => {
                self.always = !self.always;
                ModalOutcome::Unhandled
            }
            OpenWithKey::Up if count > 0 => {
                self.picked = (self.picked + count - 1) % count;
                ModalOutcome::Unhandled
            }
            OpenWithKey::Down if count > 0 => {
                self.picked = (self.picked + 1) % count;
                ModalOutcome::Unhandled
            }
            OpenWithKey::Home if count > 0 => {
                self.picked = 0;
                ModalOutcome::Unhandled
            }
            OpenWithKey::End if count > 0 => {
                self.picked = count - 1;
                ModalOutcome::Unhandled
            }
            OpenWithKey::Char(c) if count > 0 => {
                let needle = c.to_lowercase().next().unwrap_or(c);
                for step in 1..=count {
                    let index = (self.picked + step) % count;
                    let name = apps[index].name.trim_start().to_lowercase();
                    if name.starts_with(needle) {
                        self.picked = index;
                        break;
                    }
                }
                ModalOutcome::Unhandled
            }
            _ => ModalOutcome::Unhandled,
        }
    }
}

/// Type sizes and geometry for [`paint_open_with`] (logical pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenWithStyle {
    /// Modal card style.
    pub modal: ModalDialogStyle,
    /// Title font size (headlineSmall).
    pub title_size: f32,
    /// Subtitle font size (bodyMedium).
    pub subtitle_size: f32,
    /// App row label size (bodyLarge).
    pub row_size: f32,
    /// "Default" tag size (labelSmall).
    pub tag_size: f32,
    /// Always-row label size (bodyMedium).
    pub always_size: f32,
    /// App row height.
    pub row_h: f32,
    /// App icon box size.
    pub icon_size: f32,
    /// Rows visible at once; the rest scrolls.
    pub max_visible: usize,
}

impl Default for OpenWithStyle {
    fn default() -> Self {
        Self {
            modal: ModalDialogStyle::glass(28.0, 1.0),
            title_size: 22.0,
            subtitle_size: 13.0,
            row_size: 15.0,
            tag_size: 11.0,
            always_size: 13.0,
            row_h: 48.0,
            icon_size: 28.0,
            max_visible: 4,
        }
    }
}

/// Geometry returned by [`paint_open_with`] for hit testing (scaled
/// rects matching what was painted).
#[derive(Clone, Debug, Default)]
pub struct OpenWithLayout {
    /// Card rect.
    pub card: Rect,
    /// App row rects in input order.
    pub rows: Vec<Rect>,
    /// Always-checkbox row rect.
    pub always: Option<Rect>,
    /// Open button rect.
    pub confirm: Option<Rect>,
    /// Cancel button rect.
    pub cancel: Option<Rect>,
    /// App-list scrollbar track rect, when the list scrolls.
    pub scrollbar: Option<Rect>,
}

/// Paints the Open With dialog (Lumen `LumenDialog` apps mode) centred
/// in `viewport`. `progress` drives the backdrop fade and the card's
/// 0.94→1 enter scale; returned rects match the painted (scaled) card.
///
/// Only `style.max_visible` app rows are shown at a time; the list
/// scrolls by `state.scroll_rows` (animated by the host) with a slim
/// scrollbar. The selection pill slides between rows via
/// `state.pick_pos`, and only the picked row is fully round.
#[allow(clippy::too_many_arguments)]
pub fn paint_open_with(
    target: &mut Scene,
    viewport: Rect,
    title: &str,
    subtitle: &str,
    always_label: &str,
    apps: &[OpenWithApp<'_>],
    state: &OpenWithState,
    style: &OpenWithStyle,
    theme: &ThemePalette,
    progress: f32,
) -> OpenWithLayout {
    let frame = ModalFrame::new(progress);
    let modal = &style.modal;
    paint_modal_backdrop(target, viewport, theme, modal, frame.scrim);

    let pad = modal.pad;
    let gap = 16.0;
    let title_h = style.title_size * crate::render::LINE_HEIGHT_FACTOR;
    let sub_h = if subtitle.is_empty() {
        0.0
    } else {
        6.0 + style.subtitle_size * crate::render::LINE_HEIGHT_FACTOR
    };
    let visible = apps.len().min(style.max_visible.max(1)).max(1);
    let list_h = if apps.is_empty() {
        style.row_h
    } else {
        visible as f32 * style.row_h + (visible - 1) as f32 * 2.0
    };
    let always_h = 44.0;
    let buttons_h = 40.0;
    let content_h = pad * 2.0 + title_h + sub_h + gap + list_h + gap + always_h + gap + buttons_h;
    let card = modal_card_rect(viewport, content_h, modal);
    let mut content = Scene::new([0.0; 4]);
    let scene = &mut content;
    paint_modal_card(scene, card, theme, modal, 1.0, 1.0);

    let to_scaled = |rect: Rect| frame.rect(rect, card);
    let mut layout = OpenWithLayout {
        card: to_scaled(card),
        rows: Vec::with_capacity(apps.len()),
        always: None,
        confirm: None,
        cancel: None,
        scrollbar: None,
    };

    let x = card.x + pad;
    let inner_w = (card.w - pad * 2.0).max(1.0);
    let mut y = card.y + pad;
    let shown_title = fit_text(title, style.title_size, 650, inner_w);
    scene.text(
        x,
        text_vcenter(y + title_h * 0.5, style.title_size),
        shown_title,
        style.title_size,
        650,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    y += title_h;
    if !subtitle.is_empty() {
        y += 6.0;
        let shown = fit_text(subtitle, style.subtitle_size, 450, inner_w);
        scene.text(
            x,
            text_vcenter(
                y + style.subtitle_size * crate::render::LINE_HEIGHT_FACTOR * 0.5,
                style.subtitle_size,
            ),
            shown,
            style.subtitle_size,
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
        y += style.subtitle_size * crate::render::LINE_HEIGHT_FACTOR;
    }
    y += gap;

    // App rows, clipped to the scroll viewport.
    let list_rect = Rect::new(x, y, inner_w, list_h);
    let stride = style.row_h + 2.0;
    let total_h = if apps.is_empty() {
        list_h
    } else {
        apps.len() as f32 * style.row_h + (apps.len() - 1) as f32 * 2.0
    };
    let max_scroll = (total_h - list_h).max(0.0);
    let scroll_px = if state.scroll_rows.is_finite() {
        (state.scroll_rows * stride).clamp(0.0, max_scroll)
    } else {
        0.0
    };
    // Rows are clipped by hand to the scroll viewport: the scene
    // scissor is scene-global, so partial rows are intersected and
    // gradient-faded at the list edges instead.
    // Scroll-edge fades: each edge fades only while content exists
    // beyond it, ramping in over half a row of travel so the gradient
    // itself eases in and out as the list reaches either end (at rest
    // at the top/bottom the corresponding edge stays fully opaque).
    let smooth01 = |t: f32| -> f32 {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let edge = style.row_h * 0.65;
    let ramp = (style.row_h * 0.55).max(1.0);
    let top_strength = smooth01(scroll_px / ramp);
    let bottom_strength = smooth01((max_scroll - scroll_px) / ramp);
    let fade_at = |y: f32| -> f32 {
        let top_t = smooth01((y - list_rect.y) / edge);
        let bottom_t = smooth01((list_rect.bottom() - y) / edge);
        (1.0 - top_strength + top_strength * top_t)
            * (1.0 - bottom_strength + bottom_strength * bottom_t)
    };
    let lerp_rgba = |a: Rgba, b: Rgba, t: f32| -> Rgba {
        let t = t.clamp(0.0, 1.0);
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
            a[3] + (b[3] - a[3]) * t,
        ]
    };
    for (index, app) in apps.iter().enumerate() {
        let row = Rect::new(
            x,
            list_rect.y + index as f32 * stride - scroll_px,
            inner_w,
            style.row_h,
        );
        let vis = Rect::new(
            row.x.max(list_rect.x),
            row.y.max(list_rect.y),
            (row.right().min(list_rect.right()) - row.x.max(list_rect.x)).max(0.0),
            (row.bottom().min(list_rect.bottom()) - row.y.max(list_rect.y)).max(0.0),
        );
        if vis.w <= 0.5 || vis.h <= 0.5 {
            layout.rows.push(Rect::new(0.0, 0.0, 0.0, 0.0));
            continue;
        }
        layout.rows.push(to_scaled(vis));
        let clipped_top = row.y < list_rect.y;
        let clipped_bottom = row.bottom() > list_rect.bottom();
        let t = (1.0 - (state.pick_pos - index as f32).abs()).clamp(0.0, 1.0);
        let radius = 6.0 + (style.row_h * 0.5 - 6.0) * t;
        let fill = lerp_rgba(
            rgba(theme.surface_container_high, 1.0),
            rgba(theme.primary_container, 1.0),
            t,
        );
        // Partial rows and rows inside a fade zone paint through the
        // vertical gradient (sampled at the shader's 45% breakpoint);
        // fully visible rows at rest keep the plain rounded fill so
        // nothing pops when scrolling settles on a row boundary.
        let top_a = fade_at(vis.y);
        let bottom_a = fade_at(vis.bottom());
        let mid_a = fade_at(vis.y + vis.h * 0.45);
        let faded = clipped_top || clipped_bottom || top_a < 0.999 || bottom_a < 0.999;
        // Corners stay round on every side, clipped or not: squaring
        // the clipped edge flashed visibly when the edge fade ramped
        // out as scrolling settled at either end (the still-clipped
        // row turned solid with square corners until the offset
        // snapped). The slice geometry already clips to the list;
        // rounding within the slice just reads as the row ending.
        let radii = [radius; 4];
        if faded {
            scene.vertical_fade_rect(
                vis.x, vis.y, vis.w, vis.h, radii, fill, top_a, mid_a, bottom_a,
            );
        } else {
            scene.round_rect(row.x, row.y, row.w, row.h, radius, fill);
        }
        let row_hover_t = if state.hover == Some(index) {
            state.hover_t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if row_hover_t > 0.001 && t < 0.999 {
            let hover_color = rgba(
                theme.on_surface,
                crate::design::STATE_HOVER * row_hover_t * (1.0 - t),
            );
            if faded {
                scene.vertical_fade_rect(
                    vis.x,
                    vis.y,
                    vis.w,
                    vis.h,
                    radii,
                    hover_color,
                    top_a,
                    mid_a,
                    bottom_a,
                );
            } else {
                scene.round_rect(row.x, row.y, row.w, row.h, radius, hover_color);
            }
        }
        // Content (icon/text) only paints while the row centre is
        // inside the viewport, faded by the same gradient, so glyphs
        // never leak past the list edges over the subtitle/buttons.
        let content_a = fade_at(row.cy());
        if content_a <= 0.02 || row.cy() < list_rect.y || row.cy() > list_rect.bottom() {
            continue;
        }
        let ink = {
            let c = lerp_rgba(
                rgba(theme.on_surface, 1.0),
                rgba(theme.on_primary_container, 1.0),
                t,
            );
            [c[0], c[1], c[2], c[3] * content_a]
        };
        let icon_x = row.x + 14.0;
        let icon_cx = icon_x + style.icon_size * 0.5;
        let grown_icon =
            crate::navigation::hover_grown_icon_size(style.icon_size, row_hover_t, 0.0);
        if let Some(asset) = &app.icon {
            scene.image_rounded(
                icon_x,
                row.cy() - grown_icon * 0.5,
                grown_icon,
                grown_icon,
                6.0,
                Arc::clone(asset),
                content_a,
            );
        } else {
            let glyph_ink = [ink[0], ink[1], ink[2], ink[3]];
            scene.text_anchored(
                icon_cx,
                icon_vcenter(row.cy(), grown_icon),
                app.glyph,
                grown_icon,
                400,
                glyph_ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            scene.icon_fill(1.0);
        }
        let tag_w = if app.default {
            crate::desktop_widgets::text_width("Default", style.tag_size, 600) + 4.0
        } else {
            0.0
        };
        let text_x = icon_cx + style.icon_size * 0.5 + 12.0;
        let text_w = (row.right() - tag_w - 8.0 - text_x).max(10.0);
        let shown = fit_text(app.name, style.row_size, 500, text_w);
        scene.text(
            text_x,
            text_vcenter(row.cy(), style.row_size),
            shown,
            style.row_size,
            500,
            ink,
            FontFamily::Sans,
        );
        if app.default {
            let tag_color = {
                let c = lerp_rgba(
                    rgba(theme.on_surface_variant, 1.0),
                    rgba(theme.on_primary_container, 1.0),
                    t,
                );
                [c[0], c[1], c[2], c[3] * content_a]
            };
            scene.text_anchored(
                row.right() - 16.0,
                text_vcenter(row.cy(), style.tag_size),
                "Default",
                style.tag_size,
                600,
                tag_color,
                FontFamily::Sans,
                TextAnchor::End,
            );
        }
    }

    if max_scroll > 0.5 {
        let track = Rect::new(list_rect.right() - 5.0, list_rect.y, 5.0, list_h);
        layout.scrollbar = Some(to_scaled(track));
        if let Some(metrics) = widgets::scrollbar_metrics(track, list_h, total_h, scroll_px, 28.0) {
            widgets::scrollbar_animated(
                scene,
                metrics,
                theme,
                state.scrollbar_hover_t,
                state.scrollbar_press_t,
                5.0,
                8.0,
            );
        }
    }
    y = list_rect.bottom() + gap;

    // Always checkbox row.
    let always_rect = Rect::new(x, y, inner_w, always_h);
    layout.always = Some(to_scaled(always_rect));
    if state.hover_always {
        scene.round_rect(
            always_rect.x,
            always_rect.y,
            always_rect.w,
            always_rect.h,
            12.0,
            rgba(theme.on_surface, crate::design::STATE_HOVER),
        );
    }
    let box_size = 20.0;
    let box_x = always_rect.x + 4.0;
    let at = state.always_t.clamp(0.0, 1.0);
    let box_cx = box_x + box_size * 0.5;
    let box_cy = always_rect.cy();
    let box_scale = 1.0 - 0.16 * (at * std::f32::consts::PI).sin();
    let scaled_size = box_size * box_scale;
    let scaled_x = box_cx - scaled_size * 0.5;
    let scaled_y = box_cy - scaled_size * 0.5;
    let corner_r = 6.0 * box_scale;
    scene.outlined_round_rect(
        scaled_x,
        scaled_y,
        scaled_size,
        scaled_size,
        corner_r,
        2.0,
        [0.0; 4],
        rgba(theme.on_surface_variant, 1.0 - at * 0.7),
    );
    if at > 0.01 {
        let fill_size = scaled_size * at;
        let fill_x = box_cx - fill_size * 0.5;
        let fill_y = box_cy - fill_size * 0.5;
        let fill_r = (corner_r * 0.5 + (corner_r - corner_r * 0.5) * at).min(fill_size * 0.5);
        scene.round_rect(
            fill_x,
            fill_y,
            fill_size,
            fill_size,
            fill_r,
            rgba(theme.primary, smooth01(at)),
        );
    }
    let check_alpha = smooth01((at - 0.2) / 0.8);
    if check_alpha > 0.01 {
        let check_size = 16.0 * box_scale * (0.7 + 0.3 * at);
        scene.text_anchored(
            box_cx,
            icon_vcenter(box_cy, check_size),
            "check",
            check_size,
            500,
            rgba(theme.on_primary, check_alpha),
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    let always_text_x = box_x + box_size + 12.0;
    let always_text_w = (always_rect.right() - always_text_x).max(10.0);
    let always_text = if always_label.is_empty() {
        "Always use it for this kind of file"
    } else {
        always_label
    };
    let always_shown = fit_text(always_text, style.always_size, 450, always_text_w);
    scene.text(
        always_text_x,
        text_vcenter(always_rect.cy(), style.always_size),
        always_shown,
        style.always_size,
        450,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    y += always_h + gap;

    // Buttons: Cancel (text) + Open (filled), right aligned.
    let btn_h = buttons_h;
    let btn_y = y;
    let confirm_w = 104.0;
    let cancel_w = 88.0;
    let confirm = Rect::new(x + inner_w - confirm_w, btn_y, confirm_w, btn_h);
    let cancel = Rect::new(confirm.x - 8.0 - cancel_w, btn_y, cancel_w, btn_h);
    layout.confirm = Some(to_scaled(confirm));
    layout.cancel = Some(to_scaled(cancel));
    let enabled = !apps.is_empty() && state.picked < apps.len();
    widgets::button(
        scene,
        cancel,
        "Cancel",
        theme,
        widgets::ButtonVariant::Text,
        ControlState {
            hovered: state.hover_cancel,
            pressed: false,
            focused: false,
            disabled: false,
        },
        1.0,
    );
    widgets::button(
        scene,
        confirm,
        "Open",
        theme,
        widgets::ButtonVariant::Filled,
        ControlState {
            hovered: state.hover_confirm,
            pressed: false,
            focused: false,
            disabled: !enabled,
        },
        1.0,
    );
    frame.paint(target, &content, card);
    layout
}

// ---------------------------------------------------------------------------
// Confirm dialog
// ---------------------------------------------------------------------------

/// Styling for [`paint_confirm_dialog`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConfirmDialogStyle {
    /// Base modal card/scrim styling.
    pub modal: ModalDialogStyle,
    /// Optional leading Material icon inside a tonal circle badge.
    pub icon: Option<&'static str>,
    /// Renders the confirm action with `theme.error` fill and dark `theme.on_error` text.
    pub destructive: bool,
    /// Title font size.
    pub title_size: f32,
    /// Body font size.
    pub body_size: f32,
}

impl Default for ConfirmDialogStyle {
    fn default() -> Self {
        Self {
            modal: ModalDialogStyle {
                radius: 28.0,
                glass_alpha: 0.96,
                scrim_alpha: 0.46,
                elevation: Elevation::Medium,
                width: 348.0,
                pad: 24.0,
            },
            icon: None,
            destructive: false,
            title_size: 20.0,
            body_size: 13.5,
        }
    }
}

/// Pointer hover/press state for [`paint_confirm_dialog`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConfirmDialogState {
    /// Whether the pointer hovers the confirm button.
    pub hover_confirm: bool,
    /// Whether the pointer hovers the cancel button.
    pub hover_cancel: bool,
    /// Whether the confirm button is pressed.
    pub pressed_confirm: bool,
    /// Whether the cancel button is pressed.
    pub pressed_cancel: bool,
}

/// Viewport-space hit rects returned by [`paint_confirm_dialog`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConfirmDialogLayout {
    /// Scaled dialog card bounds.
    pub card: Rect,
    /// Scaled confirm button bounds.
    pub confirm: Rect,
    /// Scaled cancel button bounds.
    pub cancel: Rect,
}

fn wrap_dialog_lines(text: &str, font_size: f32, max_w: f32, max_lines: usize) -> Vec<String> {
    let char_w = (font_size * 0.52).max(1.0);
    let max_chars = (max_w / char_w).floor().max(8.0) as usize;
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let next_len = if current.is_empty() {
            word.chars().count()
        } else {
            current.chars().count() + 1 + word.chars().count()
        };
        if next_len <= max_chars || current.is_empty() {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            if lines.len() >= max_lines {
                return lines;
            }
            current.push_str(word);
        }
    }
    if !current.is_empty() && lines.len() < max_lines {
        lines.push(current);
    }
    lines
}

/// Paints a Material 3 Expressive confirmation modal centered inside `viewport`.
#[allow(clippy::too_many_arguments)]
pub fn paint_confirm_dialog(
    target: &mut Scene,
    viewport: Rect,
    title: &str,
    body: &str,
    cancel_label: &str,
    confirm_label: &str,
    state: &ConfirmDialogState,
    style: &ConfirmDialogStyle,
    theme: &ThemePalette,
    frame: ModalFrame,
) -> ConfirmDialogLayout {
    if frame.alpha <= 0.0005 || viewport.w <= 0.0 || viewport.h <= 0.0 {
        return ConfirmDialogLayout::default();
    }
    let pad = style.modal.pad;
    let card_w = style
        .modal
        .width
        .min((viewport.w - 48.0).max(180.0))
        .max(180.0);
    let inner_w = (card_w - pad * 2.0).max(80.0);
    let badge_d = if style.icon.is_some() { 44.0 } else { 0.0 };
    let badge_gap = if style.icon.is_some() { 14.0 } else { 0.0 };
    let title_h = style.title_size * crate::render::LINE_HEIGHT_FACTOR;
    let lines = wrap_dialog_lines(body, style.body_size, inner_w, 3);
    let body_line_h = style.body_size * 1.42;
    let body_gap = if lines.is_empty() { 0.0 } else { 8.0 };
    let body_h = lines.len() as f32 * body_line_h;
    let btn_h = 40.0;
    let actions_gap = 22.0;
    let content_h =
        pad * 2.0 + badge_d + badge_gap + title_h + body_gap + body_h + actions_gap + btn_h;
    let card = modal_card_rect(viewport, content_h, &style.modal);
    let mut content = Scene::new([0.0; 4]);
    let scene = &mut content;
    paint_modal_card(scene, card, theme, &style.modal, 1.0, 1.0);

    let x = card.x + pad;
    let mut y = card.y + pad;

    if let Some(icon) = style.icon {
        let cx = card.cx();
        let cy = y + badge_d * 0.5;
        let (bg, fg) = if style.destructive {
            (theme.error_container, theme.on_error_container)
        } else {
            (theme.primary_container, theme.on_primary_container)
        };
        scene.circle(cx, cy, badge_d * 0.5, rgba(bg, 1.0));
        let icon_size = 22.0;
        scene.text_anchored(
            cx,
            icon_vcenter(cy, icon_size),
            icon,
            icon_size,
            500,
            rgba(fg, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        y += badge_d + badge_gap;
    }

    let title_shown = fit_text(title, style.title_size, 650, inner_w);
    scene.text_anchored(
        card.cx(),
        text_vcenter(y + title_h * 0.5, style.title_size),
        title_shown,
        style.title_size,
        650,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
        TextAnchor::Center,
    );
    y += title_h + body_gap;

    for line in &lines {
        scene.text_anchored(
            card.cx(),
            text_vcenter(y + body_line_h * 0.5, style.body_size),
            line,
            style.body_size,
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        y += body_line_h;
    }
    y += actions_gap;

    let confirm_w = ((confirm_label.chars().count() as f32 * 8.0) + 44.0).clamp(88.0, 148.0);
    let cancel_w = ((cancel_label.chars().count() as f32 * 7.5) + 32.0).clamp(76.0, 128.0);
    let total_w = cancel_w + 10.0 + confirm_w;
    let cancel = Rect::new(
        if style.icon.is_some() {
            card.cx() - total_w * 0.5
        } else {
            x + inner_w - total_w
        },
        y,
        cancel_w,
        btn_h,
    );
    let confirm = Rect::new(cancel.right() + 10.0, y, confirm_w, btn_h);
    widgets::button(
        scene,
        cancel,
        cancel_label,
        theme,
        widgets::ButtonVariant::Text,
        ControlState {
            hovered: state.hover_cancel,
            pressed: state.pressed_cancel,
            focused: false,
            disabled: false,
        },
        1.0,
    );
    if style.destructive {
        widgets::destructive_button(
            scene,
            confirm,
            None,
            confirm_label,
            theme,
            ControlState {
                hovered: state.hover_confirm,
                pressed: state.pressed_confirm,
                focused: false,
                disabled: false,
            },
            1.0,
        );
    } else {
        widgets::button(
            scene,
            confirm,
            confirm_label,
            theme,
            widgets::ButtonVariant::Filled,
            ControlState {
                hovered: state.hover_confirm,
                pressed: state.pressed_confirm,
                focused: false,
                disabled: false,
            },
            1.0,
        );
    }
    frame.paint(target, &content, card);
    ConfirmDialogLayout {
        card: frame.rect(card, card),
        confirm: frame.rect(confirm, card),
        cancel: frame.rect(cancel, card),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &'static str, default: bool) -> OpenWithApp<'static> {
        OpenWithApp {
            id: "app.desktop",
            name,
            icon: None,
            glyph: "music_note",
            default,
        }
    }

    #[test]
    fn open_with_paints_rows_tag_always_and_buttons() {
        let theme = ThemePalette::default();
        let apps = [app("Player One", true), app("Player Two", false)];
        let mut state = OpenWithState {
            picked: 0,
            always: true,
            ..Default::default()
        };
        let mut scene = Scene::new([0.0; 4]);
        let layout = paint_open_with(
            &mut scene,
            Rect::new(0.0, 0.0, 900.0, 700.0),
            "Open with",
            "\u{201c}song.mp3\u{201d}",
            "Always use Player One for .mp3",
            &apps,
            &state,
            &OpenWithStyle::default(),
            &theme,
            1.0,
        );
        assert_eq!(layout.rows.len(), 2);
        assert!(layout.confirm.is_some() && layout.cancel.is_some() && layout.always.is_some());
        assert!(scene.texts.iter().any(|t| t.text == "Player One"));
        assert!(scene.texts.iter().any(|t| t.text == "Default"));
        assert!(scene
            .texts
            .iter()
            .any(|t| t.text == "Always use Player One for .mp3"));
        assert!(
            scene.texts.iter().any(|t| t.text == "song.mp3")
                || scene.texts.iter().any(|t| t.text.contains("song.mp3"))
        );
        state.handle_key(OpenWithKey::Down, &apps);
        assert_eq!(state.picked, 1);
        assert_eq!(
            state.handle_key(OpenWithKey::Enter, &apps),
            ModalOutcome::Confirm
        );
        assert_eq!(
            state.handle_key(OpenWithKey::Escape, &apps),
            ModalOutcome::Cancel
        );
    }

    #[test]
    fn modal_backdrop_and_card_respect_progress() {
        let theme = ThemePalette::default();
        let mut popup = ModalDialogPopup::default();
        popup.open();
        assert!(popup.advance(10.0));
        assert!((popup.transform().0 - 1.0).abs() < 1e-3);
        assert_eq!(
            popup.key_outcome(ModalKey::Escape, true),
            ModalOutcome::Cancel
        );
        assert_eq!(
            popup.key_outcome(ModalKey::Enter, false),
            ModalOutcome::Unhandled
        );
        let mut scene = Scene::new([0.0; 4]);
        popup.paint_backdrop(&mut scene, Rect::new(0.0, 0.0, 400.0, 300.0), &theme);
        popup.paint_card(&mut scene, Rect::new(50.0, 50.0, 300.0, 200.0), &theme);
        assert!(!scene.rects.is_empty());
    }

    #[test]
    fn modal_can_reverse_mid_transition_and_snap_for_reduced_motion() {
        let progress = advance_modal(0.0, true, 0.12);
        assert_eq!(progress, 0.5);
        let frame = ModalFrame::new(progress);
        let closing = advance_modal(progress, false, 0.015);
        assert!(ModalFrame::new(closing).alpha < frame.alpha);
        assert_eq!(advance_modal(closing, false, 0.15), 0.0);
        let snap = modal_dt(0.0, 1.0, true);
        assert_eq!(advance_modal(closing, true, snap), 1.0);
        assert_eq!(advance_modal(progress, false, snap), 0.0);
    }

    #[test]
    fn confirm_dialog_paints_destructive_button_and_layouts() {
        let theme = ThemePalette::default();
        let mut scene = Scene::new([0.0; 4]);
        let style = ConfirmDialogStyle {
            icon: Some("delete_sweep"),
            destructive: true,
            ..Default::default()
        };
        let layout = paint_confirm_dialog(
            &mut scene,
            Rect::new(0.0, 0.0, 640.0, 480.0),
            "Clear clipboard?",
            "This removes all saved clipboard history.",
            "Cancel",
            "Clear",
            &ConfirmDialogState::default(),
            &style,
            &theme,
            ModalFrame::new(1.0),
        );
        assert!(layout.card.w > 0.0 && layout.card.h > 0.0);
        assert!(layout
            .card
            .contains(layout.confirm.cx(), layout.confirm.cy()));
        assert!(layout.card.contains(layout.cancel.cx(), layout.cancel.cy()));
        assert!(scene.texts.iter().any(|t| t.text == "Clear clipboard?"));
        assert!(scene.texts.iter().any(|t| t.text == "Clear"));
        assert!(scene.texts.iter().any(|t| t.text == "Cancel"));
    }
}
