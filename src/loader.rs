//! Safe, explicit loader for the `libcopland.so` client ABI.
//!
//! This module is compiled only with the `client` feature. Native clients
//! should disable default features so Smithay and the compositor renderer are
//! not pulled in:
//!
//! ```toml
//! copland = { path = "../path/to/kit/crates/copland", default-features = false, features = ["client"] }
//! ```
//!
//! The loader never searches the system, the current directory, or environment
//! variables. Callers pass one explicit absolute path, the library's ABI
//! revision is checked once when it is opened, and the resulting [`Library`]
//! keeps the dynamic object alive together with its resolved function pointers.
//!
//! ```no_run
//! use copland::loader::Library;
//! use copland::CornerRadius;
//!
//! # fn main() -> Result<(), copland::loader::Error> {
//! let lib = Library::load("/absolute/path/to/libcopland.so")?;
//! assert_eq!(lib.abi_version(), 1);
//! let fitted = lib.fit_radii(CornerRadius::uniform(40.0), 100.0, 50.0)?;
//! # let _ = fitted;
//! # Ok(())
//! # }
//! ```

use std::path::{Path, PathBuf};

use libloading::Library as RawLibrary;

use crate::ffi::{ABI_VERSION, CoplandRadii, code};
use crate::style::CornerRadius;

type AbiVersionFn = unsafe extern "C" fn() -> u32;
type FitRadiiFn = unsafe extern "C" fn(f32, f32, CoplandRadii, *mut CoplandRadii) -> i32;

/// Errors returned while loading or calling the shared Copland library.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The supplied library path is not absolute.
    #[error("copland library path must be absolute: {}", .0.display())]
    RelativePath(PathBuf),
    /// No filesystem entry exists at the supplied path.
    #[error("copland library does not exist: {}", .0.display())]
    NotFound(PathBuf),
    /// The path exists but is not a regular file.
    #[error("copland library path is not a file: {}", .0.display())]
    NotAFile(PathBuf),
    /// Filesystem metadata for the supplied path could not be read.
    #[error("failed to inspect copland library path {}: {source}", path.display())]
    Metadata {
        /// The path that could not be inspected.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: std::io::Error,
    },
    /// Opening the shared object failed.
    #[error("failed to open copland library {}: {source}", path.display())]
    Open {
        /// The absolute path passed to the loader.
        path: PathBuf,
        /// Underlying dynamic-loader error.
        #[source]
        source: libloading::Error,
    },
    /// A required C ABI symbol is not exported by the shared object.
    #[error("copland library {} does not export `{symbol}`: {source}", path.display())]
    MissingSymbol {
        /// The absolute path passed to the loader.
        path: PathBuf,
        /// Name of the missing symbol.
        symbol: &'static str,
        /// Underlying dynamic-loader error.
        #[source]
        source: libloading::Error,
    },
    /// The shared object implements a different ABI revision.
    #[error(
        "copland library {} has ABI version {found}, expected {expected}",
        path.display()
    )]
    AbiMismatch {
        /// The absolute path passed to the loader.
        path: PathBuf,
        /// ABI revision reported by the shared object.
        found: u32,
        /// ABI revision this loader requires.
        expected: u32,
    },
    /// The shared library rejected the dimensions or radii.
    #[error(
        "copland_fit_radii rejected width={width} height={height} (status {status})"
    )]
    InvalidGeometry {
        /// Rejected width.
        width: f32,
        /// Rejected height.
        height: f32,
        /// Status code returned by the shared library.
        status: i32,
    },
    /// The shared library returned a status the loader does not understand.
    #[error("copland_fit_radii returned unexpected status {0}")]
    UnexpectedStatus(i32),
}

/// A loaded `libcopland.so` with its ABI already verified.
///
/// Dropping the value unloads the shared object; it is kept alive for the
/// lifetime of this struct.
#[derive(Debug)]
pub struct Library {
    _library: RawLibrary,
    abi_version: u32,
    fit_radii: FitRadiiFn,
}

impl Library {
    /// Loads the shared library at an explicit absolute `path`.
    ///
    /// Relative paths, missing paths, non-files, missing symbols, and ABI
    /// revisions other than [`ABI_VERSION`] are rejected with a descriptive
    /// [`Error`]. The loader never falls back to another library or searches
    /// library paths.
    ///
    /// # Errors
    ///
    /// Returns [`Error::RelativePath`], [`Error::NotFound`], [`Error::NotAFile`],
    /// [`Error::Metadata`], [`Error::Open`], [`Error::MissingSymbol`], or
    /// [`Error::AbiMismatch`].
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

        // Safety: loading an arbitrary shared object runs its initializers.
        // This API exists to load an explicitly trusted Copland library.
        let raw = unsafe { RawLibrary::new(path.as_os_str()) }.map_err(|source| Error::Open {
            path: path.to_path_buf(),
            source,
        })?;

        let abi_version = {
            // Safety: the symbol is read as the declared C function type and
            // called while the library handle is still alive.
            let symbol = unsafe { raw.get::<AbiVersionFn>(b"copland_abi_version\0") }
                .map_err(|source| Error::MissingSymbol {
                    path: path.to_path_buf(),
                    symbol: "copland_abi_version",
                    source,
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
            // Safety: the symbol is read as the declared C function type and
            // copied out while the library handle stays owned by `Self`.
            let symbol = unsafe { raw.get::<FitRadiiFn>(b"copland_fit_radii\0") }
                .map_err(|source| Error::MissingSymbol {
                    path: path.to_path_buf(),
                    symbol: "copland_fit_radii",
                    source,
                })?;
            *symbol
        };

        Ok(Self {
            _library: raw,
            abi_version,
            fit_radii,
        })
    }

    /// Returns the ABI revision reported by the loaded shared library.
    ///
    /// This is validated during [`Library::load`] and therefore equals
    /// [`ABI_VERSION`] (`1`) for a successfully loaded library.
    #[must_use]
    pub fn abi_version(&self) -> u32 {
        self.abi_version
    }

    /// Fits per-corner radii to a rectangle using the loaded shared library.
    ///
    /// Width and height are passed in that order to the C entry point after
    /// `radii`, matching the Rust wrapper signature. Negative finite radii are
    /// clamped to zero exactly as [`CornerRadius::fitted`] does.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidGeometry`] when the shared library rejects
    /// non-positive/non-finite dimensions or non-finite radii, and
    /// [`Error::UnexpectedStatus`] for any other status code.
    pub fn fit_radii(
        &self,
        radii: CornerRadius,
        width: f32,
        height: f32,
    ) -> Result<CornerRadius, Error> {
        let mut out = CoplandRadii::default();
        // Safety: `self.fit_radii` was resolved from an ABI-compatible library
        // kept alive by `self._library`, and `out` is a valid local pointer.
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
        let mut dir = exe
            .parent()
            .expect("test executable directory")
            .to_path_buf();
        for _ in 0..6 {
            let candidate = dir.join("libcopland.so");
            if candidate.is_file() {
                return candidate;
            }
            let Some(parent) = dir.parent() else {
                break;
            };
            dir = parent.to_path_buf();
        }
        panic!(
            "built cdylib libcopland.so not found relative to {}",
            exe.display()
        );
    }

    #[test]
    fn built_library_rejects_relative_and_missing_paths() {
        assert!(matches!(
            Library::load("libcopland.so"),
            Err(Error::RelativePath(_))
        ));
        assert!(matches!(
            Library::load("/definitely/not/a/real/libcopland.so"),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            Library::load("/"),
            Err(Error::NotAFile(_))
        ));
    }

    #[test]
    fn loads_built_library_and_fits_radii() {
        let path = built_library_path();
        let lib = Library::load(&path).expect("load built libcopland.so");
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
            Err(Error::InvalidGeometry { status: code::BAD_SIZE, .. })
        ));
        assert!(matches!(
            lib.fit_radii(CornerRadius::uniform(f32::NAN), 10.0, 10.0),
            Err(Error::InvalidGeometry { status: code::BAD_SIZE, .. })
        ));
    }

    #[test]
    fn built_library_keeps_existing_c_exports() {
        let path = built_library_path();
        let raw = unsafe { RawLibrary::new(path.as_os_str()) }.expect("raw load");
        unsafe {
            let version = raw
                .get::<extern "C" fn() -> u32>(b"copland_version\0")
                .expect("copland_version");
            assert_eq!(version(), crate::VERSION);
            let version_string = raw
                .get::<extern "C" fn() -> *const std::ffi::c_char>(
                    b"copland_version_string\0",
                )
                .expect("copland_version_string");
            let text = std::ffi::CStr::from_ptr(version_string());
            assert_eq!(text.to_str().unwrap(), "0.1.0");

            let _ = raw
                .get::<unsafe extern "C" fn(
                    u32,
                    u32,
                    CoplandRadii,
                    f32,
                    *mut u8,
                    usize,
                ) -> i32>(b"copland_rounded_mask\0")
                .expect("copland_rounded_mask");
            let _ = raw
                .get::<extern "C" fn(
                    u32,
                    u32,
                    CoplandRadii,
                    f32,
                    u32,
                    u32,
                ) -> i32>(b"copland_rounded_sample\0")
                .expect("copland_rounded_sample");
            let abi = raw
                .get::<extern "C" fn() -> u32>(b"copland_abi_version\0")
                .expect("copland_abi_version");
            assert_eq!(abi(), ABI_VERSION);
            let _ = raw
                .get::<unsafe extern "C" fn(
                    f32,
                    f32,
                    CoplandRadii,
                    *mut CoplandRadii,
                ) -> i32>(b"copland_fit_radii\0")
                .expect("copland_fit_radii");
        }
    }

    fn compile_fixture(name: &str, source: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "copland-loader-fixture-{}-{name}",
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
                pub extern "C" fn copland_abi_version() -> u32 { 2 }
            "#,
        );
        let result = Library::load(&path);
        match result {
            Err(Error::AbiMismatch { found, expected, .. }) => {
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
                pub extern "C" fn not_copland() -> u32 { 1 }
            "#,
        );
        let result = Library::load(&path);
        match result {
            Err(Error::MissingSymbol { symbol, .. }) => {
                assert_eq!(symbol, "copland_abi_version");
            }
            other => panic!("expected MissingSymbol, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
