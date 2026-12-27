//! Bounded background raster previews shared by Files and the.

use crate::icons::{decode_backdrop_asset, IconAsset, MAX_BACKDROP_INPUT_BYTES};
use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::SystemTime;

const EDGE: u32 = 160;
const LIST_EDGE: u32 = 48;
const CACHE_ENTRIES: usize = 192;

#[derive(Clone, PartialEq, Eq)]
struct Source {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
}

#[derive(Clone)]
struct CachedPreview {
    grid: Arc<IconAsset>,
    list: Arc<IconAsset>,
}

type Preview = (Source, Option<CachedPreview>);

#[derive(Default)]
pub struct Thumbnails {
    entries: VecDeque<Preview>,
    pending: Option<mpsc::Receiver<Preview>>,
}

impl Thumbnails {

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

    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn request(&mut self, path: &Path) -> Option<Arc<IconAsset>> {
        self.request_inner(path, false)
    }

    pub fn request_small(&mut self, path: &Path) -> Option<Arc<IconAsset>> {
        self.request_inner(path, true)
    }

    fn request_inner(&mut self, path: &Path, small: bool) -> Option<Arc<IconAsset>> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        let is_video = is_video_ext(&ext);
        if !is_video
            && !matches!(
                ext.as_str(),
                "png"
                    | "jpg"
                    | "jpeg"
                    | "webp"
                    | "gif"
                    | "svg"
                    | "bmp"
                    | "tiff"
                    | "tif"
                    | "qoi"
                    | "ico"
                    | "pnm"
                    | "ppm"
                    | "tga"
            )
        {
            return None;
        }
        let meta = path.metadata().ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
        if !is_video && meta.len() > MAX_BACKDROP_INPUT_BYTES as u64 {
            return None;
        }
        let source = Source {
            path: path.to_owned(),
            modified: meta.modified().ok(),
            len: meta.len(),
        };
        if let Some(index) = self.entries.iter().position(|(key, _)| key == &source) {
            let entry = self.entries.remove(index)?;
            let asset = entry
                .1
                .as_ref()
                .map(|cached| if small { &cached.list } else { &cached.grid }.clone());
            self.entries.push_back(entry);
            return asset;
        }
        if self.pending.is_none() {
            let job = source;
            self.pending = Some(atomical::global_pool().submit_result(move || {
                let asset = generate(&job.path);
                (job, asset)
            }));
        }
        None
    }
}

const MAX_VIDEO_THUMB_BYTES: usize = 4 * 1024 * 1024;

fn is_video_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp4"
            | "mkv"
            | "webm"
            | "mov"
            | "avi"
            | "m4v"
            | "flv"
            | "wmv"
            | "ogv"
            | "ts"
            | "mts"
            | "m2ts"
            | "3gp"
            | "mpg"
            | "mpeg"
    )
}

fn run_thumb_cmd(program: &str, args: &[&std::ffi::OsStr]) -> Option<Vec<u8>> {
    use std::process::{Command, Stdio};

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let mut bytes = Vec::new();
    let read_ok = stdout
        .take((MAX_VIDEO_THUMB_BYTES as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .is_ok()
        && bytes.len() <= MAX_VIDEO_THUMB_BYTES;
    if !read_ok {
        let _ = child.kill();
    }
    let status = child.wait().ok()?;
    (read_ok && status.success() && !bytes.is_empty()).then_some(bytes)
}

fn read_video_thumbnail_bytes(path: &Path) -> Option<Vec<u8>> {
    use std::ffi::OsStr;

    let size_arg = EDGE.to_string();
    let scale_arg = format!("scale={EDGE}:{EDGE}:force_original_aspect_ratio=decrease");
    run_thumb_cmd(
        "ffmpegthumbnailer",
        &[
            OsStr::new("-P"),
            OsStr::new("file"),
            OsStr::new("-i"),
            path.as_os_str(),
            OsStr::new("-o"),
            OsStr::new("-"),
            OsStr::new("-c"),
            OsStr::new("png"),
            OsStr::new("-s"),
            OsStr::new(&size_arg),
            OsStr::new("-t"),
            OsStr::new("10%"),
        ],
    )
    .or_else(|| {
        run_thumb_cmd(
            "ffmpeg",
            &[
                OsStr::new("-v"),
                OsStr::new("error"),
                OsStr::new("-nostdin"),
                OsStr::new("-y"),
                OsStr::new("-i"),
                path.as_os_str(),
                OsStr::new("-frames:v"),
                OsStr::new("1"),
                OsStr::new("-vf"),
                OsStr::new(&scale_arg),
                OsStr::new("-f"),
                OsStr::new("image2pipe"),
                OsStr::new("-vcodec"),
                OsStr::new("png"),
                OsStr::new("pipe:1"),
            ],
        )
    })
}

fn generate(path: &Path) -> Option<CachedPreview> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let grid = if is_video_ext(&ext) {
        let bytes = read_video_thumbnail_bytes(path)?;
        Arc::new(decode_backdrop_asset(&bytes, EDGE).ok()?)
    } else {
        let bytes = read_bounded_file(path, MAX_BACKDROP_INPUT_BYTES)?;
        if ext == "svg" {
            Arc::new(crate::icons::decode_svg_asset(&bytes, EDGE)?)
        } else {
            Arc::new(decode_backdrop_asset(&bytes, EDGE).ok()?)
        }
    };
    let max_dim = grid.width.max(grid.height);
    let list = if max_dim > LIST_EDGE {
        let scale = LIST_EDGE as f32 / max_dim as f32;
        let dst_w = ((grid.width as f32 * scale).round() as u32).max(1);
        let dst_h = ((grid.height as f32 * scale).round() as u32).max(1);
        match crate::icons::resize_premul_rgba(&grid.pixels, grid.width, grid.height, dst_w, dst_h)
        {
            Ok(pixels) => Arc::new(IconAsset {
                key: crate::icons::IconKey {
                    path: grid.key.path.clone(),
                    size: LIST_EDGE,
                    mtime_ns: grid.key.mtime_ns,
                    hash: grid.key.hash ^ 0x51a7_c0de_f00d_babe,
                },
                width: dst_w,
                height: dst_h,
                pixels: Arc::from(pixels),
            }),
            Err(_) => grid.clone(),
        }
    } else {
        grid.clone()
    };
    Some(CachedPreview { grid, list })
}

pub fn read_bounded_file(path: &Path, limit: usize) -> Option<Vec<u8>> {
    use std::os::unix::fs::OpenOptionsExt;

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
