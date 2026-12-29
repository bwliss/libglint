// SPDX-License-Identifier: Apache-2.0
//! Shared animated authentication widgets (avatars, user chips, session pills, ambient shapes).

use crate::icons::IconAsset;
use crate::render::{icon_vcenter, text_vcenter, with_alpha, FontFamily, Rect, Rgba, Scene, TextAnchor};
use crate::shapes::MaterialShape;
use crate::theme::ThemePalette;
use std::sync::Arc;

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientShapeConfig {
    pub time_secs: f32,
    pub alpha: f32,
    pub focus_dim: f32,
    pub scale: f32,
    pub spread: f32,
    pub rot_offset_deg: f32,
}

/// Draw slowly drifting Material 3 Expressive shapes behind auth surfaces.
pub fn draw_ambient_shapes(
    scene: &mut Scene,
    width: f32,
    height: f32,
    theme: &ThemePalette,
    cfg: AmbientShapeConfig,
) {
    let base_alpha = cfg.alpha.clamp(0.0, 1.0) * (1.0 - cfg.focus_dim.clamp(0.0, 1.0) * 0.45);
    if base_alpha <= 0.002 || width <= 0.0 || height <= 0.0 {
        return;
    }
    let t = cfg.time_secs;
    let dim = width.min(height).max(320.0);
    let shape_scale = cfg.scale.max(0.1);
    let half_w = width * 0.5;
    let half_h = height * 0.5;

    let items: &[(f32, f32, f32, f32, f32, MaterialShape, MaterialShape, [u8; 3], f32)] = &[
        (0.14, 0.22, 0.34, 0.13, 0.055, MaterialShape::Cookie12Sided, MaterialShape::SoftBurst, theme.primary_container, 0.28),
        (0.86, 0.18, 0.28, -0.17, 0.042, MaterialShape::Sunny, MaterialShape::VerySunny, theme.tertiary_container, 0.24),
        (0.82, 0.80, 0.36, 0.11, -0.048, MaterialShape::Ghostish, MaterialShape::Cookie9Sided, theme.secondary_container, 0.26),
        (0.18, 0.82, 0.22, -0.21, -0.062, MaterialShape::ClamShell, MaterialShape::Flower, theme.primary, 0.14),
    ];

    for (i, &(bx, by, size_f, drift_spd, rot_spd, a_shape, b_shape, color, opacity)) in items.iter().enumerate() {
        let phase = i as f32 * 1.7;
        let dx = (t * drift_spd + phase).sin() * dim * 0.032;
        let dy = (t * drift_spd * 0.83 + phase * 1.3).cos() * dim * 0.026;
        let morph = 0.5 + 0.5 * (t * 0.24 + phase).sin();
        let pulse = 1.0 + 0.045 * (t * 0.42 + phase).sin();
        let size = dim * size_f * pulse * shape_scale;
        let base_cx = width * bx + dx;
        let base_cy = height * by + dy;
        let cx = half_w + (base_cx - half_w) * (1.0 + cfg.spread);
        let cy = half_h + (base_cy - half_h) * (1.0 + cfg.spread);
        let angle = t * rot_spd * 57.295_78 + phase * 18.0 + cfg.rot_offset_deg * if i % 2 == 0 { 1.0 } else { -1.0 };
        scene.shape_morph_rotated(
            cx - size * 0.5,
            cy - size * 0.5,
            size,
            size,
            a_shape,
            b_shape,
            morph,
            angle,
            rgba(color, base_alpha * opacity),
        );
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AuthAvatarSpec<'a> {
    pub cx: f32,
    pub cy: f32,
    pub size: f32,
    pub initials: &'a str,
    pub image: Option<&'a Arc<IconAsset>>,
    pub font_size: f32,
    pub rotation_deg: f32,
    pub ring_alpha: f32,
    pub ring_color: Rgba,
    pub fill_color: Rgba,
    pub text_color: Rgba,
    pub shape: MaterialShape,
    pub pulse: f32,
}

/// Draw a Material Expressive rotating avatar badge with optional status ring and account picture.
pub fn draw_auth_avatar(scene: &mut Scene, spec: &AuthAvatarSpec<'_>) {
    let scale = 1.0 + spec.pulse * 0.055;
    let size = (spec.size * scale).max(8.0);
    if spec.ring_alpha > 0.01 {
        let pad = (size * 0.18).max(8.0);
        let ring = size + pad;
        scene.material_shape_rotated(
            spec.cx - ring * 0.5,
            spec.cy - ring * 0.5,
            ring,
            ring,
            spec.shape,
            spec.rotation_deg * 0.6,
            color_alpha(spec.ring_color, spec.ring_alpha),
        );
    }
    if let Some(asset) = spec.image {
        let inner = (size * 0.88).max(8.0);
        scene.image_rounded(
            spec.cx - inner * 0.5,
            spec.cy - inner * 0.5,
            inner,
            inner,
            inner * 0.5,
            Arc::clone(asset),
            spec.fill_color[3].clamp(0.0, 1.0),
        );
        scene.cover_crop_last_image();
        return;
    }
    scene.material_shape_rotated(
        spec.cx - size * 0.5,
        spec.cy - size * 0.5,
        size,
        size,
        spec.shape,
        spec.rotation_deg,
        spec.fill_color,
    );
    scene.text_anchored(
        spec.cx,
        text_vcenter(spec.cy, spec.font_size),
        spec.initials,
        spec.font_size,
        600,
        spec.text_color,
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

#[derive(Clone, Copy, Debug)]
pub struct AuthUserChipSpec<'a> {
    pub rect: Rect,
    pub initials: &'a str,
    pub label: &'a str,
    pub selected: bool,
    pub hover_t: f32,
    pub font_size: f32,
    pub avatar_size: f32,
    pub pad_x: f32,
}

/// Draw a rounded user selector chip matching Material 3 Expressive pills.
pub fn draw_auth_user_chip(
    scene: &mut Scene,
    theme: &ThemePalette,
    spec: &AuthUserChipSpec<'_>,
) {
    let r = spec.rect;
    let base_fill = if spec.selected {
        rgba(theme.primary_container, 0.96)
    } else {
        rgba(theme.surface_container_high, 0.78)
    };
    let hover_tint = if spec.selected {
        rgba(theme.primary, 0.16)
    } else {
        rgba(theme.on_surface, 0.10)
    };
    let fill = mix_rgba(base_fill, mix_rgba(base_fill, hover_tint, 0.5), spec.hover_t);
    let radius = r.h * 0.5;
    if spec.selected {
        scene.outlined_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            radius,
            1.5,
            fill,
            rgba(theme.primary, 0.75),
        );
    } else {
        scene.round_rect(r.x, r.y, r.w, r.h, radius, fill);
    }
    let ax = r.x + spec.pad_x + spec.avatar_size * 0.5;
    let ay = r.cy();
    scene.material_shape_rotated(
        ax - spec.avatar_size * 0.5,
        ay - spec.avatar_size * 0.5,
        spec.avatar_size,
        spec.avatar_size,
        MaterialShape::Cookie12Sided,
        0.0,
        if spec.selected {
            rgba(theme.primary, 1.0)
        } else {
            rgba(theme.surface_container_highest, 1.0)
        },
    );
    let init_size = (spec.avatar_size * 0.44).max(9.0);
    scene.text_anchored(
        ax,
        text_vcenter(ay, init_size),
        spec.initials,
        init_size,
        620,
        if spec.selected {
            rgba(theme.on_primary, 1.0)
        } else {
            rgba(theme.on_surface_variant, 1.0)
        },
        FontFamily::Sans,
        TextAnchor::Center,
    );
    let text_x = ax + spec.avatar_size * 0.5 + (spec.pad_x * 0.8).max(6.0);
    scene.text(
        text_x,
        text_vcenter(ay, spec.font_size),
        spec.label,
        spec.font_size,
        if spec.selected { 600 } else { 500 },
        if spec.selected {
            rgba(theme.on_primary_container, 1.0)
        } else {
            rgba(theme.on_surface, 0.92)
        },
        FontFamily::Sans,
    );
}

#[derive(Clone, Copy, Debug)]
pub struct AuthSessionPillSpec<'a> {
    pub rect: Rect,
    pub radius: f32,
    pub fill_alpha: f32,
    pub icon: &'a str,
    pub label: &'a str,
    pub open: bool,
    pub hover_t: f32,
    pub font_size: f32,
    pub icon_size: f32,
    pub pad_x: f32,
}

/// Draw a top-bar session switcher pill with animated chevron.
pub fn draw_auth_session_pill(
    scene: &mut Scene,
    theme: &ThemePalette,
    spec: &AuthSessionPillSpec<'_>,
) {
    let r = spec.rect;
    let base = if spec.open {
        rgba(theme.secondary_container, (spec.fill_alpha + 0.25).clamp(0.0, 0.96))
    } else {
        rgba(theme.surface_container, spec.fill_alpha.clamp(0.0, 0.96))
    };
    let fill = mix_rgba(base, rgba(theme.on_surface, 0.12), spec.hover_t * 0.35);
    let ink = if spec.open {
        rgba(theme.on_secondary_container, 1.0)
    } else {
        rgba(theme.on_surface, 0.95)
    };
    scene.outlined_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        spec.radius.clamp(0.0, r.h * 0.5),
        1.0,
        fill,
        if spec.open {
            rgba(theme.primary, 0.65)
        } else {
            rgba(theme.on_surface, 0.14)
        },
    );
    let ix = r.x + spec.pad_x + spec.icon_size * 0.5;
    scene.text_anchored(
        ix,
        icon_vcenter(r.cy(), spec.icon_size),
        spec.icon,
        spec.icon_size,
        400,
        if spec.open {
            rgba(theme.on_secondary_container, 1.0)
        } else {
            rgba(theme.primary, 1.0)
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let lx = ix + spec.icon_size * 0.5 + 8.0;
    scene.text(
        lx,
        text_vcenter(r.cy(), spec.font_size),
        spec.label,
        spec.font_size,
        540,
        ink,
        FontFamily::Sans,
    );
    let cx = r.right() - spec.pad_x - spec.icon_size * 0.45;
    scene.text_anchored(
        cx,
        icon_vcenter(r.cy(), spec.icon_size),
        if spec.open { "expand_less" } else { "expand_more" },
        spec.icon_size,
        400,
        rgba(theme.on_surface_variant, 0.9),
        FontFamily::Icons,
        TextAnchor::Center,
    );
}

#[derive(Clone, Copy, Debug)]
pub struct AuthStatusChipSpec<'a> {
    pub rect: Rect,
    pub icon: Option<&'a str>,
    pub label: &'a str,
    pub fill: Rgba,
    pub ink: Rgba,
    pub font_size: f32,
    pub icon_size: f32,
    pub pad_x: f32,
}

/// Draw a compact status/warning/layout badge.
pub fn draw_auth_status_chip(scene: &mut Scene, spec: &AuthStatusChipSpec<'_>) {
    let r = spec.rect;
    scene.round_rect(r.x, r.y, r.w, r.h, r.h * 0.5, spec.fill);
    let mut x = r.x + spec.pad_x;
    if let Some(icon) = spec.icon {
        scene.text_anchored(
            x + spec.icon_size * 0.5,
            icon_vcenter(r.cy(), spec.icon_size),
            icon,
            spec.icon_size,
            400,
            spec.ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        x += spec.icon_size + 5.0;
    }
    scene.text(
        x,
        text_vcenter(r.cy(), spec.font_size),
        spec.label,
        spec.font_size,
        540,
        spec.ink,
        FontFamily::Sans,
    );
}
