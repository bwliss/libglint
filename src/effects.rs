// SPDX-License-Identifier: Apache-2.0
//! Effect-geometry provider used by the Glint renderer.

#[cfg(feature = "client")]
use std::env;
use std::fmt;
#[cfg(any(feature = "client", test))]
use std::path::Path;
#[cfg(feature = "client")]
use std::path::PathBuf;

#[cfg(feature = "client")]
use crate::loader::{Error as LoaderError, Library};
use crate::CornerRadius;

pub const DEFAULT_LIBRARY: &str = "/usr/local/lib/bwliss/libglint.so";

pub const LIBRARY_ENV: &str = "BWLISS_GLINT_LIBRARY";

#[derive(Debug)]

pub enum EffectsError {
    #[cfg(not(feature = "client"))]
    InvalidGeometry {
        radii: [f32; 4],
        width: f32,
        height: f32,
    },

    #[cfg(feature = "client")]
    Load { path: PathBuf, source: LoaderError },

    #[cfg(feature = "client")]
    Geometry {
        radii: [f32; 4],

        width: f32,

        height: f32,

        source: LoaderError,
    },
}

impl fmt::Display for EffectsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(not(feature = "client"))]
            Self::InvalidGeometry {
                radii,
                width,
                height,
            } => write!(f, "invalid Glint radii {radii:?} for {width}x{height}"),
            #[cfg(feature = "client")]
            Self::Load { path, source } => write!(
                f,
                "cannot load shared Glint effects from {}: {source}. \
                 Set {LIBRARY_ENV} to an absolute libglint.so path",
                path.display()
            ),
            #[cfg(feature = "client")]
            Self::Geometry {
                radii,
                width,
                height,
                source,
            } => write!(
                f,
                "shared Glint effects rejected radii {radii:?} for {width}x{height}: {source}"
            ),
        }
    }
}

impl std::error::Error for EffectsError {
    #[cfg(feature = "client")]
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Load { source, .. } | Self::Geometry { source, .. } => Some(source),
        }
    }
}

pub struct EffectsGeometry {
    #[cfg(feature = "client")]
    library: Option<Library>,
}

impl EffectsGeometry {
    pub fn in_process() -> Self {
        Self {
            #[cfg(feature = "client")]
            library: None,
        }
    }

    #[cfg(feature = "client")]
    pub fn from_env() -> Result<Self, EffectsError> {
        if let Some(explicit) = env::var_os(LIBRARY_ENV) {
            return Self::load(Path::new(&explicit));
        }
        let path = resolve_library_path();
        Self::load(&path)
    }

    #[cfg(feature = "client")]
    pub fn load(path: &Path) -> Result<Self, EffectsError> {
        let library = Library::load(path).map_err(|source| EffectsError::Load {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(Self {
            library: Some(library),
        })
    }

    pub fn abi_version(&self) -> Option<u32> {
        #[cfg(feature = "client")]
        return self.library.as_ref().map(Library::abi_version);

        #[cfg(not(feature = "client"))]
        None
    }

    pub fn fit_radii(
        &self,
        radii: [f32; 4],
        width: f32,
        height: f32,
    ) -> Result<[f32; 4], EffectsError> {
        let radius = CornerRadius {
            top_left: radii[0],
            top_right: radii[1],
            bottom_right: radii[2],
            bottom_left: radii[3],
        };
        #[cfg(feature = "client")]
        if let Some(library) = &self.library {
            return library
                .fit_radii(radius, width, height)
                .map(|fitted| {
                    [
                        fitted.top_left,
                        fitted.top_right,
                        fitted.bottom_right,
                        fitted.bottom_left,
                    ]
                })
                .map_err(|source| EffectsError::Geometry {
                    radii,
                    width,
                    height,
                    source,
                });
        }

        if !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
            || radii.iter().any(|value| !value.is_finite())
        {
            #[cfg(feature = "client")]
            return Err(EffectsError::Geometry {
                radii,
                width,
                height,
                source: LoaderError::InvalidGeometry {
                    width,
                    height,
                    status: crate::ffi::code::BAD_SIZE,
                },
            });

            #[cfg(not(feature = "client"))]
            return Err(EffectsError::InvalidGeometry {
                radii,
                width,
                height,
            });
        }

        let fitted = radius.fitted(width, height);
        Ok([
            fitted.top_left,
            fitted.top_right,
            fitted.bottom_right,
            fitted.bottom_left,
        ])
    }
}

#[cfg(feature = "client")]
fn library_search_candidates() -> Vec<PathBuf> {
    let mut paths = Vec::with_capacity(10);
    if let Ok(exe) = env::current_exe() {
        if let Some(prefix) = exe.parent().and_then(Path::parent) {
            paths.push(prefix.join("lib/bwliss/libglint.so"));
            paths.push(prefix.join("lib64/bwliss/libglint.so"));
            paths.push(prefix.join("lib/libglint.so"));
        }
    }
    if let Some(home) = env::var_os("HOME") {
        paths.push(PathBuf::from(home).join(".local/lib/bwliss/libglint.so"));
    }
    paths.push(PathBuf::from(DEFAULT_LIBRARY));
    paths.push(PathBuf::from("/usr/lib/bwliss/libglint.so"));
    paths.push(PathBuf::from("/usr/lib64/bwliss/libglint.so"));
    paths.push(PathBuf::from(
        "/usr/lib/x86_64-linux-gnu/bwliss/libglint.so",
    ));
    paths.push(PathBuf::from(
        "/usr/lib/aarch64-linux-gnu/bwliss/libglint.so",
    ));
    paths
}

#[cfg(feature = "client")]
fn resolve_library_path() -> PathBuf {
    library_search_candidates()
        .into_iter()
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_LIBRARY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_process_matches_fitted() {
        let geometry = EffectsGeometry::in_process();
        let input = [30.0, 10.0, 45.0, 2.0];
        let fitted = geometry.fit_radii(input, 80.0, 50.0).unwrap();
        let expected = CornerRadius {
            top_left: input[0],
            top_right: input[1],
            bottom_right: input[2],
            bottom_left: input[3],
        }
        .fitted(80.0, 50.0);
        assert_eq!(
            fitted,
            [
                expected.top_left,
                expected.top_right,
                expected.bottom_right,
                expected.bottom_left
            ]
        );
        assert!(geometry.fit_radii(input, 0.0, 50.0).is_err());
        assert_eq!(geometry.abi_version(), None);
    }

    #[test]
    fn default_path_is_absolute() {
        assert!(Path::new(DEFAULT_LIBRARY).is_absolute());
    }

    #[cfg(feature = "client")]
    #[test]
    fn relative_library_path_is_rejected_with_context() {
        let error = EffectsGeometry::load(Path::new("libglint.so"))
            .err()
            .unwrap();
        let message = error.to_string();
        assert!(message.contains("libglint.so"), "{message}");
        assert!(message.contains(LIBRARY_ENV), "{message}");
    }
}
