// ============================================================
// DeskFolder — Focused Application Picker & Custom App Dialog
// ============================================================

import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import clsx from "clsx";
import {
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Clipboard,
  FolderOpen,
  Info,
  Layers,
  Loader2,
  RotateCw,
} from "lucide-react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import {
  extractIcon,
  isLikelySelfShortcut,
  isTauri,
  resolveTargetName,
  validateApp,
} from "../lib/tauri";
import { useFolderStore } from "../lib/store";
import type { AppEntry, InstalledAppEntry } from "../lib/types";
import AppIcon from "./AppIcon";
import {
  Button,
  Checkbox,
  IconButton,
  SearchInput,
  TextInput,
} from "./ui/Controls";
import { EmptyState, LoadingState, StatusBanner } from "./ui/Layout";
import { ModalDialog } from "./ui/Overlays";

export interface AppDraftInput {
  name: string;
  path: string;
  arguments?: string;
  workingDir?: string;
  icon: string;
  missing?: boolean;
}

interface AddAppDialogProps {
  open: boolean;
  /** When set, edits a single existing application entry in custom form mode */
  initialApp?: AppEntry | null;
  /** Current folder ID (excluded from "From folders" list) */
  currentFolderId?: string;
  /** Existing apps in the draft folder (used to mark already-added items & prevent duplicates) */
  existingApps: AppEntry[];
  onAddMultiple: (apps: AppDraftInput[]) => void;
  onSaveSingle: (app: AppDraftInput) => void;
  onCancel: () => void;
}

function normalizePathKey(rawPath: string): string {
  return rawPath.trim().replace(/\//g, "\\").toLowerCase();
}

const UNSUPPORTED_EXT_RE =
  /\.(dll|sys|ocx|drv|msi|msp|cab|inf|ini|log|tmp|dat|png|jpg|jpeg|gif|webp|svg|bmp|pdf|txt|doc|docx|zip|7z|rar)$/i;

export const AddAppDialog: React.FC<AddAppDialogProps> = ({
  open,
  initialApp = null,
  currentFolderId,
  existingApps,
  onAddMultiple,
  onSaveSingle,
  onCancel,
}) => {
  const folders = useFolderStore((s) => s.folders);
  const folderOrder = useFolderStore((s) => s.folderOrder);
  const installedAppsCache = useFolderStore((s) => s.installedAppsCache);
  const fetchInstalledApps = useFolderStore((s) => s.fetchInstalledApps);

  const isEditMode = Boolean(initialApp);
  const [tab, setTab] = useState<"installed" | "custom" | "folders">(
    isEditMode ? "custom" : "installed"
  );

  // Installed apps state
  const [installedApps, setInstalledApps] = useState<InstalledAppEntry[]>(
    installedAppsCache || []
  );
  const [loadingInstalled, setLoadingInstalled] = useState(false);
  const [scanError, setScanError] = useState<string | null>(null);
  const [installedQuery, setInstalledQuery] = useState("");
  const [showSystemUtilities, setShowSystemUtilities] = useState(false);
  const [selectedInstalled, setSelectedInstalled] = useState<
    Map<string, InstalledAppEntry>
  >(() => new Map());
  const [inspectedPathKey, setInspectedPathKey] = useState<string | null>(null);

  // From other folders state
  const [foldersQuery, setFoldersQuery] = useState("");
  const [selectedFromFolders, setSelectedFromFolders] = useState<
    Map<string, AppEntry>
  >(() => new Map());

  // Custom application form state
  const [customPath, setCustomPath] = useState("");
  const [customName, setCustomName] = useState("");
  const [nameEditedManually, setNameEditedManually] = useState(false);
  const [customArgs, setCustomArgs] = useState("");
  const [customWorkDir, setCustomWorkDir] = useState("");
  const [customIcon, setCustomIcon] = useState("icon:app");
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [pathValid, setPathValid] = useState<boolean | null>(null);
  const [detectedName, setDetectedName] = useState<string | null>(null);
  const [extracting, setExtracting] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [isDragOver, setIsDragOver] = useState(false);

  const validateGenRef = useRef(0);
  const installedSearchRef = useRef<HTMLInputElement>(null);
  const customPathRef = useRef<HTMLInputElement>(null);

  const existingPathKeys = useMemo(() => {
    const set = new Set<string>();
    for (const a of existingApps) {
      if (isEditMode && initialApp && a.id === initialApp.id) continue;
      if (a?.path) set.add(normalizePathKey(a.path));
    }
    return set;
  }, [existingApps, isEditMode, initialApp]);

  const loadInstalled = useCallback(
    async (forceRefresh = false) => {
      setLoadingInstalled(true);
      setScanError(null);
      try {
        const apps = await fetchInstalledApps(forceRefresh);
        setInstalledApps(apps);
      } catch (err) {
        setScanError(
          err instanceof Error
            ? err.message
            : "Unable to scan installed applications."
        );
      } finally {
        setLoadingInstalled(false);
      }
    },
    [fetchInstalledApps]
  );

  // Reset state cleanly each time dialog opens
  useEffect(() => {
    if (!open) return;

    setFormError(null);
    setScanError(null);
    setInstalledQuery("");
    setFoldersQuery("");
    setInspectedPathKey(null);
    setSelectedInstalled(new Map());
    setSelectedFromFolders(new Map());

    if (initialApp) {
      setTab("custom");
      setCustomName(initialApp.name ?? "");
      setCustomPath(initialApp.path ?? "");
      setCustomArgs(initialApp.arguments ?? "");
      setCustomWorkDir(initialApp.workingDir ?? "");
      setCustomIcon(initialApp.icon || "icon:app");
      setNameEditedManually(true);
      setShowAdvanced(Boolean(initialApp.arguments || initialApp.workingDir));
      setPathValid(initialApp.missing ? false : true);
      setDetectedName(null);
    } else {
      setTab("installed");
      setCustomName("");
      setCustomPath("");
      setCustomArgs("");
      setCustomWorkDir("");
      setCustomIcon("icon:app");
      setNameEditedManually(false);
      setShowAdvanced(false);
      setPathValid(null);
      setDetectedName(null);

      if (installedAppsCache && installedAppsCache.length > 0) {
        setInstalledApps(installedAppsCache);
      } else {
        loadInstalled(false);
      }
    }
  }, [open, initialApp, installedAppsCache, loadInstalled]);

  // Debounced validation, icon extraction, and friendly name resolution for Custom Path
  useEffect(() => {
    if (!open || tab !== "custom") return;
    const trimmed = customPath.trim();
    if (!trimmed) {
      setPathValid(null);
      setExtracting(false);
      return;
    }

    if (isLikelySelfShortcut(trimmed, folders)) {
      setPathValid(false);
      setFormError(
        "DeskFolder folder shortcuts cannot be added inside another folder."
      );
      return;
    }

    if (UNSUPPORTED_EXT_RE.test(trimmed)) {
      setPathValid(false);
      setFormError(
        "Unsupported file type. Choose an application (.exe), shortcut (.lnk, .url), or script (.bat, .cmd)."
      );
      return;
    }

    setPathValid(null);
    setFormError(null);
    const gen = ++validateGenRef.current;

    const timer = window.setTimeout(async () => {
      const valid = await validateApp(trimmed);
      if (gen !== validateGenRef.current) return;
      setPathValid(valid);

      const resolvedName = valid ? await resolveTargetName(trimmed) : null;
      if (gen !== validateGenRef.current) return;
      setDetectedName(resolvedName);
      if (!nameEditedManually && resolvedName) {
        setCustomName(resolvedName);
      }

      if (valid) {
        // Keep existing icon when editing an unchanged path
        if (
          initialApp &&
          normalizePathKey(initialApp.path) === normalizePathKey(trimmed) &&
          initialApp.icon &&
          initialApp.icon !== "icon:app"
        ) {
          setCustomIcon(initialApp.icon);
          return;
        }
        setExtracting(true);
        const extracted = await extractIcon(trimmed);
        if (gen !== validateGenRef.current) return;
        setExtracting(false);
        setCustomIcon(extracted || "icon:app");
      }
    }, 220);

    return () => window.clearTimeout(timer);
  }, [customPath, open, tab, folders, nameEditedManually, initialApp]);

  const applyExternalTargetPath = useCallback(
    async (rawPath: string) => {
      let cleaned = rawPath.trim();
      if (
        (cleaned.startsWith('"') && cleaned.endsWith('"')) ||
        (cleaned.startsWith("'") && cleaned.endsWith("'"))
      ) {
        cleaned = cleaned.slice(1, -1).trim();
      }
      if (!cleaned) return;

      if (isLikelySelfShortcut(cleaned, folders)) {
        setFormError(
          "DeskFolder folder shortcuts cannot be added inside another folder."
        );
        return;
      }

      setFormError(null);
      setCustomPath(cleaned);
      if (!nameEditedManually || !customName.trim()) {
        const resolved =
          (await resolveTargetName(cleaned)) ??
          (cleaned.split(/[\/\\]/).pop() ?? cleaned).replace(
            /\.(exe|lnk|bat|cmd|url)$/i,
            ""
          );
        setCustomName(resolved);
      }
    },
    [folders, nameEditedManually, customName]
  );

  // Installed apps counts & filtering
  const systemUtilityCount = useMemo(
    () => installedApps.filter((a) => a.category === "system").length,
    [installedApps]
  );

  const filteredInstalledApps = useMemo(() => {
    const q = installedQuery.trim().toLowerCase();
    return installedApps.filter((app) => {
      if (!showSystemUtilities && app.category === "system") {
        return false;
      }
      if (!q) return true;
      return (
        app.name.toLowerCase().includes(q) || app.path.toLowerCase().includes(q)
      );
    });
  }, [installedApps, installedQuery, showSystemUtilities]);

  // Other folders grouped cleanly
  const groupedOtherFolders = useMemo(() => {
    const allOther = Object.values(folders).filter(
      (f) => f && f.id !== currentFolderId && Array.isArray(f.apps) && f.apps.length > 0
    );

    if (folderOrder && folderOrder.length > 0) {
      const idxMap = new Map(folderOrder.map((id, i) => [id, i]));
      allOther.sort(
        (a, b) => (idxMap.get(a.id) ?? 9999) - (idxMap.get(b.id) ?? 9999)
      );
    } else {
      allOther.sort((a, b) => a.name.localeCompare(b.name));
    }

    const q = foldersQuery.trim().toLowerCase();
    return allOther
      .map((f) => ({
        folderId: f.id,
        folderName: f.name,
        apps: q
          ? f.apps.filter(
              (a) =>
                a.name.toLowerCase().includes(q) ||
                a.path.toLowerCase().includes(q) ||
                f.name.toLowerCase().includes(q)
            )
          : f.apps,
      }))
      .filter((group) => group.apps.length > 0);
  }, [folders, folderOrder, currentFolderId, foldersQuery]);

  const hasAnyAppsInOtherFolders = useMemo(
    () =>
      Object.values(folders).some(
        (f) =>
          f &&
          f.id !== currentFolderId &&
          Array.isArray(f.apps) &&
          f.apps.length > 0
      ),
    [folders, currentFolderId]
  );

  // Handlers
  const toggleSelectInstalled = (app: InstalledAppEntry) => {
    const key = normalizePathKey(app.path);
    if (existingPathKeys.has(key)) return;
    setSelectedInstalled((prev) => {
      const next = new Map(prev);
      if (next.has(key)) next.delete(key);
      else next.set(key, app);
      return next;
    });
  };

  const handleConfirmInstalled = () => {
    if (selectedInstalled.size === 0) return;
    const batch: AppDraftInput[] = Array.from(selectedInstalled.values()).map(
      (app) => ({
        name: app.name,
        path: app.path,
        icon: app.icon || "icon:app",
        missing: false,
      })
    );
    onAddMultiple(batch);
  };

  const toggleSelectFromFolder = (app: AppEntry) => {
    const key = normalizePathKey(app.path);
    if (existingPathKeys.has(key)) return;
    setSelectedFromFolders((prev) => {
      const next = new Map(prev);
      if (next.has(key)) next.delete(key);
      else next.set(key, app);
      return next;
    });
  };

  const handleConfirmFromFolders = () => {
    if (selectedFromFolders.size === 0) return;
    const batch: AppDraftInput[] = Array.from(selectedFromFolders.values()).map(
      (app) => ({
        name: app.name,
        path: app.path,
        arguments: app.arguments,
        workingDir: app.workingDir,
        icon: app.icon || "icon:app",
        missing: app.missing,
      })
    );
    onAddMultiple(batch);
  };

  const handleBrowseTarget = async () => {
    if (!isTauri()) return;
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
      if (typeof picked === "string") {
        await applyExternalTargetPath(picked);
      }
    } catch (err) {
      console.warn("File picker failed:", err);
    }
  };

  const handleBrowseWorkDir = async () => {
    if (!isTauri()) return;
    try {
      const picked = await openFileDialog({
        directory: true,
        multiple: false,
      });
      if (typeof picked === "string") {
        setCustomWorkDir(picked);
      }
    } catch (err) {
      console.warn("Directory picker failed:", err);
    }
  };

  const handlePasteClipboard = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (!text || !text.trim()) {
        setFormError("Clipboard does not contain a file path.");
        return;
      }
      await applyExternalTargetPath(text);
      customPathRef.current?.focus();
    } catch {
      setFormError("Could not read clipboard. Paste directly with Ctrl+V.");
    }
  };

  const handleDialogDrop = async (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    setIsDragOver(false);
    if (!e.dataTransfer.files || e.dataTransfer.files.length === 0) return;
    const file = e.dataTransfer.files[0];
    const droppedPath = (file as unknown as { path?: string }).path;
    if (!droppedPath) {
      setFormError("Dropped file path is unavailable outside the desktop app.");
      return;
    }
    setTab("custom");
    await applyExternalTargetPath(droppedPath);
  };

  const handleSubmitCustom = () => {
    const trimmedPath = customPath.trim();
    const trimmedName = customName.trim();

    if (!trimmedPath) {
      setFormError("Enter or browse to a target executable or shortcut.");
      return;
    }
    if (!trimmedName) {
      setFormError("Enter a display name for this application.");
      return;
    }
    if (isLikelySelfShortcut(trimmedPath, folders)) {
      setFormError(
        "DeskFolder folder shortcuts cannot be added inside another folder."
      );
      return;
    }
    if (UNSUPPORTED_EXT_RE.test(trimmedPath)) {
      setFormError(
        "Unsupported target file type. Select an .exe, .lnk, .url, .bat, or .cmd file."
      );
      return;
    }
    if (!isEditMode && existingPathKeys.has(normalizePathKey(trimmedPath))) {
      setFormError("This application is already in the folder.");
      return;
    }

    onSaveSingle({
      name: trimmedName,
      path: trimmedPath,
      arguments: customArgs.trim() || undefined,
      workingDir: customWorkDir.trim() || undefined,
      icon: customIcon || "icon:app",
      missing: pathValid === false,
    });
  };

  // Dynamic footer per active tab
  const renderFooter = () => {
    if (tab === "installed" && !isEditMode) {
      const count = selectedInstalled.size;
      return (
        <div className="w-full flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 text-[12px] text-df-secondary min-w-0">
            <span>
              {count === 0
                ? "Select applications to add"
                : `${count} selected`}
            </span>
            {count > 0 && (
              <button
                type="button"
                onClick={() => setSelectedInstalled(new Map())}
                className="text-df-accent hover:underline font-medium"
              >
                Clear
              </button>
            )}
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <Button variant="secondary" onClick={onCancel}>
              Cancel
            </Button>
            <Button
              variant="primary"
              disabled={count === 0}
              onClick={handleConfirmInstalled}
            >
              {count <= 1
                ? "Add selected"
                : `Add ${count} applications`}
            </Button>
          </div>
        </div>
      );
    }

    if (tab === "folders" && !isEditMode) {
      if (!hasAnyAppsInOtherFolders) {
        return (
          <div className="w-full flex items-center justify-end">
            <Button variant="secondary" onClick={onCancel}>
              Close
            </Button>
          </div>
        );
      }
      const count = selectedFromFolders.size;
      return (
        <div className="w-full flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 text-[12px] text-df-secondary min-w-0">
            <span>
              {count === 0 ? "Copies entries into this folder" : `${count} selected`}
            </span>
            {count > 0 && (
              <button
                type="button"
                onClick={() => setSelectedFromFolders(new Map())}
                className="text-df-accent hover:underline font-medium"
              >
                Clear
              </button>
            )}
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <Button variant="secondary" onClick={onCancel}>
              Cancel
            </Button>
            <Button
              variant="primary"
              disabled={count === 0}
              onClick={handleConfirmFromFolders}
            >
              {count <= 1
                ? "Copy selected"
                : `Copy ${count} applications`}
            </Button>
          </div>
        </div>
      );
    }

    return (
      <div className="w-full flex items-center justify-end gap-2">
        <Button variant="secondary" onClick={onCancel}>
          Cancel
        </Button>
        <Button
          variant="primary"
          disabled={!customPath.trim() || !customName.trim() || extracting}
          onClick={handleSubmitCustom}
        >
          {isEditMode ? "Save changes" : "Add application"}
        </Button>
      </div>
    );
  };

  return (
    <ModalDialog
      open={open}
      title={isEditMode ? "Edit application" : "Add applications"}
      onClose={onCancel}
      maxWidthClass="max-w-[468px]"
      highlightDrop={isDragOver}
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes("Files")) {
          e.preventDefault();
          setIsDragOver(true);
        }
      }}
      onDragLeave={() => setIsDragOver(false)}
      onDrop={handleDialogDrop}
      footer={renderFooter()}
    >
      {/* Mode Switcher Tabs (Hidden when editing an existing entry) */}
      {!isEditMode && (
        <div className="px-4 pt-2.5 pb-2 border-b border-df-subtle bg-df-subtle shrink-0">
          <div
            role="tablist"
            aria-label="Application source"
            className="grid grid-cols-3 gap-1 p-0.5 rounded-df-sm bg-df-window border border-df-subtle"
          >
            {(
              [
                { id: "installed", label: "Installed" },
                { id: "custom", label: "Custom path" },
                { id: "folders", label: "From folders" },
              ] as const
            ).map((t) => {
              const active = tab === t.id;
              return (
                <button
                  key={t.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => {
                    setFormError(null);
                    setTab(t.id);
                  }}
                  className={clsx(
                    "h-7 px-2.5 rounded-[4px] text-[12px] font-medium transition-colors duration-100",
                    active
                      ? "bg-df-surface text-df-primary border border-df-subtle shadow-sm"
                      : "text-df-secondary hover:text-df-primary"
                  )}
                >
                  {t.label}
                </button>
              );
            })}
          </div>
        </div>
      )}

      {/* ============================================================
          TAB 1: INSTALLED APPLICATIONS (Multi-select)
          ============================================================ */}
      {tab === "installed" && !isEditMode && (
        <div className="h-[318px] max-h-[calc(100vh-195px)] flex flex-col px-4 py-2.5 gap-2">
          <div className="flex items-center gap-1.5 shrink-0">
            <SearchInput
              ref={installedSearchRef}
              data-autofocus
              value={installedQuery}
              onChange={setInstalledQuery}
              placeholder="Search installed applications…"
              containerClassName="flex-1"
            />
            <IconButton
              label="Rescan installed applications"
              variant="secondary"
              disabled={loadingInstalled}
              onClick={() => loadInstalled(true)}
            >
              <RotateCw
                size={14}
                strokeWidth={1.75}
                className={clsx(loadingInstalled && "animate-spin")}
              />
            </IconButton>
          </div>

          {/* Filter & count bar */}
          <div className="flex items-center justify-between gap-2 text-[11.5px] text-df-secondary shrink-0">
            <span>
              {loadingInstalled
                ? "Scanning Start Menu…"
                : `${filteredInstalledApps.length} ${
                    filteredInstalledApps.length === 1
                      ? "application"
                      : "applications"
                  }`}
            </span>
            {systemUtilityCount > 0 && (
              <Checkbox
                checked={showSystemUtilities}
                onChange={setShowSystemUtilities}
                label={`System utilities (${systemUtilityCount})`}
              />
            )}
          </div>

          {scanError && (
            <StatusBanner
              tone="error"
              message={scanError}
              onDismiss={() => setScanError(null)}
            />
          )}

          {/* Compact Scrollable Multi-Select List */}
          <div className="flex-1 min-h-0 overflow-y-auto rounded-df-md border border-df-subtle bg-df-surface divide-y divide-df-subtle">
            {loadingInstalled ? (
              <LoadingState label="Scanning installed applications…" />
            ) : filteredInstalledApps.length === 0 ? (
              <EmptyState
                title={
                  installedQuery
                    ? "No matching applications"
                    : "No applications discovered"
                }
                description={
                  installedQuery
                    ? !showSystemUtilities && systemUtilityCount > 0
                      ? `No standard applications matched "${installedQuery}". Enable System utilities or use Custom path.`
                      : `Nothing matched "${installedQuery}". Use Custom path to browse for any executable.`
                    : "Microsoft Store apps without Start Menu shortcuts can be added via Custom path."
                }
                action={
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => setTab("custom")}
                  >
                    Use custom path
                  </Button>
                }
                className="py-8"
              />
            ) : (
              filteredInstalledApps.map((app) => {
                const key = normalizePathKey(app.path);
                const alreadyAdded = existingPathKeys.has(key);
                const isSelected = selectedInstalled.has(key);
                const showPath = inspectedPathKey === key;

                return (
                  <div
                    key={key}
                    className={clsx(
                      "flex flex-col transition-colors duration-75",
                      alreadyAdded
                        ? "opacity-60 bg-df-subtle/40"
                        : isSelected
                        ? "bg-df-selected"
                        : "hover:bg-df-hover"
                    )}
                  >
                    <div
                      role="checkbox"
                      aria-checked={alreadyAdded || isSelected}
                      aria-disabled={alreadyAdded}
                      tabIndex={alreadyAdded ? -1 : 0}
                      title={app.path}
                      onClick={() => toggleSelectInstalled(app)}
                      onKeyDown={(e) => {
                        if (e.key === " " || e.key === "Enter") {
                          e.preventDefault();
                          toggleSelectInstalled(app);
                        }
                      }}
                      className={clsx(
                        "flex items-center gap-2.5 px-2.5 h-9",
                        alreadyAdded ? "cursor-default" : "cursor-pointer"
                      )}
                    >
                      <span
                        onClick={(e) => e.stopPropagation()}
                        className="flex items-center"
                      >
                        <Checkbox
                          checked={alreadyAdded || isSelected}
                          disabled={alreadyAdded}
                          onChange={() => toggleSelectInstalled(app)}
                          ariaLabel={`Select ${app.name}`}
                        />
                      </span>

                      <AppIcon
                        value={app.icon || "icon:app"}
                        size={22}
                        shape="rounded-[4px]"
                      />

                      <span className="flex-1 min-w-0 text-[12.5px] font-medium text-df-primary truncate">
                        {app.name}
                      </span>

                      {app.category === "system" && (
                        <span className="px-1.5 py-0.5 rounded-[3px] text-[10.5px] bg-df-subtle border border-df-subtle text-df-secondary shrink-0">
                          Utility
                        </span>
                      )}

                      {alreadyAdded ? (
                        <span className="text-[11px] text-df-muted shrink-0">
                          Added
                        </span>
                      ) : (
                        <button
                          type="button"
                          aria-label={
                            showPath
                              ? `Hide path for ${app.name}`
                              : `Show path for ${app.name}`
                          }
                          title={showPath ? "Hide target path" : app.path}
                          onClick={(e) => {
                            e.stopPropagation();
                            setInspectedPathKey(showPath ? null : key);
                          }}
                          className={clsx(
                            "w-6 h-6 rounded-[4px] flex items-center justify-center shrink-0 transition-colors",
                            showPath
                              ? "text-df-primary bg-df-pressed"
                              : "text-df-muted hover:text-df-primary hover:bg-df-pressed"
                          )}
                        >
                          <Info size={13} strokeWidth={1.75} />
                        </button>
                      )}
                    </div>

                    {showPath && (
                      <div className="px-9 pb-2 text-[11px] font-mono text-df-secondary leading-[15px] select-text">
                        {app.path.split(/([\\\/])/).map((seg, idx) => (
                          <React.Fragment key={idx}>
                            {seg}
                            {(seg === "\\" || seg === "/") && <wbr />}
                          </React.Fragment>
                        ))}
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </div>
      )}

      {/* ============================================================
          TAB 2: CUSTOM APPLICATION FORM (Create or Edit)
          ============================================================ */}
      {(tab === "custom" || isEditMode) && (
        <div className="h-[318px] max-h-[calc(100vh-195px)] overflow-y-auto px-4 py-3 flex flex-col gap-2.5">
          {formError && (
            <StatusBanner
              tone="error"
              message={formError}
              onDismiss={() => setFormError(null)}
            />
          )}

          {/* Compact Identity Preview Bar */}
          <div className="flex items-center gap-3 px-3 py-2 rounded-df-md bg-df-subtle border border-df-subtle">
            <div className="w-9 h-9 rounded-df-sm bg-df-surface border border-df-subtle flex items-center justify-center shrink-0">
              {extracting ? (
                <Loader2 size={16} className="animate-spin text-df-secondary" />
              ) : (
                <AppIcon
                  value={customIcon}
                  size={26}
                  shape="rounded-[5px]"
                  missing={pathValid === false}
                />
              )}
            </div>
            <div className="min-w-0 flex-1">
              <div className="text-[13px] font-medium text-df-primary truncate">
                {customName.trim() || "Application preview"}
              </div>
              <div className="text-[11.5px] text-df-secondary flex items-center gap-1.5 truncate">
                {extracting ? (
                  <span>Extracting application icon…</span>
                ) : pathValid === true ? (
                  <span className="inline-flex items-center gap-1 text-df-success">
                    <CheckCircle2 size={12} strokeWidth={2} />
                    <span>Target verified</span>
                  </span>
                ) : pathValid === false ? (
                  <span className="text-df-warning">
                    Target file not found at this path
                  </span>
                ) : (
                  <span>Choose an .exe, .lnk, .bat, .cmd, or .url file</span>
                )}
              </div>
            </div>
          </div>

          {/* Target Path + Discoverable Browse & Paste buttons */}
          <div className="flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2">
              <label
                htmlFor="df-custom-target-path"
                className="text-[12px] font-medium text-df-secondary"
              >
                Target path
              </label>
              <div className="flex items-center gap-1">
                <Button
                  size="sm"
                  variant="subtle"
                  icon={<Clipboard size={13} strokeWidth={1.75} />}
                  onClick={handlePasteClipboard}
                  className="h-6 px-2 text-[11.5px]"
                >
                  Paste
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={!isTauri()}
                  title={
                    isTauri()
                      ? "Browse for an application, shortcut, or script"
                      : "File browsing is available in the desktop app"
                  }
                  icon={<FolderOpen size={13} strokeWidth={1.75} />}
                  onClick={handleBrowseTarget}
                  className="h-6 px-2 text-[11.5px]"
                >
                  Browse…
                </Button>
              </div>
            </div>
            <TextInput
              ref={customPathRef}
              id="df-custom-target-path"
              data-autofocus={!initialApp}
              mono
              value={customPath}
              onChange={(e) => {
                setPathValid(null);
                setExtracting(false);
                setCustomPath(e.target.value);
              }}
              placeholder="C:\Program Files\App\app.exe (or drop file here)"
            />
          </div>

          {/* Editable Display Name */}
          <TextInput
            id="df-custom-display-name"
            data-autofocus={Boolean(initialApp)}
            label="Display name"
            labelRight={
              detectedName &&
              detectedName.trim().toLowerCase() !==
                customName.trim().toLowerCase() ? (
                <button
                  type="button"
                  onClick={() => {
                    setCustomName(detectedName);
                    setNameEditedManually(true);
                  }}
                  className="text-[11px] font-medium text-df-accent hover:underline truncate max-w-[200px]"
                  title={`Apply detected application name: ${detectedName}`}
                >
                  Use detected: {detectedName}
                </button>
              ) : undefined
            }
            value={customName}
            maxLength={60}
            onChange={(e) => {
              setNameEditedManually(true);
              setCustomName(e.target.value);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                handleSubmitCustom();
              }
            }}
            placeholder="e.g. Visual Studio Code"
          />

          {/* Collapsible Advanced Launch Options */}
          <div className="pt-0.5">
            <button
              type="button"
              aria-expanded={showAdvanced}
              onClick={() => setShowAdvanced((v) => !v)}
              className="inline-flex items-center gap-1.5 h-7 px-1.5 -ml-1.5 rounded-df-sm text-[12px] font-medium text-df-secondary hover:text-df-primary hover:bg-df-hover transition-colors"
            >
              {showAdvanced ? (
                <ChevronDown size={14} strokeWidth={1.75} />
              ) : (
                <ChevronRight size={14} strokeWidth={1.75} />
              )}
              <span>Advanced launch options</span>
            </button>

            {showAdvanced && (
              <div className="mt-2 p-3 rounded-df-md bg-df-subtle border border-df-subtle flex flex-col gap-2.5">
                <TextInput
                  id="df-custom-args"
                  label="Launch arguments"
                  mono
                  value={customArgs}
                  onChange={(e) => setCustomArgs(e.target.value)}
                  placeholder='e.g. --profile-directory="Work"'
                />

                <TextInput
                  id="df-custom-workdir"
                  label="Working directory"
                  mono
                  value={customWorkDir}
                  onChange={(e) => setCustomWorkDir(e.target.value)}
                  placeholder="Defaults to target folder"
                  labelRight={
                    <Button
                      size="sm"
                      variant="secondary"
                      disabled={!isTauri()}
                      title={
                        isTauri()
                          ? "Browse for working directory"
                          : "Folder browsing is available in the desktop app"
                      }
                      onClick={handleBrowseWorkDir}
                      className="h-5 px-2 text-[11px]"
                    >
                      Browse…
                    </Button>
                  }
                />
              </div>
            )}
          </div>
        </div>
      )}

      {/* ============================================================
          TAB 3: APPLICATIONS FROM OTHER FOLDERS (Grouped + Multi-select)
          ============================================================ */}
      {tab === "folders" && !isEditMode && (
        <div className="h-[318px] max-h-[calc(100vh-195px)] flex flex-col px-4 py-2.5 gap-2">
          {!hasAnyAppsInOtherFolders ? (
            <EmptyState
              icon={<Layers size={22} strokeWidth={1.6} />}
              title="No applications in other folders"
              description="Once you populate other folders, you can copy applications from them here without browsing again."
              action={
                <Button
                  size="sm"
                  variant="primary"
                  onClick={() => setTab("installed")}
                >
                  Browse installed applications
                </Button>
              }
              className="py-10"
            />
          ) : (
            <>
              <SearchInput
                data-autofocus
                value={foldersQuery}
                onChange={setFoldersQuery}
                placeholder="Search applications in other folders…"
              />

              <div className="flex-1 min-h-0 overflow-y-auto rounded-df-md border border-df-subtle bg-df-surface">
                {groupedOtherFolders.length === 0 ? (
                  <EmptyState
                    title="No matching applications"
                    description={`Nothing in your other folders matched "${foldersQuery}".`}
                    className="py-8"
                  />
                ) : (
                  groupedOtherFolders.map((group) => (
                    <div
                      key={group.folderId}
                      className="border-b last:border-b-0 border-df-subtle"
                    >
                      <div className="px-2.5 py-1.5 bg-df-subtle text-[11.5px] font-semibold text-df-secondary flex items-center justify-between sticky top-0 z-10 border-b border-df-subtle">
                        <span className="truncate">{group.folderName}</span>
                        <span className="text-[11px] font-normal text-df-muted shrink-0">
                          {group.apps.length}
                        </span>
                      </div>

                      <div className="divide-y divide-df-subtle">
                        {group.apps.map((app) => {
                          const key = normalizePathKey(app.path);
                          const alreadyAdded = existingPathKeys.has(key);
                          const isSelected = selectedFromFolders.has(key);

                          return (
                            <div
                              key={`${group.folderId}-${app.id}`}
                              role="checkbox"
                              aria-checked={alreadyAdded || isSelected}
                              aria-disabled={alreadyAdded}
                              tabIndex={alreadyAdded ? -1 : 0}
                              title={app.path}
                              onClick={() => toggleSelectFromFolder(app)}
                              onKeyDown={(e) => {
                                if (e.key === " " || e.key === "Enter") {
                                  e.preventDefault();
                                  toggleSelectFromFolder(app);
                                }
                              }}
                              className={clsx(
                                "flex items-center gap-2.5 px-2.5 h-9 transition-colors duration-75",
                                alreadyAdded
                                  ? "opacity-60 bg-df-subtle/40 cursor-default"
                                  : isSelected
                                  ? "bg-df-selected cursor-pointer"
                                  : "hover:bg-df-hover cursor-pointer"
                              )}
                            >
                              <span
                                onClick={(e) => e.stopPropagation()}
                                className="flex items-center"
                              >
                                <Checkbox
                                  checked={alreadyAdded || isSelected}
                                  disabled={alreadyAdded}
                                  onChange={() => toggleSelectFromFolder(app)}
                                  ariaLabel={`Copy ${app.name} from ${group.folderName}`}
                                />
                              </span>

                              <AppIcon
                                value={app.icon}
                                size={22}
                                shape="rounded-[4px]"
                                missing={app.missing}
                              />

                              <span className="flex-1 min-w-0 text-[12.5px] font-medium text-df-primary truncate">
                                {app.name}
                              </span>

                              {alreadyAdded && (
                                <span className="text-[11px] text-df-muted shrink-0">
                                  In folder
                                </span>
                              )}
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  ))
                )}
              </div>
            </>
          )}
        </div>
      )}
    </ModalDialog>
  );
};

export default AddAppDialog;
