// ============================================================
// DeskFolder — In-Window Settings View
// ============================================================

import React, { useEffect, useState } from "react";
import {
  Download,
  ExternalLink,
  Power,
  RotateCw,
  Upload,
  Wrench,
} from "lucide-react";
import {
  open as openFileDialog,
  save as saveFileDialog,
} from "@tauri-apps/plugin-dialog";
import {
  exportConfig,
  getAutostart,
  getHookPaused,
  isTauri,
  openExternalUrl,
  quitApp,
  setAutostart,
  setHookPaused,
} from "../lib/tauri";
import { useFolderStore } from "../lib/store";
import {
  usePreferencesStore,
  type ThemePreference,
} from "../lib/theme";
import { APP_VERSION, RELEASES_URL } from "../lib/version";
import { Button, Select, ToggleSwitch } from "./ui/Controls";
import { PageHeader, SectionHeader, StatusBanner } from "./ui/Layout";

interface SettingsViewProps {
  onBack: () => void;
  onNotify: (type: "success" | "error", message: string) => void;
}

export const SettingsView: React.FC<SettingsViewProps> = ({
  onBack,
  onNotify,
}) => {
  const folders = useFolderStore((s) => s.folders);
  const refreshHealth = useFolderStore((s) => s.refreshHealth);
  const repairShortcut = useFolderStore((s) => s.repairShortcut);
  const fetchInstalledApps = useFolderStore((s) => s.fetchInstalledApps);
  const importConfig = useFolderStore((s) => s.importConfig);

  const theme = usePreferencesStore((s) => s.theme);
  const setTheme = usePreferencesStore((s) => s.setTheme);
  const motion = usePreferencesStore((s) => s.motion);
  const setMotion = usePreferencesStore((s) => s.setMotion);

  const [autostart, setAutostartState] = useState(false);
  const [autostartBusy, setAutostartBusy] = useState(false);
  const [hookEnabled, setHookEnabled] = useState(true);
  const [hookBusy, setHookBusy] = useState(false);
  const [repairBusy, setRepairBusy] = useState(false);
  const [rescanBusy, setRescanBusy] = useState(false);
  const [settingsError, setSettingsError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    Promise.all([
      getAutostart().catch(() => false),
      getHookPaused().catch(() => false),
    ]).then(([auto, paused]) => {
      if (cancelled) return;
      setAutostartState(auto);
      setHookEnabled(!paused);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        const tag = (document.activeElement as HTMLElement)?.tagName;
        if (tag === "SELECT") return;
        e.preventDefault();
        onBack();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onBack]);

  const handleToggleAutostart = async (next: boolean) => {
    if (autostartBusy) return;
    setAutostartBusy(true);
    setSettingsError(null);
    try {
      await setAutostart(next);
      setAutostartState(next);
    } catch (err) {
      setSettingsError(
        err instanceof Error
          ? err.message
          : "Failed to update Windows startup registration."
      );
    } finally {
      setAutostartBusy(false);
    }
  };

  const handleToggleHook = async (nextEnabled: boolean) => {
    if (hookBusy) return;
    setHookBusy(true);
    setSettingsError(null);
    try {
      await setHookPaused(!nextEnabled);
      setHookEnabled(nextEnabled);
    } catch (err) {
      setSettingsError(
        err instanceof Error
          ? err.message
          : "Failed to update desktop hook state."
      );
    } finally {
      setHookBusy(false);
    }
  };

  const handleExport = async () => {
    if (!isTauri()) {
      const raw = localStorage.getItem("deskfolder.config") || "{}";
      const blob = new Blob([raw], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "deskfolder-backup.json";
      a.click();
      URL.revokeObjectURL(url);
      onNotify("success", "Configuration exported");
      return;
    }

    try {
      const path = await saveFileDialog({
        filters: [{ name: "JSON Configuration", extensions: ["json"] }],
        defaultPath: "deskfolder-backup.json",
      });
      if (path) {
        await exportConfig(path);
        onNotify("success", "Configuration exported");
      }
    } catch (err) {
      onNotify(
        "error",
        `Export failed: ${err instanceof Error ? err.message : String(err)}`
      );
    }
  };

  const handleImport = async () => {
    if (!isTauri()) {
      onNotify("error", "File dialog import requires the desktop runtime.");
      return;
    }

    try {
      const path = await openFileDialog({
        multiple: false,
        filters: [{ name: "JSON Configuration", extensions: ["json"] }],
      });
      if (typeof path === "string") {
        await importConfig(path);
        onNotify("success", "Configuration imported");
      }
    } catch (err) {
      onNotify(
        "error",
        `Import failed: ${err instanceof Error ? err.message : String(err)}`
      );
    }
  };

  const handleCheckAndRepairShortcuts = async () => {
    if (repairBusy) return;
    setRepairBusy(true);
    try {
      await refreshHealth();
      const latestFolders = Object.values(useFolderStore.getState().folders);
      if (latestFolders.length === 0) {
        onNotify("success", "No folders exist yet to check");
        return;
      }

      let repaired = 0;
      for (const f of latestFolders) {
        if (f.shortcutStatus && f.shortcutStatus !== "ok") {
          await repairShortcut(f.id);
          repaired += 1;
        }
      }

      if (repaired > 0) {
        onNotify(
          "success",
          `Repaired ${
            repaired === 1 ? "1 desktop shortcut" : `${repaired} desktop shortcuts`
          }`
        );
      } else {
        onNotify(
          "success",
          `All ${latestFolders.length} desktop ${
            latestFolders.length === 1 ? "shortcut is" : "shortcuts are"
          } healthy`
        );
      }
    } catch (err) {
      onNotify(
        "error",
        `Shortcut repair failed: ${
          err instanceof Error ? err.message : String(err)
        }`
      );
    } finally {
      setRepairBusy(false);
    }
  };

  const handleRescanApps = async () => {
    if (rescanBusy) return;
    setRescanBusy(true);
    try {
      const apps = await fetchInstalledApps(true);
      onNotify(
        "success",
        `Application catalog refreshed (${apps.length} entries)`
      );
    } catch (err) {
      onNotify(
        "error",
        `Rescan failed: ${err instanceof Error ? err.message : String(err)}`
      );
    } finally {
      setRescanBusy(false);
    }
  };

  const folderCount = Object.keys(folders).length;

  return (
    <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
      <PageHeader
        title="Settings"
        backLabel="Folders"
        onBack={onBack}
        className="border-b border-df-subtle"
      />

      <div className="flex-1 min-h-0 overflow-y-auto px-4 py-3 flex flex-col gap-3.5">
        {settingsError && (
          <StatusBanner
            tone="error"
            message={settingsError}
            onDismiss={() => setSettingsError(null)}
          />
        )}

        {/* 1. General */}
        <section>
          <SectionHeader title="General" />
          <div className="rounded-df-md border border-df-subtle bg-df-surface divide-y divide-df-subtle">
            <SettingsRow
              title="Start with Windows"
              description="Start quietly in the system tray at sign-in so desktop shortcuts open folders with one click."
            >
              <ToggleSwitch
                label="Start with Windows"
                checked={autostart}
                disabled={autostartBusy}
                onChange={handleToggleAutostart}
              />
            </SettingsRow>

            <SettingsRow
              title="Open desktop folders with one click"
              description="Single-click opens desktop folder shortcuts; right-click opens actions. Hold Shift to bypass the desktop hook."
            >
              <ToggleSwitch
                label="Open desktop folders with one click"
                checked={hookEnabled}
                disabled={hookBusy}
                onChange={handleToggleHook}
              />
            </SettingsRow>
          </div>
        </section>

        {/* 2. Appearance */}
        <section>
          <SectionHeader title="Appearance" />
          <div className="rounded-df-md border border-df-subtle bg-df-surface divide-y divide-df-subtle">
            <SettingsRow
              title="Theme"
              description="Match your Windows appearance or choose a fixed theme."
            >
              <Select
                aria-label="Theme"
                value={theme}
                onChange={(v) => setTheme(v as ThemePreference)}
                options={[
                  { value: "system", label: "System default" },
                  { value: "dark", label: "Dark" },
                  { value: "light", label: "Light" },
                ]}
              />
            </SettingsRow>

            <SettingsRow
              title="Reduce motion"
              description="Minimize interface transitions beyond your Windows motion setting."
            >
              <ToggleSwitch
                label="Reduce motion"
                checked={motion === "reduce"}
                onChange={(reduce) => setMotion(reduce ? "reduce" : "system")}
              />
            </SettingsRow>
          </div>
        </section>

        {/* 3. Data and maintenance */}
        <section>
          <SectionHeader title="Data and maintenance" />
          <div className="rounded-df-md border border-df-subtle bg-df-surface divide-y divide-df-subtle">
            <SettingsRow
              title="Configuration backup"
              description={`Export or restore your ${
                folderCount === 1 ? "1 folder" : `${folderCount} folders`
              } as a JSON file.`}
            >
              <div className="flex items-center gap-1.5">
                <Button
                  size="sm"
                  variant="secondary"
                  icon={<Download size={13.5} strokeWidth={1.75} />}
                  onClick={handleExport}
                >
                  Export…
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  icon={<Upload size={13.5} strokeWidth={1.75} />}
                  onClick={handleImport}
                >
                  Import…
                </Button>
              </div>
            </SettingsRow>

            <SettingsRow
              title="Desktop shortcuts"
              description="Verify shortcut health and recreate any missing folder shortcuts."
            >
              <Button
                size="sm"
                variant="secondary"
                loading={repairBusy}
                icon={<Wrench size={13.5} strokeWidth={1.75} />}
                onClick={handleCheckAndRepairShortcuts}
              >
                Check & repair
              </Button>
            </SettingsRow>

            <SettingsRow
              title="Installed applications"
              description="Refresh the cached list of Start Menu and desktop applications."
            >
              <Button
                size="sm"
                variant="secondary"
                loading={rescanBusy}
                icon={<RotateCw size={13.5} strokeWidth={1.75} />}
                onClick={handleRescanApps}
              >
                Rescan
              </Button>
            </SettingsRow>

            {isTauri() && (
              <SettingsRow
                title="Quit DeskFolder completely"
                description="Exit DeskFolder, remove the tray icon, and stop the background hook. Double-clicking a desktop folder shortcut starts it again."
              >
                <Button
                  size="sm"
                  variant="secondary"
                  icon={<Power size={13.5} strokeWidth={1.75} />}
                  onClick={() => quitApp().catch(() => {})}
                >
                  Quit
                </Button>
              </SettingsRow>
            )}
          </div>
        </section>

        {/* 4. About */}
        <section className="pb-2">
          <SectionHeader title="About" />
          <div className="rounded-df-md border border-df-subtle bg-df-surface divide-y divide-df-subtle">
            <SettingsRow
              title="DeskFolder"
              description={`Version ${APP_VERSION}`}
            >
              <Button
                size="sm"
                variant="secondary"
                icon={<ExternalLink size={13} strokeWidth={1.75} />}
                onClick={() => openExternalUrl(RELEASES_URL)}
              >
                Check for updates
              </Button>
            </SettingsRow>

            <SettingsRow
              title="GitHub repository"
              description="github.com/i-ayushsingh/Deskfolder"
            >
              <Button
                size="sm"
                variant="subtle"
                icon={<ExternalLink size={13} strokeWidth={1.75} />}
                onClick={() =>
                  openExternalUrl("https://github.com/i-ayushsingh/Deskfolder")
                }
              >
                Open
              </Button>
            </SettingsRow>

            <SettingsRow
              title="Developer"
              description="Ayush Singh (@i-ayushsingh)"
            >
              <Button
                size="sm"
                variant="subtle"
                icon={<ExternalLink size={13} strokeWidth={1.75} />}
                onClick={() =>
                  openExternalUrl("https://github.com/i-ayushsingh")
                }
              >
                Profile
              </Button>
            </SettingsRow>

            <SettingsRow
              title="License"
              description="MIT License — open-source desktop utility"
            >
              <Button
                size="sm"
                variant="subtle"
                icon={<ExternalLink size={13} strokeWidth={1.75} />}
                onClick={() =>
                  openExternalUrl(
                    "https://github.com/i-ayushsingh/Deskfolder/blob/main/LICENSE"
                  )
                }
              >
                View
              </Button>
            </SettingsRow>
          </div>
        </section>
      </div>
    </div>
  );
};

const SettingsRow: React.FC<{
  title: string;
  description: string;
  children: React.ReactNode;
}> = ({ title, description, children }) => (
  <div className="px-3 py-2 flex items-center justify-between gap-3">
    <div className="min-w-0 flex-1">
      <div className="text-[13px] font-medium text-df-primary leading-[18px]">
        {title}
      </div>
      <div className="text-[11.5px] text-df-secondary leading-[15px] mt-0.5">
        {description}
      </div>
    </div>
    <div className="shrink-0">{children}</div>
  </div>
);

export default SettingsView;
