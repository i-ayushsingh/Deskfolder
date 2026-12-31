// ============================================================
// DeskFolder — Integrated Appearance Editor & Live Previews
// ============================================================

import React, { useEffect, useMemo, useState } from "react";
import {
  ArrowUpRight,
  ChevronDown,
  ChevronRight,
  MoreHorizontal,
  Search,
  X,
} from "lucide-react";
import type { AppEntry } from "../lib/types";
import { usePreferencesStore } from "../lib/theme";
import {
  POPOVER_ICON_SIZE,
  POPOVER_SEARCH_AUTO_THRESHOLD,
  POPOVER_SURFACE_PAD_X,
  POPOVER_TILE_GAP,
  POPOVER_TILE_WIDTH,
  computeEffectiveCols,
  computePopoverCardWidth,
  computePopoverTileHeight,
  getPopoverSurfaceTokens,
  sortFolderApps,
} from "../lib/popoverPreview";
import AppIcon from "./AppIcon";
import FolderIconPreview from "./ui/FolderIconPreview";
import { Select, ToggleSwitch } from "./ui/Controls";

export interface FolderAppearanceDraft {
  gridPreview: "2x2" | "3x3";
  columns: number;
  layout: string;
  showHeader: boolean;
  showLabels: boolean;
  sortBy: "custom" | "mru" | "alphabetical";
}

interface AppearanceSectionProps {
  folderName: string;
  apps: AppEntry[];
  draft: FolderAppearanceDraft;
  onChange: (patch: Partial<FolderAppearanceDraft>) => void;
}

export const AppearanceSection: React.FC<AppearanceSectionProps> = ({
  folderName,
  apps,
  draft,
  onChange,
}) => {
  const resolvedTheme = usePreferencesStore((s) => s.resolvedTheme);
  const [isNarrow, setIsNarrow] = useState<boolean>(() =>
    typeof window !== "undefined" ? window.innerWidth < 490 : false
  );
  const [previewExpandedNarrow, setPreviewExpandedNarrow] = useState(false);

  useEffect(() => {
    const onResize = () => setIsNarrow(window.innerWidth < 490);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const sortedApps = useMemo(
    () => sortFolderApps(apps, draft.sortBy),
    [apps, draft.sortBy]
  );

  const safeCols = Math.min(6, Math.max(3, draft.columns || 4));
  const effectiveCols = computeEffectiveCols(apps.length, safeCols);
  const cardWidth = computePopoverCardWidth(safeCols, apps.length);
  const tileHeight = computePopoverTileHeight(draft.showLabels);
  const displayName = folderName.trim() || "Untitled folder";
  const surfaceTokens = getPopoverSurfaceTokens(draft.layout, resolvedTheme);
  const showAutoSearch = apps.length >= POPOVER_SEARCH_AUTO_THRESHOLD;

  // Scale faithfully so any column count (3–6) fits inside the compact preview rail without overflow
  const previewScale = isNarrow
    ? Math.min(0.82, Math.max(0.46, 220 / cardWidth))
    : Math.min(0.68, Math.max(0.36, 174 / cardWidth));

  const previewApps = sortedApps.slice(0, effectiveCols * 2);
  const hiddenAppCount = Math.max(0, sortedApps.length - previewApps.length);

  const renderPreviewContent = (compactColumn: boolean) => (
    <div
      className={
        compactColumn
          ? "flex flex-col items-center gap-2.5"
          : "flex items-center gap-3"
      }
    >
      {/* Desktop shortcut icon connected directly to floating folder */}
      <div className="flex flex-col items-center shrink-0">
        <div className="relative">
          <FolderIconPreview
            apps={apps}
            gridPreview={draft.gridPreview}
            size={compactColumn ? 42 : 44}
            desktopTileTone
          />
          <span
            aria-hidden="true"
            className="absolute -bottom-0.5 -left-0.5 w-3.5 h-3.5 rounded-[3px] bg-white text-[#0067c0] border border-black/25 flex items-center justify-center shadow-sm"
          >
            <ArrowUpRight size={9.5} strokeWidth={2.6} />
          </span>
        </div>
        <span
          title={displayName}
          className="mt-1 text-[10.5px] text-df-secondary text-center leading-[13px] max-w-[110px] truncate"
        >
          {displayName}
        </span>
      </div>

      {/* Subtle connector line */}
      <div
        aria-hidden="true"
        className={
          compactColumn
            ? "w-px h-2.5 bg-df-strong"
            : "h-px w-3 bg-df-strong shrink-0"
        }
      />

      {/* Faithful scaled Quiet Fluent floating folder preview */}
      <div className="w-full flex flex-col items-center overflow-hidden">
        <div
          style={{
            width: cardWidth,
            zoom: previewScale,
            ...surfaceTokens.style,
            borderColor: surfaceTokens.borderColor,
            boxShadow: surfaceTokens.shadow,
          }}
          className="rounded-[10px] border overflow-hidden text-df-primary select-none pointer-events-none"
        >
          {draft.showHeader && (
            <div className="h-[34px] flex items-center justify-between gap-2 px-3">
              <span className="text-[12.5px] font-semibold text-df-primary truncate">
                {displayName}
              </span>
              <div className="flex items-center gap-1 text-df-muted shrink-0">
                <MoreHorizontal size={13} />
                <X size={13} />
              </div>
            </div>
          )}

          {showAutoSearch && (
            <div className="px-3 pt-1 pb-1.5">
              <div className="h-[26px] flex items-center gap-1.5 bg-df-control border border-df-subtle rounded-df-sm px-2 text-[11.5px] text-df-muted">
                <Search size={12} />
                <span>Search apps</span>
              </div>
            </div>
          )}

          {apps.length === 0 ? (
            <div className="px-4 py-5 text-center text-[12px] text-df-secondary">
              Empty folder
            </div>
          ) : (
            <div
              style={{
                paddingLeft: POPOVER_SURFACE_PAD_X,
                paddingRight: POPOVER_SURFACE_PAD_X,
                paddingTop: draft.showHeader ? 2 : 10,
                paddingBottom: 10,
              }}
            >
              <div
                className="grid justify-center"
                style={{
                  gridTemplateColumns: `repeat(${effectiveCols}, ${POPOVER_TILE_WIDTH}px)`,
                  gap: `${POPOVER_TILE_GAP}px`,
                }}
              >
                {previewApps.map((app) => (
                  <div
                    key={app.id}
                    style={{
                      width: POPOVER_TILE_WIDTH,
                      height: tileHeight,
                    }}
                    className="flex flex-col items-center justify-center gap-1.5 px-1 rounded-df-md"
                  >
                    <AppIcon
                      value={app.icon}
                      size={POPOVER_ICON_SIZE}
                      missing={app.missing}
                      shape="rounded-[8px]"
                    />
                    {draft.showLabels && (
                      <span className="text-[11px] leading-[14px] text-df-primary/95 truncate w-full text-center">
                        {app.name}
                      </span>
                    )}
                  </div>
                ))}
              </div>
              {hiddenAppCount > 0 && (
                <div className="mt-1.5 text-center text-[10.5px] text-df-muted">
                  +{hiddenAppCount} more scrollable
                </div>
              )}
            </div>
          )}
        </div>
        <span className="mt-1.5 text-[10px] text-df-muted text-center">
          {effectiveCols} cols · {draft.layout}
        </span>
      </div>
    </div>
  );

  const controlsPanel = (
    <div className="rounded-df-md border border-df-subtle bg-df-surface divide-y divide-df-subtle">
      <CompactControlRow label="Desktop icon grid">
        <Select
          aria-label="Desktop icon grid"
          value={draft.gridPreview}
          onChange={(v) => onChange({ gridPreview: v as "2x2" | "3x3" })}
          className="h-7 text-[12px]"
          options={[
            { value: "2x2", label: "2×2 (4 icons)" },
            { value: "3x3", label: "3×3 (9 icons)" },
          ]}
        />
      </CompactControlRow>

      <CompactControlRow label="Columns">
        <Select
          aria-label="Columns"
          value={draft.columns}
          onChange={(v) => onChange({ columns: Number(v) })}
          className="h-7 text-[12px]"
          options={[
            { value: 3, label: "3 columns" },
            { value: 4, label: "4 columns" },
            { value: 5, label: "5 columns" },
            { value: 6, label: "6 columns" },
          ]}
        />
      </CompactControlRow>

      <CompactControlRow label="Surface style">
        <Select
          aria-label="Surface style"
          value={draft.layout}
          onChange={(v) => onChange({ layout: v })}
          className="h-7 text-[12px]"
          options={[
            { value: "Default", label: "Default" },
            { value: "Acrylic", label: "Acrylic" },
            { value: "Solid", label: "Solid" },
            { value: "Minimal", label: "Minimal" },
          ]}
        />
      </CompactControlRow>

      <CompactControlRow label="Application order">
        <Select
          aria-label="Application order"
          value={draft.sortBy}
          onChange={(v) =>
            onChange({
              sortBy: v as "custom" | "mru" | "alphabetical",
            })
          }
          className="h-7 text-[12px]"
          options={[
            { value: "custom", label: "Manual" },
            { value: "mru", label: "Recent" },
            { value: "alphabetical", label: "A–Z" },
          ]}
        />
      </CompactControlRow>

      <CompactControlRow label="Show folder header">
        <ToggleSwitch
          label="Show folder header"
          checked={draft.showHeader}
          onChange={(checked) => onChange({ showHeader: checked })}
        />
      </CompactControlRow>

      <CompactControlRow label="Show application labels">
        <ToggleSwitch
          label="Show application labels"
          checked={draft.showLabels}
          onChange={(checked) => onChange({ showLabels: checked })}
        />
      </CompactControlRow>
    </div>
  );

  // Narrow viewport (e.g. 420×460): collapsible preview keeps all 6 controls immediately accessible
  if (isNarrow) {
    return (
      <div className="flex flex-col gap-2.5 pb-1">
        <div className="rounded-df-md border border-df-subtle bg-df-surface overflow-hidden">
          <button
            type="button"
            aria-expanded={previewExpandedNarrow}
            onClick={() => setPreviewExpandedNarrow((v) => !v)}
            className="w-full px-3 py-2 flex items-center justify-between gap-2 text-left hover:bg-df-hover transition-colors"
          >
            <div className="flex items-center gap-2 min-w-0">
              {previewExpandedNarrow ? (
                <ChevronDown size={14} className="text-df-secondary shrink-0" />
              ) : (
                <ChevronRight
                  size={14}
                  className="text-df-secondary shrink-0"
                />
              )}
              <span className="text-[12.5px] font-medium text-df-primary">
                Live preview
              </span>
              <span className="text-[11px] text-df-secondary truncate">
                {draft.gridPreview} · {effectiveCols} cols · {draft.layout}
              </span>
            </div>
            <FolderIconPreview
              apps={apps}
              gridPreview={draft.gridPreview}
              size={22}
              desktopTileTone
            />
          </button>
          {previewExpandedNarrow && (
            <div className="border-t border-df-subtle bg-df-subtle px-3 py-3">
              {renderPreviewContent(false)}
            </div>
          )}
        </div>

        {controlsPanel}
      </div>
    );
  }

  return (
    <div className="flex items-start gap-3 pb-1">
      <div className="flex-1 min-w-0">{controlsPanel}</div>

      <aside
        aria-label="Live preview"
        className="w-[196px] shrink-0 rounded-df-md border border-df-subtle bg-df-subtle px-2.5 py-2.5 flex flex-col items-center justify-center"
      >
        {renderPreviewContent(true)}
      </aside>
    </div>
  );
};

const CompactControlRow: React.FC<{
  label: string;
  children: React.ReactNode;
}> = ({ label, children }) => (
  <div className="px-2.5 py-2 flex items-center justify-between gap-2 min-h-[42px]">
    <span className="text-[12.5px] font-medium text-df-primary leading-[17px] min-w-0">
      {label}
    </span>
    <div className="shrink-0">{children}</div>
  </div>
);

export default AppearanceSection;
