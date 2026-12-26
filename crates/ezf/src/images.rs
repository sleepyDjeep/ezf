//! Image and short animation loading off the UI thread.
//!
//! The UI asks for a file path. A background thread decodes PNG / JPEG stills
//! and GIF loops into RGBA pixels; the UI thread turns them into egui
//! textures. MP4 loops stream frames from the system decoder in `video.rs`.
//! Results are cached by path and old textures and loops are dropped when the
//! cache grows too big.
//!
//! An animated file is first decoded as a single frame, which is cheap for
//! tiles. When it is shown in motion (`frame(..., true)`), the full loop is
//! decoded or streamed. Only the focused art and backgrounds play, so a
//! library full of GIF covers stays fast.
//!
//! Playback can be paused (for example while the window is minimized). Paused
//! GIF loops keep their place. Paused MP4 loops keep their decoder open and
//! resume from the same frame.
//!
//! Bad or corrupt files are skipped and remembered, so they are not decoded
//! again. `is_failed` lets the UI tell the user when a file did not load.

use crate::gif;
use crate::video;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use ezf_core::model::GameEntry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

/// Most textures kept in memory at once.
const MAX_TEXTURES: usize = 160;

/// Most memory kept for decoded still textures in the UI (96 MB).
const MAX_TEXTURE_BYTES: usize = 96 * 1024 * 1024;

/// Most memory kept for decoded GIF loops (48 MB).
const MAX_GIF_BYTES: usize = 48 * 1024 * 1024;

/// Most video loops kept alive at once.
const MAX_VIDEOS: usize = 4;

/// Largest still image side kept after decode; bigger images are scaled down.
const MAX_SIDE: u32 = 1920;

/// Largest input side accepted from a file; bigger files are skipped.
const MAX_INPUT_SIDE: u32 = 12000;

/// How long a local media folder scan is kept in memory.
const LOCAL_CACHE_SECS: u64 = 60;

/// True for a GIF file path.
pub fn is_gif_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".gif")
}

/// True for an MP4 video file path.
pub fn is_video_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".mp4") || lower.ends_with(".m4v") || lower.ends_with(".mov")
}

/// True for a path that can be an animated loop (GIF or MP4).
pub fn is_animated_path(path: &str) -> bool {
    is_gif_path(path) || is_video_path(path)
}

/// Short badge text for an animated file: "GIF" or "MP4". Still images get
/// None.
pub fn media_badge(path: &str) -> Option<&'static str> {
    if is_gif_path(path) {
        Some("GIF")
    } else if is_video_path(path) {
        Some("MP4")
    } else {
        None
    }
}

enum Job {
    Still(String),
    Gif { path: String, full: bool },
}

enum ImageResult {
    Loaded {
        path: String,
        image: ColorImage,
    },
    Gif {
        path: String,
        full: bool,
        frames: Vec<ColorImage>,
        delays_ms: Vec<u32>,
    },
    Failed {
        path: String,
        gif: Option<bool>,
    },
}

struct GifClip {
    frames: Vec<ColorImage>,
    delays_ms: Vec<u32>,
    total_ms: u64,
    full: bool,
    started: Option<f64>,
    elapsed_ms: u64,
    current: usize,
    used_frame: u64,
}

impl GifClip {
    fn bytes(&self) -> usize {
        self.frames
            .iter()
            .map(|frame| {
                let [w, h] = frame.resolution();
                w.saturating_mul(h).saturating_mul(4)
            })
            .sum()
    }

    /// Freeze the elapsed time at `now`, keeping the loop position.
    fn pause(&mut self, now: f64) {
        if let Some(started) = self.started.take() {
            self.elapsed_ms += span_ms(now - started);
        }
    }

    /// Mark the clip as drawn this frame and return the frame index and the
    /// wait in ms until the next frame. Only full multi-frame clips play.
    fn play(&mut self, now: f64, frame_no: u64) -> Option<(usize, u64)> {
        if !self.full || self.frames.len() <= 1 {
            return None;
        }
        self.used_frame = frame_no;
        let started = *self.started.get_or_insert(now);
        let elapsed_ms = self.elapsed_ms + span_ms(now - started);
        Some(self.frame_at(elapsed_ms))
    }

    /// Frame index and wait in ms (one or more) until the next frame, for
    /// `elapsed_ms` since the loop started. Empty or single-frame clips stay
    /// on frame 0.
    fn frame_at(&self, elapsed_ms: u64) -> (usize, u64) {
        if self.delays_ms.len() <= 1 || self.total_ms == 0 {
            return (0, 0);
        }
        let t = elapsed_ms % self.total_ms;
        let mut cumulative = 0u64;
        for (index, &delay) in self.delays_ms.iter().enumerate() {
            let delay = u64::from(delay.max(1));
            if t < cumulative + delay {
                return (index, cumulative + delay - t);
            }
            cumulative += delay;
        }
        (0, 100)
    }
}

/// Milliseconds in a time span, rounded and never negative.
fn span_ms(seconds: f64) -> u64 {
    (seconds.max(0.0) * 1000.0).round() as u64
}

struct VideoEntry {
    rx: Receiver<ColorImage>,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    full: bool,
    got_frame: bool,
    used_frame: u64,
}

pub struct ImageLoader {
    tx: Sender<Job>,
    rx: Receiver<ImageResult>,
    requested: HashSet<String>,
    pending_gifs: HashSet<(String, bool)>,
    failed: HashSet<String>,
    textures: HashMap<String, TextureHandle>,
    order: VecDeque<String>,
    gifs: HashMap<String, GifClip>,
    gif_order: VecDeque<String>,
    videos: HashMap<String, VideoEntry>,
    video_order: VecDeque<String>,
    local_cache: HashMap<String, (Vec<String>, Instant)>,
    paused: bool,
    frame_no: u64,
}

impl ImageLoader {
    pub fn new(ctx: Context) -> Self {
        let (tx, req_rx) = channel::<Job>();
        let (res_tx, rx) = channel::<ImageResult>();
        thread::spawn(move || {
            while let Ok(job) = req_rx.recv() {
                let message = match job {
                    Job::Still(path) => match load_image(&path) {
                        Ok(image) => ImageResult::Loaded { path, image },
                        Err(_) => ImageResult::Failed { path, gif: None },
                    },
                    Job::Gif { path, full } => match load_gif(&path, full) {
                        Ok(loaded) => {
                            let frames = loaded
                                .frames
                                .into_iter()
                                .map(|rgba| {
                                    ColorImage::from_rgba_unmultiplied(
                                        [loaded.width as usize, loaded.height as usize],
                                        &rgba,
                                    )
                                })
                                .collect();
                            ImageResult::Gif {
                                path,
                                full,
                                frames,
                                delays_ms: loaded.delays_ms,
                            }
                        }
                        Err(_) => ImageResult::Failed {
                            path,
                            gif: Some(full),
                        },
                    },
                };
                if res_tx.send(message).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            tx,
            rx,
            requested: HashSet::new(),
            pending_gifs: HashSet::new(),
            failed: HashSet::new(),
            textures: HashMap::new(),
            order: VecDeque::new(),
            gifs: HashMap::new(),
            gif_order: VecDeque::new(),
            videos: HashMap::new(),
            video_order: VecDeque::new(),
            local_cache: HashMap::new(),
            paused: false,
            frame_no: 0,
        }
    }

    /// Ask for a file to be loaded as a still / first frame. Returns false
    /// when the path is empty, missing, or known bad. Does nothing when it is
    /// already loaded or loading.
    pub fn request(&mut self, path: &str) -> bool {
        if path.is_empty() || self.failed.contains(path) {
            return false;
        }
        if self.textures.contains_key(path)
            || self.requested.contains(path)
            || self.gifs.contains_key(path)
            || self.videos.contains_key(path)
        {
            return true;
        }
        if !std::path::Path::new(path).is_file() {
            self.failed.insert(path.to_string());
            return false;
        }
        if is_gif_path(path) {
            return self.request_gif(path, false);
        }
        if is_video_path(path) {
            self.start_video(path, false);
            return true;
        }
        self.requested.insert(path.to_string());
        let _ = self.tx.send(Job::Still(path.to_string()));
        true
    }

    fn request_gif(&mut self, path: &str, full: bool) -> bool {
        if self.failed.contains(path) {
            return false;
        }
        if full && self.gifs.get(path).map(|clip| clip.full).unwrap_or(false) {
            return true;
        }
        if self.pending_gifs.contains(&(path.to_string(), full)) {
            return true;
        }
        self.pending_gifs.insert((path.to_string(), full));
        let _ = self.tx.send(Job::Gif {
            path: path.to_string(),
            full,
        });
        true
    }

    fn start_video(&mut self, path: &str, full: bool) {
        if let Some(old) = self.videos.remove(path) {
            old.stop.store(true, Ordering::Relaxed);
            self.video_order.retain(|key| key != path);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        let rx = video::spawn(path.to_string(), full, stop.clone(), pause.clone());
        self.videos.insert(
            path.to_string(),
            VideoEntry {
                rx,
                stop,
                pause,
                full,
                got_frame: false,
                used_frame: 0,
            },
        );
        self.video_order.push_back(path.to_string());
        while self.videos.len() > MAX_VIDEOS {
            let victim = self
                .video_order
                .iter()
                .find(|key| self.videos.get(*key).map(|v| !v.full).unwrap_or(false))
                .cloned()
                .or_else(|| self.video_order.front().cloned());
            let Some(victim) = victim else { break };
            self.stop_video(&victim);
        }
    }

    fn stop_video(&mut self, path: &str) {
        if let Some(video) = self.videos.remove(path) {
            video.stop.store(true, Ordering::Relaxed);
        }
        self.video_order.retain(|key| key != path);
    }

    /// Pause or resume playback. Paused video loops keep their position and
    /// pause GIF timing. Video loops resume when they are drawn again.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if paused {
            for video in self.videos.values().filter(|video| video.full) {
                video.pause.store(true, Ordering::Relaxed);
            }
        }
    }

    /// True when the file could not be decoded (bad file, missing codec).
    pub fn is_failed(&self, path: &str) -> bool {
        self.failed.contains(path)
    }

    /// First playable loop file found in the game's install folder or its
    /// common media folders. Results are cached for a short time.
    pub fn local_media_preview(&mut self, entry: &GameEntry) -> Option<String> {
        let dir = entry
            .game
            .install_dir
            .clone()
            .filter(|dir| !dir.trim().is_empty())
            .or_else(|| {
                entry
                    .game
                    .exe_path
                    .as_deref()
                    .and_then(|exe| std::path::Path::new(exe).parent())
                    .map(|parent| parent.to_string_lossy().to_string())
            })?;
        self.local_media(&dir).into_iter().next()
    }

    /// Media files in `dir`, cached for a short time.
    pub fn local_media(&mut self, dir: &str) -> Vec<String> {
        if dir.trim().is_empty() {
            return Vec::new();
        }
        if let Some((paths, at)) = self.local_cache.get(dir) {
            if at.elapsed() < Duration::from_secs(LOCAL_CACHE_SECS) {
                return paths.clone();
            }
        }
        let paths: Vec<String> = ezf_core::media::discover_local_media(dir)
            .into_iter()
            .map(|path| path.to_string_lossy().to_string())
            .collect();
        if self.local_cache.len() > 200 {
            self.local_cache.clear();
        }
        self.local_cache
            .insert(dir.to_string(), (paths.clone(), Instant::now()));
        paths
    }

    /// Turn finished decodes into textures and drop old ones.
    pub fn poll(&mut self, ctx: &Context) {
        self.frame_no = self.frame_no.wrapping_add(1);
        while let Ok(result) = self.rx.try_recv() {
            match result {
                ImageResult::Loaded { path, image } => {
                    self.insert_texture(ctx, &path, image);
                }
                ImageResult::Gif {
                    path,
                    full,
                    frames,
                    delays_ms,
                } => {
                    self.pending_gifs.remove(&(path.clone(), full));
                    if self.failed.contains(&path) {
                        continue;
                    }
                    if !full && self.gifs.get(&path).map(|c| c.full).unwrap_or(false) {
                        continue;
                    }
                    let Some(first) = frames.first().cloned() else { continue };
                    let total_ms: u64 = delays_ms.iter().map(|&d| u64::from(d)).sum();
                    self.insert_texture(ctx, &path, first);
                    if !self.gif_order.contains(&path) {
                        self.gif_order.push_back(path.clone());
                    }
                    // Keep the loop position when a full decode replaces a
                    // first-frame decode.
                    let (elapsed_ms, current) = self
                        .gifs
                        .get(&path)
                        .map(|clip| (clip.elapsed_ms, clip.current))
                        .unwrap_or((0, 0));
                    self.gifs.insert(
                        path,
                        GifClip {
                            frames,
                            delays_ms,
                            total_ms,
                            full,
                            started: None,
                            elapsed_ms,
                            current,
                            used_frame: 0,
                        },
                    );
                    self.trim_gifs();
                }
                ImageResult::Failed { path, gif } => {
                    if let Some(full) = gif {
                        self.pending_gifs.remove(&(path.clone(), full));
                        if full {
                            // A first-frame decode may still be okay; only a
                            // failed first decode marks the file bad.
                            if !self.gifs.contains_key(&path) {
                                self.failed.insert(path);
                            }
                        } else {
                            self.failed.insert(path);
                        }
                    } else {
                        self.failed.insert(path);
                    }
                }
            }
        }
        self.poll_videos(ctx);
        while self.order.len() > MAX_TEXTURES {
            self.evict_oldest();
        }
        while self.total_bytes() > MAX_TEXTURE_BYTES && self.order.len() > 1 {
            self.evict_oldest();
        }
        self.trim_gifs();
    }

    fn poll_videos(&mut self, ctx: &Context) {
        let keys: Vec<String> = self.video_order.iter().cloned().collect();
        for key in keys {
            let Some(entry) = self.videos.get(&key) else { continue };
            let mut latest: Option<ColorImage> = None;
            let mut disconnected = false;
            loop {
                match entry.rx.try_recv() {
                    Ok(image) => latest = Some(image),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if let Some(image) = latest {
                if let Some(entry) = self.videos.get_mut(&key) {
                    entry.got_frame = true;
                }
                self.insert_texture(ctx, &key, image);
                ctx.request_repaint();
            }
            if disconnected {
                // A finished first-frame worker is normal: keep its frame and
                // allow a full loop to start later. A closed full worker is
                // marked bad so it does not restart every frame.
                if let Some(entry) = self.videos.remove(&key) {
                    if entry.full || !entry.got_frame {
                        self.failed.insert(key.clone());
                    }
                }
                self.video_order.retain(|k| k != &key);
            }
        }
    }

    fn insert_texture(&mut self, ctx: &Context, path: &str, image: ColorImage) {
        if let Some(texture) = self.textures.get_mut(path) {
            texture.set(image, TextureOptions::LINEAR);
            return;
        }
        let texture = ctx.load_texture(format!("ezf-image:{path}"), image, TextureOptions::LINEAR);
        self.textures.insert(path.to_string(), texture);
        self.order.push_back(path.to_string());
    }

    fn evict_oldest(&mut self) {
        if let Some(old) = self.order.pop_front() {
            self.textures.remove(&old);
            self.requested.remove(&old);
            self.gifs.remove(&old);
            self.gif_order.retain(|key| key != &old);
            self.stop_video(&old);
        }
    }

    fn total_bytes(&self) -> usize {
        self.textures.values().map(texture_bytes).sum()
    }

    fn gif_bytes(&self) -> usize {
        self.gifs.values().map(GifClip::bytes).sum()
    }

    fn trim_gifs(&mut self) {
        while self.gif_bytes() > MAX_GIF_BYTES && self.gif_order.len() > 1 {
            if let Some(old) = self.gif_order.pop_front() {
                self.gifs.remove(&old);
                self.textures.remove(&old);
                self.order.retain(|key| key != &old);
            }
        }
    }

    /// The loaded texture for a path, if it is ready. For animated media this
    /// is the frame most recently shown.
    pub fn texture(&self, path: &str) -> Option<&TextureHandle> {
        self.textures.get(path)
    }

    /// Current texture for a path. With `play` true, GIF loops advance and
    /// MP4 loops stream; the next frame is scheduled with the egui context.
    /// With `play` false the first frame is shown and animation is paused.
    pub fn frame(&mut self, ctx: &Context, path: &str, play: bool) -> Option<TextureHandle> {
        if path.is_empty() {
            return None;
        }
        if !self.failed.contains(path)
            && !self.textures.contains_key(path)
            && !self.gifs.contains_key(path)
            && !self.videos.contains_key(path)
        {
            self.request(path);
        }
        let playing = play && !self.paused;
        let now = ctx.input(|i| i.time);
        if !playing {
            if let Some(clip) = self.gifs.get_mut(path) {
                clip.pause(now);
            }
            return self.textures.get(path).cloned();
        }
        if is_gif_path(path) {
            let has_full = self.gifs.get(path).map(|clip| clip.full).unwrap_or(false);
            if !has_full {
                self.request_gif(path, true);
            }
            if let Some(clip) = self.gifs.get_mut(path) {
                if let Some((index, wait_ms)) = clip.play(now, self.frame_no) {
                    if index != clip.current {
                        clip.current = index;
                        if let Some(image) = clip.frames.get(index).cloned() {
                            if let Some(texture) = self.textures.get_mut(path) {
                                texture.set(image, TextureOptions::LINEAR);
                            }
                        }
                    }
                    ctx.request_repaint_after(Duration::from_millis(wait_ms));
                }
            }
        } else if is_video_path(path) && !self.failed.contains(path) {
            if !self.videos.get(path).map(|v| v.full).unwrap_or(false) {
                // Replace a first-frame worker (or start if it finished) with
                // a full looping worker.
                self.start_video(path, true);
            }
            if let Some(video) = self.videos.get_mut(path) {
                video.pause.store(false, Ordering::Relaxed);
                video.used_frame = self.frame_no;
            }
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        self.textures.get(path).cloned()
    }

    /// Call once after drawing each frame. GIF loops that were not drawn this
    /// frame pause and keep their elapsed time. Video workers that were not
    /// drawn this frame are paused, so hidden or covered loops stop using the
    /// decoder but keep their place.
    pub fn end_frame(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        for clip in self.gifs.values_mut() {
            if clip.used_frame != self.frame_no {
                clip.pause(now);
            }
        }
        for video in self.videos.values() {
            if !video.full || video.used_frame != self.frame_no {
                video.pause.store(true, Ordering::Relaxed);
            }
        }
    }
}

impl Drop for ImageLoader {
    fn drop(&mut self) {
        for video in self.videos.values() {
            video.stop.store(true, Ordering::Relaxed);
        }
    }
}

fn texture_bytes(texture: &TextureHandle) -> usize {
    let [width, height] = texture.resolution();
    width.saturating_mul(height).saturating_mul(4)
}

fn load_gif(path: &str, full: bool) -> Result<gif::GifClip, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    gif::decode(&bytes, full)
}

fn load_image(path: &str) -> Result<ColorImage, String> {
    // Check the size from the file header first, before decoding pixels.
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if width == 0 || height == 0 || width > MAX_INPUT_SIDE || height > MAX_INPUT_SIDE {
        return Err(format!("image size {width}x{height} is not supported"));
    }
    let img = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let img = if img.width() > MAX_SIDE || img.height() > MAX_SIDE {
        img.thumbnail(MAX_SIDE, MAX_SIDE)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        rgba.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ezf-images-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn corrupt_files_are_skipped() {
        let dir = temp_dir("corrupt");
        let bad = dir.join("bad.png");
        std::fs::write(&bad, b"this is not an image").unwrap();
        let path = bad.to_string_lossy().to_string();
        assert!(load_image(&path).is_err());
        let empty = dir.join("empty.jpg");
        std::fs::write(&empty, b"").unwrap();
        assert!(load_image(&empty.to_string_lossy()).is_err());
        assert!(load_image(&dir.join("missing.png").to_string_lossy()).is_err());
        assert!(load_gif(&bad.to_string_lossy(), true).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn images_larger_than_the_side_limit_are_scaled_down() {
        let dir = temp_dir("scale");
        let big = dir.join("big.png");
        image::save_buffer(&big, &vec![255u8; 2200 * 4 * 4], 2200, 4, image::ColorType::Rgba8)
            .unwrap();
        let image = load_image(&big.to_string_lossy()).unwrap();
        let [width, height] = image.resolution();
        assert_eq!(width, 1920, "wide side is scaled to the limit");
        assert!(height >= 1 && height <= 4, "aspect stays close");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn animated_paths_are_detected_by_extension() {
        assert!(is_gif_path("C:/art/loop.GIF"));
        assert!(is_video_path("C:/art/clip.mp4"));
        assert!(is_video_path("C:/art/clip.M4V"));
        assert!(is_animated_path("clip.gif"));
        assert!(is_animated_path("clip.mp4"));
        assert!(!is_animated_path("cover.png"));
        assert!(!is_animated_path("cover.jpg"));
        assert_eq!(media_badge("loop.gif"), Some("GIF"));
        assert_eq!(media_badge("loop.mp4"), Some("MP4"));
        assert_eq!(media_badge("cover.png"), None);
    }

    #[test]
    fn gif_clip_frame_timing_wraps() {
        let clip = GifClip {
            frames: Vec::new(),
            delays_ms: vec![100, 200],
            total_ms: 300,
            full: true,
            started: None,
            elapsed_ms: 0,
            current: 0,
            used_frame: 0,
        };
        assert_eq!(clip.frame_at(0), (0, 100));
        assert_eq!(clip.frame_at(99), (0, 1));
        assert_eq!(clip.frame_at(100), (1, 200));
        assert_eq!(clip.frame_at(299), (1, 1));
        assert_eq!(clip.frame_at(300), (0, 100));
        let single = GifClip {
            frames: Vec::new(),
            delays_ms: vec![100],
            total_ms: 100,
            full: true,
            started: None,
            elapsed_ms: 0,
            current: 0,
            used_frame: 0,
        };
        assert_eq!(single.frame_at(150), (0, 0));
    }

    #[test]
    fn gif_play_advances_and_pauses_when_hidden() {
        let pixel = || ColorImage::from_rgba_unmultiplied([1, 1], &[0, 0, 0, 0]);
        let mut clip = GifClip {
            frames: vec![pixel(), pixel()],
            delays_ms: vec![100, 100],
            total_ms: 200,
            full: true,
            started: None,
            elapsed_ms: 0,
            current: 0,
            used_frame: 0,
        };
        // Drawn each frame: the clock keeps running without being reset.
        assert_eq!(clip.play(0.0, 1), Some((0, 100)));
        assert_eq!(clip.used_frame, 1);
        assert_eq!(clip.play(0.1, 2), Some((1, 100)));
        // Hidden frame: pause at 0.25 seconds.
        clip.pause(0.25);
        assert_eq!(clip.elapsed_ms, 250);
        assert_eq!(clip.started, None);
        // Shown again later: time resumes from 250 ms, not from zero.
        assert_eq!(clip.play(5.0, 4), Some((0, 50)));
        assert_eq!(clip.play(5.3, 5), Some((1, 50)));
    }

    #[test]
    fn gif_pause_keeps_elapsed_time() {
        let mut clip = GifClip {
            frames: Vec::new(),
            delays_ms: vec![100, 200],
            total_ms: 300,
            full: true,
            started: Some(10.0),
            elapsed_ms: 50,
            current: 0,
            used_frame: 0,
        };
        clip.pause(10.5);
        assert_eq!(clip.started, None);
        assert_eq!(clip.elapsed_ms, 550);
        // A second pause without a resume changes nothing.
        clip.pause(20.0);
        assert_eq!(clip.elapsed_ms, 550);
        clip.started = Some(20.0);
        clip.pause(20.25);
        assert_eq!(clip.elapsed_ms, 800);
    }
}
