//! C ABI for `libcopland.so`.
//!
//! The compositor uses the Rust API directly. These entry points exist for
//! external tools (themes, tests, future non-Rust consumers) and keep the
//! effect geometry available without a Rust toolchain.

use std::ffi::c_char;
use std::slice;

use crate::mask::Mask;
use crate::style::CornerRadius;

/// Current revision of the client-facing C ABI.
///
/// This is intentionally distinct from [`copland_version`], which encodes the
/// crate version. The ABI revision changes only when existing entry points are
/// removed or their behaviour changes incompatibly.
pub const ABI_VERSION: u32 = 1;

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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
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

impl From<CornerRadius> for CoplandRadii {
    fn from(value: CornerRadius) -> Self {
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

/// Returns the C ABI revision implemented by this library.
///
/// The initial shared-library slice reports [`ABI_VERSION`] (`1`). Callers
/// should compare this against the revision they were compiled for before
/// using other entry points.
#[unsafe(no_mangle)]
pub extern "C" fn copland_abi_version() -> u32 {
    ABI_VERSION
}

/// Fits per-corner radii to a `width` by `height` rectangle.
///
/// The algorithm is [`CornerRadius::fitted`]: finite negative radii are
/// clamped to zero, radii are scaled down when adjacent pairs exceed a side,
/// and each corner is capped at half the rectangle's smaller dimension.
///
/// Returns [`code::OK`] and writes the fitted radii to `out`. Returns
/// [`code::NULL`] when `out` is null, and [`code::BAD_SIZE`] when either
/// dimension is non-positive or non-finite, or any input radius is non-finite.
/// On every error path `out` is left untouched.
///
/// # Safety
///
/// When `out` is non-null it must be valid for an aligned write of one
/// [`CoplandRadii`] value. Copland never retains the pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn copland_fit_radii(
    width: f32,
    height: f32,
    radii: CoplandRadii,
    out: *mut CoplandRadii,
) -> i32 {
    if out.is_null() {
        return code::NULL;
    }

    let dimensions_valid =
        width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0;
    let radii_valid = radii.top_left.is_finite()
        && radii.top_right.is_finite()
        && radii.bottom_right.is_finite()
        && radii.bottom_left.is_finite();
    if !dimensions_valid || !radii_valid {
        return code::BAD_SIZE;
    }

    let fitted = CornerRadius::from(radii).fitted(width, height);
    // Safety: `out` is non-null (checked above); the caller guarantees it is
    // writable. `write_unaligned` also avoids imposing an alignment fault on a
    // pointer the C caller passed us.
    unsafe {
        out.write_unaligned(fitted.into());
    }
    code::OK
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

    fn fit_radii(
        width: f32,
        height: f32,
        radii: CoplandRadii,
    ) -> (i32, Option<CoplandRadii>) {
        let mut out = CoplandRadii {
            top_left: -100.0,
            top_right: -100.0,
            bottom_right: -100.0,
            bottom_left: -100.0,
        };
        let status = unsafe { copland_fit_radii(width, height, radii, &mut out) };
        let value = if status == code::OK { Some(out) } else { None };
        (status, value)
    }

    fn radii(top_left: f32, top_right: f32, bottom_right: f32, bottom_left: f32) -> CoplandRadii {
        CoplandRadii {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }

    #[test]
    fn abi_version_is_one_and_codes_are_compatible() {
        assert_eq!(ABI_VERSION, 1);
        assert_eq!(copland_abi_version(), 1);
        assert_eq!(code::OK, 0);
        assert_eq!(code::NULL, -1);
        assert_eq!(code::SHORT_BUFFER, -2);
        assert_eq!(code::BAD_SIZE, -3);
    }

    #[test]
    fn fit_radii_interpolates_and_fits_extremes() {
        // Uniform 40 on a 100x50 rectangle: vertical pairs sum to 80 > 50,
        // so every corner scales by 50/80 = 0.625.
        let (status, out) = fit_radii(100.0, 50.0, radii(40.0, 40.0, 40.0, 40.0));
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), radii(25.0, 25.0, 25.0, 25.0));

        // Oversized uniform radii are capped at half the smaller side.
        let (status, out) = fit_radii(100.0, 100.0, radii(200.0, 200.0, 200.0, 200.0));
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), radii(50.0, 50.0, 50.0, 50.0));

        // A single oversized corner also obeys the half-min-side cap.
        let (status, out) = fit_radii(100.0, 100.0, radii(200.0, 0.0, 0.0, 0.0));
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), radii(50.0, 0.0, 0.0, 0.0));

        // Fractional dimensions preserve the same exact ratio.
        let (status, out) = fit_radii(10.5, 5.25, radii(4.0, 4.0, 4.0, 4.0));
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), radii(2.625, 2.625, 2.625, 2.625));
    }

    #[test]
    fn fit_radii_handles_asymmetric_and_negative_values_like_fitted() {
        let input = radii(50.0, 50.0, 40.0, 10.0);
        let (status, out) = fit_radii(100.0, 60.0, input);
        assert_eq!(status, code::OK);
        let out = out.unwrap();
        let expected = CornerRadius::from(input).fitted(100.0, 60.0);
        assert_eq!(out.top_left, expected.top_left);
        assert_eq!(out.top_right, expected.top_right);
        assert_eq!(out.bottom_right, expected.bottom_right);
        assert_eq!(out.bottom_left, expected.bottom_left);
        // Right side: TL+TR=100 <= 100, BL+BR=50 <= 100, left=60 <= 60,
        // right=90 > 60, so all radii scale by 60/90 = 2/3, then each corner
        // is capped at min(100, 60)/2 = 30.
        assert_eq!(out.top_left, 30.0);
        assert_eq!(out.top_right, 30.0);
        assert!((out.bottom_right - 80.0 / 3.0).abs() < 1e-4);
        assert!((out.bottom_left - 20.0 / 3.0).abs() < 1e-4);

        // Negative finite radii clamp to zero; valid neighbours are unchanged.
        let (status, out) = fit_radii(100.0, 100.0, radii(-5.0, -10.0, 0.0, 3.0));
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), radii(0.0, 0.0, 0.0, 3.0));

        // Oversized asymmetric values scale and then cap each corner.
        let input = radii(80.0, 20.0, 60.0, 90.0);
        let (status, out) = fit_radii(100.0, 70.0, input);
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), CoplandRadii::from(CornerRadius::from(input).fitted(100.0, 70.0)));
    }

    #[test]
    fn fit_radii_rejects_invalid_inputs_without_touching_output() {
        let sentinel = radii(1.0, 2.0, 3.0, 4.0);

        let invalid_dimensions = [
            (0.0, 10.0),
            (-1.0, 10.0),
            (10.0, 0.0),
            (10.0, -0.5),
            (f32::NAN, 10.0),
            (10.0, f32::NAN),
            (f32::INFINITY, 10.0),
            (10.0, f32::NEG_INFINITY),
        ];
        for (width, height) in invalid_dimensions {
            let mut out = sentinel;
            let status = unsafe { copland_fit_radii(width, height, radii(5.0, 5.0, 5.0, 5.0), &mut out) };
            assert_eq!(status, code::BAD_SIZE, "width={width} height={height}");
            assert_eq!(out.top_left.to_bits(), sentinel.top_left.to_bits());
            assert_eq!(out.top_right.to_bits(), sentinel.top_right.to_bits());
            assert_eq!(out.bottom_right.to_bits(), sentinel.bottom_right.to_bits());
            assert_eq!(out.bottom_left.to_bits(), sentinel.bottom_left.to_bits());
        }

        let invalid_radii = [
            radii(f32::NAN, 0.0, 0.0, 0.0),
            radii(0.0, f32::INFINITY, 0.0, 0.0),
            radii(0.0, 0.0, f32::NEG_INFINITY, 0.0),
            radii(0.0, 0.0, 0.0, f32::NAN),
        ];
        for input in invalid_radii {
            let mut out = sentinel;
            let status = unsafe { copland_fit_radii(10.0, 10.0, input, &mut out) };
            assert_eq!(status, code::BAD_SIZE);
            assert_eq!(out.top_left.to_bits(), sentinel.top_left.to_bits());
            assert_eq!(out.top_right.to_bits(), sentinel.top_right.to_bits());
            assert_eq!(out.bottom_right.to_bits(), sentinel.bottom_right.to_bits());
            assert_eq!(out.bottom_left.to_bits(), sentinel.bottom_left.to_bits());
        }
    }

    #[test]
    fn fit_radii_null_output_returns_null_code() {
        let status = unsafe {
            copland_fit_radii(
                10.0,
                10.0,
                radii(5.0, 5.0, 5.0, 5.0),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, code::NULL);

        // Null output wins even when the dimensions are also invalid.
        let status = unsafe {
            copland_fit_radii(
                -1.0,
                f32::NAN,
                radii(5.0, 5.0, 5.0, 5.0),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, code::NULL);
    }

    #[test]
    fn existing_exports_still_behave() {
        assert_eq!(copland_rounded_sample(10, 10, CoplandRadii::default(), 1.0, 5, 5), 255);
        assert_eq!(copland_rounded_sample(0, 10, CoplandRadii::default(), 1.0, 0, 0), -1);
        let mut out = [7_u8; 1];
        let status = unsafe {
            copland_rounded_mask(
                2,
                2,
                CoplandRadii::default(),
                1.0,
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert_eq!(status, code::SHORT_BUFFER);
        assert_eq!(out, [7]);
    }
}
