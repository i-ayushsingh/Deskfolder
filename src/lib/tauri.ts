// ============================================================
// DeskFolder â€” Tauri API & Command Invocation Bridge
// ============================================================

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type {
  AppEntry,
  AppEntryPatch,
  Folder,
  FoldersConfig,
  InstalledAppEntry,
  OpenFolderPayload,
  OpenMenuPayload,
} from "./types";

/** True when running inside a Tauri WebView. */
export const isTauri = (): boolean => {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
};

function generateId(prefix?: string): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  const rand = Math.random().toString(36).slice(2, 10);
  return `${prefix ? prefix + "-" : ""}${Date.now().toString(36)}-${rand}`;
}

export function createUuid(): string {
  return generateId();
}

// ----------------------------------------------------------------
// State Queries & Mutations (Rust Authoritative)
// ----------------------------------------------------------------

export async function loadState(): Promise<FoldersConfig> {
  if (!isTauri()) {
    const params = new URLSearchParams(window.location.search);
    const devScenario = params.get("devScenario");
    if (devScenario === "load-error") {
      throw new Error(
        "folders.json could not be parsed (unexpected end of JSON input)."
      );
    }
    const raw = localStorage.getItem("deskfolder.config");
    if (!raw) return { version: 2, folders: {} };
    const parsed = JSON.parse(raw) as FoldersConfig;
    if (
      !parsed ||
      typeof parsed !== "object" ||
      typeof parsed.folders !== "object" ||
      parsed.folders === null
    ) {
      throw new Error("Stored configuration is malformed.");
    }
    if (devScenario === "health-warning") {
      const ids = Object.keys(parsed.folders);
      if (ids.length > 0) {
        parsed.folders[ids[ids.length - 1]] = {
          ...parsed.folders[ids[ids.length - 1]],
          shortcutStatus: "missing",
        };
      }
    }
    return parsed;
  }
  return invoke<FoldersConfig>("load_state");
}

export async function createFolder(name: string): Promise<Folder> {
  if (!isTauri()) {
    const id = generateId("folder");
    const folder: Folder = {
      id,
      name: name.trim() || "New Folder",
      apps: [],
      createdAt: new Date().toISOString(),
      shortcutStatus: "ok",
    };
    const current = await loadState();
    current.folders[id] = folder;
    if (Array.isArray(current.folderOrder) && !current.folderOrder.includes(id)) {
      current.folderOrder.push(id);
    }
    localStorage.setItem("deskfolder.config", JSON.stringify(current));
    return folder;
  }
  return invoke<Folder>("create_folder", { name });
}

export async function renameFolder(id: string, name: string): Promise<Folder> {
  if (!isTauri()) {
    const current = await loadState();
    if (current.folders[id]) {
      current.folders[id].name = name;
      localStorage.setItem("deskfolder.config", JSON.stringify(current));
      return current.folders[id];
    }
    throw new Error("Folder not found");
  }
  return invoke<Folder>("rename_folder", { id, name });
}

export async function deleteFolder(id: string): Promise<void> {
  if (!isTauri()) {
    const current = await loadState();
    delete current.folders[id];
    if (Array.isArray(current.folderOrder)) {
      current.folderOrder = current.folderOrder.filter((fid) => fid !== id);
    }
    localStorage.setItem("deskfolder.config", JSON.stringify(current));
    return;
  }
  await invoke("delete_folder", { id });
}

export async function addApp(
  folderId: string,
  name: string,
  path: string,
  arguments_?: string,
  workingDir?: string,
  icon: string = "icon:app"
): Promise<AppEntry> {
  if (!isTauri()) {
    const entry: AppEntry = {
      id: generateId("app"),
      name,
      path,
      arguments: arguments_,
      workingDir,
      icon,
      missing: false,
    };
    const current = await loadState();
    if (current.folders[folderId]) {
      current.folders[folderId].apps.push(entry);
      localStorage.setItem("deskfolder.config", JSON.stringify(current));
    }
    return entry;
  }
  return invoke<AppEntry>("add_app", {
    folderId,
    name,
    path,
    arguments: arguments_ || null,
    workingDir: workingDir || null,
    icon,
  });
}

export async function updateApp(
  folderId: string,
  appId: string,
  patch: AppEntryPatch
): Promise<AppEntry> {
  if (!isTauri()) {
    const current = await loadState();
    const folder = current.folders[folderId];
    if (folder) {
      const idx = folder.apps.findIndex((a) => a.id === appId);
      if (idx >= 0) {
        folder.apps[idx] = { ...folder.apps[idx], ...patch };
        localStorage.setItem("deskfolder.config", JSON.stringify(current));
        return folder.apps[idx];
      }
    }
    throw new Error("App not found");
  }
  return invoke<AppEntry>("update_app", {
    folderId,
    appId,
    patch,
  });
}

export async function removeApp(
  folderId: string,
  appId: string
): Promise<void> {
  if (!isTauri()) {
    const current = await loadState();
    const folder = current.folders[folderId];
    if (folder) {
      folder.apps = folder.apps.filter((a) => a.id !== appId);
      localStorage.setItem("deskfolder.config", JSON.stringify(current));
    }
    return;
  }
  await invoke("remove_app", { folderId, appId });
}

export async function reorderApps(
  folderId: string,
  orderedIds: string[]
): Promise<void> {
  if (!isTauri()) {
    const current = await loadState();
    const folder = current.folders[folderId];
    if (folder) {
      const map = new Map(folder.apps.map((a) => [a.id, a]));
      folder.apps = orderedIds
        .map((id) => map.get(id))
        .filter((a): a is AppEntry => Boolean(a));
      localStorage.setItem("deskfolder.config", JSON.stringify(current));
    }
    return;
  }
  await invoke("reorder_apps", { folderId, orderedIds });
}

// ----------------------------------------------------------------
// Window & Process Operations
// ----------------------------------------------------------------

export async function openFolder(folderId: string): Promise<void> {
  if (!isTauri()) {
    console.info(`[mock] openFolder(${folderId})`);
    return;
  }
  await invoke("open_folder", { folderId });
}

export async function closeOverlay(openSeq?: number): Promise<void> {
  if (!isTauri()) return;
  await invoke("close_overlay", { openSeq: openSeq ?? null });
}

export async function resizeOverlay(
  folderId: string,
  searchVisible: boolean,
  editMode: boolean,
  openSeq?: number
): Promise<void> {
  if (!isTauri()) return;
  try {
    await invoke("resize_overlay", {
      folderId,
      searchVisible,
      editMode,
      openSeq: openSeq ?? null,
    });
  } catch (err) {
    console.warn("resizeOverlay failed:", err);
  }
}

export async function broadcastPreferences(
  theme: string,
  motion: string
): Promise<void> {
  if (!isTauri()) return;
  try {
    await invoke("broadcast_preferences", { theme, motion });
  } catch {
    // Non-fatal in single-window / mock mode
  }
}

export function onPreferencesUpdated(
  cb: (prefs: { theme: string; motion: string }) => void
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return Promise.resolve(() => {});
  }
  return listen<{ theme: string; motion: string }>(
    "preferences-updated",
    (event) => cb(event.payload)
  );
}

export interface PendingDashboardNav {
  kind: "edit" | "add_app";
  folder_id: string;
}

export async function takePendingDashboardNav(): Promise<PendingDashboardNav | null> {
  if (!isTauri()) return null;
  try {
    return await invoke<PendingDashboardNav | null>("take_pending_dashboard_nav");
  } catch {
    return null;
  }
}

export async function startOverlayDragging(): Promise<void> {
  if (!isTauri()) return;
  try {
    await getCurrentWebviewWindow().startDragging();
  } catch (err) {
    console.warn("startOverlayDragging failed:", err);
  }
}

export async function startDashboardDragging(): Promise<void> {
  if (!isTauri()) return;
  try {
    await getCurrentWebviewWindow().startDragging();
  } catch (err) {
    console.warn("startDashboardDragging failed:", err);
  }
}

export async function showDashboard(): Promise<void> {
  if (!isTauri()) return;
  await invoke("show_dashboard");
}

export async function editFolderInDashboard(folderId: string): Promise<void> {
  if (!isTauri()) return;
  await invoke("edit_folder_in_dashboard", { folderId });
}

export async function addAppInDashboard(folderId: string): Promise<void> {
  if (!isTauri()) return;
  await invoke("add_app_in_dashboard", { folderId });
}

export async function hideDashboard(): Promise<void> {
  if (!isTauri()) return;
  await invoke("hide_dashboard");
}

export async function minimizeDashboard(): Promise<void> {
  if (!isTauri()) return;
  await invoke("minimize_dashboard");
}

export async function toggleMaximizeDashboard(): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>("toggle_maximize_dashboard");
}

export async function isDashboardMaximized(): Promise<boolean> {
  if (!isTauri()) return false;
  try {
    return await invoke<boolean>("is_dashboard_maximized");
  } catch {
    return false;
  }
}

export async function saveFolder(folder: Folder): Promise<Folder> {
  if (!isTauri()) {
    const current = await loadState();
    const isNew = !current.folders[folder.id];
    const saved: Folder = {
      ...folder,
      shortcutStatus: folder.shortcutStatus ?? "ok",
    };
    current.folders[folder.id] = saved;
    if (isNew && Array.isArray(current.folderOrder) && !current.folderOrder.includes(folder.id)) {
      current.folderOrder.push(folder.id);
    }
    localStorage.setItem("deskfolder.config", JSON.stringify(current));
    return saved;
  }
  return invoke<Folder>("save_folder", { folder });
}

export async function reorderFolders(orderedIds: string[]): Promise<void> {
  if (!isTauri()) {
    const current = await loadState();
    current.folderOrder = orderedIds;
    localStorage.setItem("deskfolder.config", JSON.stringify(current));
    return;
  }
  await invoke("reorder_folders", { orderedIds });
}

export async function revealInExplorer(path: string): Promise<void> {
  if (!isTauri()) {
    console.info(`[mock] revealInExplorer(${path})`);
    return;
  }
  await invoke("reveal_in_explorer", { path });
}

export async function launchApp(
  path: string,
  arguments_?: string,
  workingDir?: string,
  folderId?: string,
  appId?: string
): Promise<void> {
  if (!isTauri()) {
    console.info(`[mock] launchApp(${path})`);
    return;
  }
  await invoke("launch_app", {
    path,
    arguments: arguments_ || null,
    workingDir: workingDir || null,
    folderId: folderId || null,
    appId: appId || null,
  });
}

export async function validateApp(path: string): Promise<boolean> {
  if (!isTauri()) {
    const trimmed = path.trim();
    if (!trimmed) return false;
    if (trimmed.toLowerCase().includes("missing") || trimmed.toLowerCase().includes("invalid")) {
      return false;
    }
    return /\.(exe|lnk|bat|cmd|url)$/i.test(trimmed) || /^https?:\/\//i.test(trimmed);
  }
  return invoke<boolean>("validate_app", { path });
}

export async function resolveTargetName(path: string): Promise<string | null> {
  if (!isTauri()) {
    const trimmed = path.trim();
    if (!trimmed) return null;
    const base = trimmed.split(/[\/\\]/).pop() ?? trimmed;
    const stem = base.replace(/\.(exe|lnk|bat|cmd|url)$/i, "").trim();
    return stem || null;
  }
  try {
    return await invoke<string | null>("resolve_target_name", { path });
  } catch {
    return null;
  }
}

export async function getInstalledApps(
  forceRefresh: boolean = false
): Promise<InstalledAppEntry[]> {
  if (!isTauri()) {
    return [
      {
        name: "Antigravity",
        path: "C:\\Users\\User\\AppData\\Local\\Programs\\antigravity\\Antigravity.exe",
        icon: "icon:code",
        category: "app",
      },
      {
        name: "Bitwarden",
        path: "C:\\Users\\User\\AppData\\Local\\Programs\\Bitwarden\\Bitwarden.exe",
        icon: "icon:card",
        category: "app",
      },
      {
        name: "Brave",
        path: "C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe",
        icon: "icon:browser",
        category: "app",
      },
      {
        name: "Discord",
        path: "C:\\Users\\User\\AppData\\Local\\Discord\\Update.exe",
        icon: "icon:discord",
        category: "app",
      },
      {
        name: "Figma",
        path: "C:\\Users\\User\\AppData\\Local\\Figma\\Figma.exe",
        icon: "icon:figma",
        category: "app",
      },
      {
        name: "GitHub Desktop",
        path: "C:\\Users\\User\\AppData\\Local\\GitHubDesktop\\GitHubDesktop.exe",
        icon: "icon:github",
        category: "app",
      },
      {
        name: "Google Chrome",
        path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
        icon: "icon:chrome",
        category: "app",
      },
      {
        name: "Notepad",
        path: "C:\\Windows\\System32\\notepad.exe",
        icon: "icon:notepad",
        category: "app",
      },
      {
        name: "Spotify",
        path: "C:\\Users\\User\\AppData\\Roaming\\Spotify\\Spotify.exe",
        icon: "icon:spotify",
        category: "app",
      },
      {
        name: "Steam",
        path: "C:\\Program Files (x86)\\Steam\\steam.exe",
        icon: "icon:game",
        category: "app",
      },
      {
        name: "Visual Studio Code",
        path: "C:\\Users\\User\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe",
        icon: "icon:code",
        category: "app",
      },
      {
        name: "Windows Terminal",
        path: "C:\\Program Files\\WindowsApps\\Microsoft.WindowsTerminal\\wt.exe",
        icon: "icon:terminal",
        category: "app",
      },
      {
        name: "Application Verifier (X64)",
        path: "C:\\Windows\\System32\\appverif.exe",
        icon: "icon:cpu",
        category: "system",
      },
      {
        name: "Event Viewer",
        path: "C:\\Windows\\System32\\eventvwr.msc",
        icon: "icon:settings",
        category: "system",
      },
      {
        name: "Registry Editor",
        path: "C:\\Windows\\regedit.exe",
        icon: "icon:database",
        category: "system",
      },
    ];
  }
  return invoke<InstalledAppEntry[]>("get_installed_apps", {
    forceRefresh,
  });
}

export async function repairShortcut(folderId: string): Promise<string> {
  if (!isTauri()) {
    const current = await loadState();
    if (current.folders[folderId]) {
      current.folders[folderId].shortcutStatus = "ok";
      localStorage.setItem("deskfolder.config", JSON.stringify(current));
    }
    return "C:/Users/User/Desktop/Folder.lnk";
  }
  return invoke<string>("repair_shortcut", { folderId });
}

export async function refreshHealth(): Promise<void> {
  if (!isTauri()) return;
  await invoke("refresh_health");
}

export async function extractIcon(targetPath: string): Promise<string | null> {
  if (!isTauri()) return null;
  try {
    const dataUrl = await invoke<string>("extract_icon", { targetPath });
    return dataUrl;
  } catch (err) {
    console.warn("extract_icon failed:", err);
    return null;
  }
}

export async function exportConfig(destinationPath: string): Promise<void> {
  if (!isTauri()) return;
  await invoke("export_config", { destinationPath });
}

export async function importConfig(sourcePath: string): Promise<FoldersConfig> {
  if (!isTauri()) return { version: 2, folders: {} };
  return invoke<FoldersConfig>("import_config", { sourcePath });
}

export async function overlayReady(): Promise<void> {
  if (!isTauri()) return;
  await invoke("overlay_ready");
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!isTauri()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  try {
    await invoke("open_url", { url });
  } catch (err) {
    console.warn("Failed to open URL natively:", err);
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

export async function quitApp(): Promise<void> {
  if (!isTauri()) return;
  await invoke("quit_app");
}

export async function getSystemAccent(): Promise<string> {
  if (!isTauri()) return "#0078d4";
  try {
    return await invoke<string>("get_system_accent");
  } catch {
    return "#0078d4";
  }
}

export async function getAutostart(): Promise<boolean> {
  if (!isTauri()) {
    return localStorage.getItem("deskfolder.mock.autostart") === "true";
  }
  return invoke<boolean>("get_autostart");
}

export async function setAutostart(enabled: boolean): Promise<void> {
  if (!isTauri()) {
    localStorage.setItem("deskfolder.mock.autostart", enabled ? "true" : "false");
    return;
  }
  await invoke("set_autostart", { enabled });
}

export async function getHookPaused(): Promise<boolean> {
  if (!isTauri()) {
    return localStorage.getItem("deskfolder.mock.hookPaused") === "true";
  }
  try {
    return await invoke<boolean>("get_hook_paused");
  } catch {
    return false;
  }
}

export async function setHookPaused(paused: boolean): Promise<void> {
  if (!isTauri()) {
    localStorage.setItem("deskfolder.mock.hookPaused", paused ? "true" : "false");
    return;
  }
  await invoke("set_hook_paused", { paused });
}

export async function getRecoveryWarning(): Promise<string | null> {
  if (!isTauri()) {
    return localStorage.getItem("deskfolder.mock.recoveryWarning");
  }
  return invoke<string | null>("get_recovery_warning");
}

export async function dismissRecoveryWarning(): Promise<void> {
  if (!isTauri()) {
    localStorage.removeItem("deskfolder.mock.recoveryWarning");
    return;
  }
  await invoke("dismiss_recovery_warning");
}

export async function openConfigDir(): Promise<void> {
  if (!isTauri()) {
    console.info("[mock] openConfigDir()");
    return;
  }
  await invoke("open_config_dir");
}

export async function exportRawConfig(destinationPath: string): Promise<void> {
  if (!isTauri()) {
    const raw = localStorage.getItem("deskfolder.config") || "";
    const blob = new Blob([raw], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "deskfolder-damaged-config.json";
    a.click();
    URL.revokeObjectURL(url);
    return;
  }
  await invoke("export_raw_config", { destinationPath });
}

export async function resetConfigWithBackup(): Promise<void> {
  if (!isTauri()) {
    const raw = localStorage.getItem("deskfolder.config");
    if (raw) {
      localStorage.setItem(`deskfolder.config.corrupt.${Date.now()}`, raw);
    }
    localStorage.setItem(
      "deskfolder.config",
      JSON.stringify({ version: 2, folders: {} })
    );
    return;
  }
  await invoke("reset_config_with_backup");
}

/**
 * Lightweight client-side self-reference check.
 * Checks ONLY exact known DeskFolder shortcut paths and the `deskfolder.exe`
 * filename â€” never folder display names, so a real `Chrome.lnk` can be added
 * to a group named "Chrome". Rust performs the authoritative COM target/args check.
 */
export function isLikelySelfShortcut(
  rawPath: string,
  folders: Record<string, Folder>
): boolean {
  const cleaned = rawPath.trim().toLowerCase();
  if (!cleaned) return false;
  const base = cleaned.split(/[\/\\]/).pop() ?? cleaned;
  if (base === "deskfolder.exe") return true;
  return Object.values(folders).some(
    (f) => f.shortcutPath && f.shortcutPath.trim().toLowerCase() === cleaned
  );
}

// ----------------------------------------------------------------
// Events Subscription
// ----------------------------------------------------------------

export function onStateUpdated(
  cb: (config: FoldersConfig) => void
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return Promise.resolve(() => {});
  }
  return listen<FoldersConfig>("state-updated", (event) => {
    cb(event.payload);
  });
}

export function onOpenOverlayFolder(
  cb: (payload: OpenFolderPayload) => void
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return Promise.resolve(() => {});
  }
  return listen<OpenFolderPayload>("open-overlay-folder", (event) => {
    cb(event.payload);
  });
}

export function onOpenDesktopContextMenu(
  cb: (payload: OpenMenuPayload) => void
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return Promise.resolve(() => {});
  }
  return listen<OpenMenuPayload>("open-desktop-context-menu", (event) => {
    cb(event.payload);
  });
}

export function onOpenEditFolder(
  cb: (folderId: string) => void
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return Promise.resolve(() => {});
  }
  return listen<string>("open-edit-folder", (event) => {
    cb(event.payload);
  });
}

export function onOpenAddAppFolder(
  cb: (folderId: string) => void
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return Promise.resolve(() => {});
  }
  return listen<string>("open-add-app-folder", (event) => {
    cb(event.payload);
  });
}

export function onOverlayForceDismiss(
  cb: (openSeq: number) => void
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return Promise.resolve(() => {});
  }
  return listen<number>("overlay-force-dismiss", (event) => {
    cb(event.payload);
  });
}

export function appCountLabel(folder: Pick<Folder, "apps">): string {
  const n = folder.apps.length;
  return n === 1 ? "1 application" : `${n} applications`;
}
