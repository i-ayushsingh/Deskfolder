// ============================================================
// DeskFolder — In-Window Folder Creation & Editing View
// ============================================================

import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  DndContext,
  PointerSensor,
  closestCenter,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import {
  SortableContext,
  arrayMove,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import clsx from "clsx";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  FolderOpen,
  FolderSearch,
  GripVertical,
  MoreHorizontal,
  Pencil,
  Plus,
  Trash2,
} from "lucide-react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import type { AppEntry, Folder } from "../lib/types";
import {
  createUuid,
  extractIcon,
  isLikelySelfShortcut,
  isTauri,
  resolveTargetName,
  revealInExplorer,
  validateApp,
} from "../lib/tauri";
import { useFolderStore } from "../lib/store";
import AppIcon from "./AppIcon";
import AddAppDialog, { type AppDraftInput } from "./AddAppDialog";
import AppearanceSection, {
  type FolderAppearanceDraft,
} from "./AppearanceSection";
import FolderIconPreview from "./ui/FolderIconPreview";
import {
  BackButton,
  Button,
  IconButton,
  SearchInput,
  TextInput,
} from "./ui/Controls";
import { EmptyState, StatusBanner, StickyFooter } from "./ui/Layout";
import {
  ConfirmDialog,
  ContextMenu,
  type ContextMenuItem,
} from "./ui/Overlays";

interface FolderEditorViewProps {
  /** Existing folder when editing; null when creating a new folder */
  initialFolder: Folder | null;
  /** Open the Add Applications picker automatically on mount (e.g. from desktop "Add Application") */
  autoOpenPicker?: boolean;
  /** Monotonic trigger to open the picker even when this folder is already mounted */
  pickerRequestSeq?: number;
  /** Ref allowing parent navigation (e.g. Ctrl+, or external event) to check dirty state */
  dirtyStateRef?: React.MutableRefObject<boolean>;
  onCancelConfirmed: () => void;
  onSaved: (saved: Folder, isNew: boolean) => void;
  onNotify: (type: "success" | "error", message: string) => void;
}

function normalizeLayoutLabel(raw?: string): string {
  switch ((raw ?? "Default").toLowerCase()) {
    case "acrylic":
      return "Acrylic";
    case "solid":
      return "Solid";
    case "minimal":
      return "Minimal";
    default:
      return "Default";
  }
}

function serializeDraftSnapshot(
  name: string,
  apps: AppEntry[],
  appearance: FolderAppearanceDraft
): string {
  return JSON.stringify({
    name: name.trim(),
    apps: apps.map((a) => ({
      id: a.id,
      name: a.name,
      path: a.path,
      arguments: a.arguments ?? "",
      workingDir: a.workingDir ?? "",
      icon: a.icon,
    })),
    appearance,
  });
}

export const FolderEditorView: React.FC<FolderEditorViewProps> = ({
  initialFolder,
  autoOpenPicker = false,
  pickerRequestSeq,
  dirtyStateRef,
  onCancelConfirmed,
  onSaved,
  onNotify,
}) => {
  const isNew = !initialFolder;
  const saveFolder = useFolderStore((s) => s.saveFolder);
  const allFolders = useFolderStore((s) => s.folders);

  const initialName = initialFolder?.name ?? "";
  const initialApps = useMemo(
    () => (Array.isArray(initialFolder?.apps) ? initialFolder!.apps : []),
    [initialFolder]
  );
  const initialAppearance = useMemo<FolderAppearanceDraft>(
    () => ({
      gridPreview: initialFolder?.gridPreview === "3x3" ? "3x3" : "2x2",
      columns: Math.min(6, Math.max(3, initialFolder?.columns ?? 4)),
      layout: normalizeLayoutLabel(initialFolder?.layout),
      showHeader: initialFolder?.showHeader ?? true,
      showLabels: initialFolder?.showLabels ?? true,
      sortBy: initialFolder?.sortBy ?? "custom",
    }),
    [initialFolder]
  );

  const baselineSnapshot = useMemo(
    () => serializeDraftSnapshot(initialName, initialApps, initialAppearance),
    [initialName, initialApps, initialAppearance]
  );

  const [name, setName] = useState(initialName);
  const [nameError, setNameError] = useState<string | null>(null);
  const [apps, setApps] = useState<AppEntry[]>(initialApps);
  const [appearance, setAppearance] =
    useState<FolderAppearanceDraft>(initialAppearance);

  const [section, setSection] = useState<"applications" | "appearance">(
    "applications"
  );
  const [appSearch, setAppSearch] = useState("");
  const [pickerOpen, setPickerOpen] = useState(autoOpenPicker);
  const [editingApp, setEditingApp] = useState<AppEntry | null>(null);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [confirmDiscardOpen, setConfirmDiscardOpen] = useState(false);
  const [isFileDragOver, setIsFileDragOver] = useState(false);

  const nameInputRef = useRef<HTMLInputElement>(null);
  const lastPickerSeqRef = useRef<number | undefined>(pickerRequestSeq);

  useEffect(() => {
    if (
      pickerRequestSeq !== undefined &&
      pickerRequestSeq !== lastPickerSeqRef.current
    ) {
      lastPickerSeqRef.current = pickerRequestSeq;
      setEditingApp(null);
      setPickerOpen(true);
    }
  }, [pickerRequestSeq]);

  useEffect(() => {
    if (isNew && !autoOpenPicker) {
      nameInputRef.current?.focus();
    }
  }, [isNew, autoOpenPicker]);

  const currentSnapshot = useMemo(
    () => serializeDraftSnapshot(name, apps, appearance),
    [name, apps, appearance]
  );
  const isDirty = currentSnapshot !== baselineSnapshot;

  useEffect(() => {
    if (dirtyStateRef) {
      dirtyStateRef.current = isDirty;
    }
    return () => {
      if (dirtyStateRef) dirtyStateRef.current = false;
    };
  }, [isDirty, dirtyStateRef]);

  const requestLeave = useCallback(() => {
    if (saving) return;
    if (isDirty) {
      setConfirmDiscardOpen(true);
    } else {
      onCancelConfirmed();
    }
  }, [isDirty, saving, onCancelConfirmed]);

  const handleSave = useCallback(async () => {
    if (saving) return;
    const trimmedName = name.trim();
    if (!trimmedName) {
      setNameError("Enter a folder name.");
      nameInputRef.current?.focus();
      return;
    }

    setNameError(null);
    setSaveError(null);
    setSaving(true);
    try {
      const payload: Folder = {
        ...(initialFolder ?? {
          id: createUuid(),
          createdAt: new Date().toISOString(),
          iconType: "grid",
        }),
        name: trimmedName,
        apps,
        gridPreview: appearance.gridPreview,
        columns: appearance.columns,
        layout: appearance.layout,
        showHeader: appearance.showHeader,
        showLabels: appearance.showLabels,
        sortBy: appearance.sortBy,
      };

      const saved = await saveFolder(payload);
      onSaved(saved, isNew);
    } catch (err) {
      const msg =
        err instanceof Error ? err.message : String(err || "Failed to save folder");
      setSaveError(msg);
    } finally {
      setSaving(false);
    }
  }, [
    saving,
    name,
    initialFolder,
    apps,
    appearance,
    saveFolder,
    onSaved,
    isNew,
  ]);

  // Editor keyboard shortcuts (Ctrl+S to save, Escape to navigate back when no modal is open)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
        if (!pickerOpen && !confirmDiscardOpen) {
          e.preventDefault();
          handleSave();
        }
        return;
      }
      if (e.key === "Escape" && !pickerOpen && !confirmDiscardOpen) {
        const activeTag = (document.activeElement as HTMLElement)?.tagName;
        if (activeTag === "SELECT") return;
        e.preventDefault();
        requestLeave();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [pickerOpen, confirmDiscardOpen, handleSave, requestLeave]);

  // Detect duplicate display names inside folder so disambiguating path hints appear automatically
  const duplicateNames = useMemo(() => {
    const counts = new Map<string, number>();
    for (const a of apps) {
      const key = a.name.trim().toLowerCase();
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    const dups = new Set<string>();
    for (const [k, c] of counts.entries()) {
      if (c > 1) dups.add(k);
    }
    return dups;
  }, [apps]);

  const filteredApps = useMemo(() => {
    const q = appSearch.trim().toLowerCase();
    if (!q) return apps;
    return apps.filter(
      (a) =>
        a.name.toLowerCase().includes(q) || a.path.toLowerCase().includes(q)
    );
  }, [apps, appSearch]);

  const canReorderApps = !appSearch.trim();
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } })
  );

  const handleDragEnd = (event: DragEndEvent) => {
    if (!canReorderApps) return;
    const { active, over } = event;
    if (!over || active.id === over.id) return;
    setApps((prev) => {
      const oldIdx = prev.findIndex((a) => a.id === active.id);
      const newIdx = prev.findIndex((a) => a.id === over.id);
      if (oldIdx < 0 || newIdx < 0) return prev;
      return arrayMove(prev, oldIdx, newIdx);
    });
  };

  const moveAppByOffset = (appId: string, delta: -1 | 1) => {
    setApps((prev) => {
      const idx = prev.findIndex((a) => a.id === appId);
      const target = idx + delta;
      if (idx < 0 || target < 0 || target >= prev.length) return prev;
      return arrayMove(prev, idx, target);
    });
  };

  const handleAddMultiple = (newItems: AppDraftInput[]) => {
    setApps((prev) => {
      const seen = new Set(
        prev.map((a) => a.path.trim().replace(/\//g, "\\").toLowerCase())
      );
      const additions: AppEntry[] = [];
      for (const item of newItems) {
        const key = item.path.trim().replace(/\//g, "\\").toLowerCase();
        if (seen.has(key)) continue;
        seen.add(key);
        additions.push({
          id: createUuid(),
          name: item.name,
          path: item.path,
          arguments: item.arguments,
          workingDir: item.workingDir,
          icon: item.icon || "icon:app",
          missing: item.missing ?? false,
        });
      }
      return [...prev, ...additions];
    });
    setPickerOpen(false);
    setEditingApp(null);
  };

  const handleSaveSingle = (item: AppDraftInput) => {
    if (editingApp) {
      setApps((prev) =>
        prev.map((a) =>
          a.id === editingApp.id
            ? {
                ...a,
                name: item.name,
                path: item.path,
                arguments: item.arguments,
                workingDir: item.workingDir,
                icon: item.icon || "icon:app",
                missing: item.missing ?? false,
              }
            : a
        )
      );
    } else {
      handleAddMultiple([item]);
    }
    setPickerOpen(false);
    setEditingApp(null);
  };

  const handleLocateBrokenTarget = async (app: AppEntry) => {
    if (!isTauri()) {
      setEditingApp(app);
      setPickerOpen(true);
      return;
    }
    try {
      const picked = await openFileDialog({
        multiple: false,
        filters: [
          {
            name: "Applications & Shortcuts",
            extensions: ["exe", "lnk", "bat", "cmd", "url"],
          },
        ],
      });
      if (typeof picked !== "string") return;

      if (isLikelySelfShortcut(picked, allFolders)) {
        onNotify(
          "error",
          "DeskFolder folder shortcuts cannot be added inside a folder."
        );
        return;
      }

      const valid = await validateApp(picked);
      const extracted = valid ? await extractIcon(picked) : null;
      setApps((prev) =>
        prev.map((a) =>
          a.id === app.id
            ? {
                ...a,
                path: picked,
                icon: extracted || a.icon,
                missing: !valid,
              }
            : a
        )
      );
      onNotify("success", `Updated target path for "${app.name}"`);
    } catch {
      onNotify("error", "Could not browse for replacement target.");
    }
  };

  const handleDropFiles = async (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    e.stopPropagation();
    setIsFileDragOver(false);

    if (!e.dataTransfer.files || e.dataTransfer.files.length === 0) return;

    const batch: AppDraftInput[] = [];
    for (let i = 0; i < e.dataTransfer.files.length; i++) {
      const file = e.dataTransfer.files[i];
      const filePath = (file as unknown as { path?: string }).path;
      if (!filePath) continue;

      if (isLikelySelfShortcut(filePath, allFolders)) {
        onNotify(
          "error",
          "DeskFolder folder shortcuts cannot be added inside a folder."
        );
        continue;
      }

      const resolvedName =
        (await resolveTargetName(filePath)) ??
        (filePath.split(/[\/\\]/).pop() ?? filePath).replace(
          /\.(exe|lnk|bat|cmd|url)$/i,
          ""
        );
      const extracted = await extractIcon(filePath);
      batch.push({
        name: resolvedName,
        path: filePath,
        icon: extracted || "icon:app",
        missing: false,
      });
    }

    if (batch.length > 0) {
      handleAddMultiple(batch);
    }
  };

  const missingCount = apps.filter((a) => a.missing).length;

  return (
    <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
      {/* Top Editor Identity & Section Navigation */}
      <div className="px-4 pt-2.5 pb-0 border-b border-df-subtle bg-df-window shrink-0">
        <div className="flex items-center justify-between gap-2 mb-2">
          <BackButton label="Folders" onClick={requestLeave} />
          {missingCount > 0 && (
            <span className="text-[12px] text-df-warning font-medium">
              {missingCount} missing {missingCount === 1 ? "target" : "targets"}
            </span>
          )}
        </div>

        {/* Folder Icon Preview + Persistent Labeled Folder Name Input */}
        <div className="flex items-end gap-3 mb-2.5">
          <FolderIconPreview
            apps={apps}
            gridPreview={appearance.gridPreview}
            size={40}
            className="mb-0.5"
          />
          <div className="flex-1 min-w-0">
            <TextInput
              ref={nameInputRef}
              id="df-editor-folder-name"
              label="Folder name"
              aria-invalid={Boolean(nameError)}
              value={name}
              maxLength={60}
              error={nameError}
              onChange={(e) => {
                setName(e.target.value);
                if (nameError && e.target.value.trim()) {
                  setNameError(null);
                }
              }}
              placeholder="e.g. Development, Creative"
            />
          </div>
        </div>

        {/* Contextual Section Tabs (Applications | Appearance) */}
        <div
          role="tablist"
          aria-label="Folder editor sections"
          className="flex items-center gap-4"
        >
          {(
            [
              {
                id: "applications",
                label: `Applications (${apps.length})`,
              },
              {
                id: "appearance",
                label: "Appearance",
              },
            ] as const
          ).map((tab) => {
            const active = section === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => setSection(tab.id)}
                className={clsx(
                  "relative pb-2 text-[13px] font-medium transition-colors select-none",
                  active
                    ? "text-df-primary"
                    : "text-df-secondary hover:text-df-primary"
                )}
              >
                <span>{tab.label}</span>
                {active && (
                  <span className="absolute left-0 right-0 bottom-0 h-[2px] rounded-full bg-df-accent" />
                )}
              </button>
            );
          })}
        </div>
      </div>

      {/* Main Section Viewport */}
      <div
        onDragOver={(e) => {
          if (e.dataTransfer.types.includes("Files")) {
            e.preventDefault();
            setIsFileDragOver(true);
          }
        }}
        onDragLeave={() => setIsFileDragOver(false)}
        onDrop={handleDropFiles}
        className={clsx(
          "flex-1 min-h-0 overflow-y-auto px-4 py-3 flex flex-col gap-2.5",
          isFileDragOver && "bg-df-selected/40"
        )}
      >
        {saveError && (
          <StatusBanner
            tone="error"
            message={saveError}
            onDismiss={() => setSaveError(null)}
          />
        )}

        {section === "applications" ? (
          <>
            {/* Applications Toolbar — shown once folder has at least 1 app so empty state has a single clear CTA */}
            {apps.length > 0 && (
              <div className="flex items-center justify-between gap-2 shrink-0">
                {apps.length >= 4 || appSearch ? (
                  <SearchInput
                    value={appSearch}
                    onChange={setAppSearch}
                    placeholder="Filter applications…"
                    containerClassName="flex-1 max-w-[260px]"
                  />
                ) : (
                  <span className="text-[12px] text-df-secondary">
                    {appearance.sortBy === "custom"
                      ? apps.length > 1
                        ? "Drag or press Alt+↑/↓ to reorder"
                        : "Applications in this folder"
                      : appearance.sortBy === "alphabetical"
                      ? "Sorted alphabetically in popup"
                      : "Sorted by recent launch in popup"}
                  </span>
                )}

                <Button
                  size="sm"
                  variant="secondary"
                  icon={<Plus size={14} strokeWidth={2} />}
                  onClick={() => {
                    setEditingApp(null);
                    setPickerOpen(true);
                  }}
                >
                  Add applications
                </Button>
              </div>
            )}

            {/* Applications List Surface */}
            {apps.length === 0 ? (
              <div className="rounded-df-md border border-df-subtle bg-df-surface">
                <EmptyState
                  title="No applications in this folder"
                  description="Pick from installed programs, browse to an executable, or drop shortcuts here."
                  action={
                    <Button
                      variant="primary"
                      icon={<Plus size={15} strokeWidth={2} />}
                      onClick={() => {
                        setEditingApp(null);
                        setPickerOpen(true);
                      }}
                    >
                      Add applications
                    </Button>
                  }
                  className="py-10"
                />
              </div>
            ) : filteredApps.length === 0 ? (
              <div className="rounded-df-md border border-df-subtle bg-df-surface">
                <EmptyState
                  title="No matching applications"
                  description={`No entry in this folder matched "${appSearch}".`}
                  action={
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => setAppSearch("")}
                    >
                      Clear filter
                    </Button>
                  }
                  className="py-8"
                />
              </div>
            ) : (
              <DndContext
                sensors={sensors}
                collisionDetection={closestCenter}
                onDragEnd={handleDragEnd}
              >
                <SortableContext
                  items={filteredApps.map((a) => a.id)}
                  strategy={verticalListSortingStrategy}
                >
                  <div className="rounded-df-md border border-df-subtle bg-df-surface divide-y divide-df-subtle">
                    {filteredApps.map((app, idx) => (
                      <SortableEditorAppRow
                        key={app.id}
                        app={app}
                        index={idx}
                        totalCount={filteredApps.length}
                        canReorder={canReorderApps}
                        showDisambiguator={duplicateNames.has(
                          app.name.trim().toLowerCase()
                        )}
                        onEdit={() => {
                          setEditingApp(app);
                          setPickerOpen(true);
                        }}
                        onReveal={async () => {
                          try {
                            await revealInExplorer(app.path);
                          } catch (err) {
                            onNotify(
                              "error",
                              err instanceof Error
                                ? err.message
                                : "Could not open file location"
                            );
                          }
                        }}
                        onLocateTarget={() => handleLocateBrokenTarget(app)}
                        onMoveUp={() => moveAppByOffset(app.id, -1)}
                        onMoveDown={() => moveAppByOffset(app.id, 1)}
                        onRemove={() =>
                          setApps((prev) =>
                            prev.filter((item) => item.id !== app.id)
                          )
                        }
                      />
                    ))}
                  </div>
                </SortableContext>
              </DndContext>
            )}
          </>
        ) : (
          <AppearanceSection
            folderName={name}
            apps={apps}
            draft={appearance}
            onChange={(patch) =>
              setAppearance((prev) => ({ ...prev, ...patch }))
            }
          />
        )}
      </div>

      {/* Persistent Save / Cancel Footer */}
      <StickyFooter
        left={
          isDirty
            ? "Unsaved changes"
            : isNew
            ? "Creates a shortcut on your desktop"
            : "All changes saved"
        }
      >
        <Button variant="secondary" onClick={requestLeave} disabled={saving}>
          Cancel
        </Button>
        <Button
          variant="primary"
          loading={saving}
          onClick={handleSave}
          disabled={!isNew && !isDirty}
        >
          {isNew ? "Create folder" : "Save changes"}
        </Button>
      </StickyFooter>

      {/* Focused Application Picker / Editor Dialog */}
      <AddAppDialog
        open={pickerOpen}
        initialApp={editingApp}
        currentFolderId={initialFolder?.id}
        existingApps={apps}
        onAddMultiple={handleAddMultiple}
        onSaveSingle={handleSaveSingle}
        onCancel={() => {
          setPickerOpen(false);
          setEditingApp(null);
        }}
      />

      {/* Unsaved Changes Confirmation Dialog */}
      <ConfirmDialog
        open={confirmDiscardOpen}
        title="Discard unsaved changes?"
        description={
          isNew
            ? "This new folder has not been saved yet. Leaving now will discard your draft."
            : `Your edits to "${name.trim() || initialFolder?.name || "this folder"}" have not been saved.`
        }
        confirmLabel="Discard changes"
        cancelLabel="Keep editing"
        danger
        onConfirm={() => {
          setConfirmDiscardOpen(false);
          onCancelConfirmed();
        }}
        onCancel={() => setConfirmDiscardOpen(false)}
      />
    </div>
  );
};

// ----------------------------------------------------------------
// Compact Application Row inside Folder Editor
// ----------------------------------------------------------------

interface SortableEditorAppRowProps {
  app: AppEntry;
  index: number;
  totalCount: number;
  canReorder: boolean;
  showDisambiguator: boolean;
  onEdit: () => void;
  onReveal: () => void;
  onLocateTarget: () => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  onRemove: () => void;
}

function formatShortPathHint(fullPath: string): string {
  const parts = fullPath.replace(/\//g, "\\").split("\\").filter(Boolean);
  if (parts.length <= 2) return fullPath;
  return `…\\${parts.slice(-2).join("\\")}`;
}

const SortableEditorAppRow: React.FC<SortableEditorAppRowProps> = ({
  app,
  index,
  totalCount,
  canReorder,
  showDisambiguator,
  onEdit,
  onReveal,
  onLocateTarget,
  onMoveUp,
  onMoveDown,
  onRemove,
}) => {
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({
    id: app.id,
    disabled: !canReorder,
  });

  const [menuState, setMenuState] = useState<{
    open: boolean;
    point: { x: number; y: number } | null;
  }>({ open: false, point: null });
  const menuBtnRef = useRef<HTMLButtonElement>(null);

  const style: React.CSSProperties = {
    transform: CSS.Transform.toString(transform),
    transition,
    opacity: isDragging ? 0.55 : 1,
    zIndex: isDragging ? 20 : undefined,
  };

  const tooltipText = [
    app.name,
    app.path,
    app.arguments ? `Arguments: ${app.arguments}` : null,
    app.workingDir ? `Working dir: ${app.workingDir}` : null,
    app.missing ? "Status: Target file missing" : null,
  ]
    .filter(Boolean)
    .join("\n");

  const menuItems: ContextMenuItem[] = [
    {
      id: "edit",
      label: "Edit details…",
      icon: <Pencil size={14} strokeWidth={1.75} />,
      onSelect: onEdit,
    },
    ...(app.missing
      ? [
          {
            id: "locate",
            label: "Locate target…",
            icon: <FolderSearch size={14} strokeWidth={1.75} />,
            onSelect: onLocateTarget,
          },
        ]
      : []),
    {
      id: "reveal",
      label: "Open file location",
      icon: <FolderOpen size={14} strokeWidth={1.75} />,
      onSelect: onReveal,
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
      id: "remove",
      label: "Remove from folder",
      icon: <Trash2 size={14} strokeWidth={1.75} />,
      danger: true,
      separatorBefore: true,
      onSelect: onRemove,
    },
  ];

  return (
    <div
      ref={setNodeRef}
      style={style}
      onContextMenu={(e) => {
        e.preventDefault();
        setMenuState({ open: true, point: { x: e.clientX, y: e.clientY } });
      }}
      className={clsx(
        "flex items-center gap-2.5 px-2.5 py-2 transition-colors duration-75 select-none",
        menuState.open ? "bg-df-hover" : "hover:bg-df-hover"
      )}
    >
      {totalCount > 1 && (
        <button
          type="button"
          {...attributes}
          {...listeners}
          disabled={!canReorder}
          aria-label={`Reorder ${app.name}`}
          title={
            canReorder
              ? "Drag to reorder (or press Alt+Up / Alt+Down)"
              : "Clear filter to reorder"
          }
          onClick={(e) => e.stopPropagation()}
          className={clsx(
            "w-5 h-6 rounded-[4px] flex items-center justify-center text-df-muted shrink-0 transition-colors",
            canReorder
              ? "hover:text-df-primary hover:bg-df-pressed cursor-grab active:cursor-grabbing"
              : "opacity-30 cursor-default"
          )}
        >
          <GripVertical size={14} strokeWidth={1.75} />
        </button>
      )}

      <div
        role="button"
        tabIndex={0}
        title={tooltipText}
        aria-label={`${app.name}${app.missing ? ", missing target" : ""}. Press Enter to edit details.`}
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
        className="flex items-center gap-2.5 min-w-0 flex-1 rounded-df-sm cursor-pointer text-left"
      >
        <AppIcon
          value={app.icon}
          size={28}
          shape="rounded-[6px]"
          missing={app.missing}
        />

        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2 min-w-0">
            <span className="text-[13px] font-medium text-df-primary leading-[18px] truncate">
              {app.name}
            </span>

            {app.arguments && (
              <span
                title={`Launch arguments: ${app.arguments}`}
                className="px-1.5 py-0.5 rounded-[3px] text-[10.5px] bg-df-subtle border border-df-subtle text-df-secondary shrink-0"
              >
                Custom launch
              </span>
            )}
          </div>

          {(app.missing || showDisambiguator) && (
            <div className="flex items-center gap-1.5 text-[11px] leading-[15px] mt-0.5 truncate">
              {app.missing && (
                <span className="inline-flex items-center gap-1 text-df-warning font-medium shrink-0">
                  <AlertTriangle size={11} strokeWidth={2} />
                  <span>Target not found</span>
                </span>
              )}
              {showDisambiguator && (
                <span className="font-mono text-df-muted truncate">
                  {formatShortPathHint(app.path)}
                </span>
              )}
            </div>
          )}
        </div>
      </div>

      <div
        className="flex items-center gap-1 shrink-0"
        onClick={(e) => e.stopPropagation()}
      >
        {app.missing && (
          <button
            type="button"
            onClick={onLocateTarget}
            title="Locate moved executable"
            className="h-6 px-2 rounded-df-sm text-[11px] font-medium bg-df-warning-bg text-df-warning border border-df-warning-border hover:opacity-90 transition-opacity"
          >
            Locate…
          </button>
        )}

        <IconButton
          ref={menuBtnRef}
          label={`Actions for ${app.name}`}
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

export default FolderEditorView;
