// ============================================================
// DeskFolder — Management Window Shell & Folders View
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
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import {
  AppWindow,
  ArrowUpRight,
  Code,
  Globe,
  Plus,
  Settings,
  Terminal,
} from "lucide-react";
import { useFolderStore } from "../lib/store";
import {
  dismissRecoveryWarning,
  exportRawConfig,
  getRecoveryWarning,
  hideDashboard,
  isTauri,
  onOpenAddAppFolder,
  onOpenEditFolder,
  openConfigDir,
  resetConfigWithBackup,
  takePendingDashboardNav,
} from "../lib/tauri";
import {
  open as openFileDialog,
  save as saveFileDialog,
} from "@tauri-apps/plugin-dialog";
import type { Folder } from "../lib/types";
import FolderEditorView from "./FolderEditorView";
import FolderRow from "./FolderRow";
import SettingsView from "./SettingsView";
import { Button, IconButton, SearchInput } from "./ui/Controls";
import {
  EmptyState,
  ErrorState,
  LoadingState,
  PageHeader,
  StatusBanner,
} from "./ui/Layout";
import {
  ConfirmDialog,
  ToastViewport,
  type ToastMessage,
} from "./ui/Overlays";
import TitleBar from "./ui/TitleBar";

interface DashboardProps {
  devMode?: boolean;
}

type ManagementRoute =
  | { view: "folders" }
  | { view: "create" }
  | { view: "edit"; folderId: string; autoOpenPicker?: boolean; pickerSeq?: number }
  | { view: "settings" };

export const Dashboard: React.FC<DashboardProps> = ({ devMode = false }) => {
  const folders = useFolderStore((s) => s.folders);
  const folderOrder = useFolderStore((s) => s.folderOrder);
  const isHydrated = useFolderStore((s) => s.isHydrated);
  const isHydrating = useFolderStore((s) => s.isHydrating);
  const loadError = useFolderStore((s) => s.loadError);
  const hydrate = useFolderStore((s) => s.hydrate);
  const refreshHealth = useFolderStore((s) => s.refreshHealth);
  const reorderFolders = useFolderStore((s) => s.reorderFolders);
  const duplicateFolder = useFolderStore((s) => s.duplicateFolder);
  const deleteFolder = useFolderStore((s) => s.deleteFolder);
  const repairShortcut = useFolderStore((s) => s.repairShortcut);
  const openFolder = useFolderStore((s) => s.openFolder);
  const importConfig = useFolderStore((s) => s.importConfig);

  const [route, setRoute] = useState<ManagementRoute>({ view: "folders" });
  const [pendingRoute, setPendingRoute] = useState<ManagementRoute | null>(
    null
  );
  const [searchQuery, setSearchQuery] = useState("");
  const [recoveryWarning, setRecoveryWarning] = useState<string | null>(null);
  const [deletingFolder, setDeletingFolder] = useState<Folder | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [confirmResetOpen, setConfirmResetOpen] = useState(false);
  const [resetBusy, setResetBusy] = useState(false);
  const [toast, setToast] = useState<ToastMessage | null>(null);

  const editorDirtyRef = useRef(false);
  const pickerSeqRef = useRef(0);
  const routeRef = useRef<ManagementRoute>(route);
  routeRef.current = route;
  const searchInputRef = useRef<HTMLInputElement>(null);
  const toastTimerRef = useRef<number | undefined>(undefined);
  const toastSeqRef = useRef(0);

  const showToast = useCallback(
    (type: "success" | "error", message: string) => {
      if (toastTimerRef.current !== undefined) {
        window.clearTimeout(toastTimerRef.current);
      }
      const id = ++toastSeqRef.current;
      setToast({ id, type, message });
      toastTimerRef.current = window.setTimeout(() => {
        setToast((cur) => (cur?.id === id ? null : cur));
      }, 3600);
    },
    []
  );

  useEffect(() => {
    return () => {
      if (toastTimerRef.current !== undefined) {
        window.clearTimeout(toastTimerRef.current);
      }
    };
  }, []);

  const navigateGuarded = useCallback((next: ManagementRoute) => {
    if (editorDirtyRef.current) {
      setPendingRoute(next);
      return;
    }
    setRoute(next);
  }, []);

  // Consume any pending external navigation request (edit / add_app) reliably
  // whether this window was already open, minimized, hidden in tray, or recreated.
  const consumePendingNav = useCallback(async () => {
    const pending = await takePendingDashboardNav();
    if (!pending) return;

    const { kind, folder_id: folderId } = pending;
    if (!useFolderStore.getState().folders[folderId]) {
      await hydrate();
    }
    if (!useFolderStore.getState().folders[folderId]) {
      return;
    }

    const wantPicker = kind === "add_app";
    const cur = routeRef.current;

    // If already editing this exact folder, preserve any unsaved draft and
    // trigger the Add applications dialog directly without prompting discard.
    if (cur.view === "edit" && cur.folderId === folderId) {
      if (wantPicker) {
        const nextSeq = ++pickerSeqRef.current;
        setRoute({
          view: "edit",
          folderId,
          autoOpenPicker: true,
          pickerSeq: nextSeq,
        });
      }
      return;
    }

    navigateGuarded({
      view: "edit",
      folderId,
      autoOpenPicker: wantPicker,
      pickerSeq: wantPicker ? ++pickerSeqRef.current : undefined,
    });
  }, [hydrate, navigateGuarded]);

  // Hydrate, consume pending navigation, & validate health on focus
  useEffect(() => {
    hydrate().then(() => {
      consumePendingNav().catch(() => {});
    });
    refreshHealth().catch(() => {});
    const onFocus = () => {
      hydrate();
      consumePendingNav().catch(() => {});
      refreshHealth().catch(() => {});
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [hydrate, consumePendingNav, refreshHealth]);

  // Startup config recovery warning check
  useEffect(() => {
    let active = true;
    getRecoveryWarning()
      .then((msg) => {
        if (active && msg) setRecoveryWarning(msg);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  // Subscribe cleanly (with unmount race protection) to external overlay edit/add events
  useEffect(() => {
    let mounted = true;
    let unsubEdit: (() => void) | null = null;
    let unsubAdd: (() => void) | null = null;

    Promise.all([
      onOpenEditFolder(() => {
        if (!mounted) return;
        consumePendingNav().catch(() => {});
      }),
      onOpenAddAppFolder(() => {
        if (!mounted) return;
        consumePendingNav().catch(() => {});
      }),
    ])
      .then(([uEdit, uAdd]) => {
        if (!mounted) {
          uEdit();
          uAdd();
          return;
        }
        unsubEdit = uEdit;
        unsubAdd = uAdd;
      })
      .catch(() => {});

    return () => {
      mounted = false;
      unsubEdit?.();
      unsubAdd?.();
    };
  }, [consumePendingNav]);

  // Ordered folder list
  const folderList = useMemo(() => {
    const all = Object.values(folders);
    if (!folderOrder || folderOrder.length === 0) {
      return [...all].sort((a, b) => a.createdAt.localeCompare(b.createdAt));
    }
    const orderMap = new Map(folderOrder.map((id, idx) => [id, idx]));
    return [...all].sort((a, b) => {
      const idxA = orderMap.get(a.id) ?? 9999;
      const idxB = orderMap.get(b.id) ?? 9999;
      if (idxA !== idxB) return idxA - idxB;
      return a.createdAt.localeCompare(b.createdAt);
    });
  }, [folders, folderOrder]);

  const filteredFolders = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return folderList;
    return folderList.filter(
      (f) =>
        f.name.toLowerCase().includes(q) ||
        f.apps.some((a) => a.name.toLowerCase().includes(q))
    );
  }, [folderList, searchQuery]);

  // Global management window keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey) {
        const key = e.key.toLowerCase();
        if (key === "n" && route.view === "folders") {
          e.preventDefault();
          setRoute({ view: "create" });
        } else if (key === "," && route.view !== "settings") {
          e.preventDefault();
          navigateGuarded({ view: "settings" });
        } else if (
          key === "f" &&
          route.view === "folders" &&
          folderList.length > 0
        ) {
          e.preventDefault();
          searchInputRef.current?.focus();
          searchInputRef.current?.select();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [route.view, folderList.length, navigateGuarded]);

  // Automatically return to Folders if an open folder is deleted externally (e.g. from desktop menu)
  useEffect(() => {
    if (route.view === "edit" && isHydrated && !folders[route.folderId]) {
      editorDirtyRef.current = false;
      setRoute({ view: "folders" });
    }
  }, [route, isHydrated, folders]);

  const canReorderFolders = !searchQuery.trim();
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } })
  );

  const handleFolderDragEnd = async (event: DragEndEvent) => {
    if (!canReorderFolders) return;
    const { active, over } = event;
    if (!over || active.id === over.id) return;
    const currentIds = folderList.map((f) => f.id);
    const oldIndex = currentIds.indexOf(active.id as string);
    const newIndex = currentIds.indexOf(over.id as string);
    if (oldIndex !== -1 && newIndex !== -1) {
      await reorderFolders(arrayMove(currentIds, oldIndex, newIndex));
    }
  };

  const moveFolderByOffset = async (folderId: string, delta: -1 | 1) => {
    const currentIds = folderList.map((f) => f.id);
    const idx = currentIds.indexOf(folderId);
    const target = idx + delta;
    if (idx < 0 || target < 0 || target >= currentIds.length) return;
    await reorderFolders(arrayMove(currentIds, idx, target));
  };

  const handleConfirmDelete = async () => {
    if (!deletingFolder || deleteBusy) return;
    setDeleteBusy(true);
    try {
      const targetName = deletingFolder.name;
      await deleteFolder(deletingFolder.id);
      setDeletingFolder(null);
      showToast("success", `Deleted "${targetName}"`);
    } catch (err) {
      showToast(
        "error",
        `Delete failed: ${err instanceof Error ? err.message : String(err)}`
      );
    } finally {
      setDeleteBusy(false);
    }
  };

  const handleSaveDamagedCopy = async () => {
    try {
      if (!isTauri()) {
        await exportRawConfig("deskfolder-damaged-config.json");
        showToast("success", "Saved damaged configuration copy");
        return;
      }
      const dest = await saveFileDialog({
        filters: [{ name: "JSON Configuration", extensions: ["json"] }],
        defaultPath: "deskfolder-damaged-config.json",
      });
      if (dest) {
        await exportRawConfig(dest);
        showToast("success", "Saved damaged configuration copy");
      }
    } catch (err) {
      showToast(
        "error",
        `Export failed: ${err instanceof Error ? err.message : String(err)}`
      );
    }
  };

  const handleRestoreValidBackup = async () => {
    if (!isTauri()) {
      showToast("error", "Selecting a backup file requires the desktop app.");
      return;
    }
    try {
      const src = await openFileDialog({
        multiple: false,
        filters: [{ name: "JSON Configuration", extensions: ["json"] }],
      });
      if (typeof src === "string") {
        await importConfig(src);
        showToast("success", "Restored configuration from backup");
      }
    } catch (err) {
      showToast(
        "error",
        `Restore failed: ${err instanceof Error ? err.message : String(err)}`
      );
    }
  };

  const handleCopyErrorDetails = async () => {
    if (!loadError) return;
    try {
      await navigator.clipboard.writeText(loadError);
      showToast("success", "Error details copied to clipboard");
    } catch {
      showToast("error", "Could not copy error details");
    }
  };

  const handleConfirmResetConfig = async () => {
    if (resetBusy) return;
    setResetBusy(true);
    try {
      await resetConfigWithBackup();
      setConfirmResetOpen(false);
      await hydrate();
      showToast("success", "Previous file backed up; started with empty config");
    } catch (err) {
      showToast(
        "error",
        `Reset failed: ${err instanceof Error ? err.message : String(err)}`
      );
    } finally {
      setResetBusy(false);
    }
  };

  const titleBarSubtitle =
    route.view === "create"
      ? "New folder"
      : route.view === "edit"
      ? folders[route.folderId]?.name || "Edit folder"
      : route.view === "settings"
      ? "Settings"
      : undefined;

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden bg-df-window text-df-primary select-none">
      <TitleBar devMode={devMode} subtitle={titleBarSubtitle} />

      {/* ============================================================
          VIEW 1: FOLDERS DASHBOARD
          ============================================================ */}
      {route.view === "folders" && (
        <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
          <PageHeader
            title="Folders"
            subtitle={
              folderList.length > 0
                ? `${folderList.length} ${
                    folderList.length === 1 ? "folder" : "folders"
                  }`
                : undefined
            }
            actions={
              <>
                {folderList.length > 0 && (
                  <Button
                    variant="primary"
                    size="sm"
                    icon={<Plus size={15} strokeWidth={2} />}
                    onClick={() => setRoute({ view: "create" })}
                  >
                    New folder
                  </Button>
                )}
                <IconButton
                  label="Settings (Ctrl+,)"
                  size="sm"
                  onClick={() => setRoute({ view: "settings" })}
                >
                  <Settings size={15} strokeWidth={1.75} />
                </IconButton>
              </>
            }
          />

          {/* Recovery Warning Banner */}
          {recoveryWarning && (
            <div className="px-4 pb-2 shrink-0">
              <StatusBanner
                tone="warning"
                message={recoveryWarning}
                onDismiss={() => {
                  setRecoveryWarning(null);
                  dismissRecoveryWarning().catch(() => {});
                }}
              />
            </div>
          )}

          {/* Search Bar — shown only when folders exist */}
          {folderList.length > 0 && !loadError && (
            <div className="px-4 pb-2.5 shrink-0">
              <SearchInput
                ref={searchInputRef}
                value={searchQuery}
                onChange={setSearchQuery}
                placeholder="Search folders or applications…"
              />
            </div>
          )}

          {/* Folder Content Area */}
          <div className="flex-1 min-h-0 overflow-y-auto px-4 pb-4">
            {isHydrating && !isHydrated ? (
              <LoadingState label="Loading folders…" className="h-full" />
            ) : loadError ? (
              <div className="h-full flex items-center justify-center">
                <div className="w-full max-w-[400px] rounded-df-md border border-df-subtle bg-df-surface p-4 flex flex-col gap-3">
                  <ErrorState
                    title="Configuration could not be loaded"
                    message={loadError}
                    className="py-1 px-0"
                  />
                  <div className="flex flex-wrap items-center justify-center gap-1.5 pt-1">
                    <Button
                      size="sm"
                      variant="primary"
                      onClick={() => hydrate()}
                    >
                      Retry
                    </Button>
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() =>
                        openConfigDir().catch(() =>
                          showToast("error", "Could not open config folder")
                        )
                      }
                    >
                      Open folder
                    </Button>
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={handleSaveDamagedCopy}
                    >
                      Save damaged copy…
                    </Button>
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={handleRestoreValidBackup}
                    >
                      Restore backup…
                    </Button>
                    <Button
                      size="sm"
                      variant="subtle"
                      onClick={handleCopyErrorDetails}
                    >
                      Copy details
                    </Button>
                  </div>
                  <div className="border-t border-df-subtle pt-2.5 flex items-center justify-between gap-2 text-[11.5px] text-df-secondary">
                    <span>Your existing file has not been overwritten.</span>
                    <button
                      type="button"
                      onClick={() => setConfirmResetOpen(true)}
                      className="text-df-danger hover:underline font-medium shrink-0"
                    >
                      Reset…
                    </button>
                  </div>
                </div>
              </div>
            ) : folderList.length === 0 ? (
              <DashboardOnboardingEmptyState
                onCreateFirst={() => setRoute({ view: "create" })}
              />
            ) : filteredFolders.length === 0 ? (
              <div className="rounded-df-md border border-df-subtle bg-df-surface">
                <EmptyState
                  title="No matching folders"
                  description={`No folders or applications matched "${searchQuery}".`}
                  action={
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => setSearchQuery("")}
                    >
                      Clear search
                    </Button>
                  }
                  className="py-10"
                />
              </div>
            ) : (
              <DndContext
                sensors={sensors}
                collisionDetection={closestCenter}
                onDragEnd={handleFolderDragEnd}
              >
                <SortableContext
                  items={filteredFolders.map((f) => f.id)}
                  strategy={verticalListSortingStrategy}
                >
                  <div className="rounded-df-md border border-df-subtle bg-df-surface divide-y divide-df-subtle">
                    {filteredFolders.map((folder, index) => (
                      <FolderRow
                        key={folder.id}
                        folder={folder}
                        index={index}
                        totalCount={filteredFolders.length}
                        canReorder={canReorderFolders}
                        onEdit={() =>
                          setRoute({
                            view: "edit",
                            folderId: folder.id,
                            autoOpenPicker: false,
                          })
                        }
                        onOpenPopup={async () => {
                          try {
                            await openFolder(folder.id);
                            hideDashboard().catch(() => {});
                          } catch (err) {
                            showToast(
                              "error",
                              `Could not open folder: ${
                                err instanceof Error ? err.message : String(err)
                              }`
                            );
                          }
                        }}
                        onDuplicate={async () => {
                          try {
                            const copy = await duplicateFolder(folder.id);
                            showToast("success", `Created "${copy.name}"`);
                          } catch (err) {
                            showToast(
                              "error",
                              `Duplicate failed: ${
                                err instanceof Error ? err.message : String(err)
                              }`
                            );
                          }
                        }}
                        onMoveUp={() => moveFolderByOffset(folder.id, -1)}
                        onMoveDown={() => moveFolderByOffset(folder.id, 1)}
                        onRepairShortcut={async () => {
                          try {
                            await repairShortcut(folder.id);
                            showToast(
                              "success",
                              `Desktop shortcut updated for "${folder.name}"`
                            );
                          } catch (err) {
                            showToast(
                              "error",
                              `Repair failed: ${
                                err instanceof Error ? err.message : String(err)
                              }`
                            );
                          }
                        }}
                        onRequestDelete={() => setDeletingFolder(folder)}
                        onNotify={showToast}
                      />
                    ))}
                  </div>
                </SortableContext>
              </DndContext>
            )}
          </div>
        </div>
      )}

      {/* ============================================================
          VIEW 2 & 3: IN-WINDOW CREATE / EDIT FOLDER
          ============================================================ */}
      {(route.view === "create" || route.view === "edit") && (
        <FolderEditorView
          key={route.view === "create" ? "create-folder" : route.folderId}
          initialFolder={
            route.view === "edit" ? folders[route.folderId] ?? null : null
          }
          autoOpenPicker={
            route.view === "edit" ? Boolean(route.autoOpenPicker) : false
          }
          pickerRequestSeq={route.view === "edit" ? route.pickerSeq : undefined}
          dirtyStateRef={editorDirtyRef}
          onCancelConfirmed={() => {
            editorDirtyRef.current = false;
            setRoute({ view: "folders" });
          }}
          onSaved={(saved, wasNew) => {
            editorDirtyRef.current = false;
            setRoute({ view: "folders" });
            showToast(
              "success",
              wasNew ? `Created "${saved.name}"` : `Saved "${saved.name}"`
            );
          }}
          onNotify={showToast}
        />
      )}

      {/* ============================================================
          VIEW 4: IN-WINDOW SETTINGS
          ============================================================ */}
      {route.view === "settings" && (
        <SettingsView
          onBack={() => setRoute({ view: "folders" })}
          onNotify={showToast}
        />
      )}

      {/* Delete Folder Confirmation Dialog */}
      <ConfirmDialog
        open={Boolean(deletingFolder)}
        title={`Delete "${deletingFolder?.name ?? "folder"}"?`}
        description="This removes the folder from DeskFolder and deletes its shortcut from your Windows desktop. Your installed applications will not be modified."
        confirmLabel="Delete folder"
        cancelLabel="Cancel"
        danger
        loading={deleteBusy}
        onConfirm={handleConfirmDelete}
        onCancel={() => {
          if (!deleteBusy) setDeletingFolder(null);
        }}
      />

      {/* Guarded External Route Confirmation Dialog */}
      <ConfirmDialog
        open={Boolean(pendingRoute)}
        title="Discard unsaved changes?"
        description="You have unsaved edits in the current folder. Discard them to leave this editor?"
        confirmLabel="Discard changes"
        cancelLabel="Keep editing"
        danger
        onConfirm={() => {
          if (pendingRoute) {
            editorDirtyRef.current = false;
            setRoute(pendingRoute);
            setPendingRoute(null);
          }
        }}
        onCancel={() => setPendingRoute(null)}
      />

      {/* Explicit Config Reset Confirmation Dialog */}
      <ConfirmDialog
        open={confirmResetOpen}
        title="Reset configuration?"
        description="Your damaged folders.json and backup files will first be preserved with timestamped .corrupt backups in the config folder. DeskFolder will then initialize a fresh empty configuration."
        confirmLabel="Back up and reset"
        cancelLabel="Cancel"
        danger
        loading={resetBusy}
        onConfirm={handleConfirmResetConfig}
        onCancel={() => {
          if (!resetBusy) setConfirmResetOpen(false);
        }}
      />

      {/* Toast Notification Viewport */}
      <ToastViewport toast={toast} onDismiss={() => setToast(null)} />
    </div>
  );
};

// ----------------------------------------------------------------
// Product-Specific Zero-Folders Onboarding State (Requirement 2.4)
// ----------------------------------------------------------------

const DashboardOnboardingEmptyState: React.FC<{
  onCreateFirst: () => void;
}> = ({ onCreateFirst }) => {
  return (
    <div className="h-full min-h-[280px] flex flex-col items-center justify-center text-center px-6 py-6">
      {/* Minimal Schematic Demonstration: Desktop Shortcut -> Floating Folder */}
      <div
        aria-hidden="true"
        className="mb-4 flex items-center gap-3 px-4 py-2.5 rounded-df-md bg-df-subtle border border-df-subtle"
      >
        {/* Simulated Desktop Shortcut */}
        <div className="flex flex-col items-center gap-1">
          <div className="relative w-11 h-11 rounded-[9px] bg-df-surface border border-df-strong p-1.5 grid grid-cols-2 gap-1 place-items-center">
            <span className="w-3.5 h-3.5 rounded-[3px] bg-sky-500/20 text-sky-400 flex items-center justify-center">
              <Code size={9} strokeWidth={2.2} />
            </span>
            <span className="w-3.5 h-3.5 rounded-[3px] bg-amber-500/20 text-amber-400 flex items-center justify-center">
              <Globe size={9} strokeWidth={2.2} />
            </span>
            <span className="w-3.5 h-3.5 rounded-[3px] bg-emerald-500/20 text-emerald-400 flex items-center justify-center">
              <Terminal size={9} strokeWidth={2.2} />
            </span>
            <span className="w-3.5 h-3.5 rounded-[3px] bg-indigo-500/20 text-indigo-400 flex items-center justify-center">
              <AppWindow size={9} strokeWidth={2.2} />
            </span>
            <span className="absolute -bottom-0.5 -left-0.5 w-3 h-3 rounded-[2px] bg-df-surface border border-df-strong text-df-accent flex items-center justify-center">
              <ArrowUpRight size={8} strokeWidth={2.6} />
            </span>
          </div>
          <span className="text-[10px] text-df-secondary">Desktop</span>
        </div>

        {/* Connector */}
        <div className="w-5 h-px bg-df-border-strong" />

        {/* Simulated Floating Popover */}
        <div className="rounded-[8px] bg-df-surface border border-df-strong px-2.5 py-2 flex flex-col gap-1.5 shadow-sm">
          <div className="flex items-center justify-between gap-4">
            <span className="text-[10px] font-semibold text-df-primary">
              Work tools
            </span>
            <span className="w-1.5 h-1.5 rounded-full bg-df-muted/60" />
          </div>
          <div className="grid grid-cols-3 gap-1.5">
            <span className="w-5 h-5 rounded-[4px] bg-sky-500/15 border border-sky-500/25 flex items-center justify-center text-sky-400">
              <Code size={11} strokeWidth={2} />
            </span>
            <span className="w-5 h-5 rounded-[4px] bg-amber-500/15 border border-amber-500/25 flex items-center justify-center text-amber-400">
              <Globe size={11} strokeWidth={2} />
            </span>
            <span className="w-5 h-5 rounded-[4px] bg-emerald-500/15 border border-emerald-500/25 flex items-center justify-center text-emerald-400">
              <Terminal size={11} strokeWidth={2} />
            </span>
          </div>
        </div>
      </div>

      <h2 className="text-[14.5px] font-semibold text-df-primary leading-[20px]">
        Organize desktop applications into folders
      </h2>
      <p className="text-[12.5px] text-df-secondary leading-[18px] max-w-[330px] mt-1.5">
        DeskFolder groups applications into desktop shortcuts that open directly
        from Windows as compact floating folders instead of File Explorer
        windows.
      </p>

      <div className="mt-5">
        <Button
          variant="primary"
          icon={<Plus size={15} strokeWidth={2} />}
          onClick={onCreateFirst}
        >
          Create your first folder
        </Button>
      </div>
    </div>
  );
};

export default Dashboard;
