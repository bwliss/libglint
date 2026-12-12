//! C ABI for `libcopland.so`.
//!
//! The compositor uses the Rust API directly. These entry points exist for
//! external tools (themes, tests, future non-Rust consumers) and keep the
//! effect geometry available without a Rust toolchain.

use std::ffi::c_char;
use std::slice;

use crate::mask::Mask;
use crate::style::CornerRadius;

/// Return codes for the C API.
pub mod code {
    /// The call succeeded.
    pub const OK: i32 = 0;
    /// A pointer was null.
    pub const NULL: i32 = -1;
    /// The output buffer is too small.
    pub const SHORT_BUFFER: i32 = -2;
    /// The requested dimensions were rejected.
    pub const BAD_SIZE: i32 = -3;
}

/// Per-corner radii in the same order as the Rust type.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CoplandRadii {
    /// Top-left radius.
    pub top_left: f32,
    /// Top-right radius.
    pub top_right: f32,
    /// Bottom-right radius.
    pub bottom_right: f32,
    /// Bottom-left radius.
    pub bottom_left: f32,
}

impl From<CoplandRadii> for CornerRadius {
    fn from(value: CoplandRadii) -> Self {
        Self {
            top_left: value.top_left,
            top_right: value.top_right,
            bottom_right: value.bottom_right,
            bottom_left: value.bottom_left,
        }
    }
}

/// Returns the encoded library version (`major << 16 | minor << 8 | patch`).
#[unsafe(no_mangle)]
pub extern "C" fn copland_version() -> u32 {
    crate::VERSION
}

/// Returns a static, NUL-terminated version string.
#[unsafe(no_mangle)]
pub extern "C" fn copland_version_string() -> *const c_char {
    c"0.1.0".as_ptr()
}

/// Fills `out` (`width * height` bytes) with an anti-aliased rounded-rectangle
/// coverage mask.
///
/// # Safety
///
/// `out` must be valid for writes of `out_len` bytes. The caller owns the
/// buffer; Copland never retains it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn copland_rounded_mask(
    width: u32,
    height: u32,
    radii: CoplandRadii,
    scale: f32,
    out: *mut u8,
    out_len: usize,
) -> i32 {
    if out.is_null() {
        return code::NULL;
    }
    let Ok(mask) = Mask::rounded_rect(width, height, radii.into(), scale) else {
        return code::BAD_SIZE;
    };
    if out_len < mask.data().len() {
        return code::SHORT_BUFFER;
    }
    // Safety: checked non-null and long enough above.
    unsafe {
        slice::from_raw_parts_mut(out, mask.data().len()).copy_from_slice(mask.data());
    }
    code::OK
}

/// Writes a single coverage sample at `(x, y)` for a rounded rectangle.
///
/// Returns `0..=255`, or `-1` for invalid dimensions/coordinates.
#[unsafe(no_mangle)]
pub extern "C" fn copland_rounded_sample(
    width: u32,
    height: u32,
    radii: CoplandRadii,
    scale: f32,
    x: u32,
    y: u32,
) -> i32 {
    if width == 0 || height == 0 || x >= width || y >= height {
        return -1;
    }
    let coverage = crate::sdf::rounded_rect_coverage(
        x as f32 + 0.5,
        y as f32 + 0.5,
        width as f32,
        height as f32,
        radii.into(),
        scale,
    );
    (coverage.clamp(0.0, 1.0) * 255.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_round_trips() {
        assert_eq!(copland_version(), crate::VERSION);
        // Safety: the returned pointer is a static c-string.
        let text = unsafe { std::ffi::CStr::from_ptr(copland_version_string()) };
        assert_eq!(text.to_str().unwrap(), "0.1.0");
    }

    #[test]
    fn null_buffer_is_rejected() {
        let rc = unsafe {
            copland_rounded_mask(
                10,
                10,
                CoplandRadii::default(),
                1.0,
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(rc, code::NULL);
    }

    #[test]
    fn short_buffer_is_rejected() {
        let mut out = [0_u8; 4];
        let rc = unsafe {
            copland_rounded_mask(
                10,
                10,
                CoplandRadii::default(),
                1.0,
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert_eq!(rc, code::SHORT_BUFFER);
    }

    #[test]
    fn mask_writes_expected_pixels() {
        let mut out = [0_u8; 100];
        let rc = unsafe {
            copland_rounded_mask(
                10,
                10,
                CoplandRadii {
                    top_left: 2.0,
                    top_right: 2.0,
                    bottom_right: 2.0,
                    bottom_left: 2.0,
                },
                1.0,
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert_eq!(rc, code::OK);
        assert_eq!(out[5 * 10 + 5], 255);
        // A rounded corner legitimately covers part of the corner pixel; it
        // must not be fully opaque.
        assert!(out[0] < 128, "{}", out[0]);
    }
}
