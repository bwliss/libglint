// SPDX-License-Identifier: Apache-2.0
//! Reusable file-manager chrome: toolbar buttons (via [`crate::navigation`]),
//! breadcrumb path bar, sidebar, list/grid content, preview pane and modal
//! dialog.
//!
//! The host owns file-system data, selection and hit routing. These widgets
//! own geometry, painting and scrollbar metrics, and return flat layouts so a
//! host can map painted rects back to its own hit enum.

use std::sync::Arc;

use crate::desktop_widgets::{fit_text, text_width};
use crate::field::{paint_inline_edit, TextFieldColors, TextFieldSpec};
use crate::icons::IconAsset;
use crate::navigation::{
    paint_nav_item_progress, paint_section_header, NavItem, NavRailStyle, SectionHeaderStyle,
};
use crate::render::{icon_vcenter, text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor};
use crate::theme::ThemePalette;
use crate::views::{paint_dialog_surface, DialogStyle};
use crate::widgets::{self, label_button, Elevation, ScrollbarMetrics};

/// Typography-ish sizes and colours for file-manager chrome.
#[derive(Clone, Debug)]
pub struct FilesStyle {
    /// Active Material palette.
    pub theme: ThemePalette,
    /// Logical-pixel scale factor.
    pub scale: f32,
    /// Corner scale multiplier.
    pub corner_scale: f32,
    /// Glass alpha of the window background.
    pub background_alpha: f32,
    /// Body small `(size, weight)`.
    pub body_small: (f32, u16),
    /// Body medium `(size, weight)`.
    pub body_medium: (f32, u16),
    /// Label small `(size, weight)`.
    pub label_small: (f32, u16),
    /// Label medium `(size, weight)`.
    pub label_medium: (f32, u16),
    /// Label large `(size, weight)`.
    pub label_large: (f32, u16),
    /// Title small `(size, weight)`.
    pub title_small: (f32, u16),
    /// Title medium `(size, weight)`.
    pub title_medium: (f32, u16),
    /// Headline small `(size, weight)`.
    pub headline_small: (f32, u16),
}

impl FilesStyle {
    /// Creates a style from a theme with default fallback type sizes.
    pub fn new(theme: ThemePalette, scale: f32, corner_scale: f32, background_alpha: f32) -> Self {
        Self {
            theme,
            scale,
            corner_scale,
            background_alpha,
            body_small: (12.0, 450),
            body_medium: (13.0, 450),
            label_small: (11.0, 500),
            label_medium: (12.0, 550),
            label_large: (13.0, 550),
            title_small: (14.0, 600),
            title_medium: (16.0, 600),
            headline_small: (22.0, 650),
        }
    }

    /// Scaled logical pixel value.
    pub fn dp(&self, v: f32) -> f32 {
        v * self.scale
    }

    /// Scaled radius with corner-scale applied to card-sized radii.
    pub fn rad(&self, v: f32) -> f32 {
        if v >= 8.0 {
            self.dp(v) * self.corner_scale
        } else {
            self.dp(v)
        }
    }

    /// RGBA from an 8-bit RGB triplet and alpha.
    pub fn rgba(&self, rgb: [u8; 3], alpha: f32) -> Rgba {
        [
            f32::from(rgb[0]) / 255.0,
            f32::from(rgb[1]) / 255.0,
            f32::from(rgb[2]) / 255.0,
            alpha.clamp(0.0, 1.0),
        ]
    }
    /// Primary text ink.
    pub fn ink(&self) -> Rgba {
        self.rgba(self.theme.on_surface, 1.0)
    }
    /// Secondary text ink.
    pub fn dim(&self) -> Rgba {
        self.rgba(self.theme.on_surface_variant, 1.0)
    }
    /// Accent colour.
    pub fn accent(&self) -> Rgba {
        self.rgba(self.theme.primary, 1.0)
    }
    /// Accent container colour.
    pub fn accent_container(&self) -> Rgba {
        self.rgba(self.theme.primary_container, 1.0)
    }
    /// Ink on accent container.
    pub fn on_accent_container(&self) -> Rgba {
        self.rgba(self.theme.on_primary_container, 1.0)
    }
    /// High surface container.
    pub fn high(&self) -> Rgba {
        self.rgba(self.theme.surface_container_high, 1.0)
    }
    /// Highest surface container.
    pub fn highest(&self) -> Rgba {
        self.rgba(self.theme.surface_container_highest, 1.0)
    }
    /// Outline variant.
    pub fn outline(&self) -> Rgba {
        self.rgba(self.theme.outline_variant, 1.0)
    }
    /// Secondary container.
    pub fn secondary_container(&self) -> Rgba {
        self.rgba(self.theme.secondary_container, 1.0)
    }
    /// Surface colour.
    pub fn surface(&self) -> Rgba {
        self.rgba(self.theme.surface, 1.0)
    }
    /// Error colour.
    pub fn error(&self) -> Rgba {
        self.rgba(self.theme.error, 1.0)
    }
    /// Error container.
    pub fn error_container(&self) -> Rgba {
        self.rgba(self.theme.error_container, 1.0)
    }
    /// Ink on error container.
    pub fn on_error_container(&self) -> Rgba {
        self.rgba(self.theme.on_error_container, 1.0)
    }
    /// Pane fill.
    pub fn pane_fill(&self) -> Rgba {
        self.rgba(
            self.theme.surface_container_lowest,
            (self.background_alpha * 0.86).clamp(0.52, 0.96),
        )
    }
    /// High fill.
    pub fn high_fill(&self) -> Rgba {
        self.rgba(
            self.theme.surface_container_high,
            (self.background_alpha * 0.94).clamp(0.68, 1.0),
        )
    }
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn with_a(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}

fn icon(scene: &mut Scene, cx: f32, cy: f32, name: &str, size: f32, color: Rgba) {
    scene.text_anchored(
        cx,
        icon_vcenter(cy, size),
        name,
        size,
        400,
        color,
        FontFamily::Icons,
        TextAnchor::Center,
    );
}

// ---------------------------------------------------------------------------
// Path bar / breadcrumbs
// ---------------------------------------------------------------------------

/// One breadcrumb item in the path bar.
#[derive(Clone, Debug)]
pub struct PathCrumb<'a> {
    /// Visible label.
    pub label: &'a str,
    /// Optional icon glyph.
    pub icon: Option<&'static str>,
}

/// Inline text edit shown in place of the path bar.
#[derive(Clone, Debug)]
pub struct PathEdit<'a> {
    /// Current text.
    pub text: &'a str,
    /// Placeholder when empty.
    pub placeholder: &'a str,
    /// Leading icon glyph.
    pub icon: &'static str,
    /// Whether the caret is visible.
    pub caret_visible: bool,
    /// Caret byte index.
    pub cursor: usize,
    /// Selection anchor byte index.
    pub anchor: usize,
}

/// Input state for painting the path bar.
#[derive(Clone, Debug, Default)]
pub struct PathBarInput<'a> {
    /// Breadcrumb trail.
    pub crumbs: &'a [PathCrumb<'a>],
    /// Inline edit state, if editing a path/filter.
    pub edit: Option<PathEdit<'a>>,
    /// Active folder filter query, if any.
    pub filter: Option<&'a str>,
    /// Whether administrator mode badge is shown.
    pub admin: bool,
    /// Drop-target crumb index.
    pub drop_target: Option<usize>,
    /// Clear-button hover progress.
    pub clear_hover: f32,
    /// Current horizontal breadcrumb scroll.
    pub scroll: f32,
    /// Whether the crumb strip should stay scrolled to the end.
    pub follow_end: bool,
    /// Hovered crumb index.
    pub hover: Option<usize>,
    /// Pressed crumb index.
    pub press: Option<usize>,
    /// Horizontal scrollbar hover state.
    pub scroll_hover: bool,
    /// Horizontal scrollbar press state.
    pub scroll_press: bool,
}

/// Painted path-bar layout and hit rects.
#[derive(Clone, Debug, Default)]
pub struct PathBarLayout {
    /// Maximum crumb scroll offset.
    pub max_scroll: f32,
    /// Clamped/effective scroll used while painting.
    pub scroll: f32,
    /// Full (unclipped) rects of every crumb, in input order.
    pub crumbs: Vec<Rect>,
    /// Clipped visible rects of every crumb; zero-size when off-screen.
    pub clipped_crumbs: Vec<Rect>,
    /// Clear-edit button rect.
    pub clear: Option<Rect>,
    /// Breadcrumb scrollbar metrics.
    pub scrollbar: Option<ScrollbarMetrics>,
}

/// Paints the breadcrumb path bar and returns geometry for hit testing.
pub fn paint_path_bar(
    scene: &mut Scene,
    rect: Rect,
    input: &PathBarInput<'_>,
    style: &FilesStyle,
) -> PathBarLayout {
    let dp = |v: f32| style.dp(v);
    let mut layout = PathBarLayout::default();
    let bg = with_a(
        style.rgba(style.theme.surface_container_high, 1.0),
        (style.background_alpha * 0.9).clamp(0.55, 0.98),
    );
    scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, bg);

    let clear_rect = Rect::new(
        rect.right() - dp(32.0),
        rect.cy() - dp(12.0),
        dp(24.0),
        dp(24.0),
    );
    if let Some(edit) = &input.edit {
        layout.clear = (!edit.text.is_empty()).then_some(clear_rect);
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            rect.h * 0.5,
            dp(1.5),
            [0.0; 4],
            style.accent(),
        );
        icon(
            scene,
            rect.x + dp(21.0),
            rect.cy(),
            edit.icon,
            dp(18.0),
            style.accent(),
        );
        let text_x = rect.x + dp(40.0);
        let text_w =
            (rect.w - dp(56.0) - if edit.text.is_empty() { 0.0 } else { dp(28.0) }).max(dp(20.0));
        let font = style.title_small;
        let spec = TextFieldSpec {
            text: edit.text,
            cursor: edit.cursor,
            anchor: edit.anchor,
            placeholder: edit.placeholder,
            caret_visible: edit.caret_visible,
        };
        let colors = TextFieldColors {
            text: style.ink(),
            placeholder: with_a(style.dim(), 0.65),
            selection: with_a(style.accent(), 0.32),
            caret: style.accent(),
            leading: style.accent(),
            trailing: style.dim(),
        };
        paint_inline_edit(
            scene,
            text_x,
            rect.cy(),
            font.0,
            font.1,
            text_w,
            &spec,
            &colors,
        );
    } else if let Some(filter) = input.filter.filter(|q| !q.is_empty()) {
        icon(
            scene,
            rect.x + dp(21.0),
            rect.cy(),
            "search",
            dp(18.0),
            style.accent(),
        );
        let text_x = rect.x + dp(40.0);
        let text_w = (rect.w - dp(82.0)).max(dp(20.0));
        let font = style.title_small;
        let shown = fit_text(&format!("Filter: {filter}"), font.0, font.1, text_w);
        scene.text(
            text_x,
            text_vcenter(rect.cy(), font.0),
            shown,
            font.0,
            font.1,
            style.ink(),
            FontFamily::Sans,
        );
        layout.clear = Some(clear_rect);
    } else {
        let area_x = rect.x + dp(8.0);
        let area_w = (rect.w - dp(16.0) - if input.admin { dp(28.0) } else { 0.0 }).max(dp(20.0));
        let clip_l = area_x;
        let clip_r = area_x + area_w;
        let font = style.label_large;
        let font_last = style.title_small;
        let chevron_w = dp(15.0);
        let widths: Vec<f32> = input
            .crumbs
            .iter()
            .enumerate()
            .map(|(index, crumb)| {
                let crumb_font = if index + 1 == input.crumbs.len() {
                    font_last
                } else {
                    font
                };
                dp(24.0)
                    + if crumb.icon.is_some() { dp(22.0) } else { 0.0 }
                    + text_width(crumb.label, crumb_font.0, crumb_font.1)
            })
            .collect();
        let total =
            widths.iter().sum::<f32>() + chevron_w * input.crumbs.len().saturating_sub(1) as f32;
        let max_scroll = (total - area_w).max(0.0);
        layout.max_scroll = max_scroll;
        let scroll = if input.follow_end {
            max_scroll
        } else {
            input.scroll.clamp(0.0, max_scroll)
        };
        layout.scroll = scroll;
        let has_scrollbar = max_scroll > 0.5;
        let (crumb_y, crumb_h, content_cy) = if has_scrollbar {
            let y = rect.y + dp(3.0);
            let h = (rect.h - dp(14.0)).max(dp(18.0));
            (y, h, y + h * 0.5)
        } else {
            let y = rect.y + dp(4.0);
            let h = (rect.h - dp(8.0)).max(dp(18.0));
            (y, h, rect.cy())
        };
        let clip_text = |scene: &mut Scene, left: f32, right: f32| {
            if let Some(item) = scene.texts.last_mut() {
                let base = item.x;
                if left < clip_l {
                    let start = clip_l - base;
                    item.fade_left = Some((start, start + 0.75));
                }
                if right > clip_r {
                    let end = clip_r - base;
                    item.fade_right = Some((end - 0.75, end));
                }
            }
        };
        let mut x = area_x - scroll;
        for (index, crumb) in input.crumbs.iter().enumerate() {
            if index > 0 {
                let icon_cx = x + chevron_w * 0.5;
                let icon_size = dp(14.0);
                if icon_cx + icon_size * 0.5 > clip_l && icon_cx - icon_size * 0.5 < clip_r {
                    icon(
                        scene,
                        icon_cx,
                        content_cy,
                        "chevron_right",
                        icon_size,
                        with_a(style.dim(), 0.72),
                    );
                    clip_text(scene, icon_cx - icon_size * 0.5, icon_cx + icon_size * 0.5);
                }
                x += chevron_w;
            }
            let width = widths[index];
            let crumb_rect = Rect::new(x, crumb_y, width, crumb_h);
            layout.crumbs.push(crumb_rect);
            let vis_x0 = crumb_rect.x.max(clip_l);
            let vis_x1 = crumb_rect.right().min(clip_r);
            let clipped = if vis_x1 > vis_x0 {
                Rect::new(vis_x0, crumb_y, vis_x1 - vis_x0, crumb_h)
            } else {
                Rect::new(0.0, 0.0, 0.0, 0.0)
            };
            layout.clipped_crumbs.push(clipped);
            if vis_x1 > vis_x0 {
                let last = index + 1 == input.crumbs.len();
                let radius = crumb_h.min(clipped.w) * 0.5;
                if last && input.crumbs.len() > 1 {
                    scene.round_rect(
                        clipped.x,
                        clipped.y,
                        clipped.w,
                        clipped.h,
                        radius,
                        with_a(style.highest(), 0.45),
                    );
                }
                if input.hover == Some(index) {
                    scene.round_rect(
                        clipped.x,
                        clipped.y,
                        clipped.w,
                        clipped.h,
                        radius,
                        with_a(style.accent(), 0.16),
                    );
                }
                if input.press == Some(index) {
                    scene.round_rect(
                        clipped.x,
                        clipped.y,
                        clipped.w,
                        clipped.h,
                        radius,
                        with_a(style.accent(), 0.12),
                    );
                }
                if input.drop_target == Some(index) {
                    scene.outlined_round_rect(
                        clipped.x,
                        clipped.y,
                        clipped.w,
                        clipped.h,
                        radius,
                        dp(1.5),
                        with_a(style.accent(), 0.14),
                        style.accent(),
                    );
                }
                let mut text_x = x + dp(12.0);
                if let Some(glyph_name) = crumb.icon {
                    let icon_cx = x + dp(19.0);
                    let icon_size = dp(17.0)
                        * if input.hover == Some(index) {
                            1.12
                        } else {
                            1.0
                        };
                    if icon_cx + icon_size * 0.5 > clip_l && icon_cx - icon_size * 0.5 < clip_r {
                        icon(
                            scene,
                            icon_cx,
                            content_cy,
                            glyph_name,
                            icon_size,
                            if last { style.ink() } else { style.dim() },
                        );
                        scene.icon_fill(1.0);
                        clip_text(scene, icon_cx - icon_size * 0.5, icon_cx + icon_size * 0.5);
                    }
                    text_x = x + dp(32.0);
                }
                let crumb_font = if last { font_last } else { font };
                let text_w = text_width(crumb.label, crumb_font.0, crumb_font.1);
                if text_x + text_w > clip_l && text_x < clip_r {
                    scene.text(
                        text_x,
                        text_vcenter(content_cy, crumb_font.0),
                        crumb.label,
                        crumb_font.0,
                        crumb_font.1,
                        if last { style.ink() } else { style.dim() },
                        FontFamily::Sans,
                    );
                    clip_text(scene, text_x, text_x + text_w);
                }
            }
            x += width;
        }
        if has_scrollbar {
            let track = Rect::new(area_x, rect.bottom() - dp(9.0), area_w, dp(7.0));
            if let Some(metrics) =
                widgets::scrollbar_metrics_h(track, area_w, total, scroll, dp(24.0))
            {
                widgets::scrollbar_animated_h(
                    scene,
                    metrics,
                    &style.theme,
                    f32::from(input.scroll_hover),
                    f32::from(input.scroll_press),
                    dp(2.5),
                    dp(4.0),
                );
                layout.scrollbar = Some(metrics);
            }
        }
        if input.admin {
            icon(
                scene,
                rect.right() - dp(18.0),
                rect.cy(),
                "lock_open",
                dp(16.0),
                style.accent(),
            );
        }
    }
    if layout.clear.is_some() {
        if input.clear_hover > 0.01 {
            scene.round_rect(
                clear_rect.x,
                clear_rect.y,
                clear_rect.w,
                clear_rect.h,
                clear_rect.h * 0.5,
                with_a(style.highest(), 0.85 * input.clear_hover),
            );
        }
        icon(
            scene,
            clear_rect.cx(),
            clear_rect.cy(),
            "close",
            dp(15.0),
            style.dim(),
        );
    }
    layout
}

// ---------------------------------------------------------------------------
// Sidebar
// ---------------------------------------------------------------------------

/// One sidebar row.
#[derive(Clone, Debug)]
pub struct SidebarRow<'a> {
    /// Host identifier passed through in the returned layout.
    pub id: usize,
    /// Visible label.
    pub label: &'a str,
    /// Material symbol.
    pub icon: &'static str,
    /// 0..=1 active-row crossfade.
    pub lit: f32,
    /// 0..=1 hover progress.
    pub hover: f32,
    /// 0..=1 press progress.
    pub press: f32,
    /// Whether a drag is hovering this row.
    pub drop_target: bool,
}

/// One collapsible sidebar section.
#[derive(Clone, Debug)]
pub struct SidebarSection<'a> {
    /// Host identifier passed through in the returned layout.
    pub id: usize,
    /// Section title.
    pub title: &'a str,
    /// Rows in this section.
    pub rows: &'a [SidebarRow<'a>],
    /// Hint shown when empty.
    pub empty_text: &'a str,
    /// Animated body height in logical pixels.
    pub body_h: f32,
    /// Whether the body is fully revealed.
    pub revealed: bool,
    /// Open progress 0..=1 for the disclosure glyph.
    pub open_t: f32,
}

/// Sidebar input state.
#[derive(Clone, Debug)]
pub struct SidebarInput<'a> {
    /// Sections to paint.
    pub sections: &'a [SidebarSection<'a>],
    /// Current vertical scroll offset.
    pub scroll_y: f32,
    /// Animated active-row pill `(top, bottom, alpha)`.
    pub pill: Option<(f32, f32, f32)>,
}

/// Sidebar layout returned for hit testing.
#[derive(Clone, Debug, Default)]
pub struct SidebarLayout {
    /// Section heading rects `(section_id, rect)`.
    pub headings: Vec<(usize, Rect)>,
    /// Row rects `(row_id, rect)`.
    pub rows: Vec<(usize, Rect)>,
    /// Total scrollable content height.
    pub content_h: f32,
    /// Scrollbar metrics.
    pub scrollbar: Option<ScrollbarMetrics>,
}

/// Paints the filesystem sidebar and returns geometry for hit testing.
pub fn paint_sidebar(
    scene: &mut Scene,
    sheet: Rect,
    input: &SidebarInput<'_>,
    style: &FilesStyle,
    is_drawer: bool,
) -> SidebarLayout {
    let mut layout = SidebarLayout::default();
    if sheet.w <= 1.0 || sheet.h <= 1.0 {
        return layout;
    }
    let dp = |v: f32| style.dp(v);
    if is_drawer {
        widgets::shadow(scene, sheet, style.rad(24.0), Elevation::High, &style.theme);
        scene.round_rect_radii(
            sheet.x,
            sheet.y,
            sheet.w,
            sheet.h,
            [0.0, style.rad(24.0), style.rad(24.0), 0.0],
            style.rgba(style.theme.surface_container, 1.0),
        );
    }
    let row_h = dp(42.0);
    let heading_h = dp(28.0);
    let pill_x = sheet.x + dp(8.0);
    let pill_w = (sheet.w - dp(16.0)).max(0.0);
    let clip_top = sheet.y;
    let clip_bottom = sheet.bottom();
    let mut y = sheet.y + dp(6.0) - input.scroll_y;
    if let Some((top, bottom, alpha)) = input.pill {
        if alpha > 0.01 {
            let p_top = top.max(clip_top);
            let p_bot = bottom.min(clip_bottom);
            let p_h = p_bot - p_top;
            if p_h > 2.0 {
                scene.round_rect(
                    pill_x,
                    p_top,
                    pill_w,
                    p_h,
                    (row_h).min(p_h) * 0.5,
                    with_a(style.accent_container(), 0.96 * alpha),
                );
            }
        }
    }
    let nav_style_base = NavRailStyle::from_theme(&style.theme);
    for section in input.sections {
        let heading_rect = Rect::new(pill_x, y, pill_w, heading_h);
        if heading_rect.y >= clip_top - 0.01 && heading_rect.bottom() <= clip_bottom + 0.01 {
            layout.headings.push((section.id, heading_rect));
            let label = fit_text(
                section.title,
                style.label_large.0,
                style.label_large.1,
                (heading_rect.w - dp(40.0)).max(1.0),
            );
            paint_section_header(
                scene,
                heading_rect,
                &label,
                &SectionHeaderStyle {
                    font_size: style.label_large.0,
                    weight: style.label_large.1,
                    ink: with_a(style.dim(), 0.88),
                    disclosure: Some(if section.open_t >= 0.5 {
                        "expand_more"
                    } else {
                        "chevron_right"
                    }),
                    disclosure_size: dp(14.0),
                },
            );
        }
        y += heading_h;
        if section.revealed {
            let open_t = section.open_t.clamp(0.0, 1.0);
            let body_top = y;
            let body_bottom = (y + section.body_h).min(clip_bottom);
            let visible_top = body_top.max(clip_top);
            let slide_y = (1.0 - open_t) * -dp(8.0);
            if body_bottom > visible_top && open_t > 0.01 {
                if section.rows.is_empty() {
                    let hint_rect = Rect::new(pill_x, y + slide_y, pill_w, dp(26.0));
                    if hint_rect.y >= visible_top - 0.5 && hint_rect.bottom() <= body_bottom + 0.5 {
                        let size = style.body_small;
                        let shown = fit_text(
                            section.empty_text,
                            size.0,
                            size.1,
                            (hint_rect.w - dp(24.0)).max(1.0),
                        );
                        scene.text(
                            hint_rect.x + dp(18.0),
                            text_vcenter(hint_rect.y + dp(13.0), size.0),
                            shown,
                            size.0,
                            size.1,
                            with_a(style.dim(), 0.6 * open_t),
                            FontFamily::Sans,
                        );
                    }
                } else {
                    let mut row_y = y + slide_y;
                    for row in section.rows {
                        let rect = Rect::new(pill_x, row_y, pill_w, row_h);
                        let vis_y = rect.y.max(visible_top);
                        let vis_b = rect.bottom().min(body_bottom);
                        if vis_b > vis_y {
                            let clip_frac = ((vis_b - vis_y) / row_h.max(1.0)).clamp(0.0, 1.0);
                            let row_alpha = open_t * clip_frac;
                            if open_t > 0.35 && vis_b - vis_y >= row_h * 0.4 {
                                layout.rows.push((row.id, rect));
                            }
                            let radius = row_h * 0.5;
                            if row.drop_target && vis_b - vis_y >= row_h * 0.5 {
                                scene.outlined_round_rect(
                                    rect.x,
                                    vis_y + dp(1.0),
                                    rect.w,
                                    (vis_b - vis_y - dp(2.0)).max(1.0),
                                    radius.min((vis_b - vis_y) * 0.5),
                                    dp(2.0),
                                    with_a(style.accent(), 0.16 * row_alpha),
                                    with_a(style.accent(), row_alpha),
                                );
                            }
                            let fg = with_a(
                                mix(style.dim(), style.on_accent_container(), row.lit),
                                row_alpha,
                            );
                            let mut nav_style = nav_style_base;
                            nav_style.row_h = row_h;
                            nav_style.radius = radius;
                            nav_style.icon_size = dp(22.0);
                            nav_style.font_size = style.title_small.0;
                            nav_style.weight = style.title_small.1 as f32;
                            nav_style.selected_weight = style.title_small.1 as f32;
                            nav_style.selected_fill = [0.0; 4];
                            nav_style.selected_ink = fg;
                            nav_style.idle_ink = fg;
                            nav_style.state_tint = with_a(style.ink(), row_alpha);
                            nav_style.icon_inset = dp(14.0);
                            nav_style.icon_gap = dp(14.0);
                            let item = NavItem {
                                label: row.label,
                                icon: row.icon,
                                badge: None,
                                selected: false,
                                filled: true,
                            };
                            let hover_t = row.hover.clamp(0.0, 1.0) * row_alpha;
                            paint_nav_item_progress(
                                scene,
                                rect,
                                &item,
                                1.0,
                                hover_t,
                                row.press * row_alpha,
                                &nav_style,
                            );
                        }
                        row_y += row_h;
                    }
                }
            }
        }
        y += section.body_h;
    }
    layout.content_h = (y + input.scroll_y - sheet.y).max(0.0);
    let track = Rect::new(
        sheet.right() - dp(7.0),
        sheet.y + dp(6.0),
        dp(6.0),
        (sheet.h - dp(12.0)).max(0.0),
    );
    if let Some(metrics) =
        widgets::scrollbar_metrics(track, sheet.h, layout.content_h, input.scroll_y, dp(28.0))
    {
        widgets::scrollbar(scene, metrics, &style.theme, false, false, dp(3.0), dp(5.0));
        layout.scrollbar = Some(metrics);
    }
    layout
}

// ---------------------------------------------------------------------------
// List / grid content
// ---------------------------------------------------------------------------

/// Inline rename edit inside a file item.
#[derive(Clone, Debug)]
pub struct FileItemEdit<'a> {
    /// Current rename text.
    pub text: &'a str,
    /// Caret byte index.
    pub cursor: usize,
    /// Selection anchor byte index.
    pub anchor: usize,
    /// Whether the caret is visible.
    pub caret_visible: bool,
}

/// One visible file/folder row or grid cell.
#[derive(Clone, Debug)]
pub struct FileItem<'a> {
    /// Host identifier (usually slot index).
    pub id: usize,
    /// Display name.
    pub name: &'a str,
    /// Local path for the optional raster preview.
    pub preview_path: Option<&'a std::path::Path>,
    /// Material icon glyph.
    pub icon: &'static str,
    /// Category accent colour.
    pub category_color: Rgba,
    /// Size column text.
    pub size: &'a str,
    /// Modified date column text.
    pub modified: &'a str,
    /// Type/kind column text.
    pub kind: &'a str,
    /// Animated selection progress 0..=1.
    pub sel_t: f32,
    /// Hover progress 0..=1.
    pub hover: f32,
    /// Press progress 0..=1.
    pub press: f32,
    /// Cut/muted state.
    pub cut: bool,
    /// Hidden-file muting.
    pub hidden: bool,
    /// Symlink badge.
    pub symlink: bool,
    /// Folder drop target highlight.
    pub drop_target: bool,
    /// Joined selection group above/below (list view).
    pub join_up: bool,
    /// Joined selection group below.
    pub join_down: bool,
    /// Optional active rename edit.
    pub rename: Option<FileItemEdit<'a>>,
    /// Per-item spatial glide offset in pixels (for sort/reflow/delete animations).
    pub offset_x: f32,
    /// Per-item spatial glide offset in pixels.
    pub offset_y: f32,
    /// Per-item arrival/exit opacity multiplier 0..=1.
    pub enter: f32,
    /// Per-item arrival/exit scale multiplier.
    pub pop: f32,
}

/// Sortable column keys for list headers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSortKey {
    /// Name column.
    Name,
    /// Size column.
    Size,
    /// Modified column.
    Modified,
    /// Type/kind column.
    Kind,
}

/// Active list sort state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileSort {
    /// Sorted column.
    pub key: FileSortKey,
    /// Descending order.
    pub desc: bool,
}

/// Grid geometry settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSpec {
    /// Icon box size in logical pixels (pre-scale).
    pub icon_px: f32,
}

/// Input for list/grid content painting.
#[derive(Clone, Debug)]
pub struct FileViewInput<'a> {
    /// Items to paint (already visible/filtered/ordered).
    pub items: &'a [FileItem<'a>],
    /// Inner viewport rect.
    pub viewport: Rect,
    /// Current scroll offset.
    pub scroll_y: f32,
    /// Horizontal page-push offset.
    pub push_x: f32,
    /// Vertical settle offset (e.g. rows gliding up after a deletion).
    pub push_y: f32,
    /// View-mode switch vertical lift (14dp -> 0dp).
    pub shift_y: f32,
    /// Content fade 0..=1.
    pub view_fade: f32,
    /// Grid mode with icon-size preference.
    pub grid: Option<GridSpec>,
    /// Active sort state for list headers.
    pub sort: FileSort,
    /// Hovered sort column index (Name=0, Size=1, Modified=2, Kind=3).
    pub sort_hover: Option<usize>,
    /// Whether the list scrollbar is hovered/pressed.
    pub scrollbar_hover: bool,
    /// Whether the list scrollbar is pressed.
    pub scrollbar_press: bool,
}

/// Layout/hit geometry produced by list/grid painting.
#[derive(Clone, Debug, Default)]
pub struct FileViewLayout {
    /// Visible item rects (grid: cell rect; list: row/plate rect).
    pub items: Vec<(usize, Rect)>,
    /// Sort header hit rects `(column index, rect)` in list mode.
    pub headers: Vec<(usize, Rect)>,
    /// Maximum scroll offset.
    pub max_scroll: f32,
    /// Grid column count (grid mode).
    pub grid_cols: usize,
    /// Grid cell width.
    pub cell_w: f32,
    /// Grid cell height.
    pub cell_h: f32,
    /// List row height.
    pub row_h: f32,
    /// Scrollbar metrics.
    pub scrollbar: Option<ScrollbarMetrics>,
}

fn scroll_edge_fade(
    y: f32,
    view_top: f32,
    view_bottom: f32,
    scroll_y: f32,
    max_scroll: f32,
    fade_span: f32,
) -> f32 {
    let smooth = |v: f32| {
        let t = v.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let top_fade = if scroll_y > 0.5 {
        smooth((y - view_top) / fade_span)
    } else {
        1.0
    };
    let bot_fade = if max_scroll - scroll_y > 0.5 {
        smooth((view_bottom - y) / fade_span)
    } else {
        1.0
    };
    top_fade.min(bot_fade)
}

fn paint_sort_headers(
    scene: &mut Scene,
    layout: &mut FileViewLayout,
    view: Rect,
    input: &FileViewInput<'_>,
    style: &FilesStyle,
    grid_mode: bool,
) {
    let dp = |v: f32| style.dp(v);
    let inner_x = view.x;
    let inner_right = view.right();
    let inner_w = view.w;
    let header_y = view.y - dp(38.0);
    let header_h = dp(36.0);
    let header_cy = header_y + header_h * 0.5;
    let cols: Vec<(usize, &str, f32, f32, bool)> = if grid_mode {
        let mut x = inner_x + dp(2.0);
        let gap = dp(6.0);
        let defs = [
            (0, "Name"),
            (1, "Size"),
            (2, "Modified"),
            (3, "Type"),
        ];
        let mut pills = Vec::with_capacity(defs.len());
        let font = style.label_medium;
        for (index, title) in defs {
            let active = input.sort.key
                == match index {
                    0 => FileSortKey::Name,
                    1 => FileSortKey::Size,
                    2 => FileSortKey::Modified,
                    _ => FileSortKey::Kind,
                };
            let tw = text_width(title, font.0, font.1);
            let pill_w = tw + dp(20.0) + if active { dp(16.0) } else { 0.0 };
            if x + pill_w > inner_right && index > 1 {
                break;
            }
            pills.push((index, title, x + dp(10.0), pill_w - dp(20.0), false));
            x += pill_w + gap;
        }
        pills
    } else {
        let show_modified = inner_w >= dp(540.0);
        let show_type = inner_w >= dp(320.0);
        let col_gap = dp(12.0);
        let col_size = dp(82.0).min(inner_w * 0.22);
        let col_mod = if show_modified {
            dp(136.0).min(inner_w * 0.26)
        } else {
            0.0
        };
        let col_type = if show_type {
            dp(104.0).min(inner_w * 0.22)
        } else {
            0.0
        };
        let type_x = inner_right - col_type - dp(6.0);
        let mod_x = type_x
            - if show_modified {
                col_mod + col_gap
            } else {
                0.0
            };
        let size_right = (if show_modified {
            mod_x
        } else if show_type {
            type_x
        } else {
            inner_right - dp(6.0)
        }) - col_gap;
        let size_x = size_right - col_size;
        let text_x = inner_x + dp(42.0);
        let name_right = (size_x - col_gap).max(text_x + dp(40.0));
        let name_width = (name_right - text_x).max(dp(30.0));
        let mut c = vec![
            (0, "Name", text_x, name_width, false),
            (1, "Size", size_x, col_size, true),
        ];
        if show_modified {
            c.push((2, "Modified", mod_x, col_mod, false));
        }
        if show_type {
            c.push((3, "Type", type_x, col_type, false));
        }
        c
    };

    for (index, title, col_x, col_w, right_align) in cols {
        let key = match index {
            0 => FileSortKey::Name,
            1 => FileSortKey::Size,
            2 => FileSortKey::Modified,
            _ => FileSortKey::Kind,
        };
        let active = input.sort.key == key;
        let hovered = input.sort_hover == Some(index);
        let rect = if grid_mode {
            Rect::new(
                col_x - dp(10.0),
                header_y + dp(4.0),
                col_w + dp(20.0) + if active { dp(16.0) } else { 0.0 },
                header_h - dp(8.0),
            )
        } else {
            Rect::new(
                col_x - dp(4.0),
                header_y,
                (col_w + dp(8.0)).max(dp(24.0)),
                header_h,
            )
        };
        layout.headers.push((index, rect));
        if grid_mode {
            let pill_r = rect.h * 0.5;
            if active {
                scene.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    pill_r,
                    with_a(style.accent_container(), if hovered { 1.0 } else { 0.88 }),
                );
            } else if hovered {
                scene.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    pill_r,
                    with_a(style.ink(), 0.08),
                );
            } else {
                scene.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    pill_r,
                    with_a(style.ink(), 0.035),
                );
            }
        } else if hovered {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                style.rad(10.0),
                with_a(style.ink(), 0.07),
            );
        }
        let color = if active {
            if grid_mode {
                style.on_accent_container()
            } else {
                style.accent()
            }
        } else {
            style.dim()
        };
        let font = style.label_medium;
        if right_align {
            let arrow_pad = if active { dp(16.0) } else { 0.0 };
            let shown = fit_text(title, font.0, font.1, (col_w - arrow_pad).max(1.0));
            scene.text_anchored(
                col_x + col_w - arrow_pad,
                text_vcenter(header_cy, font.0),
                shown,
                font.0,
                font.1,
                color,
                FontFamily::Sans,
                TextAnchor::End,
            );
            if active {
                icon(
                    scene,
                    col_x + col_w - dp(7.0),
                    header_cy,
                    if input.sort.desc {
                        "arrow_downward"
                    } else {
                        "arrow_upward"
                    },
                    dp(14.0),
                    color,
                );
            }
        } else {
            let shown = if grid_mode {
                title.to_owned()
            } else {
                fit_text(
                    title,
                    font.0,
                    font.1,
                    (col_w - if active { dp(18.0) } else { 0.0 }).max(1.0),
                )
            };
            scene.text(
                col_x,
                text_vcenter(header_cy, font.0),
                shown,
                font.0,
                font.1,
                color,
                FontFamily::Sans,
            );
            if active {
                let tw = text_width(title, font.0, font.1);
                let ax = if grid_mode {
                    rect.right() - dp(12.0)
                } else {
                    (col_x + tw + dp(14.0)).min(col_x + col_w - dp(6.0))
                };
                icon(
                    scene,
                    ax,
                    header_cy,
                    if input.sort.desc {
                        "arrow_downward"
                    } else {
                        "arrow_upward"
                    },
                    dp(14.0),
                    color,
                );
            }
        }
    }
}

/// Paints the file list (column headers + rows) and returns its layout.
pub fn paint_file_list(
    scene: &mut Scene,
    pane: Rect,
    input: &FileViewInput<'_>,
    style: &FilesStyle,
    thumbnails: &mut crate::thumbnails::Thumbnails,
) -> FileViewLayout {
    let dp = |v: f32| style.dp(v);
    let mut layout = FileViewLayout::default();
    let view = input.viewport;
    let inner_x = view.x;
    let inner_right = view.right();
    let inner_w = view.w;
    let view_top = view.y;
    let view_h = view.h;
    let row_h = dp(42.0);
    layout.row_h = row_h;
    let show_modified = inner_w >= dp(540.0);
    let show_type = inner_w >= dp(320.0);
    let col_gap = dp(12.0);
    let col_size = dp(82.0).min(inner_w * 0.22);
    let col_mod = if show_modified {
        dp(136.0).min(inner_w * 0.26)
    } else {
        0.0
    };
    let col_type = if show_type {
        dp(104.0).min(inner_w * 0.22)
    } else {
        0.0
    };
    let type_x = inner_right - col_type - dp(6.0);
    let mod_x = type_x
        - if show_modified {
            col_mod + col_gap
        } else {
            0.0
        };
    let size_right = (if show_modified {
        mod_x
    } else if show_type {
        type_x
    } else {
        inner_right - dp(6.0)
    }) - col_gap;
    let size_x = size_right - col_size;
    let text_x = inner_x + dp(42.0);
    let name_right = (size_x - col_gap).max(text_x + dp(40.0));
    let name_width = (name_right - text_x).max(dp(30.0));

    paint_sort_headers(scene, &mut layout, view, input, style, false);

    let content_h = input.items.len() as f32 * row_h;
    let max_scroll = (content_h - view_h).max(0.0);
    layout.max_scroll = max_scroll;
    let scroll_y = input.scroll_y.clamp(0.0, max_scroll);
    let view_bottom = view_top + view_h;
    let fade_span = (row_h * 1.15).min(view_h * 0.28).max(16.0);
    let fade_at = |y: f32| {
        scroll_edge_fade(y, view_top, view_bottom, scroll_y, max_scroll, fade_span)
    };
    for (slot, item) in input.items.iter().enumerate() {
        let item_enter = item.enter.clamp(0.0, 1.0);
        if item_enter <= 0.005 {
            continue;
        }
        let item_pop = item.pop.clamp(0.5, 1.25);
        let row = Rect::new(
            pane.x + dp(10.0) + input.push_x + item.offset_x,
            view_top + slot as f32 * row_h - scroll_y + input.push_y + input.shift_y + item.offset_y,
            (pane.w - dp(20.0)).max(0.0),
            row_h,
        );
        if row.bottom() <= view_top + 0.5 || row.y >= view_bottom - 0.5 {
            continue;
        }
        let edge_fade = fade_at(row.cy());
        if edge_fade <= 0.01 {
            continue;
        }
        if edge_fade > 0.15 {
            layout.items.push((item.id, row));
        }
        let plate = Rect::new(
            row.x + dp(2.0),
            row.y + dp(1.0),
            (row.w - dp(4.0)).max(0.0),
            (row_h - dp(2.0)).max(0.0),
        );
        let full_r = plate.h * 0.5;
        let join_r = dp(6.0);
        let radii = [
            if item.join_up { join_r } else { full_r },
            if item.join_up { join_r } else { full_r },
            if item.join_down { join_r } else { full_r },
            if item.join_down { join_r } else { full_r },
        ];
        let plate_h = plate.h * (0.97 + 0.03 * item.sel_t.clamp(0.0, 1.12)) * item_pop;
        let plate_w = plate.w * (0.985 + 0.015 * item.sel_t.clamp(0.0, 1.12)) * item_pop;
        let plate_x = plate.cx() - plate_w * 0.5;
        let plate_y = plate.cy() - plate_h * 0.5;
        let vis_y = plate_y.max(view_top);
        let vis_b = (plate_y + plate_h).min(view_bottom);
        let vis_h = (vis_b - vis_y).max(0.0);
        let top_a = fade_at(vis_y);
        let mid_a = fade_at(vis_y + vis_h * 0.5);
        let bot_a = fade_at(vis_b);
        let use_grad = top_a < 0.999 || mid_a < 0.999 || bot_a < 0.999;
        if item.sel_t > 0.01 && vis_h > 0.5 {
            let sel_col = with_a(
                style.accent_container(),
                0.96 * item.sel_t.clamp(0.0, 1.0) * input.view_fade * item_enter,
            );
            if use_grad {
                let vis_radii = radii.map(|r| r.min(vis_h * 0.5));
                scene.vertical_fade_rect(
                    plate_x,
                    vis_y,
                    plate_w,
                    vis_h,
                    vis_radii,
                    sel_col,
                    top_a,
                    mid_a,
                    bot_a,
                );
            } else {
                scene.round_rect_radii(plate_x, plate_y, plate_w, plate_h, radii, sel_col);
            }
        }
        if item.drop_target && vis_h > 1.0 {
            scene.outlined_round_rect_radii(
                plate.x,
                vis_y,
                plate.w,
                vis_h,
                radii,
                dp(2.0),
                with_a(style.accent(), 0.16 * edge_fade),
                with_a(style.accent(), edge_fade),
            );
        }
        let hover_t = item.hover.clamp(0.0, 1.0);
        let press_t = item.press.clamp(0.0, 1.0);
        let hover_a = 0.07 * hover_t * (1.0 - item.sel_t.clamp(0.0, 1.0)) * input.view_fade;
        let press_a = 0.12 * press_t * input.view_fade;
        if hover_a.max(press_a) > 0.0005 && vis_h > 0.5 {
            let tint = if press_a >= hover_a {
                style.accent()
            } else {
                style.ink()
            };
            let a = hover_a.max(press_a);
            if use_grad {
                let vis_radii = radii.map(|r| r.min(vis_h * 0.5));
                scene.vertical_fade_rect(
                    plate.x,
                    vis_y,
                    plate.w,
                    vis_h,
                    vis_radii,
                    with_a(tint, a),
                    top_a,
                    mid_a,
                    bot_a,
                );
            } else {
                scene.round_rect_radii(plate.x, plate_y, plate.w, plate_h, radii, with_a(tint, a));
            }
        }
        let content_alpha = input.view_fade
            * item_enter
            * edge_fade
            * if item.cut { 0.5 } else { 1.0 }
            * if item.hidden { 0.64 } else { 1.0 };
        let selected_color = mix(style.ink(), style.on_accent_container(), item.sel_t);
        let primary = with_a(selected_color, content_alpha);
        let dim_color = with_a(
            mix(style.dim(), style.on_accent_container(), item.sel_t),
            content_alpha,
        );
        let glyph_x = inner_x + dp(18.0) + input.push_x + item.offset_x;
        let list_icon_size =
            crate::navigation::hover_grown_icon_size(dp(21.0), item.hover, item.press) * item_pop;
        if let Some(asset) = item.preview_path.and_then(|path| thumbnails.request_small(path)) {
            crate::thumbnails::paint_preview(
                scene,
                asset,
                glyph_x,
                row.cy(),
                dp(26.0) * item_pop,
                content_alpha,
            );
        } else {
            icon(
                scene,
                glyph_x,
                row.cy(),
                item.icon,
                list_icon_size,
                if item.sel_t > 0.5 {
                    primary
                } else {
                    with_a(item.category_color, content_alpha)
                },
            );
            scene.icon_fill(1.0);
        }
        if item.symlink {
            icon(
                scene,
                glyph_x + dp(9.0),
                row.cy() + dp(8.0),
                "link",
                dp(11.0),
                dim_color,
            );
            scene.icon_fill(1.0);
        }
        if let Some(edit) = &item.rename {
            let edit_rect = Rect::new(
                text_x - dp(4.0) + input.push_x + item.offset_x,
                row.cy() - dp(14.0),
                (name_width + dp(8.0)).max(dp(70.0)),
                dp(28.0),
            );
            scene.outlined_round_rect(
                edit_rect.x,
                edit_rect.y,
                edit_rect.w,
                edit_rect.h,
                style.rad(8.0),
                dp(1.5),
                with_a(style.surface(), 0.98),
                style.accent(),
            );
            let colors = TextFieldColors {
                text: style.ink(),
                placeholder: style.dim(),
                selection: with_a(style.accent(), 0.35),
                caret: style.accent(),
                leading: style.accent(),
                trailing: style.dim(),
            };
            let spec = TextFieldSpec {
                text: edit.text,
                cursor: edit.cursor,
                anchor: edit.anchor,
                placeholder: "",
                caret_visible: edit.caret_visible,
            };
            let font = style.body_medium;
            paint_inline_edit(
                scene,
                edit_rect.x + dp(7.0),
                edit_rect.cy(),
                font.0,
                font.1,
                edit_rect.w - dp(14.0),
                &spec,
                &colors,
            );
        } else {
            let font = style.body_medium;
            let shown = fit_text(item.name, font.0, font.1, name_width);
            scene.text(
                text_x + input.push_x,
                text_vcenter(row.cy(), font.0),
                shown,
                font.0,
                font.1,
                primary,
                FontFamily::Sans,
            );
        }
        let size_font = style.body_small;
        let shown_size = fit_text(item.size, size_font.0, size_font.1, col_size);
        scene.text_anchored(
            size_right + input.push_x,
            text_vcenter(row.cy(), size_font.0),
            shown_size,
            size_font.0,
            size_font.1,
            dim_color,
            FontFamily::Sans,
            TextAnchor::End,
        );
        if show_modified {
            let shown = fit_text(item.modified, size_font.0, size_font.1, col_mod);
            scene.text(
                mod_x + input.push_x,
                text_vcenter(row.cy(), size_font.0),
                shown,
                size_font.0,
                size_font.1,
                dim_color,
                FontFamily::Sans,
            );
        }
        if show_type {
            let shown = fit_text(item.kind, size_font.0, size_font.1, col_type);
            scene.text(
                type_x + input.push_x,
                text_vcenter(row.cy(), size_font.0),
                shown,
                size_font.0,
                size_font.1,
                dim_color,
                FontFamily::Sans,
            );
        }
    }
    let track = Rect::new(pane.right() - dp(9.0), view_top, dp(7.0), view_h);
    if let Some(metrics) = widgets::scrollbar_metrics(track, view_h, content_h, scroll_y, dp(36.0))
    {
        widgets::scrollbar(
            scene,
            metrics,
            &style.theme,
            input.scrollbar_hover,
            input.scrollbar_press,
            dp(4.0),
            dp(6.0),
        );
        layout.scrollbar = Some(metrics);
    }
    layout
}

/// Paints the icon grid and returns its layout.
pub fn paint_file_grid(
    scene: &mut Scene,
    pane: Rect,
    input: &FileViewInput<'_>,
    style: &FilesStyle,
    thumbnails: &mut crate::thumbnails::Thumbnails,
) -> FileViewLayout {
    let dp = |v: f32| style.dp(v);
    let mut layout = FileViewLayout::default();
    let spec = input.grid.unwrap_or(GridSpec { icon_px: 64.0 });
    let view = input.viewport;
    paint_sort_headers(scene, &mut layout, view, input, style, true);
    let icon_px = dp(spec.icon_px);
    let min_w = (icon_px + dp(44.0)).max(icon_px * 1.55);
    let cols = ((view.w / min_w).floor() as usize).max(1);
    let cell_w = view.w / cols as f32;
    let cell_h = icon_px + dp(58.0);
    let rows = input.items.len().div_ceil(cols);
    let content_h = rows as f32 * cell_h;
    let max_scroll = (content_h - view.h).max(0.0);
    layout.max_scroll = max_scroll;
    layout.grid_cols = cols;
    layout.cell_w = cell_w;
    layout.cell_h = cell_h;
    let scroll_y = input.scroll_y.clamp(0.0, max_scroll);
    let view_bottom = view.bottom();
    let fade_span = (cell_h * 0.65).min(view.h * 0.25).max(24.0);
    let fade_at = |y: f32| {
        scroll_edge_fade(y, view.y, view_bottom, scroll_y, max_scroll, fade_span)
    };
    for (slot, item) in input.items.iter().enumerate() {
        let item_enter = item.enter.clamp(0.0, 1.0);
        if item_enter <= 0.005 {
            continue;
        }
        let item_pop = item.pop.clamp(0.5, 1.25);
        let col = slot % cols;
        let row = slot / cols;
        let cell = Rect::new(
            view.x + col as f32 * cell_w + input.push_x + item.offset_x,
            view.y + row as f32 * cell_h - scroll_y + input.push_y + input.shift_y + item.offset_y,
            cell_w,
            cell_h,
        );
        if cell.bottom() <= view.y + 0.5 || cell.y >= view_bottom - 0.5 {
            continue;
        }
        let edge_fade = fade_at(cell.cy());
        if edge_fade <= 0.01 {
            continue;
        }
        if edge_fade > 0.15 {
            layout.items.push((item.id, cell));
        }
        let card = Rect::new(
            cell.x + dp(4.0),
            cell.y + dp(3.0),
            (cell.w - dp(8.0)).max(0.0),
            (cell.h - dp(6.0)).max(0.0),
        );
        // lumen GridCell: plate springs 0.92 -> 1.0 on selection, cell scales with pop
        let plate_scale = (0.92 + 0.08 * item.sel_t.clamp(0.0, 1.15)) * item_pop;
        let sc_w = card.w * plate_scale;
        let sc_h = card.h * plate_scale;
        let sc_x = card.cx() - sc_w * 0.5;
        let sc_y = card.cy() - sc_h * 0.5;
        let vis_y = sc_y.max(view.y);
        let vis_b = (sc_y + sc_h).min(view_bottom);
        let vis_h = (vis_b - vis_y).max(0.0);
        let top_a = fade_at(vis_y);
        let mid_a = fade_at(vis_y + vis_h * 0.5);
        let bot_a = fade_at(vis_b);
        let use_grad = top_a < 0.999 || mid_a < 0.999 || bot_a < 0.999;
        let card_r = style.rad(18.0).min(vis_h * 0.5);
        if item.sel_t > 0.005 && vis_h > 0.5 {
            let sel_col = with_a(
                style.accent_container(),
                0.95 * item.sel_t.clamp(0.0, 1.0) * input.view_fade * item_enter,
            );
            if use_grad {
                scene.vertical_fade_rect(
                    sc_x, vis_y, sc_w, vis_h, [card_r; 4], sel_col, top_a, mid_a, bot_a,
                );
            } else {
                scene.round_rect(sc_x, sc_y, sc_w, sc_h, style.rad(18.0), sel_col);
            }
        }
        if item.drop_target && vis_h > 1.0 {
            scene.outlined_round_rect(
                card.x,
                vis_y,
                card.w,
                vis_h,
                card_r,
                dp(2.0),
                with_a(style.accent(), 0.18 * edge_fade),
                with_a(style.accent(), edge_fade),
            );
        }
        let hover_t = item.hover.clamp(0.0, 1.0);
        let press_t = item.press.clamp(0.0, 1.0);
        let hover_a = 0.08 * hover_t * (1.0 - item.sel_t.clamp(0.0, 1.0)) * input.view_fade;
        let press_a = 0.12 * press_t * input.view_fade;
        if hover_a.max(press_a) > 0.0005 && vis_h > 0.5 {
            let tint = if press_a >= hover_a {
                style.accent()
            } else {
                style.ink()
            };
            let a = hover_a.max(press_a);
            if use_grad {
                scene.vertical_fade_rect(
                    card.x,
                    vis_y,
                    card.w,
                    vis_h,
                    [card_r; 4],
                    with_a(tint, a),
                    top_a,
                    mid_a,
                    bot_a,
                );
            } else {
                scene.round_rect(
                    card.x,
                    card.y,
                    card.w,
                    card.h,
                    style.rad(18.0),
                    with_a(tint, a),
                );
            }
        }
        let content_alpha = input.view_fade
            * item_enter
            * edge_fade
            * if item.cut { 0.5 } else { 1.0 }
            * if item.hidden { 0.64 } else { 1.0 };
        let glyph_box = crate::navigation::quantize_icon_size(
            icon_px
                * item_pop
                * (1.0 - 0.10 * item.press)
                * (1.0 + 0.12 * item.hover.clamp(0.0, 1.0)),
        );
        let glyph_cy = cell.y + dp(12.0) + icon_px * 0.5;
        let tint = if item.sel_t > 0.4 {
            style.on_accent_container()
        } else {
            item.category_color
        };
        if let Some(asset) = item.preview_path.and_then(|path| thumbnails.request(path)) {
            crate::thumbnails::paint_preview(
                scene,
                asset,
                cell.cx(),
                glyph_cy,
                glyph_box,
                content_alpha,
            );
        } else {
            scene.round_rect(
                cell.cx() - glyph_box * 0.52,
                glyph_cy - glyph_box * 0.52,
                glyph_box * 1.04,
                glyph_box * 1.04,
                style.rad(14.0).min(glyph_box * 0.28),
                with_a(
                    tint,
                    (if item.sel_t > 0.4 { 0.14 } else { 0.12 }) * content_alpha,
                ),
            );
            icon(
                scene,
                cell.cx(),
                glyph_cy,
                item.icon,
                glyph_box * 0.62,
                with_a(tint, content_alpha),
            );
            scene.icon_fill(1.0);
        }
        if item.symlink {
            let selected_color = mix(style.ink(), style.on_accent_container(), item.sel_t);
            icon(
                scene,
                cell.cx() + glyph_box * 0.34,
                glyph_cy + glyph_box * 0.34,
                "link",
                dp(13.0),
                with_a(selected_color, content_alpha),
            );
            scene.icon_fill(1.0);
        }
        let selected_color = mix(style.ink(), style.on_accent_container(), item.sel_t);
        if let Some(edit) = &item.rename {
            let edit_rect = Rect::new(
                card.x + dp(8.0),
                cell.bottom() - dp(31.0),
                (card.w - dp(16.0)).max(dp(40.0)),
                dp(25.0),
            );
            scene.outlined_round_rect(
                edit_rect.x,
                edit_rect.y,
                edit_rect.w,
                edit_rect.h,
                style.rad(8.0),
                dp(1.5),
                with_a(style.surface(), 0.98),
                style.accent(),
            );
            let colors = TextFieldColors {
                text: style.ink(),
                placeholder: style.dim(),
                selection: with_a(style.accent(), 0.35),
                caret: style.accent(),
                leading: style.accent(),
                trailing: style.dim(),
            };
            let spec = TextFieldSpec {
                text: edit.text,
                cursor: edit.cursor,
                anchor: edit.anchor,
                placeholder: "",
                caret_visible: edit.caret_visible,
            };
            let font = style.body_medium;
            // Center-aligned edit: approximate with left-aligned inline edit
            // inside the field box.
            let text_w = text_width(edit.text, font.0, font.1).min(edit_rect.w - dp(10.0));
            let x = edit_rect.cx() - text_w * 0.5;
            paint_inline_edit(
                scene,
                x,
                edit_rect.cy(),
                font.0,
                font.1,
                (edit_rect.w - dp(10.0)).max(1.0),
                &spec,
                &colors,
            );
        } else {
            let name_font = style.body_small;
            let shown = fit_text(
                item.name,
                name_font.0,
                name_font.1,
                (card.w - dp(12.0)).max(1.0),
            );
            scene.text_anchored(
                cell.cx(),
                text_vcenter(cell.bottom() - dp(18.0), name_font.0),
                shown,
                name_font.0,
                name_font.1,
                with_a(selected_color, content_alpha),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }
    let track = Rect::new(pane.right() - dp(9.0), view.y, dp(7.0), view.h);
    if let Some(metrics) = widgets::scrollbar_metrics(track, view.h, content_h, scroll_y, dp(36.0))
    {
        widgets::scrollbar(
            scene,
            metrics,
            &style.theme,
            input.scrollbar_hover,
            input.scrollbar_press,
            dp(4.0),
            dp(6.0),
        );
        layout.scrollbar = Some(metrics);
    }
    layout
}

// ---------------------------------------------------------------------------
// Preview pane
// ---------------------------------------------------------------------------

/// Kind of preview hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    /// Raster image asset.
    Image,
    /// Text preview lines.
    Text,
    /// Stacked folder/file cards for multiple selection.
    Many,
    /// Large icon badge.
    Icon,
}

/// One metadata row in the preview pane.
#[derive(Clone, Debug)]
pub struct PreviewRow<'a> {
    /// Row label.
    pub label: &'a str,
    /// Row value.
    pub value: &'a str,
}

/// Preview pane model.
#[derive(Clone, Debug)]
pub struct PreviewModel<'a> {
    /// Title line.
    pub title: &'a str,
    /// Optional subtitle.
    pub subtitle: &'a str,
    /// Metadata rows.
    pub rows: &'a [PreviewRow<'a>],
    /// Hero kind.
    pub kind: PreviewKind,
    /// Hero image asset.
    pub image: Option<Arc<IconAsset>>,
    /// Pre-wrapped text lines for `PreviewKind::Text`.
    pub text_lines: &'a [String],
    /// Icon glyph for icon hero.
    pub icon: &'static str,
    /// Stacked-card glyphs for `PreviewKind::Many`.
    pub stack_icons: &'a [&'static str],
    /// Whether to show the pane's Open button.
    pub show_open: bool,
}

/// Preview pane button geometry.
#[derive(Clone, Copy, Debug, Default)]
pub struct PreviewLayout {
    /// "Open" button, when selection exists.
    pub open: Option<Rect>,
    /// "Properties" button.
    pub properties: Option<Rect>,
}

/// Paints the preview pane and returns its action button rects.
pub fn paint_preview_pane(
    scene: &mut Scene,
    sheet: Rect,
    model: &PreviewModel<'_>,
    style: &FilesStyle,
    hover_open: f32,
    hover_props: f32,
) -> PreviewLayout {
    let mut layout = PreviewLayout::default();
    if sheet.w <= 1.0 || sheet.h <= 1.0 {
        return layout;
    }
    let dp = |v: f32| style.dp(v);
    let rad = |v: f32| style.rad(v);
    let panel_fill = style.pane_fill();
    scene.round_rect(sheet.x, sheet.y, sheet.w, sheet.h, rad(24.0), panel_fill);
    scene.outlined_round_rect(
        sheet.x,
        sheet.y,
        sheet.w,
        sheet.h,
        rad(24.0),
        1.0,
        [0.0; 4],
        with_a(style.outline(), 0.16),
    );
    let margin = dp(14.0);
    let inner_x = sheet.x + margin;
    let inner_w = (sheet.w - margin * 2.0).max(dp(40.0));
    let hero_h = if model.kind == PreviewKind::Text {
        (inner_w * 1.02).min((sheet.h - dp(160.0)).max(dp(96.0)))
    } else {
        (inner_w * 0.72).min((sheet.h - dp(160.0)).max(dp(96.0)))
    };
    let hero = Rect::new(inner_x, sheet.y + margin, inner_w, hero_h.max(dp(84.0)));
    scene.round_rect(
        hero.x,
        hero.y,
        hero.w,
        hero.h,
        rad(18.0),
        with_a(
            style.high(),
            (style.background_alpha * 0.92).clamp(0.55, 1.0),
        ),
    );
    match model.kind {
        PreviewKind::Image => {
            if let Some(asset) = &model.image {
                let pad = dp(8.0);
                let box_w = (hero.w - pad * 2.0).max(1.0);
                let box_h = (hero.h - pad * 2.0).max(1.0);
                let iw = asset.width as f32;
                let ih = asset.height as f32;
                let fit = (box_w / iw).min(box_h / ih).max(0.01);
                let fw = iw * fit;
                let fh = ih * fit;
                scene.image_rounded(
                    hero.cx() - fw * 0.5,
                    hero.cy() - fh * 0.5,
                    fw,
                    fh,
                    rad(10.0),
                    Arc::clone(asset),
                    1.0,
                );
            }
        }
        PreviewKind::Text => {
            let font = dp(11.0);
            let line_h = font * 1.35;
            if model.text_lines.is_empty() {
                scene.text(
                    hero.x + dp(12.0),
                    text_vcenter(hero.y + dp(20.0), font),
                    "(empty file)",
                    font,
                    400,
                    style.dim(),
                    FontFamily::Sans,
                );
            } else {
                for (index, line) in model.text_lines.iter().enumerate() {
                    if hero.y + dp(10.0) + index as f32 * line_h > hero.bottom() - dp(4.0) {
                        break;
                    }
                    scene.text(
                        hero.x + dp(12.0),
                        hero.y + dp(10.0) + index as f32 * line_h,
                        fit_text(line, font, 400, (hero.w - dp(24.0)).max(1.0)),
                        font,
                        400,
                        with_a(style.ink(), 0.88),
                        FontFamily::Mono,
                    );
                }
            }
        }
        PreviewKind::Many => {
            let count = model.stack_icons.len().min(3);
            let card_w = dp(58.0);
            let card_h = dp(66.0);
            for idx in 0..count {
                let offset = (idx as f32 - (count as f32 - 1.0) * 0.5) * dp(22.0);
                let drop = (idx as f32 - (count as f32 - 1.0) * 0.5).abs() * dp(5.0);
                let card = Rect::new(
                    hero.cx() - card_w * 0.5 + offset,
                    hero.cy() - card_h * 0.5 + drop,
                    card_w,
                    card_h,
                );
                scene.round_rect(
                    card.x,
                    card.y,
                    card.w,
                    card.h,
                    rad(14.0),
                    if idx + 1 == count {
                        style.accent_container()
                    } else {
                        with_a(style.highest(), 0.92)
                    },
                );
                scene.outlined_round_rect(
                    card.x,
                    card.y,
                    card.w,
                    card.h,
                    rad(14.0),
                    1.0,
                    [0.0; 4],
                    with_a(style.outline(), 0.35),
                );
                // Only paint the front card's glyph: the renderer draws all
                // rects before all text/icons, so back-card glyphs bleed through.
                if idx + 1 == count {
                    if let Some(glyph) = model.stack_icons.get(idx) {
                        icon(
                            scene,
                            card.cx(),
                            card.cy(),
                            glyph,
                            dp(28.0),
                            style.on_accent_container(),
                        );
                    }
                }
            }
        }
        PreviewKind::Icon => {
            let badge_sz = (hero.h * 0.56).clamp(dp(64.0), dp(104.0));
            scene.material_shape(
                hero.cx() - badge_sz * 0.5,
                hero.cy() - badge_sz * 0.5,
                badge_sz,
                badge_sz,
                crate::shapes::MaterialShape::Cookie9Sided,
                with_a(style.accent_container(), 0.72),
            );
            let sym_sz = (badge_sz * 0.62).max(dp(30.0));
            icon(
                scene,
                hero.cx(),
                hero.cy(),
                model.icon,
                sym_sz,
                style.on_accent_container(),
            );
            scene.icon_fill(1.0);
        }
    }
    let text_top = hero.bottom() + dp(14.0);
    let title_font = style.title_medium;
    scene.text(
        inner_x,
        text_vcenter(text_top + title_font.0 * 0.5, title_font.0),
        fit_text(model.title, title_font.0, title_font.1, inner_w),
        title_font.0,
        title_font.1,
        style.ink(),
        FontFamily::Sans,
    );
    let mut y = text_top + title_font.0 + dp(4.0);
    if !model.subtitle.is_empty() {
        let font = style.body_medium;
        scene.text(
            inner_x,
            text_vcenter(y + font.0 * 0.5, font.0),
            fit_text(model.subtitle, font.0, font.1, inner_w),
            font.0,
            font.1,
            style.dim(),
            FontFamily::Sans,
        );
        y += font.0 + dp(12.0);
    } else {
        y += dp(8.0);
    }
    let label_font = style.label_medium;
    let value_font = style.body_medium;
    let row_gap = dp(12.0);
    for row in model.rows {
        let row_h = label_font.0 + value_font.0 + dp(6.0);
        if y + row_h > sheet.bottom() - dp(50.0) {
            break;
        }
        scene.text(
            inner_x,
            text_vcenter(y + label_font.0 * 0.5, label_font.0),
            fit_text(row.label, label_font.0, label_font.1, inner_w),
            label_font.0,
            label_font.1,
            with_a(style.dim(), 0.85),
            FontFamily::Sans,
        );
        y += label_font.0 + dp(5.0);
        scene.text(
            inner_x,
            text_vcenter(y + value_font.0 * 0.5, value_font.0),
            fit_text(row.value, value_font.0, value_font.1, inner_w),
            value_font.0,
            value_font.1,
            style.ink(),
            FontFamily::Sans,
        );
        y += value_font.0 + row_gap;
    }
    let button_h = dp(34.0);
    let button_y = sheet.bottom() - margin - button_h;
    if button_y > y + dp(4.0) {
        let has_open =
            model.show_open && model.title != "Nothing to preview" && !model.rows.is_empty();
        if has_open {
            let open_rect = Rect::new(inner_x, button_y, dp(80.0), button_h);
            let font = style.label_large;
            let fill = style.accent_container();
            let ink = with_a(style.on_accent_container(), 1.0);
            label_button(
                scene, open_rect, None, "Open", fill, ink, font.0, font.1, 0.0, 1.0,
            );
            layout.open = Some(open_rect);
        }
        let props_x = layout.open.map_or(inner_x, |r| r.right() + dp(8.0));
        let props_rect = Rect::new(props_x, button_y, dp(104.0), button_h);
        let font = style.label_large;
        let fill = with_a(style.highest(), 0.58 + 0.32 * hover_props);
        label_button(
            scene,
            props_rect,
            None,
            "Properties",
            fill,
            style.ink(),
            font.0,
            font.1,
            0.0,
            1.0,
        );
        layout.properties = Some(props_rect);
        let _ = hover_open;
    }
    layout
}

// ---------------------------------------------------------------------------
// Dialog
// ---------------------------------------------------------------------------

/// Dialog action button.
#[derive(Clone, Debug)]
pub struct DialogButtonSpec<'a> {
    /// Button label.
    pub label: &'a str,
    /// Whether this is the primary action.
    pub primary: bool,
    /// Destructive/danger styling.
    pub danger: bool,
}

/// Modal dialog model.
#[derive(Clone, Debug)]
pub struct FileDialogModel<'a> {
    /// Title.
    pub title: &'a str,
    /// Body copy.
    pub text: &'a str,
    /// Optional metadata rows.
    pub rows: &'a [PreviewRow<'a>],
    /// Trailing action buttons (laid out right-to-left in input order).
    pub buttons: &'a [DialogButtonSpec<'a>],
    /// Whether metadata rows are shown (properties dialog).
    pub show_rows: bool,
}

/// Painted dialog geometry.
#[derive(Clone, Debug, Default)]
pub struct FileDialogLayout {
    /// Dialog card rect.
    pub card: Rect,
    /// Button rects in input order.
    pub buttons: Vec<Rect>,
}

/// Paints a modal files dialog and returns its hit geometry.
pub fn paint_file_dialog(
    scene: &mut Scene,
    width: f32,
    height: f32,
    model: &FileDialogModel<'_>,
    style: &FilesStyle,
    modal_t: f32,
    hover: Option<usize>,
    press: Option<usize>,
) -> FileDialogLayout {
    let mut layout = FileDialogLayout::default();
    let dp = |v: f32| style.dp(v);
    let rad = |v: f32| style.rad(v);
    let max_w = (width - dp(48.0)).max(dp(200.0));
    let card_w = max_w.min(if model.show_rows {
        dp(480.0)
    } else {
        dp(430.0)
    });
    let pad = dp(24.0);
    let title_font = style.headline_small;
    let body_font = style.body_medium;
    let body_lines: Vec<String> = if model.text.is_empty() {
        Vec::new()
    } else {
        wrap_text_lines(model.text, card_w - pad * 2.0, body_font.0, 4)
    };
    let row_label = style.label_small;
    let row_value = style.body_medium;
    let row_h = row_label.0 + row_value.0 + dp(9.0);
    let max_rows = if model.show_rows {
        let available = (height - dp(48.0) - pad * 2.0 - dp(150.0)).max(dp(40.0));
        ((available / row_h).floor() as usize).min(model.rows.len())
    } else {
        0
    };
    let mut card_h =
        pad * 2.0 + title_font.0 + dp(6.0) + body_lines.len() as f32 * body_font.0 * 1.3;
    if !model.text.is_empty() && !body_lines.is_empty() {
        card_h += dp(8.0);
    }
    card_h += max_rows as f32 * row_h + dp(10.0) + dp(38.0);
    card_h = card_h.min(height - dp(32.0));
    let card = Rect::new(
        (width - card_w) * 0.5,
        ((height - card_h) * 0.5).max(dp(12.0)),
        card_w,
        card_h,
    );
    let scale_in = 0.96 + 0.04 * modal_t;
    let draw_card = Rect::new(
        card.cx() - card.w * scale_in * 0.5,
        card.cy() - card.h * scale_in * 0.5,
        card.w * scale_in,
        card.h * scale_in,
    );
    paint_dialog_surface(
        scene,
        draw_card,
        &style.theme,
        &DialogStyle {
            radius: rad(26.0),
            glass_alpha: 0.98 * modal_t.clamp(0.1, 1.0),
            elevation: Elevation::Low,
            outline_width: 1.0,
            outline_alpha: 0.45 * modal_t,
        },
    );
    layout.card = draw_card;
    let x = card.x + pad;
    let mut y = card.y + pad;
    scene.text(
        x,
        text_vcenter(y + title_font.0 * 0.5, title_font.0),
        fit_text(model.title, title_font.0, title_font.1, card_w - pad * 2.0),
        title_font.0,
        title_font.1,
        with_a(style.ink(), modal_t),
        FontFamily::Sans,
    );
    y += title_font.0 + dp(8.0);
    for line in body_lines.iter().take(4) {
        scene.text(
            x,
            text_vcenter(y + body_font.0 * 0.5, body_font.0),
            fit_text(line, body_font.0, body_font.1, card_w - pad * 2.0),
            body_font.0,
            body_font.1,
            with_a(style.dim(), modal_t),
            FontFamily::Sans,
        );
        y += body_font.0 * 1.3;
    }
    if model.show_rows {
        y += dp(4.0);
        for row in model.rows.iter().take(max_rows) {
            scene.text(
                x,
                text_vcenter(y + row_label.0 * 0.5, row_label.0),
                fit_text(row.label, row_label.0, row_label.1, card_w - pad * 2.0),
                row_label.0,
                row_label.1,
                with_a(style.dim(), modal_t),
                FontFamily::Sans,
            );
            y += row_label.0 + dp(1.0);
            scene.text(
                x,
                text_vcenter(y + row_value.0 * 0.5, row_value.0),
                fit_text(row.value, row_value.0, row_value.1, card_w - pad * 2.0),
                row_value.0,
                row_value.1,
                with_a(style.ink(), modal_t),
                FontFamily::Sans,
            );
            y += row_value.0 + dp(8.0);
        }
    }
    let button_h = dp(36.0);
    let button_y = card.bottom() - pad - button_h;
    let mut bx = card.right() - pad;
    let mut rects = vec![Rect::new(0.0, 0.0, 0.0, 0.0); model.buttons.len()];
    for (index, button) in model.buttons.iter().enumerate().rev() {
        let font = style.label_large;
        let bw = (text_width(button.label, font.0, font.1) + dp(30.0)).max(dp(68.0));
        bx -= bw;
        let rect = Rect::new(bx, button_y, bw, button_h);
        rects[index] = rect;
        let (fill, ink) = if button.primary {
            if button.danger {
                (
                    with_a(style.error_container(), modal_t),
                    with_a(style.on_error_container(), modal_t),
                )
            } else {
                (
                    with_a(style.accent_container(), modal_t),
                    with_a(style.on_accent_container(), modal_t),
                )
            }
        } else if hover == Some(index) {
            (
                with_a(style.highest(), 0.75 * modal_t),
                with_a(
                    if button.danger {
                        style.error()
                    } else {
                        style.accent()
                    },
                    modal_t,
                ),
            )
        } else {
            (
                [0.0; 4],
                with_a(
                    if button.danger {
                        style.error()
                    } else {
                        style.accent()
                    },
                    modal_t,
                ),
            )
        };
        label_button(
            scene,
            rect,
            None,
            button.label,
            fill,
            ink,
            font.0,
            font.1,
            0.0,
            1.0,
        );
        if press == Some(index) {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                with_a(style.accent(), 0.14 * modal_t),
            );
        }
        bx -= dp(8.0);
    }
    layout.buttons = rects;
    layout
}

fn wrap_text_lines(text: &str, max_w: f32, font_size: f32, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let trial = if current.is_empty() {
                word.to_owned()
            } else {
                format!("{current} {word}")
            };
            if text_width(&trial, font_size, 400) <= max_w || current.is_empty() {
                current = trial;
            } else {
                lines.push(std::mem::take(&mut current));
                if lines.len() >= max_lines {
                    return lines;
                }
                current = word.to_owned();
            }
        }
        lines.push(current);
        if lines.len() >= max_lines {
            break;
        }
    }
    lines.truncate(max_lines);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> FilesStyle {
        FilesStyle::new(ThemePalette::default(), 1.0, 1.0, 0.8)
    }

    #[test]
    fn path_bar_lays_out_crumbs_and_edit() {
        let style = style();
        let mut scene = Scene::new([0.0; 4]);
        let crumbs = [
            PathCrumb {
                label: "Home",
                icon: Some("home"),
            },
            PathCrumb {
                label: "Docs",
                icon: None,
            },
        ];
        let layout = paint_path_bar(
            &mut scene,
            Rect::new(0.0, 0.0, 400.0, 40.0),
            &PathBarInput {
                crumbs: &crumbs,
                ..Default::default()
            },
            &style,
        );
        assert_eq!(layout.crumbs.len(), 2);
        assert!(scene.texts.iter().any(|t| t.text == "Docs"));
        let mut edit_scene = Scene::new([0.0; 4]);
        let edit = PathEdit {
            text: "~/Docs",
            placeholder: "Go to a folder…",
            icon: "folder_open",
            caret_visible: true,
            cursor: 6,
            anchor: 0,
        };
        let edit_layout = paint_path_bar(
            &mut edit_scene,
            Rect::new(0.0, 0.0, 400.0, 40.0),
            &PathBarInput {
                edit: Some(edit),
                ..Default::default()
            },
            &style,
        );
        assert!(edit_layout.clear.is_some());
    }

    #[test]
    fn sidebar_list_grid_preview_and_dialog_emit_geometry() {
        let style = style();
        let mut scene = Scene::new([0.0; 4]);
        let rows = vec![SidebarRow {
            id: 7,
            label: "Home",
            icon: "home",
            lit: 1.0,
            hover: 0.0,
            press: 0.0,
            drop_target: false,
        }];
        let sections = vec![SidebarSection {
            id: 1,
            title: "Places",
            rows: &rows,
            empty_text: "No places",
            body_h: 42.0,
            revealed: true,
            open_t: 1.0,
        }];
        let sb = paint_sidebar(
            &mut scene,
            Rect::new(0.0, 0.0, 200.0, 300.0),
            &SidebarInput {
                sections: &sections,
                scroll_y: 0.0,
                pill: Some((0.0, 42.0, 1.0)),
            },
            &style,
            false,
        );
        assert_eq!(sb.rows.len(), 1);
        assert_eq!(sb.rows[0].0, 7);

        let items = vec![FileItem {
            preview_path: None,
            id: 3,
            name: "notes.txt",
            icon: "description",
            category_color: style.accent(),
            size: "1 KB",
            modified: "today",
            kind: "Text",
            sel_t: 1.0,
            hover: 0.0,
            press: 0.0,
            cut: false,
            hidden: false,
            symlink: false,
            drop_target: false,
            join_up: false,
            join_down: false,
            rename: None,
        }];
        let input = FileViewInput {
            items: &items,
            viewport: Rect::new(0.0, 40.0, 500.0, 200.0),
            scroll_y: 0.0,
            push_x: 0.0,
            push_y: 0.0,
            view_fade: 1.0,
            grid: None,
            sort: FileSort {
                key: FileSortKey::Name,
                desc: false,
            },
            sort_hover: None,
            scrollbar_hover: false,
            scrollbar_press: false,
        };
        let list = paint_file_list(
            &mut scene,
            Rect::new(0.0, 0.0, 500.0, 300.0),
            &input,
            &style,
            &mut Default::default(),
        );
        assert_eq!(list.items.len(), 1);
        assert!(!list.headers.is_empty());
        let grid_input = FileViewInput {
            grid: Some(GridSpec { icon_px: 64.0 }),
            ..input.clone()
        };
        let grid = paint_file_grid(
            &mut scene,
            Rect::new(0.0, 0.0, 500.0, 300.0),
            &grid_input,
            &style,
            &mut Default::default(),
        );
        assert_eq!(grid.items.len(), 1);

        let rows = [PreviewRow {
            label: "Size",
            value: "1 KB",
        }];
        let preview = paint_preview_pane(
            &mut scene,
            Rect::new(0.0, 0.0, 280.0, 400.0),
            &PreviewModel {
                title: "notes.txt",
                subtitle: "",
                rows: &rows,
                kind: PreviewKind::Icon,
                image: None,
                text_lines: &[],
                icon: "description",
                stack_icons: &[],
                show_open: true,
            },
            &style,
            0.0,
            0.0,
        );
        assert!(preview.properties.is_some());

        let buttons = [
            DialogButtonSpec {
                label: "Cancel",
                primary: false,
                danger: false,
            },
            DialogButtonSpec {
                label: "Delete",
                primary: true,
                danger: true,
            },
        ];
        let dialog = paint_file_dialog(
            &mut scene,
            700.0,
            500.0,
            &FileDialogModel {
                title: "Delete?",
                text: "This cannot be undone.",
                rows: &[],
                buttons: &buttons,
                show_rows: false,
            },
            &style,
            1.0,
            None,
            None,
        );
        assert_eq!(dialog.buttons.len(), 2);
        assert!(dialog.buttons[1].x > dialog.buttons[0].x);
    }
}
