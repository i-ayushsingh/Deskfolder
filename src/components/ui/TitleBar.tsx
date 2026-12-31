// ============================================================
// DeskFolder — Native-Equivalent Windows Utility Title Bar
// ============================================================

import React, { useEffect, useState, useCallback } from "react";
import { Minus, Square, Copy, X } from "lucide-react";
import {
  hideDashboard,
  isDashboardMaximized,
  minimizeDashboard,
  startDashboardDragging,
  toggleMaximizeDashboard,
} from "../../lib/tauri";

interface TitleBarProps {
  devMode?: boolean;
  subtitle?: string;
}

export const TitleBar: React.FC<TitleBarProps> = ({ devMode = false, subtitle }) => {
  const [isMaximized, setIsMaximized] = useState(false);

  const syncMaximized = useCallback(() => {
    if (devMode) return;
    isDashboardMaximized()
      .then(setIsMaximized)
      .catch(() => {});
  }, [devMode]);

  useEffect(() => {
    syncMaximized();
    window.addEventListener("resize", syncMaximized);
    return () => window.removeEventListener("resize", syncMaximized);
  }, [syncMaximized]);

  const handleMinimize = () => {
    if (devMode) return;
    minimizeDashboard().catch(() => {});
  };

  const handleToggleMaximize = () => {
    if (devMode) {
      setIsMaximized((prev) => !prev);
      return;
    }
    toggleMaximizeDashboard()
      .then(setIsMaximized)
      .catch(() => {});
  };

  const handleClose = () => {
    if (devMode) return;
    hideDashboard().catch(() => {});
  };

  const handleTitleMouseDown = (e: React.MouseEvent<HTMLElement>) => {
    if (
      devMode ||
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
        startDashboardDragging();
      }
    };

    const onUp = () => cleanup();

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  return (
    <header
      onMouseDown={handleTitleMouseDown}
      onDoubleClick={(e) => {
        if ((e.target as HTMLElement).closest(".no-drag")) return;
        handleToggleMaximize();
      }}
      className="drag-region h-[34px] pl-3.5 flex items-center justify-between shrink-0 bg-df-window border-b border-df-subtle select-none"
    >
      <div className="flex items-center gap-2 min-w-0 pointer-events-none">
        <img
          src="/logo.png"
          alt=""
          className="w-4 h-4 rounded-[3px] shrink-0"
          draggable={false}
        />
        <span className="text-[12px] font-normal text-df-primary truncate">
          DeskFolder
        </span>
        {subtitle && (
          <>
            <span className="text-[12px] text-df-muted">/</span>
            <span className="text-[12px] text-df-secondary truncate">
              {subtitle}
            </span>
          </>
        )}
      </div>

      {/* Native-proportioned Windows 11 caption controls */}
      <div className="flex items-stretch h-full no-drag shrink-0">
        <button
          type="button"
          onClick={handleMinimize}
          aria-label="Minimize window"
          title="Minimize"
          className="w-[44px] h-full flex items-center justify-center text-df-secondary hover:text-df-primary hover:bg-df-hover active:bg-df-pressed transition-colors duration-100"
        >
          <Minus size={14} strokeWidth={1.5} />
        </button>
        <button
          type="button"
          onClick={handleToggleMaximize}
          aria-label={isMaximized ? "Restore window" : "Maximize window"}
          title={isMaximized ? "Restore" : "Maximize"}
          className="w-[44px] h-full flex items-center justify-center text-df-secondary hover:text-df-primary hover:bg-df-hover active:bg-df-pressed transition-colors duration-100"
        >
          {isMaximized ? (
            <Copy size={12} strokeWidth={1.6} className="-scale-x-100" />
          ) : (
            <Square size={11.5} strokeWidth={1.6} />
          )}
        </button>
        <button
          type="button"
          onClick={handleClose}
          aria-label="Close window"
          title="Close"
          className="w-[44px] h-full flex items-center justify-center text-df-secondary hover:text-white hover:bg-[#c42b1c] active:bg-[#b02518] transition-colors duration-100"
        >
          <X size={15} strokeWidth={1.5} />
        </button>
      </div>
    </header>
  );
};

export default TitleBar;
