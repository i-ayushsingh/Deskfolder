// ============================================================
// DeskFolder — Compact Dashboard Folder Row
// ============================================================

import React, { useRef, useState } from "react";
import { useSortable } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import clsx from "clsx";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  Copy,
  ExternalLink,
  GripVertical,
  MoreHorizontal,
  Pencil,
  Trash2,
  Wrench,
} from "lucide-react";
import type { Folder } from "../lib/types";
import { appCountLabel, extractIcon, isLikelySelfShortcut, resolveTargetName } from "../lib/tauri";
import { useFolderStore } from "../lib/store";
import FolderIconPreview from "./ui/FolderIconPreview";
import { IconButton } from "./ui/Controls";
import { ContextMenu, type ContextMenuItem } from "./ui/Overlays";

export interface FolderRowProps {
  folder: Folder;
  index: number;
  totalCount: number;
  canReorder: boolean;
  onEdit: () => void;
  onOpenPopup: () => void;
  onDuplicate: () => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  onRepairShortcut: () => void;
  onRequestDelete: () => void;
  onNotify: (type: "success" | "error", message: string) => void;
}

export const FolderRow: React.FC<FolderRowProps> = ({
  folder,
  index,
  totalCount,
  canReorder,
  onEdit,
  onOpenPopup,
  onDuplicate,
  onMoveUp,
  onMoveDown,
  onRepairShortcut,
  onRequestDelete,
  onNotify,
}) => {
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({
    id: folder.id,
    disabled: !canReorder,
  });

  const addApp = useFolderStore((s) => s.addApp);
  const allFolders = useFolderStore((s) => s.folders);

  const [isFileDragOver, setIsFileDragOver] = useState(false);
  const [menuState, setMenuState] = useState<{
    open: boolean;
    point: { x: number; y: number } | null;
  }>({ open: false, point: null });
  const menuBtnRef = useRef<HTMLButtonElement>(null);

  const isShortcutMissing =
    Boolean(folder.shortcutStatus) && folder.shortcutStatus !== "ok";
  const missingTargetCount = folder.apps.filter((a) => a.missing).length;

  const sortLabel =
    folder.sortBy === "alphabetical"
      ? "A–Z"
      : folder.sortBy === "mru"
      ? "Recent"
      : null;

  const style: React.CSSProperties = {
    transform: CSS.Transform.toString(transform),
    transition,
    opacity: isDragging ? 0.55 : 1,
    zIndex: isDragging ? 20 : undefined,
  };

  const handleFileDrop = async (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    e.stopPropagation();
    setIsFileDragOver(false);

    if (!e.dataTransfer.files || e.dataTransfer.files.length === 0) return;

    let added = 0;
    for (let i = 0; i < e.dataTransfer.files.length; i++) {
      const file = e.dataTransfer.files[i];
      const filePath = (file as unknown as { path?: string }).path;
      if (!filePath) continue;

      if (isLikelySelfShortcut(filePath, allFolders)) {
        onNotify("error", "DeskFolder folder shortcuts cannot be added inside a folder.");
        continue;
      }

      const resolvedName =
        (await resolveTargetName(filePath)) ??
        (filePath.split(/[\/\\]/).pop() ?? filePath).replace(
          /\.(exe|lnk|bat|cmd|url)$/i,
          ""
        );
      const extracted = await extractIcon(filePath);
      try {
        await addApp(
          folder.id,
          resolvedName,
          filePath,
          undefined,
          undefined,
          extracted || "icon:app"
        );
        added += 1;
      } catch (err) {
        onNotify(
          "error",
          err instanceof Error ? err.message : "Failed to add dropped application"
        );
      }
    }

    if (added > 0) {
      onNotify(
        "success",
        `Added ${added === 1 ? "1 application" : `${added} applications`} to "${folder.name}"`
      );
    }
  };

  const menuItems: ContextMenuItem[] = [
    {
      id: "open",
      label: "Open folder popup",
      icon: <ExternalLink size={14} strokeWidth={1.75} />,
      onSelect: onOpenPopup,
    },
    {
      id: "edit",
      label: "Edit folder",
      icon: <Pencil size={14} strokeWidth={1.75} />,
      onSelect: onEdit,
    },
    {
      id: "duplicate",
      label: "Duplicate folder",
      icon: <Copy size={14} strokeWidth={1.75} />,
      onSelect: onDuplicate,
    },
    ...(totalCount > 1 && canReorder
      ? [
          {
            id: "move-up",
            label: "Move up",
            icon: <ArrowUp size={14} strokeWidth={1.75} />,
            shortcutHint: "Alt+↑",
            disabled: index === 0,
            separatorBefore: true,
            onSelect: onMoveUp,
          },
          {
            id: "move-down",
            label: "Move down",
            icon: <ArrowDown size={14} strokeWidth={1.75} />,
            shortcutHint: "Alt+↓",
            disabled: index === totalCount - 1,
            onSelect: onMoveDown,
          },
        ]
      : []),
    {
      id: "repair",
      label: isShortcutMissing
        ? "Recreate desktop shortcut"
        : "Rebuild desktop shortcut",
      icon: <Wrench size={14} strokeWidth={1.75} />,
      separatorBefore: !(totalCount > 1 && canReorder),
      onSelect: onRepairShortcut,
    },
    {
      id: "delete",
      label: "Delete folder…",
      icon: <Trash2 size={14} strokeWidth={1.75} />,
      danger: true,
      separatorBefore: true,
      onSelect: onRequestDelete,
    },
  ];

  return (
    <div
      ref={setNodeRef}
      style={style}
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes("Files")) {
          e.preventDefault();
          e.stopPropagation();
          setIsFileDragOver(true);
        }
      }}
      onDragLeave={(e) => {
        e.preventDefault();
        setIsFileDragOver(false);
      }}
      onDrop={handleFileDrop}
      onContextMenu={(e) => {
        e.preventDefault();
        setMenuState({ open: true, point: { x: e.clientX, y: e.clientY } });
      }}
      className={clsx(
        "group relative flex items-center gap-2.5 px-2.5 py-2 transition-colors duration-100 select-none",
        isFileDragOver
          ? "bg-df-selected ring-1 ring-inset ring-df-accent"
          : menuState.open
          ? "bg-df-hover"
          : "hover:bg-df-hover"
      )}
    >
      {/* Drag Handle */}
      {totalCount > 1 && (
        <button
          type="button"
          {...attributes}
          {...listeners}
          disabled={!canReorder}
          aria-label={`Reorder ${folder.name}`}
          title={
            canReorder
              ? "Drag to reorder (or press Alt+Up / Alt+Down on row)"
              : "Clear search to reorder folders"
          }
          onClick={(e) => e.stopPropagation()}
          className={clsx(
            "w-5 h-7 rounded-[4px] flex items-center justify-center text-df-muted shrink-0 transition-colors",
            canReorder
              ? "hover:text-df-primary hover:bg-df-pressed cursor-grab active:cursor-grabbing"
              : "opacity-30 cursor-default"
          )}
        >
          <GripVertical size={14} strokeWidth={1.75} />
        </button>
      )}

      {/* Primary Row Activation Target (Edit Folder) */}
      <div
        role="button"
        tabIndex={0}
        aria-label={`${folder.name}, ${appCountLabel(folder)}. Press Enter to edit.`}
        onClick={onEdit}
        onKeyDown={(e) => {
          if (e.altKey && canReorder && e.key === "ArrowUp" && index > 0) {
            e.preventDefault();
            onMoveUp();
            return;
          }
          if (
            e.altKey &&
            canReorder &&
            e.key === "ArrowDown" &&
            index < totalCount - 1
          ) {
            e.preventDefault();
            onMoveDown();
            return;
          }
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            onEdit();
          }
        }}
        className="flex items-center gap-3 min-w-0 flex-1 rounded-df-sm py-0.5 pr-1 cursor-pointer text-left"
      >
        <FolderIconPreview
          apps={folder.apps}
          gridPreview={folder.gridPreview ?? "2x2"}
          size={38}
        />

        <div className="flex flex-col min-w-0 flex-1">
          <div className="flex items-center gap-2 min-w-0">
            <span
              title={folder.name}
              className="text-[13.5px] font-medium text-df-primary leading-[18px] truncate"
            >
              {folder.name}
            </span>
          </div>

          <div className="flex items-center gap-1.5 text-[12px] text-df-secondary leading-[16px] mt-0.5 flex-wrap">
            <span>{appCountLabel(folder)}</span>

            {sortLabel && (
              <>
                <span className="text-df-muted">·</span>
                <span>{sortLabel}</span>
              </>
            )}

            {isShortcutMissing && (
              <>
                <span className="text-df-muted">·</span>
                <span className="inline-flex items-center gap-1 text-df-warning font-medium">
                  <AlertTriangle size={12} strokeWidth={2} />
                  <span>Shortcut missing</span>
                </span>
              </>
            )}

            {!isShortcutMissing && missingTargetCount > 0 && (
              <>
                <span className="text-df-muted">·</span>
                <span className="inline-flex items-center gap-1 text-df-warning">
                  <AlertTriangle size={12} strokeWidth={2} />
                  <span>
                    {missingTargetCount} missing{" "}
                    {missingTargetCount === 1 ? "target" : "targets"}
                  </span>
                </span>
              </>
            )}
          </div>
        </div>
      </div>

      {/* Inline Quick Actions */}
      <div
        className="flex items-center gap-1 shrink-0"
        onClick={(e) => e.stopPropagation()}
      >
        {isShortcutMissing && (
          <button
            type="button"
            onClick={onRepairShortcut}
            title="Recreate missing desktop shortcut"
            className="h-7 px-2 rounded-df-sm text-[11.5px] font-medium bg-df-warning-bg text-df-warning border border-df-warning-border hover:opacity-90 transition-opacity"
          >
            Repair
          </button>
        )}

        <IconButton
          label={`Edit ${folder.name}`}
          size="sm"
          onClick={onEdit}
        >
          <Pencil size={14} strokeWidth={1.75} />
        </IconButton>

        <IconButton
          ref={menuBtnRef}
          label={`More actions for ${folder.name}`}
          size="sm"
          active={menuState.open}
          aria-haspopup="menu"
          aria-expanded={menuState.open}
          onClick={() =>
            setMenuState((prev) => ({
              open: !prev.open,
              point: null,
            }))
          }
        >
          <MoreHorizontal size={15} strokeWidth={1.75} />
        </IconButton>
      </div>

      <ContextMenu
        open={menuState.open}
        anchorPoint={menuState.point}
        anchorEl={menuBtnRef.current}
        items={menuItems}
        onClose={() => setMenuState({ open: false, point: null })}
      />
    </div>
  );
};

export default FolderRow;
