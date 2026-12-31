// ============================================================
// DeskFolder — Composite Desktop Folder Icon Preview
// ============================================================
//
// Renders the recognizable folder-tab silhouette containing the 2×2 (4-app)
// or 3×3 (9-app) composite preview, matching `src-tauri/src/icons.rs`.

import React from "react";
import clsx from "clsx";
import AppIcon from "../AppIcon";
import type { AppEntry } from "../../lib/types";

interface FolderIconPreviewProps {
  apps: AppEntry[];
  gridPreview?: "2x2" | "3x3";
  /** Outer box size in logical pixels (default 40) */
  size?: number;
  /** Render using desktop dark-graphite folder palette (for shortcut preview) */
  desktopTileTone?: boolean;
  className?: string;
}

export const FolderIconPreview: React.FC<FolderIconPreviewProps> = ({
  apps,
  gridPreview = "2x2",
  size = 40,
  desktopTileTone = false,
  className,
}) => {
  const is3x3 = gridPreview === "3x3";
  const visibleApps = Array.isArray(apps)
    ? apps.slice(0, is3x3 ? 9 : 4)
    : [];

  const tabHeight = Math.max(3, Math.round(size * 0.14));
  const bodyTop = Math.max(5, Math.round(size * 0.19));
  const bodyHeight = size - bodyTop - Math.max(1, Math.round(size * 0.04));
  const bodyPad = Math.max(3, Math.round(size * 0.11));
  const innerW = size - bodyPad * 2;
  const innerH = bodyHeight - bodyPad * 2;
  const innerMin = Math.min(innerW, innerH);

  const singleSize = Math.max(10, Math.round(innerMin * 0.84));
  const twoSize = Math.max(8, Math.floor((innerW - 3) / 2));
  const cellSize = is3x3
    ? Math.max(6, Math.floor((innerMin - 4) / 3))
    : Math.max(8, Math.floor((innerMin - 3) / 2));

  const bodyBg = desktopTileTone
    ? "linear-gradient(180deg, #343941 0%, #22252b 100%)"
    : "var(--df-folder-tile-bg)";
  const tabBg = desktopTileTone ? "#434954" : "var(--df-border-strong)";
  const borderCol = desktopTileTone
    ? "rgba(255,255,255,0.14)"
    : "var(--df-folder-tile-border)";

  return (
    <div
      style={{ width: size, height: size }}
      className={clsx("relative shrink-0 select-none", className)}
    >
      {/* Back folder tab */}
      <div
        aria-hidden="true"
        style={{
          left: Math.max(1, Math.round(size * 0.04)),
          top: Math.max(1, Math.round(size * 0.08)),
          width: Math.round(size * 0.44),
          height: tabHeight + bodyTop - Math.round(size * 0.08),
          background: tabBg,
          borderColor: borderCol,
          borderTopLeftRadius: Math.max(3, Math.round(size * 0.08)),
          borderTopRightRadius: Math.max(3, Math.round(size * 0.08)),
        }}
        className="absolute border border-b-0"
      />

      {/* Front folder body */}
      <div
        style={{
          left: 0,
          right: 0,
          top: bodyTop,
          height: bodyHeight,
          background: bodyBg,
          borderColor: borderCol,
          borderRadius: Math.max(4, Math.round(size * 0.11)),
          padding: bodyPad,
        }}
        className="absolute border flex items-center justify-center overflow-hidden shadow-sm"
      >
        {visibleApps.length === 0 ? (
          <div className="grid grid-cols-2 gap-[2px] opacity-30">
            {[0, 1, 2, 3].map((k) => (
              <span
                key={k}
                style={{ width: Math.max(4, cellSize - 2), height: Math.max(4, cellSize - 2) }}
                className="rounded-[2px] bg-current text-df-muted"
              />
            ))}
          </div>
        ) : visibleApps.length === 1 ? (
          <AppIcon
            value={visibleApps[0].icon}
            size={singleSize}
            shape="rounded-[3px]"
          />
        ) : visibleApps.length === 2 && !is3x3 ? (
          <div className="flex items-center justify-center gap-[3px]">
            {visibleApps.map((app) => (
              <AppIcon
                key={app.id}
                value={app.icon}
                size={twoSize}
                shape="rounded-[2.5px]"
              />
            ))}
          </div>
        ) : (
          <div
            className={clsx(
              "grid place-items-center",
              is3x3 ? "grid-cols-3 gap-[2px]" : "grid-cols-2 gap-[3px]"
            )}
          >
            {visibleApps.map((app) => (
              <AppIcon
                key={app.id}
                value={app.icon}
                size={cellSize}
                shape="rounded-[2px]"
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
};

export default FolderIconPreview;
