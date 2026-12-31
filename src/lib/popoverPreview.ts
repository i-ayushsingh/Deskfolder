// ============================================================
// DeskFolder — Shared Popover Sorting, Surface & Geometry Metrics
// ============================================================
//
// Single frontend mirror of `src-tauri/src/monitor.rs` so the real floating
// folder (`Overlay.tsx`) and the Appearance editor live preview never diverge.

import type React from "react";
import type { AppEntry } from "./types";

export const POPOVER_SURFACE_PAD_X = 12;
export const POPOVER_SURFACE_PAD_Y = 10;
export const POPOVER_TILE_WIDTH = 76;
export const POPOVER_TILE_GAP = 6;
export const POPOVER_ICON_SIZE = 42;
export const POPOVER_MIN_CARD_WIDTH = 196;
export const POPOVER_EMPTY_CARD_WIDTH = 248;
export const POPOVER_SHADOW_PAD = 0;
export const POPOVER_SEARCH_AUTO_THRESHOLD = 9;

// Compact taskbar flyout constants (logical px) — mirror of `src-tauri/src/monitor.rs`.
// Desktop constants above remain completely unchanged.
export const TB_SURFACE_PAD_X = 10;
export const TB_SURFACE_PAD_Y = 8;
export const TB_GRID_GAP = 6;
export const TB_ICON_SIZE = 32;
export const TB_CELL_W_WITH_LABEL = 64;
export const TB_CELL_W_NO_LABEL = 48;
export const TB_CELL_H_WITH_LABEL = 66;
export const TB_CELL_H_NO_LABEL = 46;
export const TB_HEADER_H = 30;
export const TB_SEARCH_H = 32;
export const TB_EDIT_BAR_H = 30;
export const TB_EMPTY_CARD_W = 220;
export const TB_MIN_CARD_W = 168;

export interface PopoverDensityMetrics {
  iconSize: number;
  tileWidth: number;
  tileHeight: number;
  tileGap: number;
  padX: number;
  padY: number;
  headerHeight: number;
  searchBarHeight: number;
  editBarHeight: number;
  minCardWidth: number;
  emptyCardWidth: number;
  menuItemHeight: number;
  headerBtnClass: string;
  headerTitleClass: string;
  labelClass: string;
}

export function getPopoverDensityMetrics(
  compact: boolean,
  showLabels: boolean
): PopoverDensityMetrics {
  if (compact) {
    return {
      iconSize: TB_ICON_SIZE,
      tileWidth: showLabels ? TB_CELL_W_WITH_LABEL : TB_CELL_W_NO_LABEL,
      tileHeight: showLabels ? TB_CELL_H_WITH_LABEL : TB_CELL_H_NO_LABEL,
      tileGap: TB_GRID_GAP,
      padX: TB_SURFACE_PAD_X,
      padY: TB_SURFACE_PAD_Y,
      headerHeight: TB_HEADER_H,
      searchBarHeight: TB_SEARCH_H,
      editBarHeight: TB_EDIT_BAR_H,
      minCardWidth: TB_MIN_CARD_W,
      emptyCardWidth: TB_EMPTY_CARD_W,
      menuItemHeight: 26,
      headerBtnClass: "w-[22px] h-[22px]",
      headerTitleClass: "text-[12px] font-semibold",
      labelClass: "text-[11px] leading-[13px]",
    };
  }
  return {
    iconSize: POPOVER_ICON_SIZE,
    tileWidth: POPOVER_TILE_WIDTH,
    tileHeight: computePopoverTileHeight(showLabels),
    tileGap: POPOVER_TILE_GAP,
    padX: POPOVER_SURFACE_PAD_X,
    padY: POPOVER_SURFACE_PAD_Y,
    headerHeight: 34,
    searchBarHeight: 36,
    editBarHeight: 34,
    minCardWidth: POPOVER_MIN_CARD_WIDTH,
    emptyCardWidth: POPOVER_EMPTY_CARD_WIDTH,
    menuItemHeight: 28,
    headerBtnClass: "w-6 h-6",
    headerTitleClass: "text-[12.5px] font-semibold",
    labelClass: "text-[11px] leading-[14px]",
  };
}

// Back-compat alias used across preview helpers
export const POPOVER_CARD_PADDING = POPOVER_SURFACE_PAD_X;

export function clampConfiguredCols(columns: number): number {
  return Math.min(6, Math.max(3, columns || 4));
}

export function computeEffectiveCols(
  appCount: number,
  configuredColumns: number
): number {
  const maxCols = clampConfiguredCols(configuredColumns);
  if (appCount <= 0) return maxCols;
  return Math.max(1, Math.min(maxCols, appCount));
}

export function computePopoverCardWidth(
  columns: number,
  appCount?: number
): number {
  if (appCount === 0) return POPOVER_EMPTY_CARD_WIDTH;
  const cols =
    appCount !== undefined
      ? computeEffectiveCols(appCount, columns)
      : clampConfiguredCols(columns);
  const gridW = cols * POPOVER_TILE_WIDTH + (cols - 1) * POPOVER_TILE_GAP;
  return Math.max(POPOVER_MIN_CARD_WIDTH, gridW + POPOVER_SURFACE_PAD_X * 2);
}

export function computePopoverTileHeight(showLabels: boolean): number {
  return showLabels ? 76 : 54;
}

export function sortFolderApps(
  apps: AppEntry[],
  sortBy?: "custom" | "mru" | "alphabetical" | string
): AppEntry[] {
  const list = [...apps];
  if (sortBy === "mru") {
    list.sort((a, b) => (b.lastLaunched ?? 0) - (a.lastLaunched ?? 0));
  } else if (sortBy === "alphabetical") {
    list.sort((a, b) =>
      a.name.localeCompare(b.name, undefined, { sensitivity: "base" })
    );
  }
  return list;
}

export interface PopoverSurfaceTokens {
  style: React.CSSProperties;
  borderColor: string;
  shadow: string;
}

/**
 * Shared Quiet Fluent surface styles for all 4 layout presets (`Default`,
 * `Acrylic`, `Solid`, `Minimal`), synchronized across Light and Dark themes.
 * Falls back cleanly when reduced transparency is requested.
 *
 * When `nativeOverlay` is true, outer CSS `box-shadow` and `backdrop-filter`
 * are omitted so WebView2's transparent layered window never clips a dark
 * rectangular strip underneath the card or smears ghost shadows on menu hover.
 */
export function getPopoverSurfaceTokens(
  layout?: string,
  resolvedTheme: "dark" | "light" = "dark",
  nativeOverlay: boolean = false
): PopoverSurfaceTokens {
  const isLight = resolvedTheme === "light";
  const reducedTransparency =
    typeof window !== "undefined" &&
    (window.matchMedia?.("(prefers-reduced-transparency: reduce)").matches ||
      window.matchMedia?.("(prefers-contrast: more)").matches);

  const key = (layout ?? "Default").toLowerCase();

  if (key === "acrylic") {
    if (reducedTransparency) {
      return {
        style: { backgroundColor: isLight ? "#f4f5f7" : "#222326" },
        borderColor: isLight ? "rgba(0,0,0,0.14)" : "rgba(255,255,255,0.12)",
        shadow: nativeOverlay
          ? "none"
          : isLight
          ? "0 8px 24px rgba(0,0,0,0.16), 0 1px 4px rgba(0,0,0,0.08)"
          : "0 10px 28px rgba(0,0,0,0.52), 0 1px 4px rgba(0,0,0,0.34)",
      };
    }
    return {
      style: nativeOverlay
        ? {
            backgroundColor: isLight
              ? "rgba(244, 246, 250, 0.84)"
              : "rgba(26, 27, 30, 0.82)",
          }
        : {
            backgroundColor: isLight
              ? "rgba(244, 246, 250, 0.80)"
              : "rgba(26, 27, 30, 0.78)",
            backdropFilter: "blur(32px) saturate(160%)",
            WebkitBackdropFilter: "blur(32px) saturate(160%)",
          },
      borderColor: isLight ? "rgba(0,0,0,0.14)" : "rgba(255,255,255,0.16)",
      shadow: nativeOverlay
        ? "none"
        : isLight
        ? "0 8px 24px rgba(0,0,0,0.14), 0 1px 3px rgba(0,0,0,0.06)"
        : "0 10px 28px rgba(0,0,0,0.48), 0 1px 3px rgba(0,0,0,0.28)",
    };
  }

  if (key === "solid") {
    return {
      style: {
        backgroundColor: isLight ? "#f8f8f8" : "#202020",
      },
      borderColor: isLight ? "#d0d0d0" : "#383838",
      shadow: nativeOverlay
        ? "none"
        : isLight
        ? "0 6px 20px rgba(0,0,0,0.14), 0 1px 3px rgba(0,0,0,0.08)"
        : "0 8px 24px rgba(0,0,0,0.54), 0 1px 3px rgba(0,0,0,0.35)",
    };
  }

  if (key === "minimal") {
    return {
      style: {
        backgroundColor: isLight
          ? "rgba(255, 255, 255, 0.96)"
          : "rgba(22, 22, 24, 0.95)",
      },
      borderColor: isLight ? "rgba(0,0,0,0.09)" : "rgba(255,255,255,0.09)",
      shadow: nativeOverlay
        ? "none"
        : isLight
        ? "0 3px 12px rgba(0,0,0,0.09)"
        : "0 4px 14px rgba(0,0,0,0.38)",
    };
  }

  // Default (restrained Quiet Fluent)
  return {
    style:
      reducedTransparency || nativeOverlay
        ? {
            backgroundColor: isLight
              ? reducedTransparency
                ? "#f6f6f6"
                : "rgba(248, 248, 250, 0.95)"
              : reducedTransparency
              ? "#222224"
              : "rgba(32, 32, 34, 0.95)",
          }
        : {
            backgroundColor: isLight
              ? "rgba(248, 248, 250, 0.94)"
              : "rgba(32, 32, 34, 0.94)",
            backdropFilter: "blur(20px) saturate(130%)",
            WebkitBackdropFilter: "blur(20px) saturate(130%)",
          },
    borderColor: isLight ? "rgba(0,0,0,0.12)" : "rgba(255,255,255,0.11)",
    shadow: nativeOverlay
      ? "none"
      : isLight
      ? "0 6px 20px rgba(0,0,0,0.13), 0 1px 3px rgba(0,0,0,0.07)"
      : "0 8px 24px rgba(0,0,0,0.48), 0 1px 3px rgba(0,0,0,0.30)",
  };
}

export function getPopoverSurfaceStyle(
  layout?: string,
  resolvedTheme: "dark" | "light" = "dark"
): React.CSSProperties {
  const tokens = getPopoverSurfaceTokens(layout, resolvedTheme);
  return {
    ...tokens.style,
    borderColor: tokens.borderColor,
    boxShadow: tokens.shadow,
  };
}
