// ============================================================
// DeskFolder — Monitor Work Area, DPI & Layout Positioning Engine
// ============================================================
//
// Single authoritative Rust side of the shared geometry contract
// (mirrored in `src/lib/popoverPreview.ts`).
//
// Coordinate contract:
//   - All `LayoutDimensions` fields are in LOGICAL pixels (CSS px).
//   - All `Rect`, `MonitorInfo`, cursor, anchor, and `OverlayBounds`
//     fields are in Win32 PHYSICAL screen pixels (virtual desktop coords,
//     which may be negative on secondary monitors left/above primary).
//   - Conversion happens exactly once: `physical = (logical * dpi_scale).round()`.

use serde::{Deserialize, Serialize};

// Shared Quiet Fluent geometry constants (logical px) — keep in sync with src/lib/popoverPreview.ts
pub const SURFACE_PAD_X: f64 = 12.0;
pub const SURFACE_PAD_Y: f64 = 10.0;
pub const GRID_GAP_X: f64 = 6.0;
pub const GRID_GAP_Y: f64 = 6.0;
pub const CELL_W: f64 = 76.0;
pub const CELL_H_WITH_LABEL: f64 = 76.0;
pub const CELL_H_NO_LABEL: f64 = 54.0;
pub const HEADER_H: f64 = 34.0;
pub const SEARCH_H: f64 = 36.0;
pub const EDIT_BAR_H: f64 = 34.0;
pub const EMPTY_CARD_W: f64 = 248.0;
pub const EMPTY_CONTENT_H: f64 = 124.0;
pub const MIN_CARD_W: f64 = 196.0;
pub const SHADOW_PAD: f64 = 0.0;
pub const SEARCH_AUTO_THRESHOLD: usize = 9;
pub const WORK_AREA_MARGIN_LOGICAL: f64 = 10.0;
pub const TASKBAR_GAP_LOGICAL: f64 = 8.0;

// Compact taskbar flyout geometry constants (logical px) — keep in sync with src/lib/popoverPreview.ts.
// Desktop constants above remain completely unchanged.
pub const TB_SURFACE_PAD_X: f64 = 10.0;
pub const TB_SURFACE_PAD_Y: f64 = 8.0;
pub const TB_GRID_GAP: f64 = 6.0;
pub const TB_CELL_W_WITH_LABEL: f64 = 64.0;
pub const TB_CELL_W_NO_LABEL: f64 = 48.0;
pub const TB_CELL_H_WITH_LABEL: f64 = 66.0;
pub const TB_CELL_H_NO_LABEL: f64 = 46.0;
pub const TB_HEADER_H: f64 = 30.0;
pub const TB_SEARCH_H: f64 = 32.0;
pub const TB_EDIT_BAR_H: f64 = 30.0;
pub const TB_EMPTY_CARD_W: f64 = 220.0;
pub const TB_EMPTY_CONTENT_H: f64 = 112.0;
pub const TB_MIN_CARD_W: f64 = 168.0;

/// Presentation density for the floating folder (desktop = Default, taskbar = Compact).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum LayoutDensity {
    Default,
    Compact,
}

impl LayoutDensity {
    pub fn as_str(self) -> &'static str {
        match self {
            LayoutDensity::Default => "default",
            LayoutDensity::Compact => "compact",
        }
    }
}

/// Origin of a folder activation request.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ActivationSource {
    Desktop,
    Taskbar,
    Unknown,
}

/// Which edge of its monitor a Windows taskbar occupies.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum TaskbarEdge {
    Bottom,
    Top,
    Left,
    Right,
}

/// Captured Windows taskbar geometry at the moment of activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskbarContext {
    pub taskbar_rect: Rect,
    pub edge: TaskbarEdge,
    /// Exact pinned taskbar button rect when exposed by Windows accessibility.
    pub button_rect: Option<Rect>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LayoutOptions {
    pub app_count: usize,
    pub configured_columns: usize,
    pub show_header: bool,
    pub show_labels: bool,
    pub search_visible: bool,
    pub edit_mode: bool,
    /// Available monitor work-area height in logical pixels (optional cap).
    pub max_height_logical: Option<f64>,
    /// Available monitor work-area width in logical pixels (optional cap).
    pub max_width_logical: Option<f64>,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            app_count: 0,
            configured_columns: 4,
            show_header: true,
            show_labels: true,
            search_visible: false,
            edit_mode: false,
            max_height_logical: None,
            max_width_logical: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LayoutDimensions {
    pub cols: usize,
    pub rows: usize,
    pub card_width: f64,
    pub card_height: f64,
    pub width: f64,
    pub height: f64,
    /// Transparent outer padding on every side for soft elevation shadow (logical px).
    #[serde(default)]
    pub shadow_pad: f64,
    /// Maximum scrollable height for the app grid region (logical px).
    #[serde(default)]
    pub max_grid_height: f64,
    /// Whether the grid content exceeds `max_grid_height` and needs scrolling.
    #[serde(default)]
    pub scrollable: bool,
    /// Whether the search input bar is allocated vertical height.
    #[serde(default)]
    pub search_visible: bool,
}

/// Clamp configured column count into supported range `[3, 6]`.
pub fn clamp_configured_cols(cols: usize) -> usize {
    cols.clamp(3, 6)
}

/// Compute effective columns for rendering a folder grid.
/// Preserves configured column counts while collapsing unused trailing columns
/// for very small folders (1–3 apps).
pub fn compute_effective_cols(app_count: usize, configured_columns: usize) -> usize {
    let max_cols = clamp_configured_cols(configured_columns);
    if app_count == 0 {
        return max_cols;
    }
    app_count.min(max_cols).max(1)
}

/// Compute outer window width and height from full folder customization options.
pub fn compute_layout_for_options(opts: LayoutOptions) -> LayoutDimensions {
    let max_cols = clamp_configured_cols(opts.configured_columns);
    let cols = compute_effective_cols(opts.app_count, max_cols);
    let rows = if opts.app_count == 0 {
        0
    } else {
        opts.app_count.div_ceil(cols)
    };

    let cell_h = if opts.show_labels {
        CELL_H_WITH_LABEL
    } else {
        CELL_H_NO_LABEL
    };

    let search_visible = opts.search_visible || opts.app_count >= SEARCH_AUTO_THRESHOLD;
    let header_h = if opts.show_header { HEADER_H } else { 0.0 };
    let search_h = if search_visible && opts.app_count > 0 {
        SEARCH_H
    } else {
        0.0
    };
    let edit_h = if opts.edit_mode { EDIT_BAR_H } else { 0.0 };
    // When header is hidden, reserve a tiny top pad so icons breathe nicely.
    let top_pad = if opts.show_header { 2.0 } else { SURFACE_PAD_Y };
    let bottom_pad = SURFACE_PAD_Y;

    let mut card_width = if opts.app_count == 0 {
        EMPTY_CARD_W
    } else {
        let grid_w = (cols as f64) * CELL_W + ((cols.saturating_sub(1)) as f64) * GRID_GAP_X;
        (grid_w + SURFACE_PAD_X * 2.0).max(MIN_CARD_W)
    };

    if let Some(max_w) = opts.max_width_logical {
        let allowed = (max_w - SHADOW_PAD * 2.0 - WORK_AREA_MARGIN_LOGICAL * 2.0).max(MIN_CARD_W);
        if card_width > allowed {
            card_width = allowed;
        }
    }

    let full_grid_h = if opts.app_count == 0 {
        EMPTY_CONTENT_H
    } else {
        (rows as f64) * cell_h + ((rows.saturating_sub(1)) as f64) * GRID_GAP_Y
    };

    let chrome_h = header_h + search_h + edit_h + top_pad + bottom_pad + 2.0; // +2px for 1px top/bottom card border

    let max_card_h = opts
        .max_height_logical
        .map(|mh| (mh - SHADOW_PAD * 2.0 - WORK_AREA_MARGIN_LOGICAL * 2.0).max(160.0))
        .unwrap_or(520.0);

    let max_grid_height = (max_card_h - chrome_h).max(cell_h);
    let scrollable = full_grid_h > max_grid_height + 0.5;
    let effective_grid_h = if scrollable {
        max_grid_height
    } else {
        full_grid_h
    };

    let card_height = chrome_h + effective_grid_h;
    let width = card_width + SHADOW_PAD * 2.0;
    let height = card_height + SHADOW_PAD * 2.0;

    LayoutDimensions {
        cols,
        rows,
        card_width,
        card_height,
        width,
        height,
        shadow_pad: SHADOW_PAD,
        max_grid_height,
        scrollable,
        search_visible: search_visible && opts.app_count > 0,
    }
}

/// Convenience helper retained for legacy callers / unit tests.
pub fn compute_layout(app_count: usize) -> LayoutDimensions {
    compute_layout_for_options(LayoutOptions {
        app_count,
        configured_columns: 4,
        show_header: true,
        show_labels: true,
        search_visible: false,
        edit_mode: false,
        max_height_logical: None,
        max_width_logical: None,
    })
}

/// Compute outer window width and height using either Desktop (`Default`) or
/// Taskbar (`Compact`) presentation density metrics.
pub fn compute_layout_for_density(opts: LayoutOptions, density: LayoutDensity) -> LayoutDimensions {
    if density == LayoutDensity::Default {
        return compute_layout_for_options(opts);
    }

    let max_cols = clamp_configured_cols(opts.configured_columns);
    let cols = compute_effective_cols(opts.app_count, max_cols);
    let rows = if opts.app_count == 0 {
        0
    } else {
        opts.app_count.div_ceil(cols)
    };

    let cell_w = if opts.show_labels {
        TB_CELL_W_WITH_LABEL
    } else {
        TB_CELL_W_NO_LABEL
    };
    let cell_h = if opts.show_labels {
        TB_CELL_H_WITH_LABEL
    } else {
        TB_CELL_H_NO_LABEL
    };

    let search_visible = opts.search_visible || opts.app_count >= SEARCH_AUTO_THRESHOLD;
    let header_h = if opts.show_header { TB_HEADER_H } else { 0.0 };
    let search_h = if search_visible && opts.app_count > 0 {
        TB_SEARCH_H
    } else {
        0.0
    };
    let edit_h = if opts.edit_mode { TB_EDIT_BAR_H } else { 0.0 };
    let top_pad = if opts.show_header { 2.0 } else { TB_SURFACE_PAD_Y };
    let bottom_pad = TB_SURFACE_PAD_Y;

    let mut card_width = if opts.app_count == 0 {
        TB_EMPTY_CARD_W
    } else {
        let grid_w = (cols as f64) * cell_w + ((cols.saturating_sub(1)) as f64) * TB_GRID_GAP;
        (grid_w + TB_SURFACE_PAD_X * 2.0).max(TB_MIN_CARD_W)
    };

    if let Some(max_w) = opts.max_width_logical {
        let allowed = (max_w - SHADOW_PAD * 2.0 - WORK_AREA_MARGIN_LOGICAL * 2.0).max(TB_MIN_CARD_W);
        if card_width > allowed {
            card_width = allowed;
        }
    }

    let full_grid_h = if opts.app_count == 0 {
        TB_EMPTY_CONTENT_H
    } else {
        (rows as f64) * cell_h + ((rows.saturating_sub(1)) as f64) * TB_GRID_GAP
    };

    let chrome_h = header_h + search_h + edit_h + top_pad + bottom_pad + 2.0;

    let max_card_h = opts
        .max_height_logical
        .map(|mh| (mh - SHADOW_PAD * 2.0 - WORK_AREA_MARGIN_LOGICAL * 2.0).max(140.0))
        .unwrap_or(440.0);

    let max_grid_height = (max_card_h - chrome_h).max(cell_h);
    let scrollable = full_grid_h > max_grid_height + 0.5;
    let effective_grid_h = if scrollable {
        max_grid_height
    } else {
        full_grid_h
    };

    let card_height = chrome_h + effective_grid_h;
    let width = card_width + SHADOW_PAD * 2.0;
    let height = card_height + SHADOW_PAD * 2.0;

    LayoutDimensions {
        cols,
        rows,
        card_width,
        card_height,
        width,
        height,
        shadow_pad: SHADOW_PAD,
        max_grid_height,
        scrollable,
        search_visible: search_visible && opts.app_count > 0,
    }
}

/// Compute layout for a `Folder` using its saved customization preferences and density.
pub fn compute_folder_layout_with_density(
    folder: &crate::models::Folder,
    monitor: MonitorInfo,
    search_visible: bool,
    edit_mode: bool,
    density: LayoutDensity,
) -> LayoutDimensions {
    let scale = if monitor.dpi_scale > 0.0 {
        monitor.dpi_scale
    } else {
        1.0
    };
    let max_width_logical = (monitor.work_area.width() as f64) / scale;
    let max_height_logical = (monitor.work_area.height() as f64) / scale;

    compute_layout_for_density(
        LayoutOptions {
            app_count: folder.apps.len(),
            configured_columns: folder.columns.unwrap_or(4) as usize,
            show_header: folder.show_header.unwrap_or(true),
            show_labels: folder.show_labels.unwrap_or(true),
            search_visible,
            edit_mode,
            max_height_logical: Some(max_height_logical),
            max_width_logical: Some(max_width_logical),
        },
        density,
    )
}

/// Compute layout for a `Folder` using its saved customization preferences
/// constrained to the active monitor's logical work area (desktop density).
pub fn compute_folder_layout(
    folder: &crate::models::Folder,
    monitor: MonitorInfo,
    search_visible: bool,
    edit_mode: bool,
) -> LayoutDimensions {
    compute_folder_layout_with_density(
        folder,
        monitor,
        search_visible,
        edit_mode,
        LayoutDensity::Default,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn center(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }

    pub fn intersection_area(&self, other: &Rect) -> i64 {
        let ix = (self.right.min(other.right) - self.left.max(other.left)).max(0) as i64;
        let iy = (self.bottom.min(other.bottom) - self.top.max(other.top)).max(0) as i64;
        ix * iy
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorInfo {
    pub monitor_rect: Rect,
    pub work_area: Rect,
    pub dpi_scale: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct OverlayBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Which side of the desktop shortcut icon the floating folder was placed on.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum PlacementDirection {
    Below,
    Above,
    Right,
    Left,
    Clamped,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacementResult {
    pub bounds: OverlayBounds,
    pub direction: PlacementDirection,
}

/// Get the global cursor position in physical screen coordinates.
#[cfg(windows)]
pub fn get_cursor_pos() -> Result<(i32, i32), String> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut point = POINT { x: 0, y: 0 };
    unsafe {
        let ok = GetCursorPos(&mut point);
        if ok.is_err() {
            return Err("GetCursorPos failed".into());
        }
    }
    Ok((point.x, point.y))
}

#[cfg(not(windows))]
pub fn get_cursor_pos() -> Result<(i32, i32), String> {
    Ok((500, 500))
}

/// Query the monitor and work area containing the given physical screen point.
#[cfg(windows)]
pub fn get_monitor_at_point(x: i32, y: i32) -> Result<MonitorInfo, String> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    let pt = POINT { x, y };
    unsafe {
        let hmonitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if hmonitor.is_invalid() {
            return Err("MonitorFromPoint returned null".into());
        }

        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };

        if !GetMonitorInfoW(hmonitor, &mut mi).as_bool() {
            return Err("GetMonitorInfoW failed".into());
        }

        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let _ = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let dpi_scale = (dpi_x as f64) / 96.0;

        Ok(MonitorInfo {
            monitor_rect: Rect {
                left: mi.rcMonitor.left,
                top: mi.rcMonitor.top,
                right: mi.rcMonitor.right,
                bottom: mi.rcMonitor.bottom,
            },
            work_area: Rect {
                left: mi.rcWork.left,
                top: mi.rcWork.top,
                right: mi.rcWork.right,
                bottom: mi.rcWork.bottom,
            },
            dpi_scale: if dpi_scale > 0.0 { dpi_scale } else { 1.0 },
        })
    }
}

#[cfg(not(windows))]
pub fn get_monitor_at_point(_x: i32, _y: i32) -> Result<MonitorInfo, String> {
    Ok(MonitorInfo {
        monitor_rect: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        work_area: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        },
        dpi_scale: 1.0,
    })
}

/// Convert logical size to physical pixels clamped to at least 1x1.
#[inline]
pub fn logical_to_physical(logical: f64, dpi_scale: f64) -> i32 {
    let scale = if dpi_scale > 0.0 { dpi_scale } else { 1.0 };
    (logical * scale).round() as i32
}

/// Intelligent shortcut-relative placement across Below -> Above -> Right -> Left.
/// Avoids covering `anchor_rect` whenever space permits and strictly clamps the
/// visible card area inside `monitor.work_area`.
pub fn calculate_placement_for_rect(
    anchor_rect: Rect,
    layout: LayoutDimensions,
    monitor: MonitorInfo,
) -> PlacementResult {
    let scale = if monitor.dpi_scale > 0.0 {
        monitor.dpi_scale
    } else {
        1.0
    };
    let shadow_px = logical_to_physical(layout.shadow_pad, scale).max(0);
    let win_w = logical_to_physical(layout.width, scale).max(1);
    let win_h = logical_to_physical(layout.height, scale).max(1);
    let card_w = (win_w - shadow_px * 2).max(1);
    let card_h = (win_h - shadow_px * 2).max(1);
    let margin = logical_to_physical(WORK_AREA_MARGIN_LOGICAL, scale).max(0);
    let gap = logical_to_physical(6.0, scale).max(0);

    let work = monitor.work_area;
    let min_card_x = work.left + margin;
    let max_card_x = (work.right - card_w - margin).max(min_card_x);
    let min_card_y = work.top + margin;
    let max_card_y = (work.bottom - card_h - margin).max(min_card_y);

    let (acx, acy) = anchor_rect.center();

    // Candidate positions for the VISIBLE card rect (excluding transparent shadow padding).
    let candidates: [(PlacementDirection, i32, i32); 4] = [
        // 1. Below shortcut (centered horizontally)
        (
            PlacementDirection::Below,
            (acx - card_w / 2).clamp(min_card_x, max_card_x),
            anchor_rect.bottom + gap,
        ),
        // 2. Above shortcut (centered horizontally)
        (
            PlacementDirection::Above,
            (acx - card_w / 2).clamp(min_card_x, max_card_x),
            anchor_rect.top - gap - card_h,
        ),
        // 3. Right of shortcut (centered vertically)
        (
            PlacementDirection::Right,
            anchor_rect.right + gap,
            (acy - card_h / 2).clamp(min_card_y, max_card_y),
        ),
        // 4. Left of shortcut (centered vertically)
        (
            PlacementDirection::Left,
            anchor_rect.left - gap - card_w,
            (acy - card_h / 2).clamp(min_card_y, max_card_y),
        ),
    ];

    // Pick first candidate whose visible card sits strictly inside work area margins without overlapping the icon.
    for (dir, cx, cy) in candidates {
        let card_rect = Rect {
            left: cx,
            top: cy,
            right: cx + card_w,
            bottom: cy + card_h,
        };
        let fits_work = card_rect.left >= min_card_x
            && card_rect.right <= work.right - margin
            && card_rect.top >= min_card_y
            && card_rect.bottom <= work.bottom - margin;
        if fits_work && card_rect.intersection_area(&anchor_rect) == 0 {
            return PlacementResult {
                bounds: OverlayBounds {
                    x: cx - shadow_px,
                    y: cy - shadow_px,
                    width: win_w as u32,
                    height: win_h as u32,
                },
                direction: dir,
            };
        }
    }

    // Fallback: clamp all candidates and pick minimum overlap with anchor_rect (preferring earlier order on tie).
    let mut best: Option<(i64, PlacementDirection, i32, i32)> = None;
    for (dir, cx, cy) in candidates {
        let clamped_x = cx.clamp(min_card_x, max_card_x);
        let clamped_y = cy.clamp(min_card_y, max_card_y);
        let card_rect = Rect {
            left: clamped_x,
            top: clamped_y,
            right: clamped_x + card_w,
            bottom: clamped_y + card_h,
        };
        let overlap = card_rect.intersection_area(&anchor_rect);
        if best.map(|(b_ov, _, _, _)| overlap < b_ov).unwrap_or(true) {
            best = Some((overlap, dir, clamped_x, clamped_y));
        }
    }

    let (_, _, fx, fy) = best.unwrap_or((0, PlacementDirection::Clamped, min_card_x, min_card_y));
    PlacementResult {
        bounds: OverlayBounds {
            x: fx - shadow_px,
            y: fy - shadow_px,
            width: win_w as u32,
            height: win_h as u32,
        },
        direction: PlacementDirection::Clamped,
    }
}

/// Calculate clamped popup bounds around a cursor point (when no exact desktop icon rect is known).
pub fn calculate_clamped_bounds(
    cursor_x: i32,
    cursor_y: i32,
    layout: LayoutDimensions,
    monitor: MonitorInfo,
) -> OverlayBounds {
    let scale = if monitor.dpi_scale > 0.0 {
        monitor.dpi_scale
    } else {
        1.0
    };
    let half_w = logical_to_physical(24.0, scale);
    let half_h = logical_to_physical(30.0, scale);
    let anchor = Rect {
        left: cursor_x - half_w,
        top: cursor_y - half_h,
        right: cursor_x + half_w,
        bottom: cursor_y + half_h,
    };
    calculate_placement_for_rect(anchor, layout, monitor).bounds
}

/// Compute target overlay bounds anchored to an optional desktop icon rect or cursor point.
pub fn compute_bounds_for_anchor(
    anchor_point: (i32, i32),
    anchor_rect: Option<Rect>,
    folder: &crate::models::Folder,
    search_visible: bool,
    edit_mode: bool,
) -> Result<(LayoutDimensions, OverlayBounds), String> {
    let (cx, cy) = anchor_rect.map(|r| r.center()).unwrap_or(anchor_point);
    let monitor = get_monitor_at_point(cx, cy)?;
    let layout = compute_folder_layout(folder, monitor, search_visible, edit_mode);
    let bounds = match anchor_rect {
        Some(rect) => calculate_placement_for_rect(rect, layout, monitor).bounds,
        None => calculate_clamped_bounds(anchor_point.0, anchor_point.1, layout, monitor),
    };
    Ok((layout, bounds))
}

/// Helper: compute full target overlay bounds from cursor and app count.
pub fn compute_target_overlay_bounds(app_count: usize) -> Result<OverlayBounds, String> {
    let (cx, cy) = get_cursor_pos()?;
    let monitor = get_monitor_at_point(cx, cy)?;
    let layout = compute_layout(app_count);
    Ok(calculate_clamped_bounds(cx, cy, layout, monitor))
}

/// Infer which monitor edge a taskbar occupies from its physical bounding rect.
pub fn infer_taskbar_edge(taskbar_rect: Rect, monitor_rect: Rect) -> TaskbarEdge {
    let (_, tcy) = taskbar_rect.center();
    let (tcx, _) = taskbar_rect.center();
    let (mcx, mcy) = monitor_rect.center();
    if taskbar_rect.width() >= taskbar_rect.height() {
        if tcy >= mcy {
            TaskbarEdge::Bottom
        } else {
            TaskbarEdge::Top
        }
    } else if tcx >= mcx {
        TaskbarEdge::Right
    } else {
        TaskbarEdge::Left
    }
}

/// Position a floating folder like a native Windows taskbar flyout relative to
/// its taskbar edge and pinned icon (or captured activation point fallback).
/// Supports bottom/top/left/right taskbars, mixed DPI, multi-monitor negative
/// coordinates, and auto-hide taskbars where `work_area == monitor_rect`.
pub fn calculate_taskbar_placement(
    anchor_point: (i32, i32),
    taskbar: TaskbarContext,
    layout: LayoutDimensions,
    monitor: MonitorInfo,
) -> OverlayBounds {
    let scale = if monitor.dpi_scale > 0.0 {
        monitor.dpi_scale
    } else {
        1.0
    };
    let shadow_px = logical_to_physical(layout.shadow_pad, scale).max(0);
    let win_w = logical_to_physical(layout.width, scale).max(1);
    let win_h = logical_to_physical(layout.height, scale).max(1);
    let card_w = (win_w - shadow_px * 2).max(1);
    let card_h = (win_h - shadow_px * 2).max(1);
    let gap = logical_to_physical(TASKBAR_GAP_LOGICAL, scale).max(0);
    let margin = logical_to_physical(WORK_AREA_MARGIN_LOGICAL, scale).max(0);

    let (ax, ay) = taskbar.button_rect.map(|r| r.center()).unwrap_or(anchor_point);

    let work = monitor.work_area;
    let mon = monitor.monitor_rect;
    let min_x = work.left + margin;
    let max_x = (work.right - card_w - margin).max(min_x);
    let min_y = work.top + margin;
    let max_y = (work.bottom - card_h - margin).max(min_y);

    let mon_min_x = mon.left + margin;
    let mon_max_x = (mon.right - card_w - margin).max(mon_min_x);
    let mon_min_y = mon.top + margin;
    let mon_max_y = (mon.bottom - card_h - margin).max(mon_min_y);

    let (card_x, card_y) = match taskbar.edge {
        TaskbarEdge::Bottom => {
            let x = (ax - card_w / 2).clamp(min_x, max_x);
            let y = (taskbar.taskbar_rect.top - gap - card_h).clamp(mon_min_y, mon_max_y);
            (x, y)
        }
        TaskbarEdge::Top => {
            let x = (ax - card_w / 2).clamp(min_x, max_x);
            let y = (taskbar.taskbar_rect.bottom + gap).clamp(mon_min_y, mon_max_y);
            (x, y)
        }
        TaskbarEdge::Left => {
            let x = (taskbar.taskbar_rect.right + gap).clamp(mon_min_x, mon_max_x);
            let y = (ay - card_h / 2).clamp(min_y, max_y);
            (x, y)
        }
        TaskbarEdge::Right => {
            let x = (taskbar.taskbar_rect.left - gap - card_w).clamp(mon_min_x, mon_max_x);
            let y = (ay - card_h / 2).clamp(min_y, max_y);
            (x, y)
        }
    };

    OverlayBounds {
        x: card_x - shadow_px,
        y: card_y - shadow_px,
        width: win_w as u32,
        height: win_h as u32,
    }
}

/// Compute layout and native flyout bounds for a taskbar-activated folder.
/// Uses the monitor containing the taskbar button (or taskbar rect center) so
/// mixed DPI and multi-monitor placements stay crisp and clamped properly.
pub fn compute_bounds_for_taskbar(
    anchor_point: (i32, i32),
    taskbar: TaskbarContext,
    folder: &crate::models::Folder,
    search_visible: bool,
    edit_mode: bool,
) -> Result<(LayoutDimensions, OverlayBounds), String> {
    let probe = taskbar
        .button_rect
        .map(|r| r.center())
        .unwrap_or(anchor_point);
    let monitor = get_monitor_at_point(probe.0, probe.1)?;
    let layout = compute_folder_layout_with_density(
        folder,
        monitor,
        search_visible,
        edit_mode,
        LayoutDensity::Compact,
    );
    let bounds = calculate_taskbar_placement(anchor_point, taskbar, layout, monitor);
    Ok((layout, bounds))
}

/// Compute clamped bounds strictly around `anchor_point` when neither desktop
/// icon bounds nor taskbar context is known (never jumps to a desktop shortcut).
pub fn compute_bounds_for_point_only(
    anchor_point: (i32, i32),
    folder: &crate::models::Folder,
    search_visible: bool,
    edit_mode: bool,
) -> Result<(LayoutDimensions, OverlayBounds), String> {
    let monitor = get_monitor_at_point(anchor_point.0, anchor_point.1)?;
    let layout = compute_folder_layout(folder, monitor, search_visible, edit_mode);
    let bounds = calculate_clamped_bounds(anchor_point.0, anchor_point.1, layout, monitor);
    Ok((layout, bounds))
}
