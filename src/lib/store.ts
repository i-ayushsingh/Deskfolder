// ============================================================
// DeskFolder — Reactive State Store (Zustand Cache)
// ============================================================

import { create } from "zustand";
import type {
  AppEntry,
  AppEntryPatch,
  Folder,
  FoldersConfig,
  InstalledAppEntry,
} from "./types";
import {
  loadState,
  createFolder,
  renameFolder,
  saveFolder,
  deleteFolder,
  reorderFolders,
  addApp,
  updateApp,
  removeApp,
  reorderApps,
  repairShortcut,
  refreshHealth,
  openFolder,
  getInstalledApps,
  importConfig,
  onStateUpdated,
  createUuid,
} from "./tauri";

interface FolderState {
  folders: Record<string, Folder>;
  folderOrder: string[] | null;
  isHydrated: boolean;
  isHydrating: boolean;
  loadError: string | null;
  activeOverlayFolder: Folder | null;
  desktopContextMenuFolder: Folder | null;
  installedAppsCache: InstalledAppEntry[] | null;

  // Lifecycle
  hydrate: () => Promise<void>;
  setActiveOverlayFolder: (folder: Folder | null) => void;
  setDesktopContextMenuFolder: (folder: Folder | null) => void;
  fetchInstalledApps: (forceRefresh?: boolean) => Promise<InstalledAppEntry[]>;

  // Folder Actions
  createFolder: (name: string) => Promise<Folder>;
  renameFolder: (id: string, name: string) => Promise<Folder>;
  saveFolder: (folder: Folder) => Promise<Folder>;
  duplicateFolder: (id: string) => Promise<Folder>;
  deleteFolder: (id: string) => Promise<void>;
  reorderFolders: (orderedIds: string[]) => Promise<void>;

  // App Actions
  addApp: (
    folderId: string,
    name: string,
    path: string,
    arguments_?: string,
    workingDir?: string,
    icon?: string
  ) => Promise<AppEntry>;
  updateApp: (
    folderId: string,
    appId: string,
    patch: AppEntryPatch
  ) => Promise<AppEntry>;
  removeApp: (folderId: string, appId: string) => Promise<void>;
  reorderApps: (folderId: string, orderedIds: string[]) => Promise<void>;

  // Shortcut Actions
  repairShortcut: (folderId: string) => Promise<string>;
  refreshHealth: () => Promise<void>;
  openFolder: (folderId: string) => Promise<void>;

  // Config Actions
  importConfig: (sourcePath: string) => Promise<void>;
}

let listenerInitialized = false;

export const useFolderStore = create<FolderState>((set, get) => ({
  folders: {},
  folderOrder: null,
  isHydrated: false,
  isHydrating: false,
  loadError: null,
  activeOverlayFolder: null,
  desktopContextMenuFolder: null,
  installedAppsCache: null,

  setActiveOverlayFolder(folder) {
    set({ activeOverlayFolder: folder, desktopContextMenuFolder: null });
  },

  setDesktopContextMenuFolder(folder) {
    set({ desktopContextMenuFolder: folder, activeOverlayFolder: null });
  },

  async fetchInstalledApps(forceRefresh = false) {
    if (!forceRefresh) {
      const current = get().installedAppsCache;
      if (current && current.length > 0) {
        return current;
      }
    }
    const apps = await getInstalledApps(forceRefresh);
    set({ installedAppsCache: apps });
    return apps;
  },

  async hydrate() {
    if (!get().isHydrated) {
      set({ isHydrating: true });
    }
    try {
      const config = await loadState();
      set({
        folders: config.folders ?? {},
        folderOrder: config.folderOrder ?? null,
        isHydrated: true,
        isHydrating: false,
        loadError: null,
      });
    } catch (err) {
      const message =
        err instanceof Error ? err.message : String(err || "Failed to read configuration");
      console.error("Failed to load initial state:", err);
      set({
        isHydrated: true,
        isHydrating: false,
        loadError: message,
      });
    }

    if (!listenerInitialized) {
      listenerInitialized = true;
      onStateUpdated((newConfig: FoldersConfig) => {
        set((s) => {
          const updatedFolders = newConfig.folders ?? {};
          let updatedActive = s.activeOverlayFolder;
          if (updatedActive && updatedFolders[updatedActive.id]) {
            updatedActive = updatedFolders[updatedActive.id];
          }
          return {
            folders: updatedFolders,
            folderOrder: newConfig.folderOrder ?? null,
            activeOverlayFolder: updatedActive,
            loadError: null,
          };
        });
      }).catch((err) => {
        console.warn("Failed to attach state-updated listener:", err);
      });
    }
  },

  async createFolder(name: string) {
    const folder = await createFolder(name);
    set((s) => ({
      folders: { ...s.folders, [folder.id]: folder },
      folderOrder: s.folderOrder ? [...s.folderOrder, folder.id] : null,
    }));
    return folder;
  },

  async renameFolder(id: string, name: string) {
    const updated = await renameFolder(id, name);
    set((s) => ({
      folders: { ...s.folders, [id]: updated },
    }));
    return updated;
  },

  async saveFolder(folder: Folder) {
    const isNew = !get().folders[folder.id];
    const updated = await saveFolder(folder);
    set((s) => ({
      folders: { ...s.folders, [updated.id]: updated },
      folderOrder:
        isNew && s.folderOrder && !s.folderOrder.includes(updated.id)
          ? [...s.folderOrder, updated.id]
          : s.folderOrder,
    }));
    return updated;
  },

  async duplicateFolder(id: string) {
    const source = get().folders[id];
    if (!source) {
      throw new Error("Source folder not found");
    }
    const existingNames = new Set(
      Object.values(get().folders).map((f) => f.name.toLowerCase())
    );
    let candidateName = `${source.name} Copy`;
    let suffix = 2;
    while (existingNames.has(candidateName.toLowerCase()) && suffix < 100) {
      candidateName = `${source.name} Copy ${suffix}`;
      suffix += 1;
    }

    const duplicated: Folder = {
      id: createUuid(),
      name: candidateName.slice(0, 60),
      apps: source.apps.map((a) => ({
        ...a,
        id: createUuid(),
      })),
      createdAt: new Date().toISOString(),
      iconType: source.iconType ?? "grid",
      gridPreview: source.gridPreview ?? "2x2",
      columns: source.columns ?? 4,
      layout: source.layout ?? "Default",
      showHeader: source.showHeader ?? true,
      showLabels: source.showLabels ?? true,
      sortBy: source.sortBy ?? "custom",
    };

    return get().saveFolder(duplicated);
  },

  async deleteFolder(id: string) {
    await deleteFolder(id);
    set((s) => {
      const next = { ...s.folders };
      delete next[id];
      const nextOrder = s.folderOrder
        ? s.folderOrder.filter((fId) => fId !== id)
        : null;
      return { folders: next, folderOrder: nextOrder };
    });
  },

  async reorderFolders(orderedIds: string[]) {
    await reorderFolders(orderedIds);
    set({ folderOrder: orderedIds });
  },

  async addApp(folderId, name, path, arguments_, workingDir, icon) {
    const entry = await addApp(folderId, name, path, arguments_, workingDir, icon);
    set((s) => {
      const folder = s.folders[folderId];
      if (!folder) return s;
      return {
        folders: {
          ...s.folders,
          [folderId]: { ...folder, apps: [...folder.apps, entry] },
        },
      };
    });
    return entry;
  },

  async updateApp(folderId, appId, patch) {
    const updated = await updateApp(folderId, appId, patch);
    set((s) => {
      const folder = s.folders[folderId];
      if (!folder) return s;
      return {
        folders: {
          ...s.folders,
          [folderId]: {
            ...folder,
            apps: folder.apps.map((a) => (a.id === appId ? updated : a)),
          },
        },
      };
    });
    return updated;
  },

  async removeApp(folderId, appId) {
    await removeApp(folderId, appId);
    set((s) => {
      const folder = s.folders[folderId];
      if (!folder) return s;
      return {
        folders: {
          ...s.folders,
          [folderId]: {
            ...folder,
            apps: folder.apps.filter((a) => a.id !== appId),
          },
        },
      };
    });
  },

  async reorderApps(folderId, orderedIds) {
    await reorderApps(folderId, orderedIds);
    set((s) => {
      const folder = s.folders[folderId];
      if (!folder) return s;
      const byId = new Map(folder.apps.map((a) => [a.id, a]));
      const reordered = orderedIds
        .map((id) => byId.get(id))
        .filter((a): a is AppEntry => Boolean(a));
      return {
        folders: {
          ...s.folders,
          [folderId]: { ...folder, apps: reordered },
        },
      };
    });
  },

  async repairShortcut(folderId) {
    const path = await repairShortcut(folderId);
    set((s) => {
      const folder = s.folders[folderId];
      if (!folder) return s;
      return {
        folders: {
          ...s.folders,
          [folderId]: {
            ...folder,
            shortcutPath: path,
            shortcutStatus: "ok",
          },
        },
      };
    });
    return path;
  },

  async refreshHealth() {
    await refreshHealth();
  },

  async openFolder(folderId) {
    await openFolder(folderId);
  },

  async importConfig(sourcePath: string) {
    await importConfig(sourcePath);
    await get().hydrate();
  },
}));
