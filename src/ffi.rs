//! C ABI for `libglint.

use std::ffi::c_char;
use std::slice;

use crate::mask::Mask;
use crate::style::CornerRadius;

pub const ABI_VERSION: u32 = 1;

pub mod code {

    pub const OK: i32 = 0;

    pub const NULL: i32 = -1;

    pub const SHORT_BUFFER: i32 = -2;

    pub const BAD_SIZE: i32 = -3;
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlintRadii {

    pub top_left: f32,

    pub top_right: f32,

    pub bottom_right: f32,

    pub bottom_left: f32,
}

impl From<GlintRadii> for CornerRadius {
    fn from(value: GlintRadii) -> Self {
        Self {
            top_left: value.top_left,
            top_right: value.top_right,
            bottom_right: value.bottom_right,
            bottom_left: value.bottom_left,
        }
    }
}

impl From<CornerRadius> for GlintRadii {
    fn from(value: CornerRadius) -> Self {
        Self {
            top_left: value.top_left,
            top_right: value.top_right,
            bottom_right: value.bottom_right,
            bottom_left: value.bottom_left,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn glint_version() -> u32 {
    crate::VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn glint_version_string() -> *const c_char {
    c"0.1.0".as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn glint_abi_version() -> u32 {
    ABI_VERSION
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn glint_fit_radii(
    width: f32,
    height: f32,
    radii: GlintRadii,
    out: *mut GlintRadii,
) -> i32 {
    if out.is_null() {
        return code::NULL;
    }

    let dimensions_valid = width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0;
    let radii_valid = radii.top_left.is_finite()
        && radii.top_right.is_finite()
        && radii.bottom_right.is_finite()
        && radii.bottom_left.is_finite();
    if !dimensions_valid || !radii_valid {
        return code::BAD_SIZE;
    }

    let fitted = CornerRadius::from(radii).fitted(width, height);

    unsafe {
        out.write_unaligned(fitted.into());
    }
    code::OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn glint_rounded_mask(
    width: u32,
    height: u32,
    radii: GlintRadii,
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

    unsafe {
        slice::from_raw_parts_mut(out, mask.data().len()).copy_from_slice(mask.data());
    }
    code::OK
}

#[unsafe(no_mangle)]
pub extern "C" fn glint_rounded_sample(
    width: u32,
    height: u32,
    radii: GlintRadii,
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
        assert_eq!(glint_version(), crate::VERSION);

        let text = unsafe { std::ffi::CStr::from_ptr(glint_version_string()) };
        assert_eq!(text.to_str().unwrap(), "0.1.0");
    }

    #[test]
    fn null_buffer_is_rejected() {
        let rc = unsafe {
            glint_rounded_mask(10, 10, GlintRadii::default(), 1.0, std::ptr::null_mut(), 0)
        };
        assert_eq!(rc, code::NULL);
    }

    #[test]
    fn short_buffer_is_rejected() {
        let mut out = [0_u8; 4];
        let rc = unsafe {
            glint_rounded_mask(
                10,
                10,
                GlintRadii::default(),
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
            glint_rounded_mask(
                10,
                10,
                GlintRadii {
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

        assert!(out[0] < 128, "{}", out[0]);
    }

    fn fit_radii(width: f32, height: f32, radii: GlintRadii) -> (i32, Option<GlintRadii>) {
        let mut out = GlintRadii {
            top_left: -100.0,
            top_right: -100.0,
            bottom_right: -100.0,
            bottom_left: -100.0,
        };
        let status = unsafe { glint_fit_radii(width, height, radii, &mut out) };
        let value = if status == code::OK { Some(out) } else { None };
        (status, value)
    }

    fn radii(top_left: f32, top_right: f32, bottom_right: f32, bottom_left: f32) -> GlintRadii {
        GlintRadii {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }

    #[test]
    fn abi_version_is_one_and_codes_are_compatible() {
        assert_eq!(ABI_VERSION, 1);
        assert_eq!(glint_abi_version(), 1);
        assert_eq!(code::OK, 0);
        assert_eq!(code::NULL, -1);
        assert_eq!(code::SHORT_BUFFER, -2);
        assert_eq!(code::BAD_SIZE, -3);
    }

    #[test]
    fn fit_radii_interpolates_and_fits_extremes() {

        let (status, out) = fit_radii(100.0, 50.0, radii(40.0, 40.0, 40.0, 40.0));
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), radii(25.0, 25.0, 25.0, 25.0));

        let (status, out) = fit_radii(100.0, 100.0, radii(200.0, 200.0, 200.0, 200.0));
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), radii(50.0, 50.0, 50.0, 50.0));

        let (status, out) = fit_radii(100.0, 100.0, radii(200.0, 0.0, 0.0, 0.0));
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), radii(100.0, 0.0, 0.0, 0.0));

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

        assert!((out.top_left - 100.0 / 3.0).abs() < 1e-4);
        assert!((out.top_right - 100.0 / 3.0).abs() < 1e-4);
        assert!((out.bottom_right - 80.0 / 3.0).abs() < 1e-4);
        assert!((out.bottom_left - 20.0 / 3.0).abs() < 1e-4);

        let (status, out) = fit_radii(100.0, 100.0, radii(-5.0, -10.0, 0.0, 3.0));
        assert_eq!(status, code::OK);
        assert_eq!(out.unwrap(), radii(0.0, 0.0, 0.0, 3.0));

        let input = radii(80.0, 20.0, 60.0, 90.0);
        let (status, out) = fit_radii(100.0, 70.0, input);
        assert_eq!(status, code::OK);
        assert_eq!(
            out.unwrap(),
            GlintRadii::from(CornerRadius::from(input).fitted(100.0, 70.0))
        );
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
            let status =
                unsafe { glint_fit_radii(width, height, radii(5.0, 5.0, 5.0, 5.0), &mut out) };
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
            let status = unsafe { glint_fit_radii(10.0, 10.0, input, &mut out) };
            assert_eq!(status, code::BAD_SIZE);
            assert_eq!(out.top_left.to_bits(), sentinel.top_left.to_bits());
            assert_eq!(out.top_right.to_bits(), sentinel.top_right.to_bits());
            assert_eq!(out.bottom_right.to_bits(), sentinel.bottom_right.to_bits());
            assert_eq!(out.bottom_left.to_bits(), sentinel.bottom_left.to_bits());
        }
    }

    #[test]
    fn fit_radii_null_output_returns_null_code() {
        let status =
            unsafe { glint_fit_radii(10.0, 10.0, radii(5.0, 5.0, 5.0, 5.0), std::ptr::null_mut()) };
        assert_eq!(status, code::NULL);

        let status = unsafe {
            glint_fit_radii(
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
        assert_eq!(
            glint_rounded_sample(10, 10, GlintRadii::default(), 1.0, 5, 5),
            255
        );
        assert_eq!(
            glint_rounded_sample(0, 10, GlintRadii::default(), 1.0, 0, 0),
            -1
        );
        let mut out = [7_u8; 1];
        let status = unsafe {
            glint_rounded_mask(
                2,
                2,
                GlintRadii::default(),
                1.0,
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert_eq!(status, code::SHORT_BUFFER);
        assert_eq!(out, [7]);
    }
}
