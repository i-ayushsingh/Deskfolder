// ============================================================
// DeskFolder — Windows Icon Extraction & Caching Engine
// ============================================================
//
// Extracts high-resolution application icons from `.exe` and `.lnk` files,
// caches them as PNG in `%APPDATA%/DeskFolder/icons/`, and returns `file:<path>`
// URLs for rendering in the React frontend.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex, OnceLock,
};
use tauri::{AppHandle, Manager};

/// Bounded in-memory cache of base64 PNG data URLs keyed by `cache_key(path)` so
/// repeated icon lookups avoid disk reads and base64 re-encoding.
const ICON_MEM_CACHE_MAX: usize = 256;
static ICON_MEM_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
/// Throttles disk-cache pruning so bulk discovery does not perform O(N^2) scans.
static EXTRACTIONS_SINCE_PRUNE: AtomicUsize = AtomicUsize::new(0);
const PRUNE_EVERY_N_EXTRACTIONS: usize = 25;

fn icon_mem_cache() -> &'static Mutex<HashMap<String, String>> {
    ICON_MEM_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn mem_cache_get(key: &str) -> Option<String> {
    icon_mem_cache().lock().ok()?.get(key).cloned()
}

fn mem_cache_insert(key: String, data_url: String) {
    if let Ok(mut map) = icon_mem_cache().lock() {
        if map.len() >= ICON_MEM_CACHE_MAX && !map.contains_key(&key) {
            // Simple bounded eviction: drop ~1/4 of entries to avoid clearing hot cache.
            let drop_count = map.len() / 4;
            let keys: Vec<String> = map.keys().take(drop_count).cloned().collect();
            for k in keys {
                map.remove(&k);
            }
        }
        map.insert(key, data_url);
    }
}

/// Directory where extracted PNG icons are cached.
/// Under `--features qa-isolation`, nests cleanly inside `DESKFOLDER_QA_CONFIG_DIR/icons`.
pub fn icon_cache_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let app_dir = crate::config::app_data_dir(app)?;
    let cache_dir = app_dir.join("icons");
    fs::create_dir_all(&cache_dir).map_err(|e| format!("create icons dir: {}", e))?;
    Ok(cache_dir)
}

/// Compute cache filename from target path and modification time.
fn cache_key(target_path: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&target_path, &mut hasher);
    if let Ok(meta) = fs::metadata(target_path) {
        if let Ok(mtime) = meta.modified() {
            std::hash::Hash::hash(&mtime, &mut hasher);
        }
    }
    use std::hash::Hasher;
    format!("icon_{:016x}.png", hasher.finish())
}

/// Extract icon from target executable or shortcut and return as base64 PNG data URL.
pub fn extract_icon(app: &AppHandle, target_path: &str) -> Result<String, String> {
    let target = Path::new(target_path);
    if !target.exists() {
        return Err("Target file does not exist".to_string());
    }

    let key = cache_key(target_path);
    // 1. Check bounded in-memory cache first (zero disk read, zero base64 re-encoding).
    if let Some(cached) = mem_cache_get(&key) {
        return Ok(cached);
    }

    // 2. Check disk cache
    let cache_dir = icon_cache_dir(app)?;
    let output_file = cache_dir.join(&key);

    if output_file.exists() {
        let bytes = fs::read(&output_file).map_err(|e| format!("read cache: {}", e))?;
        let data_url = format!("data:image/png;base64,{}", base64_encode(&bytes));
        mem_cache_insert(key, data_url.clone());
        return Ok(data_url);
    }

    #[cfg(windows)]
    {
        extract_windows_icon(target, &output_file)?;
        if EXTRACTIONS_SINCE_PRUNE.fetch_add(1, Ordering::Relaxed) + 1 >= PRUNE_EVERY_N_EXTRACTIONS
        {
            EXTRACTIONS_SINCE_PRUNE.store(0, Ordering::Relaxed);
            prune_icon_cache(app, 500);
        }
        let bytes = fs::read(&output_file).map_err(|e| format!("read icon: {}", e))?;
        let data_url = format!("data:image/png;base64,{}", base64_encode(&bytes));
        mem_cache_insert(key, data_url.clone());
        Ok(data_url)
    }

    #[cfg(not(windows))]
    {
        Err("Icon extraction is only supported on Windows".to_string())
    }
}

/// Cap icon cache at `max_files` files, deleting oldest unprotected files by mtime.
/// Never deletes any filename in `protected` (lowercase comparison).
pub fn prune_icon_cache_in_dir(
    dir: &Path,
    max_files: usize,
    protected: &std::collections::HashSet<String>,
) -> usize {
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return 0,
    };
    let mut entries: Vec<(std::time::SystemTime, PathBuf, String)> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let name_lower = p
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let mt = fs::metadata(&p)
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        entries.push((mt, p, name_lower));
    }
    if entries.len() <= max_files {
        return 0;
    }
    let to_remove = entries.len() - max_files;
    entries.sort_by_key(|a| a.0); // oldest first
    let mut removed = 0usize;
    for (_, p, name_lower) in entries.iter() {
        if removed >= to_remove {
            break;
        }
        if protected.contains(name_lower) {
            continue;
        }
        if fs::remove_file(p).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Collect lowercase icon filenames currently in use by any folder.
pub fn protected_icon_filenames(cfg: &crate::models::FoldersConfig) -> std::collections::HashSet<String> {
    let mut set = std::collections::HashSet::new();
    for folder in cfg.folders.values() {
        set.insert(folder_icon_filename(folder).to_ascii_lowercase());
        if let Some(custom) = &folder.custom_icon_path {
            if let Some(name) = Path::new(custom).file_name().and_then(|n| n.to_str()) {
                set.insert(name.to_ascii_lowercase());
            }
        }
        if let Some(sc_path) = &folder.shortcut_path {
            if let Some(icon_loc) = crate::shortcut::read_shortcut_icon_path(Path::new(sc_path)) {
                if let Some(name) = icon_loc.file_name().and_then(|n| n.to_str()) {
                    set.insert(name.to_ascii_lowercase());
                }
            }
        }
    }
    set
}

/// Cap icon cache at `max_files` files, deleting oldest by mtime while never
/// deleting any icon referenced by a current folder or its desktop shortcut.
pub fn prune_icon_cache(app: &AppHandle, max_files: usize) {
    let dir = match icon_cache_dir(app) {
        Ok(d) => d,
        Err(_) => return,
    };
    let mut protected = std::collections::HashSet::new();
    if let Some(state) = app.try_state::<crate::state::AppState>() {
        let cfg = state.get_config();
        protected = protected_icon_filenames(&cfg);
    } else if let Ok(rd) = fs::read_dir(&dir) {
        // Fallback if AppState is not yet managed: protect all folder_*.ico files.
        for e in rd.flatten() {
            if let Some(name) = e.path().file_name().and_then(|n| n.to_str()) {
                let lower = name.to_ascii_lowercase();
                if lower.starts_with("folder_") && lower.ends_with(".ico") {
                    protected.insert(lower);
                }
            }
        }
    }
    prune_icon_cache_in_dir(&dir, max_files, &protected);
}

/// Simple base64 encoder (no external dep needed — alphabet is standard).
fn base64_encode(input: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = if chunk.len() > 1 { chunk[1] as usize } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as usize } else { 0 };
        out.push(ALPHABET[b0 >> 2] as char);
        out.push(ALPHABET[((b0 & 3) << 4) | (b1 >> 4)] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((b1 & 0xf) << 2) | (b2 >> 6)] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[b2 & 0x3f] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Decode base64 string into bytes.
fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let clean = input.trim();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;

    for byte in clean.bytes() {
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return Err("Invalid base64 character".to_string()),
        } as u32;

        buffer = (buffer << 6) | val;
        bits += 6;

        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }

    Ok(out)
}

/// Load image from app_entry (supports base64 data URLs, local files, and EXE extraction).
fn load_or_extract_app_image(app: &AppHandle, app_entry: &crate::models::AppEntry) -> Option<image::RgbaImage> {
    // 1. If app_entry.icon is a base64 data URL (e.g. data:image/png;base64,...)
    if let Some(b64_data) = app_entry.icon.strip_prefix("data:image/png;base64,")
        .or_else(|| app_entry.icon.strip_prefix("data:image/jpeg;base64,"))
        .or_else(|| app_entry.icon.strip_prefix("data:image/webp;base64,"))
        .or_else(|| app_entry.icon.strip_prefix("data:image/ico;base64,"))
    {
        if let Ok(bytes) = base64_decode(b64_data) {
            if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                return Some(dyn_img.to_rgba8());
            }
        }
    }

    // 2. If app_entry.icon is a local file path
    if app_entry.icon.starts_with("file:") {
        let path = app_entry.icon.trim_start_matches("file:");
        if let Ok(dyn_img) = image::open(path) {
            return Some(dyn_img.to_rgba8());
        }
    }

    // 3. If app_entry.path points to an executable, lnk, or ico
    let target = Path::new(&app_entry.path);
    if target.exists() {
        if let Ok(img) = load_or_extract_image(app, &app_entry.path) {
            return Some(img);
        }
    }

    None
}

/// Bumped whenever the generated composite folder icon style changes so
/// Explorer picks up fresh icons cleanly without mutating in-use `.ico` files.
pub const FOLDER_ICON_STYLE_VERSION: u32 = 2;

/// Multi-resolution sizes embedded into every generated Windows `.ico`.
pub const ICO_SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256];

/// Deterministic filename for a folder's generated `.ico` file.
pub fn folder_icon_filename(folder: &crate::models::Folder) -> String {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&FOLDER_ICON_STYLE_VERSION, &mut hasher);
    std::hash::Hash::hash(&folder.id, &mut hasher);
    std::hash::Hash::hash(&folder.grid_preview, &mut hasher);
    for app in &folder.apps {
        std::hash::Hash::hash(&app.id, &mut hasher);
        std::hash::Hash::hash(&app.icon, &mut hasher);
        std::hash::Hash::hash(&app.path, &mut hasher);
    }
    format!("folder_{}_{:08x}.ico", folder.id, hasher.finish())
}

/// Signed distance to a rounded rectangle centered between `(min_x, min_y)` and `(max_x, max_y)`.
#[inline]
fn sd_round_rect(px: f32, py: f32, min_x: f32, min_y: f32, max_x: f32, max_y: f32, r: f32) -> f32 {
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let hw = ((max_x - min_x) * 0.5 - r).max(0.0);
    let hh = ((max_y - min_y) * 0.5 - r).max(0.0);
    let dx = (px - cx).abs() - hw;
    let dy = (py - cy).abs() - hh;
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - r
}

#[inline]
fn blend_pixel(dst: &mut image::Rgba<u8>, src: [f32; 4]) {
    let sa = src[3].clamp(0.0, 1.0);
    if sa <= 0.0001 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0001 {
        *dst = image::Rgba([0, 0, 0, 0]);
        return;
    }
    let dr = dst[0] as f32 / 255.0;
    let dg = dst[1] as f32 / 255.0;
    let db = dst[2] as f32 / 255.0;
    let or = (src[0] * sa + dr * da * (1.0 - sa)) / out_a;
    let og = (src[1] * sa + dg * da * (1.0 - sa)) / out_a;
    let ob = (src[2] * sa + db * da * (1.0 - sa)) / out_a;
    *dst = image::Rgba([
        (or * 255.0).round().clamp(0.0, 255.0) as u8,
        (og * 255.0).round().clamp(0.0, 255.0) as u8,
        (ob * 255.0).round().clamp(0.0, 255.0) as u8,
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]);
}

/// Resize an image to fit within `(max_w, max_h)` while preserving its aspect ratio.
pub fn fit_icon_preserve_aspect(src: &image::RgbaImage, max_w: u32, max_h: u32) -> image::RgbaImage {
    let sw = src.width().max(1);
    let sh = src.height().max(1);
    let scale = (max_w as f32 / sw as f32).min(max_h as f32 / sh as f32);
    let dw = ((sw as f32 * scale).round() as u32).clamp(1, max_w.max(1));
    let dh = ((sh as f32 * scale).round() as u32).clamp(1, max_h.max(1));
    if dw == sw && dh == sh {
        return src.clone();
    }
    let filter = if max_w <= 32 {
        image::imageops::FilterType::Triangle
    } else {
        image::imageops::FilterType::Lanczos3
    };
    image::imageops::resize(src, dw, dh, filter)
}

/// Draw a subtle rounded placeholder tile when an app icon is missing or folder is empty.
fn draw_placeholder_tile(canvas: &mut image::RgbaImage, x: f32, y: f32, w: f32, h: f32, r: f32, alpha: f32) {
    let min_x = x.floor().max(0.0) as u32;
    let min_y = y.floor().max(0.0) as u32;
    let max_x = (x + w + 1.0).ceil().min(canvas.width() as f32) as u32;
    let max_y = (y + h + 1.0).ceil().min(canvas.height() as f32) as u32;
    for py in min_y..max_y {
        for px in min_x..max_x {
            let d = sd_round_rect(px as f32 + 0.5, py as f32 + 0.5, x, y, x + w, y + h, r);
            if d < 0.75 {
                let cov = (0.75 - d).clamp(0.0, 1.0);
                let pixel = canvas.get_pixel_mut(px, py);
                blend_pixel(pixel, [1.0, 1.0, 1.0, alpha * cov]);
            }
        }
    }
}

/// Render a recognizable DeskFolder composite folder icon at a specific pixel size.
/// Works identically for high-res (256px) and crisp small sizes (16/24/32px).
pub fn render_folder_composite_frame(
    size: u32,
    app_images: &[Option<image::RgbaImage>],
    is_3x3: bool,
) -> image::RgbaImage {
    let s = size.max(16) as f32;
    let mut img = image::RgbaImage::new(size.max(16), size.max(16));

    let small = size <= 32;
    let pad_x = (s * if small { 0.04 } else { 0.06 }).max(0.5);
    let body_top = s * if small { 0.19 } else { 0.22 };
    let body_bottom = s * if small { 0.94 } else { 0.91 };
    let tab_top = s * if small { 0.08 } else { 0.11 };
    let tab_right = pad_x + (s - pad_x * 2.0) * 0.46;
    let body_r = (s * if small { 0.11 } else { 0.095 }).max(1.5);
    let tab_r = (s * 0.065).max(1.0);

    // 1. Background folder silhouette: back tab + rounded front body with subtle rim
    for y in 0..img.height() {
        for x in 0..img.width() {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let px = img.get_pixel_mut(x, y);

            // Soft drop shadow (subtle, visible on light wallpapers without heavy blur)
            if !small {
                let sd_sh = sd_round_rect(
                    fx,
                    fy - s * 0.022,
                    pad_x + s * 0.015,
                    body_top + s * 0.02,
                    s - pad_x - s * 0.015,
                    body_bottom + s * 0.012,
                    body_r,
                );
                if sd_sh < s * 0.045 {
                    let sh_cov = (1.0 - (sd_sh.max(0.0) / (s * 0.045))).powi(2) * 0.30;
                    blend_pixel(px, [0.0, 0.0, 0.0, sh_cov]);
                }
            }

            // Tab + upper back plate (distinctive folder silhouette!)
            let d_tab = sd_round_rect(fx, fy, pad_x, tab_top, tab_right, body_top + body_r * 1.4, tab_r);
            let d_back = sd_round_rect(
                fx,
                fy,
                pad_x,
                body_top - s * 0.045,
                s - pad_x,
                body_bottom - s * 0.02,
                body_r,
            );
            let d_silhouette = d_tab.min(d_back);

            if d_silhouette < 0.75 {
                let cov = (0.75 - d_silhouette).clamp(0.0, 1.0);
                // Slightly lighter neutral graphite back tab (#434954 -> #343942)
                let t = ((fy - tab_top) / (body_top - tab_top + 1.0)).clamp(0.0, 1.0);
                let r = 0.275 * (1.0 - t) + 0.215 * t;
                let g = 0.298 * (1.0 - t) + 0.232 * t;
                let b = 0.340 * (1.0 - t) + 0.268 * t;
                blend_pixel(px, [r, g, b, cov]);

                // Outer edge contrast stroke for dark/light wallpaper separation
                if d_silhouette > -s * 0.018 - 0.8 {
                    blend_pixel(px, [0.0, 0.0, 0.0, cov * if small { 0.35 } else { 0.28 }]);
                }
            }

            // Front rounded folder body
            let d_body = sd_round_rect(fx, fy, pad_x, body_top, s - pad_x, body_bottom, body_r);
            if d_body < 0.75 {
                let cov = (0.75 - d_body).clamp(0.0, 1.0);
                let t = ((fy - body_top) / (body_bottom - body_top).max(1.0)).clamp(0.0, 1.0);
                // Restrained Fluent graphite gradient #333840 -> #21252b
                let r = 0.205 * (1.0 - t) + 0.130 * t;
                let g = 0.220 * (1.0 - t) + 0.145 * t;
                let b = 0.252 * (1.0 - t) + 0.168 * t;
                blend_pixel(px, [r, g, b, cov]);

                // Crisp top inner specular rim (catches eye nicely on dark wallpapers)
                if fy >= body_top && fy <= body_top + s * 0.02 + 1.0 && d_body < 0.0 {
                    let edge = (1.0 - (fy - body_top) / (s * 0.02 + 1.0)).clamp(0.0, 1.0);
                    blend_pixel(px, [1.0, 1.0, 1.0, cov * edge * if small { 0.24 } else { 0.16 }]);
                }

                // Subtle perimeter stroke for light wallpapers
                if d_body > -s * 0.014 - 0.75 {
                    blend_pixel(px, [0.0, 0.0, 0.0, cov * 0.26]);
                }
            }
        }
    }

    // 2. Interior safe area for composite app icons
    let inner_pad_x = s * if small { 0.09 } else { 0.105 };
    let inner_top = body_top + s * if small { 0.085 } else { 0.09 };
    let inner_bottom = body_bottom - s * if small { 0.075 } else { 0.085 };
    let inner_left = pad_x + inner_pad_x * 0.55;
    let inner_right = s - pad_x - inner_pad_x * 0.55;
    let inner_w = (inner_right - inner_left).max(4.0);
    let inner_h = (inner_bottom - inner_top).max(4.0);

    let place_icon_in_slot = |canvas: &mut image::RgbaImage, opt_img: &Option<image::RgbaImage>, sx: f32, sy: f32, sw: f32, sh: f32| {
        if let Some(app_img) = opt_img {
            let max_w = sw.round().max(1.0) as u32;
            let max_h = sh.round().max(1.0) as u32;
            let fitted = fit_icon_preserve_aspect(app_img, max_w, max_h);
            let ox = (sx + (sw - fitted.width() as f32) * 0.5).round() as i64;
            let oy = (sy + (sh - fitted.height() as f32) * 0.5).round() as i64;
            image::imageops::overlay(canvas, &fitted, ox, oy);
        } else {
            draw_placeholder_tile(canvas, sx, sy, sw, sh, (sw * 0.22).max(1.0), 0.10);
        }
    };

    if app_images.is_empty() {
        // Empty folder: draw 4 subtle faint ghost slots so it feels unmistakably like an app folder
        let gap = (s * if small { 0.05 } else { 0.04 }).max(1.0);
        let cell_w = (inner_w - gap) * 0.5;
        let cell_h = (inner_h - gap) * 0.5;
        let cell_sz = cell_w.min(cell_h);
        let start_x = inner_left + (inner_w - (cell_sz * 2.0 + gap)) * 0.5;
        let start_y = inner_top + (inner_h - (cell_sz * 2.0 + gap)) * 0.5;
        let r = (cell_sz * 0.24).max(1.0);
        for row in 0..2 {
            for col in 0..2 {
                draw_placeholder_tile(
                    &mut img,
                    start_x + col as f32 * (cell_sz + gap),
                    start_y + row as f32 * (cell_sz + gap),
                    cell_sz,
                    cell_sz,
                    r,
                    0.13,
                );
            }
        }
    } else if app_images.len() == 1 {
        // Single app: centered prominently INSIDE the folder frame so it stays clearly a folder
        let side = inner_w.min(inner_h) * 0.78;
        let sx = inner_left + (inner_w - side) * 0.5;
        let sy = inner_top + (inner_h - side) * 0.5;
        place_icon_in_slot(&mut img, &app_images[0], sx, sy, side, side);
    } else if app_images.len() == 2 && !is_3x3 {
        // Two apps: balanced side-by-side horizontally inside the folder body
        let gap = (s * if small { 0.06 } else { 0.055 }).max(1.0);
        let cell_sz = ((inner_w - gap) * 0.5).min(inner_h * 0.78);
        let start_x = inner_left + (inner_w - (cell_sz * 2.0 + gap)) * 0.5;
        let start_y = inner_top + (inner_h - cell_sz) * 0.5;
        place_icon_in_slot(&mut img, &app_images[0], start_x, start_y, cell_sz, cell_sz);
        place_icon_in_slot(&mut img, &app_images[1], start_x + cell_sz + gap, start_y, cell_sz, cell_sz);
    } else if is_3x3 {
        // 3x3 Grid (up to 9 apps)
        let gap = (s * if small { 0.025 } else { 0.032 }).max(0.5);
        let cell_sz = ((inner_w - gap * 2.0) / 3.0).min((inner_h - gap * 2.0) / 3.0);
        let total_w = cell_sz * 3.0 + gap * 2.0;
        let total_h = cell_sz * 3.0 + gap * 2.0;
        let start_x = inner_left + (inner_w - total_w) * 0.5;
        let start_y = inner_top + (inner_h - total_h) * 0.5;
        for (i, slot) in app_images.iter().take(9).enumerate() {
            let col = (i % 3) as f32;
            let row = (i / 3) as f32;
            place_icon_in_slot(
                &mut img,
                slot,
                start_x + col * (cell_sz + gap),
                start_y + row * (cell_sz + gap),
                cell_sz,
                cell_sz,
            );
        }
    } else {
        // 2x2 Grid (3 or 4+ apps)
        let gap = (s * if small { 0.04 } else { 0.045 }).max(1.0);
        let cell_sz = ((inner_w - gap) * 0.5).min((inner_h - gap) * 0.5);
        let total_w = cell_sz * 2.0 + gap;
        let total_h = cell_sz * 2.0 + gap;
        let start_x = inner_left + (inner_w - total_w) * 0.5;
        let start_y = inner_top + (inner_h - total_h) * 0.5;
        for (i, slot) in app_images.iter().take(4).enumerate() {
            let col = (i % 2) as f32;
            let row = (i / 2) as f32;
            place_icon_in_slot(
                &mut img,
                slot,
                start_x + col * (cell_sz + gap),
                start_y + row * (cell_sz + gap),
                cell_sz,
                cell_sz,
            );
        }
    }

    img
}

/// Encode multiple RGBA frames into a single Windows Vista+ multi-resolution `.ico` file
/// using lossless PNG-compressed entries (16, 24, 32, 48, 64, 128, 256px).
pub fn encode_multi_res_ico(frames: &[image::RgbaImage]) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("encode_multi_res_ico: no frames provided".to_string());
    }
    let mut png_blobs: Vec<Vec<u8>> = Vec::with_capacity(frames.len());
    for frame in frames {
        let mut buf = std::io::Cursor::new(Vec::new());
        frame
            .write_to(&mut buf, image::ImageFormat::Png)
            .map_err(|e| format!("PNG encode failed for {}x{}: {}", frame.width(), frame.height(), e))?;
        png_blobs.push(buf.into_inner());
    }

    let count = frames.len() as u16;
    let header_len = 6usize + frames.len() * 16usize;
    let total_len: usize = header_len + png_blobs.iter().map(|b| b.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total_len);

    // ICONDIR header (reserved=0, type=1 icon, count)
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());

    // ICONDIRENTRY table
    let mut offset = header_len as u32;
    for (frame, png) in frames.iter().zip(png_blobs.iter()) {
        let w = if frame.width() >= 256 { 0u8 } else { frame.width() as u8 };
        let h = if frame.height() >= 256 { 0u8 } else { frame.height() as u8 };
        out.push(w); // width
        out.push(h); // height
        out.push(0); // color count
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // color planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes()); // image byte size
        out.extend_from_slice(&offset.to_le_bytes()); // offset from start of file
        offset += png.len() as u32;
    }

    for png in png_blobs {
        out.extend_from_slice(&png);
    }

    Ok(out)
}

/// Generate a crisp multi-resolution Windows `.ico` file for a folder.
pub fn generate_folder_icon_ico(
    app: &AppHandle,
    folder: &crate::models::Folder,
) -> Result<PathBuf, String> {
    let cache_dir = icon_cache_dir(app)?;
    let icon_filename = folder_icon_filename(folder);
    let output_ico = cache_dir.join(&icon_filename);

    if output_ico.exists() {
        return Ok(output_ico);
    }

    let is_3x3 = folder.grid_preview.as_deref() == Some("3x3");
    let max_apps = if is_3x3 { 9 } else { 4 };
    let app_images: Vec<Option<image::RgbaImage>> = folder
        .apps
        .iter()
        .take(max_apps)
        .map(|entry| load_or_extract_app_image(app, entry))
        .collect();

    let frames: Vec<image::RgbaImage> = ICO_SIZES
        .iter()
        .map(|&sz| render_folder_composite_frame(sz, &app_images, is_3x3))
        .collect();

    let ico_bytes = encode_multi_res_ico(&frames)?;

    // Atomic temp-then-rename write so Explorer never reads a half-written .ico file.
    let tmp_path = cache_dir.join(format!("{}.tmp", icon_filename));
    fs::write(&tmp_path, &ico_bytes).map_err(|e| format!("Failed to write temp ico: {}", e))?;
    if let Err(e) = fs::rename(&tmp_path, &output_ico) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to finalize folder ico: {}", e));
    }

    Ok(output_ico)
}

/// Ensure every folder whose icon `.ico` is missing from the cache has it
/// regenerated. Does NOT recreate deleted desktop shortcuts; only refreshes
/// the shell icon notification when a shortcut already exists on disk.
pub fn regenerate_missing_folder_icons(app: &AppHandle, cfg: &crate::models::FoldersConfig) {
    let cache_dir = match icon_cache_dir(app) {
        Ok(d) => d,
        Err(_) => return,
    };
    for folder in cfg.folders.values() {
        let expected = cache_dir.join(folder_icon_filename(folder));
        let needs_regen = !expected.exists();
        if needs_regen {
            if let Err(e) = generate_folder_icon_ico(app, folder) {
                eprintln!(
                    "[DeskFolder] Failed to regenerate missing icon for '{}': {}",
                    folder.name, e
                );
                continue;
            }
        }
        // If the folder's shortcut exists and points to a missing .ico, repair it.
        if let Some(sc_str) = &folder.shortcut_path {
            let sc_path = Path::new(sc_str);
            if sc_path.exists() {
                let icon_missing = crate::shortcut::read_shortcut_icon_path(sc_path)
                    .map(|p| !p.exists())
                    .unwrap_or(needs_regen);
                if icon_missing {
                    let _ = crate::shortcut::create_or_update(app, folder);
                }
            }
        }
    }
}

/// Helper to load cached icon or extract from exe.
fn load_or_extract_image(app: &AppHandle, target_path: &str) -> Result<image::RgbaImage, String> {
    let cache_dir = icon_cache_dir(app)?;
    let key = cache_key(target_path);
    let output_file = cache_dir.join(&key);

    if !output_file.exists() {
        #[cfg(windows)]
        extract_windows_icon(Path::new(target_path), &output_file)?;
    }

    if output_file.exists() {
        let dyn_img = image::open(&output_file).map_err(|e| format!("open png: {}", e))?;
        Ok(dyn_img.to_rgba8())
    } else {
        Err("Icon file not found".to_string())
    }
}

/// Result of inspecting a Windows `.lnk` target path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutTargetResolution {
    /// Shortcut resolved to an existing target path on disk.
    Exists(PathBuf),
    /// Shortcut carries a concrete filesystem path that does not exist on disk.
    Missing(PathBuf),
    /// Shortcut has no standard filesystem path (e.g. shell/advertised item) or could not be read.
    Unresolved,
}

#[cfg(windows)]
pub fn inspect_shortcut_target(lnk_path: &Path) -> ShortcutTargetResolution {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        IPersistFile, STGM,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    struct ComApt {
        initialized: bool,
    }
    impl ComApt {
        fn new() -> Self {
            let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
            Self { initialized }
        }
    }
    impl Drop for ComApt {
        fn drop(&mut self) {
            if self.initialized {
                unsafe { windows::Win32::System::Com::CoUninitialize() };
            }
        }
    }

    unsafe {
        let _guard = ComApt::new();
        if let Ok(shell_link) =
            CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
        {
            if let Ok(persist_file) = shell_link.cast::<IPersistFile>() {
                let wide_null: Vec<u16> =
                    lnk_path.as_os_str().encode_wide().chain(Some(0)).collect();
                if persist_file
                    .Load(PCWSTR::from_raw(wide_null.as_ptr()), STGM(0))
                    .is_ok()
                {
                    let mut path_buf = [0u16; 1024];
                    let mut find_data = std::mem::zeroed();
                    if shell_link.GetPath(&mut path_buf, &mut find_data, 0).is_ok() {
                        let len = path_buf
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(path_buf.len());
                        let target_str = String::from_utf16_lossy(&path_buf[..len])
                            .trim()
                            .to_string();
                        if target_str.is_empty() || target_str.contains('%') {
                            return ShortcutTargetResolution::Unresolved;
                        }
                        let p = PathBuf::from(&target_str);
                        if p.exists() {
                            return ShortcutTargetResolution::Exists(p);
                        }
                        return ShortcutTargetResolution::Missing(p);
                    }
                }
            }
        }
    }
    ShortcutTargetResolution::Unresolved
}

#[cfg(not(windows))]
pub fn inspect_shortcut_target(_lnk_path: &Path) -> ShortcutTargetResolution {
    ShortcutTargetResolution::Unresolved
}

#[cfg(windows)]
pub fn resolve_shortcut_target(lnk_path: &Path) -> Option<PathBuf> {
    match inspect_shortcut_target(lnk_path) {
        ShortcutTargetResolution::Exists(p) => Some(p),
        _ => None,
    }
}

#[cfg(windows)]
fn extract_windows_icon(target: &Path, output_png: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, SelectObject,
        BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, HGDIOBJ, RGBQUAD,
    };
    use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};

    let resolved_target = if target.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("lnk")).unwrap_or(false) {
        resolve_shortcut_target(target).unwrap_or_else(|| target.to_path_buf())
    } else {
        target.to_path_buf()
    };

    let wide_vec: Vec<u16> = resolved_target.as_os_str().encode_wide().collect();
    let wide_null: Vec<u16> = resolved_target.as_os_str().encode_wide().chain(Some(0)).collect();

    unsafe {
        let mut hicons = [HICON::default(); 1];
        let mut icon_ids = [0u32; 1];
        let mut extracted = 0u32;

        // PrivateExtractIconsW accepts a MAX_PATH (260-char) buffer; skip directly
        // to SHGetFileInfoW when the target exceeds MAX_PATH so we never pass a
        // truncated path.
        if wide_vec.len() < 260 {
            let mut wide_buf = [0u16; 260];
            wide_buf[..wide_vec.len()].copy_from_slice(&wide_vec);

            // 1. Try extracting ultra-high-resolution 256x256 icon first
            extracted = PrivateExtractIconsW(
                &wide_buf,
                0,
                256,
                256,
                Some(&mut hicons[..]),
                Some(icon_ids.as_mut_ptr()),
                1,
            );

            // 2. Fallback to 128x128
            if extracted == 0 || hicons[0].is_invalid() {
                extracted = PrivateExtractIconsW(
                    &wide_buf,
                    0,
                    128,
                    128,
                    Some(&mut hicons[..]),
                    Some(icon_ids.as_mut_ptr()),
                    1,
                );
            }

            // 3. Fallback to 64x64
            if extracted == 0 || hicons[0].is_invalid() {
                extracted = PrivateExtractIconsW(
                    &wide_buf,
                    0,
                    64,
                    64,
                    Some(&mut hicons[..]),
                    Some(icon_ids.as_mut_ptr()),
                    1,
                );
            }
        }

        let hicon: HICON = if extracted > 0 && !hicons[0].is_invalid() {
            hicons[0]
        } else {
            let mut sfi = SHFILEINFOW::default();
            let res = SHGetFileInfoW(
                PCWSTR::from_raw(wide_null.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut sfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );

            if res == 0 || sfi.hIcon.is_invalid() {
                return Err("Failed to extract icon from target".to_string());
            }
            sfi.hIcon
        };

        let mut icon_info = ICONINFO::default();
        if GetIconInfo(hicon, &mut icon_info).is_err() {
            let _ = DestroyIcon(hicon);
            return Err("GetIconInfo failed".to_string());
        }

        let hbm_color = icon_info.hbmColor;
        let hbm_mask = icon_info.hbmMask;

        if hbm_color.is_invalid() {
            if !hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
            }
            let _ = DestroyIcon(hicon);
            return Err("Icon has no color bitmap".to_string());
        }

        let mut bm = BITMAP::default();
        let get_obj_res = GetObjectW(
            HGDIOBJ(hbm_color.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        );

        if get_obj_res == 0 {
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            if !hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
            }
            let _ = DestroyIcon(hicon);
            return Err("GetObjectW failed on color bitmap".to_string());
        }

        let width = bm.bmWidth;
        let height = bm.bmHeight;

        // Guard absurd dims from crafted icons before any i32 arithmetic or
        // allocation (real icons are <= 256px; cap generously at 1024).
        if width <= 0 || height <= 0 || width > 1024 || height > 1024 {
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            if !hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
            }
            let _ = DestroyIcon(hicon);
            return Err("Invalid icon dimensions".to_string());
        }
        let pixel_count = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| "Icon dimensions overflow".to_string())?;

        let hdc_screen = HDC(std::ptr::null_mut());
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            if !hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
            }
            let _ = DestroyIcon(hicon);
            return Err("CreateCompatibleDC failed".to_string());
        }

        let old_obj = SelectObject(hdc_mem, HGDIOBJ(hbm_color.0));
        if old_obj.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            if !hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
            }
            let _ = DestroyIcon(hicon);
            return Err("SelectObject failed on memory DC".to_string());
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut raw_pixels: Vec<u8> = vec![0; pixel_count];
        let get_di_res = GetDIBits(
            hdc_mem,
            hbm_color,
            0,
            height as u32,
            Some(raw_pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        if get_di_res == 0 {
            SelectObject(hdc_mem, old_obj);
            let _ = DeleteDC(hdc_mem);
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            if !hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
            }
            let _ = DestroyIcon(hicon);
            return Err("GetDIBits failed to read pixel data".to_string());
        }

        // Convert BGRA to RGBA
        let mut rgba_pixels: Vec<u8> = vec![0; pixel_count];
        let mut has_alpha = false;
        for i in (0..raw_pixels.len()).step_by(4) {
            let b = raw_pixels[i];
            let g = raw_pixels[i + 1];
            let r = raw_pixels[i + 2];
            let a = raw_pixels[i + 3];

            if a > 0 {
                has_alpha = true;
            }

            rgba_pixels[i] = r;
            rgba_pixels[i + 1] = g;
            rgba_pixels[i + 2] = b;
            rgba_pixels[i + 3] = a;
        }

        // If alpha channel is all zeros, use 1-bit mask to compute transparency.
        // NOTE: a 1bpp DIB_RGB_COLORS read REQUIRES a 2-entry palette; without
        // it GetDIBits fails and every icon falls back to fully opaque
        // (square boxes instead of transparency). BITMAPINFO only embeds one
        // RGBQUAD, so the palette lives in an oversized backing buffer.
        if !has_alpha {
            if !hbm_mask.is_invalid() {
                let header_size = std::mem::size_of::<BITMAPINFOHEADER>();
                let quad_size = std::mem::size_of::<RGBQUAD>();
                let mut mask_bmi_buf = vec![0u8; header_size + 2 * quad_size];
                let mask_bmi = mask_bmi_buf.as_mut_ptr() as *mut BITMAPINFO;
                (*mask_bmi).bmiHeader.biSize = header_size as u32;
                (*mask_bmi).bmiHeader.biWidth = width;
                (*mask_bmi).bmiHeader.biHeight = -height;
                (*mask_bmi).bmiHeader.biPlanes = 1;
                (*mask_bmi).bmiHeader.biBitCount = 1;
                (*mask_bmi).bmiHeader.biCompression = BI_RGB.0;
                let palette = mask_bmi_buf.as_mut_ptr().add(header_size) as *mut RGBQUAD;
                // Index 0 = black, index 1 = white (mask bit 1 = transparent).
                *palette = RGBQUAD {
                    rgbBlue: 0,
                    rgbGreen: 0,
                    rgbRed: 0,
                    rgbReserved: 0,
                };
                *palette.add(1) = RGBQUAD {
                    rgbBlue: 255,
                    rgbGreen: 255,
                    rgbRed: 255,
                    rgbReserved: 0,
                };
                let mask_row_bytes = ((width + 31) / 32) * 4;
                let mask_len = match (mask_row_bytes as usize).checked_mul(height as usize) {
                    Some(len) => len,
                    None => {
                        SelectObject(hdc_mem, old_obj);
                        let _ = DeleteDC(hdc_mem);
                        let _ = DeleteObject(HGDIOBJ(hbm_color.0));
                        let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
                        let _ = DestroyIcon(hicon);
                        return Err("Icon mask dimensions overflow".to_string());
                    }
                };
                let mut mask_pixels = vec![0u8; mask_len];
                let mask_res = GetDIBits(
                    hdc_mem,
                    hbm_mask,
                    0,
                    height as u32,
                    Some(mask_pixels.as_mut_ptr() as *mut _),
                    &mut *mask_bmi,
                    DIB_RGB_COLORS,
                );
                // Keep the buffer alive across the call.
                std::mem::drop(mask_bmi_buf);
                if mask_res > 0 {
                    for y in 0..height {
                        for x in 0..width {
                            let mask_byte_idx = (y * mask_row_bytes + x / 8) as usize;
                            let bit_idx = 7 - (x % 8);
                            let is_transparent = ((mask_pixels[mask_byte_idx] >> bit_idx) & 1) == 1;
                            let px_idx = ((y * width + x) * 4) as usize;
                            rgba_pixels[px_idx + 3] = if is_transparent { 0 } else { 255 };
                        }
                    }
                } else {
                    for i in (0..rgba_pixels.len()).step_by(4) {
                        rgba_pixels[i + 3] = 255;
                    }
                }
            } else {
                for i in (0..rgba_pixels.len()).step_by(4) {
                    rgba_pixels[i + 3] = 255;
                }
            }
        }

        // Cleanup Win32 objects
        SelectObject(hdc_mem, old_obj);
        let _ = DeleteDC(hdc_mem);
        let _ = DeleteObject(HGDIOBJ(hbm_color.0));
        if !hbm_mask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
        }
        let _ = DestroyIcon(hicon);

        // Save as PNG
        let img = image::RgbaImage::from_raw(width as u32, height as u32, rgba_pixels)
            .ok_or_else(|| "Failed to construct RGBA image buffer".to_string())?;

        img.save_with_format(output_png, image::ImageFormat::Png)
            .map_err(|e| format!("Failed to save icon PNG: {}", e))?;

        Ok(())
    }
}
