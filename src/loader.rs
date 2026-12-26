//! Safe, explicit loader for the `libglint.

use std::path::{Path, PathBuf};

use libloading::Library as RawLibrary;

use crate::ffi::{code, GlintRadii, ABI_VERSION};
use crate::style::CornerRadius;

type AbiVersionFn = unsafe extern "C" fn() -> u32;
type FitRadiiFn = unsafe extern "C" fn(f32, f32, GlintRadii, *mut GlintRadii) -> i32;

#[derive(Debug, thiserror::Error)]
pub enum Error {

    #[error("glint library path must be absolute: {}", .0.display())]
    RelativePath(PathBuf),

    #[error("glint library does not exist: {}", .0.display())]
    NotFound(PathBuf),

    #[error("glint library path is not a file: {}", .0.display())]
    NotAFile(PathBuf),

    #[error("failed to inspect glint library path {}: {source}", path.display())]
    Metadata {

        path: PathBuf,

        #[source]
        source: std::io::Error,
    },

    #[error("failed to open glint library {}: {source}", path.display())]
    Open {

        path: PathBuf,

        #[source]
        source: libloading::Error,
    },

    #[error("glint library {} does not export `{symbol}`: {source}", path.display())]
    MissingSymbol {

        path: PathBuf,

        symbol: &'static str,

        #[source]
        source: libloading::Error,
    },

    #[error(
        "glint library {} has ABI version {found}, expected {expected}",
        path.display()
    )]
    AbiMismatch {

        path: PathBuf,

        found: u32,

        expected: u32,
    },

    #[error("glint_fit_radii rejected width={width} height={height} (status {status})")]
    InvalidGeometry {

        width: f32,

        height: f32,

        status: i32,
    },

    #[error("glint_fit_radii returned unexpected status {0}")]
    UnexpectedStatus(i32),
}

#[derive(Debug)]
pub struct Library {
    _library: RawLibrary,
    abi_version: u32,
    fit_radii: FitRadiiFn,
}

impl Library {

    pub fn load(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        if !path.is_absolute() {
            return Err(Error::RelativePath(path.to_path_buf()));
        }

        match std::fs::metadata(path) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Err(Error::NotAFile(path.to_path_buf())),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::NotFound(path.to_path_buf()));
            }
            Err(source) => {
                return Err(Error::Metadata {
                    path: path.to_path_buf(),
                    source,
                });
            }
        }

        let raw = unsafe { RawLibrary::new(path.as_os_str()) }.map_err(|source| Error::Open {
            path: path.to_path_buf(),
            source,
        })?;

        let abi_version = {

            let symbol =
                unsafe { raw.get::<AbiVersionFn>(b"glint_abi_version\0") }.map_err(|source| {
                    Error::MissingSymbol {
                        path: path.to_path_buf(),
                        symbol: "glint_abi_version",
                        source,
                    }
                })?;
            unsafe { symbol() }
        };

        if abi_version != ABI_VERSION {
            return Err(Error::AbiMismatch {
                path: path.to_path_buf(),
                found: abi_version,
                expected: ABI_VERSION,
            });
        }

        let fit_radii = {

            let symbol =
                unsafe { raw.get::<FitRadiiFn>(b"glint_fit_radii\0") }.map_err(|source| {
                    Error::MissingSymbol {
                        path: path.to_path_buf(),
                        symbol: "glint_fit_radii",
                        source,
                    }
                })?;
            *symbol
        };

        Ok(Self {
            _library: raw,
            abi_version,
            fit_radii,
        })
    }

    #[must_use]
    pub fn abi_version(&self) -> u32 {
        self.abi_version
    }

    pub fn fit_radii(
        &self,
        radii: CornerRadius,
        width: f32,
        height: f32,
    ) -> Result<CornerRadius, Error> {
        let mut out = GlintRadii::default();

        let status = unsafe { (self.fit_radii)(width, height, radii.into(), &mut out) };
        match status {
            code::OK => Ok(out.into()),
            code::BAD_SIZE => Err(Error::InvalidGeometry {
                width,
                height,
                status,
            }),
            other => Err(Error::UnexpectedStatus(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn built_library_path() -> PathBuf {
        let exe = std::env::current_exe().expect("test executable path");
        for dir in exe.ancestors().skip(1).take(7) {
            for relative in ["libglint.so", "deps/libglint.so"] {
                let candidate = dir.join(relative);
                if candidate.is_file() {
                    return candidate;
                }
            }
            if dir.file_name().is_some_and(|name| name == "build") {
                let sibling_outputs = dir.join("glint").read_dir().into_iter().flatten()
                    .filter_map(Result::ok)
                    .map(|entry| entry.path().join("out/libglint.so"))
                    .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file)));
                if let Some((_, path)) = sibling_outputs.max() {
                    return path;
                }
            }
        }
        panic!(
            "built cdylib libglint.so not found relative to {}",
            exe.display()
        );
    }

    #[test]
    fn built_library_rejects_relative_and_missing_paths() {
        assert!(matches!(
            Library::load("libglint.so"),
            Err(Error::RelativePath(_))
        ));
        assert!(matches!(
            Library::load("/definitely/not/a/real/libglint.so"),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(Library::load("/"), Err(Error::NotAFile(_))));
    }

    #[test]
    fn loads_built_library_and_fits_radii() {
        let path = built_library_path();
        let lib = Library::load(&path).expect("load built libglint.so");
        assert_eq!(lib.abi_version(), 1);

        let fitted = lib
            .fit_radii(CornerRadius::uniform(40.0), 100.0, 50.0)
            .expect("valid fit");
        assert_eq!(fitted, CornerRadius::uniform(25.0));

        let negative = lib
            .fit_radii(
                CornerRadius {
                    top_left: -5.0,
                    top_right: 10.0,
                    bottom_right: 0.0,
                    bottom_left: -0.0,
                },
                100.0,
                100.0,
            )
            .expect("negative finite radii clamp");
        assert_eq!(negative.top_left, 0.0);
        assert_eq!(negative.top_right, 10.0);
        assert_eq!(negative.bottom_right, 0.0);
        assert_eq!(negative.bottom_left, 0.0);

        assert!(matches!(
            lib.fit_radii(CornerRadius::ZERO, 0.0, 10.0),
            Err(Error::InvalidGeometry {
                status: code::BAD_SIZE,
                ..
            })
        ));
        assert!(matches!(
            lib.fit_radii(CornerRadius::uniform(f32::NAN), 10.0, 10.0),
            Err(Error::InvalidGeometry {
                status: code::BAD_SIZE,
                ..
            })
        ));
    }

    #[test]
    fn built_library_keeps_existing_c_exports() {
        let path = built_library_path();
        let raw = unsafe { RawLibrary::new(path.as_os_str()) }.expect("raw load");
        unsafe {
            let version = raw
                .get::<extern "C" fn() -> u32>(b"glint_version\0")
                .expect("glint_version");
            assert_eq!(version(), crate::VERSION);
            let version_string = raw
                .get::<extern "C" fn() -> *const std::ffi::c_char>(b"glint_version_string\0")
                .expect("glint_version_string");
            let text = std::ffi::CStr::from_ptr(version_string());
            assert_eq!(text.to_str().unwrap(), "0.1.0");

            let _ = raw
                .get::<unsafe extern "C" fn(u32, u32, GlintRadii, f32, *mut u8, usize) -> i32>(
                    b"glint_rounded_mask\0",
                )
                .expect("glint_rounded_mask");
            let _ = raw
                .get::<extern "C" fn(u32, u32, GlintRadii, f32, u32, u32) -> i32>(
                    b"glint_rounded_sample\0",
                )
                .expect("glint_rounded_sample");
            let abi = raw
                .get::<extern "C" fn() -> u32>(b"glint_abi_version\0")
                .expect("glint_abi_version");
            assert_eq!(abi(), ABI_VERSION);
            let _ = raw
                .get::<unsafe extern "C" fn(f32, f32, GlintRadii, *mut GlintRadii) -> i32>(
                    b"glint_fit_radii\0",
                )
                .expect("glint_fit_radii");
        }
    }

    fn compile_fixture(name: &str, source: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glint-loader-fixture-{}-{name}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create fixture dir");
        let src = dir.join("fixture.rs");
        let out = dir.join(format!("lib{name}.so"));
        std::fs::write(&src, source).expect("write fixture source");
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let output = Command::new(&rustc)
            .arg("--crate-type=cdylib")
            .arg("--edition=2024")
            .arg("-o")
            .arg(&out)
            .arg(&src)
            .output()
            .expect("run rustc for fixture");
        assert!(
            output.status.success(),
            "fixture compile failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        out
    }

    #[test]
    fn rejects_wrong_abi_before_resolving_other_symbols() {
        let path = compile_fixture(
            "wrong_abi",
            r#"
                #[unsafe(no_mangle)]
                pub extern "C" fn glint_abi_version() -> u32 { 2 }
            "#,
        );
        let result = Library::load(&path);
        match result {
            Err(Error::AbiMismatch {
                found, expected, ..
            }) => {
                assert_eq!(found, 2);
                assert_eq!(expected, ABI_VERSION);
            }
            other => panic!("expected AbiMismatch, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn reports_missing_abi_symbol() {
        let path = compile_fixture(
            "missing_abi",
            r#"
                #[unsafe(no_mangle)]
                pub extern "C" fn not_glint() -> u32 { 1 }
            "#,
        );
        let result = Library::load(&path);
        match result {
            Err(Error::MissingSymbol { symbol, .. }) => {
                assert_eq!(symbol, "glint_abi_version");
            }
            other => panic!("expected MissingSymbol, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
