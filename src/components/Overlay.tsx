// ============================================================
// DeskFolder — Quiet Fluent Floating Folder Overlay
// ============================================================

import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { motion, AnimatePresence } from "framer-motion";
import {
  DndContext,
  PointerSensor,
  useSensor,
  useSensors,
  closestCenter,
  type DragEndEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import {
  SortableContext,
  useSortable,
  rectSortingStrategy,
  arrayMove,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import {
  AlertCircle,
  Check,
  FolderOpen,
  FolderSearch,
  MoreHorizontal,
  Pencil,
  Play,
  Plus,
  Search,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import clsx from "clsx";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useFolderStore } from "../lib/store";
import { usePreferencesStore } from "../lib/theme";
import {
  addAppInDashboard,
  closeOverlay,
  editFolderInDashboard,
  extractIcon,
  isLikelySelfShortcut,
  launchApp,
  onOpenDesktopContextMenu,
  onOpenOverlayFolder,
  onOverlayForceDismiss,
  openFolder,
  overlayReady,
  resizeOverlay,
  resolveTargetName,
  revealInExplorer,
  startOverlayDragging,
  validateApp,
} from "../lib/tauri";
import type { AppEntry, Folder, LayoutDimensions } from "../lib/types";
import {
  POPOVER_SEARCH_AUTO_THRESHOLD,
  computeEffectiveCols,
  getPopoverDensityMetrics,
  getPopoverSurfaceTokens,
  sortFolderApps,
} from "../lib/popoverPreview";
import AppIcon from "./AppIcon";

interface OverlayProps {
  devBackdrop?: boolean;
}

const SUPPORTED_DROP_EXT = /\.(exe|lnk|bat|cmd|url)$/i;

function isUrlTarget(targetPath: string): boolean {
  return /^https?:\/\//i.test(targetPath.trim());
}

/** Deterministic grid arrow navigation handling incomplete final rows. */
export function nextGridIndex(
  current: number,
  total: number,
  cols: number,
  key: "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" | "Home" | "End"
): number {
  if (total <= 0) return -1;
  const safeCols = Math.max(1, cols);
  switch (key) {
    case "Home":
      return 0;
    case "End":
      return total - 1;
    case "ArrowLeft":
      return Math.max(0, current - 1);
    case "ArrowRight":
      return Math.min(total - 1, current + 1);
    case "ArrowUp": {
      const target = current - safeCols;
      return target >= 0 ? target : current;
    }
    case "ArrowDown": {
      const target = current + safeCols;
      if (target < total) return target;
      const curRow = Math.floor(current / safeCols);
      const lastRow = Math.floor((total - 1) / safeCols);
      return curRow < lastRow ? total - 1 : current;
    }
  }
}

export const Overlay: React.FC<OverlayProps> = ({ devBackdrop = false }) => {
  const activeOverlayFolder = useFolderStore((s) => s.activeOverlayFolder);
  const desktopContextMenuFolder = useFolderStore(
    (s) => s.desktopContextMenuFolder
  );
  const reorderApps = useFolderStore((s) => s.reorderApps);
  const removeApp = useFolderStore((s) => s.removeApp);
  const addApp = useFolderStore((s) => s.addApp);
  const deleteFolder = useFolderStore((s) => s.deleteFolder);

  const resolvedTheme = usePreferencesStore((s) => s.resolvedTheme);
  const prefersReduced = usePreferencesStore((s) => s.prefersReducedMotion);

  const [myLabel] = useState<string | null>(() => {
    try {
      return getCurrentWebviewWindow().label;
    } catch {
      return null;
    }
  });

  const [localView, setLocalView] = useState<{
    kind: "folder" | "menu";
    id: string;
    seq: number;
    density: "default" | "compact";
  } | null>(null);
  const [layoutHint, setLayoutHint] = useState<LayoutDimensions | null>(null);
  const snapshotRef = useRef<Folder | null>(null);

  const [open, setOpen] = useState(false);
  const openRef = useRef(false);
  useEffect(() => {
    openRef.current = open;
  }, [open]);

  const [isDragOver, setIsDragOver] = useState(false);
  const [launchError, setLaunchError] = useState<string | null>(null);
  const [dropError, setDropError] = useState<string | null>(null);
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [editMode, setEditMode] = useState(false);
  const [folderMenuOpen, setFolderMenuOpen] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [headerControlsHover, setHeaderControlsHover] = useState(false);
  const [contextMenu, setContextMenu] = useState<{
    app: AppEntry;
    x: number;
    y: number;
  } | null>(null);

  const overlayRef = useRef<HTMLDivElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const appMenuRef = useRef<HTMLDivElement>(null);
  const folderMenuRef = useRef<HTMLDivElement>(null);
  const isDraggingAppTileRef = useRef(false);
  const isDraggingWindowRef = useRef(false);
  const lastWindowDragTimeRef = useRef<number>(0);
  const openTimeRef = useRef<number>(0);
  const lastSeqRef = useRef<number>(0);
  const closingSeqRef = useRef<number | null>(null);

  const resetTransientState = useCallback(() => {
    setSearchOpen(false);
    setSearchQuery("");
    setEditMode(false);
    setFolderMenuOpen(false);
    setConfirmDelete(false);
    setContextMenu(null);
    setLaunchError(null);
    setDropError(null);
    setIsDragOver(false);
    isDraggingWindowRef.current = false;
    isDraggingAppTileRef.current = false;
    lastWindowDragTimeRef.current = 0;
    openTimeRef.current = Date.now();
  }, []);

  // Subscribe directly to open events so each deliberate open resets transient UI cleanly.
  useEffect(() => {
    let cancelled = false;
    let unsubs: (() => void)[] = [];
    (async () => {
      try {
        const [u1, u2, u3] = await Promise.all([
          onOpenOverlayFolder((payload) => {
            if (cancelled) return;
            if (
              myLabel &&
              payload.window_label &&
              payload.window_label !== myLabel
            ) {
              return;
            }
            snapshotRef.current = payload.folder;
            setLayoutHint(payload.layout ?? null);
            const seq = payload.open_seq ?? lastSeqRef.current + 1;
            lastSeqRef.current = seq;
            closingSeqRef.current = null;
            const density = payload.density === "compact" ? "compact" : "default";
            setLocalView({ kind: "folder", id: payload.folder.id, seq, density });
            resetTransientState();
            openRef.current = true;
            setOpen(true);
          }),
          onOpenDesktopContextMenu((payload) => {
            if (cancelled) return;
            if (
              myLabel &&
              payload.window_label &&
              payload.window_label !== myLabel
            ) {
              return;
            }
            snapshotRef.current = payload.folder;
            const seq = lastSeqRef.current + 1;
            lastSeqRef.current = seq;
            closingSeqRef.current = null;
            setLocalView({ kind: "menu", id: payload.folder.id, seq, density: "default" });
            resetTransientState();
            openRef.current = true;
            setOpen(true);
          }),
          onOverlayForceDismiss((seq) => {
            if (cancelled) return;
            if (seq !== undefined && seq < lastSeqRef.current) return;
            closingSeqRef.current = null;
            openRef.current = false;
            setOpen(false);
            setEditMode(false);
            setSearchOpen(false);
            setSearchQuery("");
            setContextMenu(null);
            setFolderMenuOpen(false);
            setConfirmDelete(false);
            isDraggingWindowRef.current = false;
          }),
        ]);
        if (cancelled) {
          u1();
          u2();
          u3();
          return;
        }
        unsubs = [u1, u2, u3];
        // Signal readiness only after Overlay's own event listeners are attached
        // so cold-start open payloads are never dropped.
        overlayReady().catch(() => {});
      } catch {
        // Browser dev preview mode: no Tauri event bus
      }
    })();
    return () => {
      cancelled = true;
      unsubs.forEach((u) => u());
    };
  }, [myLabel, resetTransientState]);

  const liveFolder = useFolderStore((s) =>
    localView ? s.folders[localView.id] : undefined
  );
  const isDesktopMenu = localView
    ? localView.kind === "menu"
    : Boolean(desktopContextMenuFolder);
  const isCompact = !isDesktopMenu && localView?.density === "compact";
  const folder: Folder | null =
    liveFolder ??
    snapshotRef.current ??
    desktopContextMenuFolder ??
    activeOverlayFolder;

  // Browser dev / mock fallback when folder is set directly in store without Tauri event
  const devOpenIdRef = useRef<string | null>(null);
  useEffect(() => {
    if (localView || !folder) return;
    if (devOpenIdRef.current !== folder.id) {
      devOpenIdRef.current = folder.id;
      resetTransientState();
      openRef.current = true;
      setOpen(true);
    }
  }, [localView, folder, resetTransientState]);

  const configuredCols = folder?.columns ?? 4;
  const showHeader = folder?.showHeader ?? true;
  const showLabels = folder?.showLabels ?? true;
  const layout = folder?.layout ?? "Default";
  const autoSearch = (folder?.apps.length ?? 0) >= POPOVER_SEARCH_AUTO_THRESHOLD;
  const showSearchBar = !isDesktopMenu && (folder?.apps.length ?? 0) > 0 && (autoSearch || searchOpen);

  // Sync native overlay window bounds when Search or Edit Mode toggles dynamically
  const prevDynamicRef = useRef<{ id: string; search: boolean; edit: boolean } | null>(null);
  useEffect(() => {
    if (!folder || isDesktopMenu || !open) return;
    const prev = prevDynamicRef.current;
    prevDynamicRef.current = { id: folder.id, search: showSearchBar, edit: editMode };
    if (
      prev &&
      prev.id === folder.id &&
      (prev.search !== showSearchBar || prev.edit !== editMode)
    ) {
      resizeOverlay(folder.id, showSearchBar, editMode, lastSeqRef.current);
    }
  }, [folder, isDesktopMenu, open, showSearchBar, editMode]);

  // Focus search input when opened via header button / Ctrl+F / type-to-search
  useEffect(() => {
    if (searchOpen && showSearchBar) {
      requestAnimationFrame(() => searchInputRef.current?.focus());
    }
  }, [searchOpen, showSearchBar]);

  // Focus first item when app or folder context menu opens
  useEffect(() => {
    if (contextMenu) {
      requestAnimationFrame(() => {
        appMenuRef.current?.querySelector<HTMLButtonElement>("button")?.focus();
      });
    }
  }, [contextMenu]);

  useEffect(() => {
    if (folderMenuOpen) {
      requestAnimationFrame(() => {
        folderMenuRef.current
          ?.querySelector<HTMLButtonElement>("button")
          ?.focus();
      });
    }
  }, [folderMenuOpen]);

  const dismiss = useCallback(() => {
    if (!openRef.current) return;
    closingSeqRef.current = lastSeqRef.current;
    openRef.current = false;
    setOpen(false);
    setEditMode(false);
    setSearchOpen(false);
    setSearchQuery("");
    setContextMenu(null);
    setFolderMenuOpen(false);
    setConfirmDelete(false);
    isDraggingWindowRef.current = false;
  }, []);

  // Global mouseup to reset window dragging flag
  useEffect(() => {
    const handleMouseUp = () => {
      if (isDraggingWindowRef.current) {
        isDraggingWindowRef.current = false;
        lastWindowDragTimeRef.current = Date.now();
      }
    };
    window.addEventListener("mouseup", handleMouseUp);
    return () => window.removeEventListener("mouseup", handleMouseUp);
  }, []);

  // Dismiss on window blur (native EVENT_SYSTEM_FOREGROUND hook also enforces
  // dismissal even if WebView2 never emits a browser blur event).
  useEffect(() => {
    if (!open) return;
    const handleBlur = () => {
      if (
        isDraggingWindowRef.current ||
        isDraggingAppTileRef.current ||
        Date.now() - lastWindowDragTimeRef.current < 150 ||
        Date.now() - openTimeRef.current < 120
      ) {
        return;
      }
      dismiss();
    };
    window.addEventListener("blur", handleBlur);
    return () => window.removeEventListener("blur", handleBlur);
  }, [open, dismiss]);

  // Dismiss open sub-menus or overlay on outside pointerdown
  useEffect(() => {
    if (!open) return;
    const handler = (e: MouseEvent) => {
      const target = e.target as Node;
      if (contextMenu && !appMenuRef.current?.contains(target)) {
        setContextMenu(null);
      }
      if (folderMenuOpen && !folderMenuRef.current?.contains(target)) {
        setFolderMenuOpen(false);
      }
      if (
        overlayRef.current &&
        !overlayRef.current.contains(target) &&
        !isDraggingWindowRef.current &&
        Date.now() - lastWindowDragTimeRef.current > 150
      ) {
        dismiss();
      }
    };
    const t = setTimeout(() => document.addEventListener("mousedown", handler), 60);
    return () => {
      clearTimeout(t);
      document.removeEventListener("mousedown", handler);
    };
  }, [open, contextMenu, folderMenuOpen, dismiss]);

  // Keyboard shortcuts scoped to focused overlay window:
  // Escape priority: menu -> search -> editMode -> dismiss
  // Ctrl+F / type-to-search (only in Launcher mode)
  useEffect(() => {
    if (!open || !folder) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        if (confirmDelete) {
          setConfirmDelete(false);
        } else if (contextMenu) {
          setContextMenu(null);
        } else if (folderMenuOpen) {
          setFolderMenuOpen(false);
        } else if (searchQuery) {
          setSearchQuery("");
        } else if (searchOpen && !autoSearch) {
          setSearchOpen(false);
        } else if (editMode) {
          setEditMode(false);
        } else {
          dismiss();
        }
        return;
      }

      if (isDesktopMenu) return;

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        if (folder.apps.length > 0) {
          e.preventDefault();
          setSearchOpen(true);
          requestAnimationFrame(() => searchInputRef.current?.focus());
        }
        return;
      }

      // Type-to-search while focused on launcher (ignore inputs/menus/modifiers/Space)
      const activeTag = (document.activeElement as HTMLElement | null)?.tagName;
      if (
        !editMode &&
        !contextMenu &&
        !folderMenuOpen &&
        activeTag !== "INPUT" &&
        activeTag !== "TEXTAREA" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        e.key.length === 1 &&
        e.key !== " " &&
        folder.apps.length > 0
      ) {
        setSearchOpen(true);
        setSearchQuery((prev) => prev + e.key);
        requestAnimationFrame(() => searchInputRef.current?.focus());
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    open,
    folder,
    isDesktopMenu,
    confirmDelete,
    contextMenu,
    folderMenuOpen,
    searchQuery,
    searchOpen,
    autoSearch,
    editMode,
    dismiss,
  ]);

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } })
  );

  const handleDragStart = (_e: DragStartEvent) => {
    isDraggingAppTileRef.current = true;
    setContextMenu(null);
    setFolderMenuOpen(false);
  };

  const handleDragEnd = async (e: DragEndEvent) => {
    setTimeout(() => {
      isDraggingAppTileRef.current = false;
    }, 120);
    const { active, over } = e;
    if (!over || active.id === over.id || !folder) return;
    const ids = folder.apps.map((a) => a.id);
    const from = ids.indexOf(active.id as string);
    const to = ids.indexOf(over.id as string);
    if (from < 0 || to < 0) return;
    await reorderApps(folder.id, arrayMove(ids, from, to));
  };

  const sortedApps = useMemo(() => {
    if (!folder) return [];
    return sortFolderApps(folder.apps, folder.sortBy);
  }, [folder]);

  const displayApps = useMemo(() => {
    if (!searchQuery.trim()) return sortedApps;
    const q = searchQuery.toLowerCase().trim();
    return sortedApps.filter((a) => a.name.toLowerCase().includes(q));
  }, [sortedApps, searchQuery]);

  const handleLaunch = useCallback(
    async (app: AppEntry) => {
      if (editMode || isDraggingAppTileRef.current || isDraggingWindowRef.current) {
        return;
      }
      try {
        setLaunchError(null);
        await launchApp(
          app.path,
          app.arguments,
          app.workingDir,
          folder?.id,
          app.id
        );
        dismiss();
      } catch (err: unknown) {
        const msg =
          typeof err === "string"
            ? err
            : err instanceof Error
            ? err.message
            : "Could not launch application.";
        setLaunchError(msg);
      }
    },
    [editMode, folder?.id, dismiss]
  );

  const handleKeyboardReorder = useCallback(
    async (appId: string, direction: "left" | "right" | "up" | "down", cols: number) => {
      if (!folder || searchQuery.trim()) return;
      const ids = sortedApps.map((a) => a.id);
      const from = ids.indexOf(appId);
      if (from < 0) return;
      const keyMap = {
        left: "ArrowLeft",
        right: "ArrowRight",
        up: "ArrowUp",
        down: "ArrowDown",
      } as const;
      const to = nextGridIndex(from, ids.length, cols, keyMap[direction]);
      if (to >= 0 && to !== from) {
        await reorderApps(folder.id, arrayMove(ids, from, to));
      }
    },
    [folder, searchQuery, sortedApps, reorderApps]
  );

  const openAppContextMenu = useCallback(
    (app: AppEntry, clientX: number, clientY: number, cardW: number) => {
      const rect = overlayRef.current?.getBoundingClientRect();
      if (!rect) return;
      const menuW = 188;
      const menuH = app.missing ? 196 : 164;
      const x = Math.max(
        6,
        Math.min(clientX - rect.left, cardW - menuW - 6)
      );
      const y = Math.max(
        6,
        Math.min(clientY - rect.top, rect.height - menuH - 6)
      );
      setFolderMenuOpen(false);
      setContextMenu({ app, x, y });
    },
    []
  );

  const handleMenuKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const items = Array.from(
      e.currentTarget.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")
    );
    const idx = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown") {
      e.preventDefault();
      items[(idx + 1 + items.length) % items.length]?.focus();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      items[(idx - 1 + items.length) % items.length]?.focus();
    } else if (e.key === "Home") {
      e.preventDefault();
      items[0]?.focus();
    } else if (e.key === "End") {
      e.preventDefault();
      items[items.length - 1]?.focus();
    }
  };

  if (!folder) return null;

  const effectiveCols = computeEffectiveCols(folder.apps.length, configuredCols);
  const dm = getPopoverDensityMetrics(isCompact, showLabels);
  const cardWidth = isDesktopMenu
    ? 206
    : layoutHint?.card_width && layoutHint.card_width > 0
    ? layoutHint.card_width
    : folder.apps.length === 0
    ? dm.emptyCardWidth
    : Math.max(
        dm.minCardWidth,
        effectiveCols * dm.tileWidth +
          (effectiveCols - 1) * dm.tileGap +
          dm.padX * 2
      );
  const tileHeight = dm.tileHeight;
  const surfaceTokens = getPopoverSurfaceTokens(
    isDesktopMenu ? "Solid" : layout,
    resolvedTheme,
    true
  );

  const maxGridHeight =
    layoutHint?.max_grid_height && layoutHint.max_grid_height > 0
      ? layoutHint.max_grid_height
      : 360;

  const handleWindowDragStart = (e: React.MouseEvent) => {
    if (
      e.button !== 0 ||
      e.detail > 1 ||
      (e.target as HTMLElement).closest(".no-drag")
    ) {
      return;
    }
    const startX = e.screenX;
    const startY = e.screenY;

    const cleanup = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };

    const onUp = () => cleanup();

    const onMove = (ev: MouseEvent) => {
      if ((ev.buttons & 1) !== 1) {
        cleanup();
        return;
      }
      if (
        Math.abs(ev.screenX - startX) >= 4 ||
        Math.abs(ev.screenY - startY) >= 4
      ) {
        cleanup();
        isDraggingWindowRef.current = true;
        lastWindowDragTimeRef.current = Date.now();
        startOverlayDragging();
      }
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  return (
    <div
      className={clsx(
        "h-screen w-screen overflow-hidden flex items-stretch justify-stretch select-none cursor-default",
        devBackdrop && "bg-df-window"
      )}
    >
      <AnimatePresence
        onExitComplete={() => {
          const seqToClose = closingSeqRef.current;
          if (!openRef.current && seqToClose !== null && seqToClose === lastSeqRef.current) {
            closingSeqRef.current = null;
            closeOverlay(seqToClose).catch(() => {});
          }
        }}
      >
        {open && (
          <motion.div
            ref={overlayRef}
            role="dialog"
            aria-label={isDesktopMenu ? `${folder.name} menu` : folder.name}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{
              duration: prefersReduced ? 0.01 : open ? 0.09 : 0.075,
              ease: [0.2, 0, 0, 1],
            }}
            onMouseEnter={() => setHeaderControlsHover(true)}
            onMouseLeave={() => setHeaderControlsHover(false)}
            onContextMenu={(e) => {
              if (isDesktopMenu) return;
              // Allow right-clicking blank folder surface to open the folder menu
              if (
                !(e.target as HTMLElement).closest("[data-tile-id]") &&
                !(e.target as HTMLElement).closest("input")
              ) {
                e.preventDefault();
                setContextMenu(null);
                setFolderMenuOpen(true);
              }
            }}
            onDragOver={(e) => {
              if (isDesktopMenu) return;
              e.preventDefault();
              e.stopPropagation();
              setIsDragOver(true);
            }}
            onDragLeave={(e) => {
              if (!e.currentTarget.contains(e.relatedTarget as Node)) {
                setIsDragOver(false);
              }
            }}
            onDrop={async (e) => {
              if (isDesktopMenu || !folder) return;
              e.preventDefault();
              e.stopPropagation();
              setIsDragOver(false);
              setDropError(null);

              if (!e.dataTransfer.files || e.dataTransfer.files.length === 0) {
                return;
              }

              const existingPaths = new Set(
                folder.apps.map((a) =>
                  a.path.trim().replace(/\//g, "\\").toLowerCase()
                )
              );
              let skippedUnsupported = 0;
              let skippedMissing = 0;

              for (let i = 0; i < e.dataTransfer.files.length; i++) {
                const file = e.dataTransfer.files[i];
                const filePath: string =
                  (file as File & { path?: string }).path || file.name;
                if (!filePath) continue;

                if (!SUPPORTED_DROP_EXT.test(filePath)) {
                  skippedUnsupported++;
                  continue;
                }
                if (isLikelySelfShortcut(filePath, useFolderStore.getState().folders)) {
                  skippedUnsupported++;
                  continue;
                }
                const normKey = filePath.trim().replace(/\//g, "\\").toLowerCase();
                if (existingPaths.has(normKey)) {
                  continue;
                }

                const exists = await validateApp(filePath);
                if (!exists) {
                  skippedMissing++;
                  continue;
                }

                const base = filePath.split(/[\/\\]/).pop() ?? filePath;
                const fallbackName = base.replace(SUPPORTED_DROP_EXT, "");
                const resolvedName = await resolveTargetName(filePath);
                const appName = resolvedName || fallbackName;
                const extracted = await extractIcon(filePath);
                const icon = extracted || "icon:app";

                try {
                  await addApp(
                    folder.id,
                    appName,
                    filePath,
                    undefined,
                    undefined,
                    icon
                  );
                  existingPaths.add(normKey);
                } catch (err) {
                  setDropError(
                    typeof err === "string"
                      ? err
                      : "Could not add dropped item."
                  );
                }
              }

              if (skippedUnsupported > 0 && skippedMissing > 0) {
                setDropError(
                  "Some dropped items were unsupported or missing and were skipped."
                );
              } else if (skippedMissing > 0) {
                setDropError("Dropped target file could not be found.");
              } else if (skippedUnsupported > 0) {
                setDropError(
                  "Only .exe, .lnk, .bat, .cmd, and .url shortcuts can be added."
                );
              }
            }}
            style={{
              width: devBackdrop ? cardWidth : "100%",
              height: "100%",
              isolation: "isolate",
              ...surfaceTokens.style,
              borderColor: isDragOver
                ? "var(--df-accent)"
                : editMode
                ? "var(--df-accent)"
                : surfaceTokens.borderColor,
            }}
            className={clsx(
              "relative rounded-[10px] border overflow-hidden text-df-primary transition-[border-color] duration-100",
              isDragOver && "ring-2 ring-df-accent/40"
            )}
          >
            {isDesktopMenu ? (
              /* Custom Desktop Right-Click Context Menu */
              <div
                role="menu"
                aria-label={`${folder.name} actions`}
                onKeyDown={handleMenuKeyDown}
                className="p-1.5 flex flex-col gap-0.5 select-none"
              >
                <div className="px-2 py-1.5 border-b border-df-subtle flex items-center justify-between gap-2 mb-0.5">
                  <span className="text-[12px] font-semibold text-df-primary truncate">
                    {folder.name}
                  </span>
                  <span className="text-[11px] text-df-muted shrink-0">
                    {folder.apps.length}
                  </span>
                </div>

                {confirmDelete ? (
                  <div className="p-2 flex flex-col gap-2">
                    <p className="text-[11.5px] text-df-secondary leading-[15px]">
                      Delete folder <strong className="text-df-primary">{folder.name}</strong>?
                      Installed apps will not be uninstalled.
                    </p>
                    <div className="flex items-center justify-end gap-1.5">
                      <button
                        type="button"
                        onClick={() => setConfirmDelete(false)}
                        className="h-6 px-2 rounded-df-sm bg-df-control hover:bg-df-control-hover text-[11.5px] text-df-primary"
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          dismiss();
                          await deleteFolder(folder.id);
                        }}
                        className="h-6 px-2 rounded-df-sm bg-df-danger-bg border border-df-danger-border text-[11.5px] font-medium text-df-danger"
                      >
                        Delete
                      </button>
                    </div>
                  </div>
                ) : (
                  <>
                    <MenuItemButton
                      icon={<FolderOpen size={14} />}
                      label="Open folder"
                      onClick={async () => {
                        dismiss();
                        await openFolder(folder.id);
                      }}
                    />
                    <MenuItemButton
                      icon={<Plus size={14} />}
                      label="Add application…"
                      onClick={() => {
                        dismiss();
                        addAppInDashboard(folder.id).catch(() => {});
                      }}
                    />
                    <MenuItemButton
                      icon={<Pencil size={14} />}
                      label="Edit folder"
                      onClick={() => {
                        dismiss();
                        editFolderInDashboard(folder.id).catch(() => {});
                      }}
                    />
                    <div className="h-px bg-df-subtle my-1" />
                    <MenuItemButton
                      icon={<Trash2 size={14} />}
                      label="Delete folder"
                      danger
                      onClick={() => setConfirmDelete(true)}
                    />
                  </>
                )}
              </div>
            ) : (
              /* Quiet Fluent Floating Folder */
              <>
                {/* Optional Header Bar */}
                {showHeader ? (
                  <div
                    onDoubleClick={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                    }}
                    onMouseDown={handleWindowDragStart}
                    style={{ height: dm.headerHeight }}
                    className={clsx(
                      "flex items-center justify-between gap-2 cursor-move select-none",
                      isCompact ? "px-2.5" : "px-3"
                    )}
                  >
                    <span
                      title={folder.name}
                      className={clsx(
                        dm.headerTitleClass,
                        "text-df-primary truncate pointer-events-none"
                      )}
                    >
                      {folder.name}
                    </span>

                    <div
                      className="flex items-center gap-0.5 shrink-0 no-drag"
                      onMouseDown={(e) => e.stopPropagation()}
                    >
                      {folder.apps.length >= 2 && !autoSearch && (
                        <button
                          type="button"
                          onClick={() => {
                            setSearchOpen((v) => !v);
                            if (searchOpen) setSearchQuery("");
                          }}
                          className={clsx(
                            dm.headerBtnClass,
                            "rounded-df-sm flex items-center justify-center transition-colors",
                            searchOpen
                              ? "bg-df-selected text-df-accent"
                              : "text-df-muted hover:text-df-primary hover:bg-df-hover"
                          )}
                          title="Search apps (Ctrl+F)"
                          aria-label="Search apps"
                        >
                          <Search size={isCompact ? 12 : 13} />
                        </button>
                      )}

                      <button
                        type="button"
                        onClick={() => {
                          setContextMenu(null);
                          setFolderMenuOpen((v) => !v);
                        }}
                        aria-haspopup="menu"
                        aria-expanded={folderMenuOpen}
                        className={clsx(
                          dm.headerBtnClass,
                          "rounded-df-sm flex items-center justify-center transition-colors",
                          folderMenuOpen
                            ? "bg-df-pressed text-df-primary"
                            : "text-df-muted hover:text-df-primary hover:bg-df-hover"
                        )}
                        title="Folder options"
                        aria-label="Folder options"
                      >
                        <MoreHorizontal size={isCompact ? 13 : 14} />
                      </button>

                      <button
                        type="button"
                        onClick={dismiss}
                        className={clsx(
                          dm.headerBtnClass,
                          "rounded-df-sm flex items-center justify-center text-df-muted hover:text-df-primary hover:bg-df-hover transition-colors"
                        )}
                        title="Close (Esc)"
                        aria-label="Close folder"
                      >
                        <X size={isCompact ? 12.5 : 13.5} />
                      </button>
                    </div>
                  </div>
                ) : (
                  /* Header hidden: unobtrusive floating corner controls only on hover / focus / editing */
                  <div
                    className={clsx(
                      "absolute top-1.5 right-1.5 z-20 flex items-center gap-0.5 rounded-df-sm px-0.5 py-0.5 bg-df-floating/95 border border-df-subtle transition-opacity duration-100 no-drag",
                      headerControlsHover || folderMenuOpen || editMode
                        ? "opacity-100"
                        : "opacity-0 pointer-events-none focus-within:opacity-100 focus-within:pointer-events-auto"
                    )}
                    onMouseDown={(e) => e.stopPropagation()}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        setContextMenu(null);
                        setFolderMenuOpen((v) => !v);
                      }}
                      aria-haspopup="menu"
                      aria-expanded={folderMenuOpen}
                      className="w-5 h-5 rounded-[4px] flex items-center justify-center text-df-secondary hover:text-df-primary hover:bg-df-hover"
                      title="Folder options"
                      aria-label="Folder options"
                    >
                      <MoreHorizontal size={12} />
                    </button>
                    <button
                      type="button"
                      onClick={dismiss}
                      className="w-5 h-5 rounded-[4px] flex items-center justify-center text-df-secondary hover:text-df-primary hover:bg-df-hover"
                      title="Close (Esc)"
                      aria-label="Close folder"
                    >
                      <X size={11.5} />
                    </button>
                  </div>
                )}

                {/* Contextual Edit Mode Strip */}
                {editMode && (
                  <div
                    style={{ height: dm.editBarHeight }}
                    className="px-2.5 flex items-center justify-between gap-2 bg-df-accent-subtle border-y border-df-accent/25 no-drag"
                  >
                    <span className="text-[11px] font-medium text-df-accent truncate">
                      Editing · drag to reorder
                    </span>
                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        type="button"
                        onClick={() => {
                          dismiss();
                          addAppInDashboard(folder.id).catch(() => {});
                        }}
                        className="h-5 px-1.5 rounded-[4px] bg-df-control hover:bg-df-control-hover border border-df-subtle text-[11px] text-df-primary flex items-center gap-1"
                        title="Add application"
                      >
                        <Plus size={11} />
                        <span>Add</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => setEditMode(false)}
                        className="h-5 px-2 rounded-[4px] bg-df-accent hover:bg-df-accent-hover text-[11px] font-medium text-df-accent-fg flex items-center gap-1"
                      >
                        <Check size={11} />
                        <span>Done</span>
                      </button>
                    </div>
                  </div>
                )}

                {/* Optional Search Bar (auto for 9+ apps, or Ctrl+F / button / typing) */}
                {showSearchBar && (
                  <div className={clsx(isCompact ? "px-2.5 pt-0.5 pb-1.5" : "px-3 pt-1 pb-1.5", "no-drag")}>
                    <div className="relative flex items-center">
                      <Search
                        size={isCompact ? 11.5 : 12.5}
                        className="absolute left-2 text-df-muted pointer-events-none"
                      />
                      <input
                        ref={searchInputRef}
                        type="text"
                        value={searchQuery}
                        onChange={(e) => setSearchQuery(e.target.value)}
                        placeholder="Search apps"
                        aria-label="Search applications in folder"
                        className={clsx(
                          "w-full rounded-df-sm bg-df-control border border-df-subtle focus:border-df-accent focus:ring-1 focus:ring-df-accent/40 text-df-primary pl-7 pr-6 placeholder:text-df-muted outline-none focus-visible:outline-none transition-colors",
                          isCompact ? "h-[24px] text-[11.5px]" : "h-[26px] text-[12px]"
                        )}
                      />
                      {(searchQuery || !autoSearch) && (
                        <button
                          type="button"
                          onClick={() => {
                            if (searchQuery) {
                              setSearchQuery("");
                              searchInputRef.current?.focus();
                            } else {
                              setSearchOpen(false);
                            }
                          }}
                          className="absolute right-1 p-0.5 rounded-[3px] text-df-muted hover:text-df-primary"
                          aria-label={searchQuery ? "Clear search" : "Close search"}
                        >
                          <X size={11.5} />
                        </button>
                      )}
                    </div>
                  </div>
                )}

                {/* Inline Error Feedback (never dismisses on launch failure) */}
                {(launchError || dropError) && (
                  <div
                    role="alert"
                    className="mx-3 mb-1.5 px-2.5 py-2 rounded-df-sm bg-df-danger-bg border border-df-danger-border flex items-start gap-2 text-[11px] text-df-danger no-drag"
                  >
                    <AlertCircle size={13} className="shrink-0 mt-0.5" />
                    <div className="flex-1 min-w-0">
                      <p className="leading-[15px] break-words">
                        {launchError || dropError}
                      </p>
                      {launchError && (
                        <button
                          type="button"
                          onClick={() => {
                            dismiss();
                            editFolderInDashboard(folder.id).catch(() => {});
                          }}
                          className="mt-1 underline text-[10.5px] font-medium hover:opacity-85"
                        >
                          Repair or edit in DeskFolder
                        </button>
                      )}
                    </div>
                    <button
                      type="button"
                      onClick={() => {
                        setLaunchError(null);
                        setDropError(null);
                      }}
                      className="text-df-danger/80 hover:text-df-danger shrink-0"
                      aria-label="Dismiss error"
                    >
                      <X size={11.5} />
                    </button>
                  </div>
                )}

                {/* Empty Folder State vs Search No-Results vs App Grid */}
                {folder.apps.length === 0 ? (
                  <div className="px-4 py-3.5 flex flex-col items-center justify-center text-center gap-1.5 no-drag">
                    <span className="text-[12px] font-medium text-df-primary">
                      This folder is empty
                    </span>
                    <span className="text-[11px] text-df-secondary leading-[15px]">
                      Drop shortcuts here or add apps from DeskFolder.
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        dismiss();
                        addAppInDashboard(folder.id).catch(() => {});
                      }}
                      className="mt-1 h-7 px-3 rounded-df-sm bg-df-accent hover:bg-df-accent-hover text-df-accent-fg text-[12px] font-medium flex items-center gap-1.5 transition-colors"
                    >
                      <Plus size={13} />
                      <span>Add applications</span>
                    </button>
                  </div>
                ) : displayApps.length === 0 ? (
                  <div className="px-4 py-5 flex flex-col items-center justify-center text-center gap-1.5 no-drag">
                    <span className="text-[12px] text-df-secondary">
                      No apps match “{searchQuery}”
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        setSearchQuery("");
                        searchInputRef.current?.focus();
                      }}
                      className="text-[11.5px] text-df-accent hover:underline"
                    >
                      Clear search
                    </button>
                  </div>
                ) : (
                  <div
                    className="overflow-y-auto overflow-x-hidden"
                    style={{
                      paddingLeft: dm.padX,
                      paddingRight: dm.padX,
                      paddingTop: showHeader ? 2 : dm.padY,
                      paddingBottom: dm.padY,
                      maxHeight: maxGridHeight + dm.padY + 4,
                    }}
                  >
                    <DndContext
                      sensors={sensors}
                      collisionDetection={closestCenter}
                      onDragStart={handleDragStart}
                      onDragEnd={handleDragEnd}
                    >
                      <SortableContext
                        items={displayApps.map((a) => a.id)}
                        strategy={rectSortingStrategy}
                      >
                        <div
                          className="grid justify-center"
                          style={{
                            gridTemplateColumns: `repeat(${effectiveCols}, ${dm.tileWidth}px)`,
                            gap: `${dm.tileGap}px`,
                          }}
                          onKeyDown={(e) => {
                            if (
                              e.key !== "ArrowRight" &&
                              e.key !== "ArrowLeft" &&
                              e.key !== "ArrowDown" &&
                              e.key !== "ArrowUp" &&
                              e.key !== "Home" &&
                              e.key !== "End"
                            ) {
                              return;
                            }
                            const tiles = Array.from(
                              overlayRef.current?.querySelectorAll<HTMLElement>(
                                "[data-tile-id]"
                              ) ?? []
                            );
                            const idx = tiles.indexOf(
                              document.activeElement as HTMLElement
                            );
                            if (idx < 0) return;
                            e.preventDefault();

                            // Alt+Arrow reorders directly inside Edit Mode
                            if (editMode && e.altKey && e.key !== "Home" && e.key !== "End") {
                              const appId = tiles[idx].dataset.tileId;
                              if (appId) {
                                const dirMap = {
                                  ArrowLeft: "left",
                                  ArrowRight: "right",
                                  ArrowUp: "up",
                                  ArrowDown: "down",
                                } as const;
                                handleKeyboardReorder(appId, dirMap[e.key], effectiveCols);
                              }
                              return;
                            }

                            const next = nextGridIndex(
                              idx,
                              tiles.length,
                              effectiveCols,
                              e.key
                            );
                            if (next >= 0) tiles[next]?.focus();
                          }}
                        >
                          {displayApps.map((app) =>
                            editMode && !searchQuery.trim() ? (
                              <SortableEditTile
                                key={app.id}
                                app={app}
                                showLabel={showLabels}
                                tileWidth={dm.tileWidth}
                                tileHeight={tileHeight}
                                iconSize={dm.iconSize}
                                labelClass={dm.labelClass}
                                onRemove={() => removeApp(folder.id, app.id)}
                                onContextMenu={(e) => {
                                  e.preventDefault();
                                  e.stopPropagation();
                                  openAppContextMenu(
                                    app,
                                    e.clientX,
                                    e.clientY,
                                    cardWidth
                                  );
                                }}
                              />
                            ) : (
                              <LauncherAppTile
                                key={app.id}
                                app={app}
                                showLabel={showLabels}
                                tileWidth={dm.tileWidth}
                                tileHeight={tileHeight}
                                iconSize={dm.iconSize}
                                labelClass={dm.labelClass}
                                editMode={editMode}
                                onLaunch={() => handleLaunch(app)}
                                onRemove={() => removeApp(folder.id, app.id)}
                                onContextMenu={(e) => {
                                  e.preventDefault();
                                  e.stopPropagation();
                                  openAppContextMenu(
                                    app,
                                    e.clientX,
                                    e.clientY,
                                    cardWidth
                                  );
                                }}
                                onKeyboardMenu={(el) => {
                                  const r = el.getBoundingClientRect();
                                  openAppContextMenu(
                                    app,
                                    r.left + r.width / 2,
                                    r.top + r.height / 2,
                                    cardWidth
                                  );
                                }}
                              />
                            )
                          )}
                        </div>
                      </SortableContext>
                    </DndContext>
                  </div>
                )}

                {/* Folder Contextual Menu (3 items) */}
                {folderMenuOpen && (
                  <div
                    ref={folderMenuRef}
                    role="menu"
                    aria-label="Folder options"
                    onKeyDown={handleMenuKeyDown}
                    onClick={(e) => e.stopPropagation()}
                    className={clsx(
                      "absolute right-2 z-50 w-auto rounded-df-md bg-df-floating border border-df-strong p-1 flex flex-col gap-0.5 no-drag select-none",
                      isCompact ? "top-8 min-w-[152px]" : "top-9 min-w-[164px]"
                    )}
                  >
                    <MenuItemButton
                      icon={<Plus size={isCompact ? 12.5 : 13} />}
                      label="Add application…"
                      compact={isCompact}
                      onClick={() => {
                        const targetFolderId = folder.id;
                        setFolderMenuOpen(false);
                        dismiss();
                        addAppInDashboard(targetFolderId).catch(() => {});
                      }}
                    />
                    <MenuItemButton
                      icon={<SlidersHorizontal size={isCompact ? 12.5 : 13} />}
                      label={editMode ? "Done editing" : "Edit grid"}
                      compact={isCompact}
                      disabled={folder.apps.length === 0}
                      onClick={() => {
                        setFolderMenuOpen(false);
                        setEditMode((v) => !v);
                      }}
                    />
                    <MenuItemButton
                      icon={<X size={isCompact ? 12.5 : 13} />}
                      label="Close"
                      shortcut="Esc"
                      compact={isCompact}
                      onClick={() => {
                        setFolderMenuOpen(false);
                        dismiss();
                      }}
                    />
                  </div>
                )}

                {/* App Contextual Menu */}
                {contextMenu && (
                  <div
                    ref={appMenuRef}
                    role="menu"
                    aria-label={`${contextMenu.app.name} actions`}
                    onKeyDown={handleMenuKeyDown}
                    style={{
                      top: contextMenu.y,
                      left: contextMenu.x,
                    }}
                    className="absolute z-50 w-[188px] rounded-df-md bg-df-floating border border-df-strong p-1 flex flex-col gap-0.5 no-drag select-none"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <MenuItemButton
                      icon={<Play size={13} />}
                      label="Open"
                      onClick={() => {
                        const app = contextMenu.app;
                        setContextMenu(null);
                        handleLaunch(app);
                      }}
                    />
                    {!isUrlTarget(contextMenu.app.path) && (
                      <MenuItemButton
                        icon={<FolderOpen size={13} />}
                        label="Open file location"
                        onClick={() => {
                          const app = contextMenu.app;
                          setContextMenu(null);
                          revealInExplorer(app.path).catch(() => {});
                        }}
                      />
                    )}
                    {contextMenu.app.missing && (
                      <MenuItemButton
                        icon={<FolderSearch size={13} />}
                        label="Locate missing target…"
                        onClick={() => {
                          setContextMenu(null);
                          dismiss();
                          editFolderInDashboard(folder.id).catch(() => {});
                        }}
                      />
                    )}
                    <MenuItemButton
                      icon={<Pencil size={13} />}
                      label="Edit application"
                      onClick={() => {
                        setContextMenu(null);
                        dismiss();
                        editFolderInDashboard(folder.id).catch(() => {});
                      }}
                    />
                    <div className="h-px bg-df-subtle my-0.5" />
                    <MenuItemButton
                      icon={<Trash2 size={13} />}
                      label="Remove from folder"
                      title="Removes this shortcut from the folder only. Does not uninstall the application."
                      danger
                      onClick={async () => {
                        const appId = contextMenu.app.id;
                        setContextMenu(null);
                        await removeApp(folder.id, appId);
                      }}
                    />
                  </div>
                )}
              </>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
};

// ----------------------------------------------------------------
// Shared Quiet Fluent Menu Item
// ----------------------------------------------------------------

const MenuItemButton: React.FC<{
  icon: React.ReactNode;
  label: string;
  shortcut?: string;
  danger?: boolean;
  disabled?: boolean;
  compact?: boolean;
  title?: string;
  onClick: () => void;
}> = ({ icon, label, shortcut, danger, disabled, compact, title, onClick }) => (
  <button
    type="button"
    role="menuitem"
    disabled={disabled}
    title={title}
    onClick={onClick}
    className={clsx(
      "w-full px-2 rounded-df-sm flex items-center justify-between gap-2 text-left cursor-default transition-colors duration-75 outline-none",
      compact ? "h-[26px] text-[11.5px]" : "h-[28px] text-[12px]",
      disabled && "opacity-40 pointer-events-none",
      danger
        ? "text-df-danger hover:bg-df-danger-bg focus-visible:bg-df-danger-bg"
        : "text-df-primary hover:bg-df-hover focus-visible:bg-df-hover"
    )}
  >
    <span className="flex items-center gap-2 min-w-0">
      <span
        className={clsx(
          "shrink-0",
          danger ? "text-df-danger" : "text-df-secondary"
        )}
      >
        {icon}
      </span>
      <span className="truncate">{label}</span>
    </span>
    {shortcut && (
      <span className="text-[10.5px] text-df-muted shrink-0">{shortcut}</span>
    )}
  </button>
);

// ----------------------------------------------------------------
// Launcher App Tile (no drag listeners -> zero click latency)
// ----------------------------------------------------------------

interface LauncherAppTileProps {
  app: AppEntry;
  showLabel: boolean;
  tileWidth: number;
  tileHeight: number;
  iconSize: number;
  labelClass: string;
  editMode: boolean;
  onLaunch: () => void;
  onRemove: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
  onKeyboardMenu: (el: HTMLElement) => void;
}

const LauncherAppTile: React.FC<LauncherAppTileProps> = ({
  app,
  showLabel,
  tileWidth,
  tileHeight,
  iconSize,
  labelClass,
  editMode,
  onLaunch,
  onRemove,
  onContextMenu,
  onKeyboardMenu,
}) => (
  <div
    tabIndex={0}
    role="button"
    aria-label={app.missing ? `${app.name} (target missing)` : app.name}
    data-tile-id={app.id}
    onClick={onLaunch}
    onContextMenu={onContextMenu}
    onKeyDown={(e) => {
      if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
        e.preventDefault();
        onKeyboardMenu(e.currentTarget);
      }
    }}
    title={
      app.missing ? `${app.name} — Target file missing` : app.name
    }
    style={{ width: tileWidth, height: tileHeight }}
    className={clsx(
      "relative flex flex-col items-center justify-center gap-1 px-1 rounded-df-md select-none outline-none no-drag cursor-default transition-colors duration-[90ms]",
      "hover:bg-df-hover active:bg-df-pressed"
    )}
  >
    <div className="relative flex items-center justify-center">
      <AppIcon
        value={app.icon}
        size={iconSize}
        missing={app.missing}
        shape={iconSize <= 34 ? "rounded-[7px]" : "rounded-[8px]"}
      />
      {editMode && (
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            onRemove();
          }}
          aria-label={`Remove ${app.name} from folder`}
          title="Remove from folder (does not uninstall)"
          className="absolute -top-1.5 -right-1.5 w-4 h-4 rounded-full bg-df-floating border border-df-strong text-df-secondary hover:text-df-danger flex items-center justify-center shadow-sm"
        >
          <X size={10} />
        </button>
      )}
    </div>
    {showLabel && (
      <span
        className={clsx(
          labelClass,
          "font-normal text-df-primary/95 truncate w-full text-center"
        )}
      >
        {app.name}
      </span>
    )}
  </div>
);

// ----------------------------------------------------------------
// Sortable App Tile (active only inside Edit Mode)
// ----------------------------------------------------------------

interface SortableEditTileProps {
  app: AppEntry;
  showLabel: boolean;
  tileWidth: number;
  tileHeight: number;
  iconSize: number;
  labelClass: string;
  onRemove: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
}

const SortableEditTile: React.FC<SortableEditTileProps> = ({
  app,
  showLabel,
  tileWidth,
  tileHeight,
  iconSize,
  labelClass,
  onRemove,
  onContextMenu,
}) => {
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: app.id });

  return (
    <div
      ref={setNodeRef}
      style={{
        transform: CSS.Transform.toString(transform),
        transition,
        zIndex: isDragging ? 40 : undefined,
        width: tileWidth,
        height: tileHeight,
      }}
      {...attributes}
      {...listeners}
      onContextMenu={onContextMenu}
      tabIndex={0}
      role="button"
      aria-label={`Reorder ${app.name}. Press Alt plus arrow keys to move.`}
      data-tile-id={app.id}
      title={`${app.name} — Drag or use Alt+Arrows to reorder`}
      className={clsx(
        "relative group flex flex-col items-center justify-center gap-1 px-1 rounded-df-md select-none outline-none no-drag cursor-grab active:cursor-grabbing transition-colors duration-[90ms]",
        isDragging
          ? "bg-df-pressed ring-1 ring-df-accent/50"
          : "bg-df-hover/40 hover:bg-df-hover border border-dashed border-df-strong/70"
      )}
    >
      <div className="relative flex items-center justify-center">
        <AppIcon
          value={app.icon}
          size={iconSize}
          missing={app.missing}
          shape={iconSize <= 34 ? "rounded-[7px]" : "rounded-[8px]"}
        />
        <button
          type="button"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => {
            e.stopPropagation();
            onRemove();
          }}
          aria-label={`Remove ${app.name} from folder`}
          title="Remove from folder (does not uninstall)"
          className="absolute -top-1.5 -right-2 w-4 h-4 rounded-full bg-df-floating border border-df-strong text-df-secondary hover:text-df-danger hover:border-df-danger-border flex items-center justify-center shadow-sm"
        >
          <X size={10} />
        </button>
      </div>
      {showLabel && (
        <span
          className={clsx(
            labelClass,
            "font-normal text-df-primary/95 truncate w-full text-center"
          )}
        >
          {app.name}
        </span>
      )}
    </div>
  );
};

export default Overlay;
