//! Bounded background raster previews shared by Files and the desktop.
use crate::icons::{decode_backdrop_asset, IconAsset, MAX_BACKDROP_INPUT_BYTES};
use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::SystemTime;

const EDGE: u32 = 160;
const CACHE_ENTRIES: usize = 192;

#[derive(Clone, PartialEq, Eq)]
struct Source {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
}

type Preview = (Source, Option<Arc<IconAsset>>);

/// An in-memory LRU and at most one background decoder.
#[derive(Default)]
pub struct Thumbnails {
    entries: VecDeque<Preview>,
    pending: Option<mpsc::Receiver<Preview>>,
}

impl Thumbnails {
    /// Collects a finished preview. Call from the host's regular tick.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = self.pending.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Ok(preview) => {
                self.entries.push_back(preview);
                if self.entries.len() > CACHE_ENTRIES {
                    self.entries.pop_front();
                }
            }
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
        self.pending = None;
        true
    }

    /// Returns a pre-generated preview or schedules one bounded job.
    /// Failures are cached against the source revision too.
    pub fn request(&mut self, path: &Path) -> Option<Arc<IconAsset>> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(
            ext.as_str(),
            "png"
                | "jpg"
                | "jpeg"
                | "webp"
                | "gif"
                | "bmp"
                | "tiff"
                | "tif"
                | "qoi"
                | "ico"
                | "pnm"
                | "ppm"
                | "tga"
        ) {
            return None;
        }
        let meta = path.metadata().ok()?;
        if !meta.is_file() || meta.len() > MAX_BACKDROP_INPUT_BYTES as u64 {
            return None;
        }
        let source = Source {
            path: path.to_owned(),
            modified: meta.modified().ok(),
            len: meta.len(),
        };
        if let Some(index) = self.entries.iter().position(|(key, _)| key == &source) {
            let entry = self.entries.remove(index)?;
            let asset = entry.1.clone();
            self.entries.push_back(entry);
            return asset;
        }
        if self.pending.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            let job = source;
            if std::thread::Builder::new()
                .name("image-thumbnail".into())
                .spawn(move || {
                    let asset = generate(&job.path).map(Arc::new);
                    let _ = tx.send((job, asset));
                })
                .is_ok()
            {
                self.pending = Some(rx);
            }
        }
        None
    }
}

fn generate(path: &Path) -> Option<IconAsset> {
    let bytes = read_bounded_file(path, MAX_BACKDROP_INPUT_BYTES)?;
    decode_backdrop_asset(&bytes, EDGE).ok()
}

/// Reads a regular file without blocking on pipes or growing past the limit.
pub fn read_bounded_file(path: &Path, limit: usize) -> Option<Vec<u8>> {
    use std::os::unix::fs::OpenOptionsExt;
    // A directory entry may change between stat and open. O_NONBLOCK
    // prevents a replacement FIFO from stalling the worker.
    let file: File = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

/// Fits the thumbnail in a square while preserving its aspect ratio.
pub fn paint_preview(
    scene: &mut crate::render::Scene,
    asset: Arc<IconAsset>,
    cx: f32,
    cy: f32,
    edge: f32,
    alpha: f32,
) {
    let scale = edge / asset.width.max(asset.height) as f32;
    let w = asset.width as f32 * scale;
    let h = asset.height as f32 * scale;
    scene.image_rounded(
        cx - w * 0.5,
        cy - h * 0.5,
        w,
        h,
        w.min(h) * 0.12,
        asset,
        alpha,
    );
}
