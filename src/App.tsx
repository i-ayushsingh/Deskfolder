// ============================================================
// DeskFolder — App Root
// ============================================================

import {
  Component,
  useEffect,
  useState,
  type ErrorInfo,
  type ReactNode,
} from "react";
import Dashboard from "./components/Dashboard";
import Overlay from "./components/Overlay";
import { useFolderStore } from "./lib/store";
import { usePreferencesStore } from "./lib/theme";
import {
  isTauri,
  onOpenDesktopContextMenu,
  onOpenOverlayFolder,
} from "./lib/tauri";
import type { AppMode } from "./lib/types";

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  hasError: boolean;
  error: Error | null;
}

class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  constructor(props: ErrorBoundaryProps) {
    super(props);
    this.state = { hasError: false, error: null };
  }

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { hasError: true, error };
  }

  componentDidCatch(error: Error, errorInfo: ErrorInfo) {
    console.error("[DeskFolder ErrorBoundary caught error]:", error, errorInfo);
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="h-screen w-screen flex flex-col items-center justify-center p-5 bg-df-window text-df-primary select-none">
          <div className="w-full max-w-[380px] p-5 rounded-df-lg bg-df-surface border border-df-strong shadow-df-dialog flex flex-col gap-3">
            <h2 className="text-[14px] font-semibold text-df-primary">
              DeskFolder encountered an unexpected error
            </h2>
            <p className="text-[11.5px] text-df-secondary font-mono bg-df-subtle border border-df-subtle p-2.5 rounded-df-sm break-all max-h-28 overflow-y-auto">
              {this.state.error?.message || "An unexpected rendering error occurred."}
            </p>
            <div className="flex justify-end">
              <button
                type="button"
                onClick={() => window.location.reload()}
                className="h-8 px-3.5 rounded-df-sm bg-df-accent text-df-accent-fg text-[12.5px] font-medium hover:bg-df-accent-hover transition-colors"
              >
                Reload window
              </button>
            </div>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

function readQuery(): AppMode {
  const params = new URLSearchParams(window.location.search);
  return params.get("mode") === "overlay" ? "overlay" : "dashboard";
}

export default function App() {
  const [mode] = useState(readQuery);
  const hydrate = useFolderStore((s) => s.hydrate);
  const setActiveOverlayFolder = useFolderStore((s) => s.setActiveOverlayFolder);
  const setDesktopContextMenuFolder = useFolderStore(
    (s) => s.setDesktopContextMenuFolder
  );
  const initPreferences = usePreferencesStore((s) => s.initPreferences);

  useEffect(() => {
    hydrate();
  }, [hydrate]);

  useEffect(() => {
    return initPreferences();
  }, [initPreferences]);

  useEffect(() => {
    document.body.classList.remove("mode-dashboard", "mode-overlay");
    document.body.classList.add(`mode-${mode}`);
  }, [mode]);

  useEffect(() => {
    if (mode === "overlay") {
      let isMounted = true;
      let unlistenFolder: (() => void) | null = null;
      let unlistenMenu: (() => void) | null = null;

      Promise.all([
        onOpenOverlayFolder((payload) => {
          if (isMounted) {
            setActiveOverlayFolder(payload.folder);
          }
        }),
        onOpenDesktopContextMenu((payload) => {
          if (isMounted) {
            setDesktopContextMenuFolder(payload.folder);
          }
        }),
      ])
        .then(([unsubFolder, unsubMenu]) => {
          if (!isMounted) {
            unsubFolder();
            unsubMenu();
            return;
          }
          unlistenFolder = unsubFolder;
          unlistenMenu = unsubMenu;
        })
        .catch((err) => {
          console.warn("Failed to attach overlay listener:", err);
        });

      return () => {
        isMounted = false;
        if (unlistenFolder) unlistenFolder();
        if (unlistenMenu) unlistenMenu();
      };
    }
  }, [mode, setActiveOverlayFolder, setDesktopContextMenuFolder]);

  return (
    <ErrorBoundary>
      {mode === "overlay" ? (
        <Overlay devBackdrop={!isTauri()} />
      ) : (
        <Dashboard devMode={!isTauri()} />
      )}
    </ErrorBoundary>
  );
}
