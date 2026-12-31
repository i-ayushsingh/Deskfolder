// ============================================================
// DeskFolder — Accessible Context Menus, Modal Dialogs & Toasts
// ============================================================

import React, { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import clsx from "clsx";
import { AlertCircle, CheckCircle2, X } from "lucide-react";
import { Button, IconButton } from "./Controls";

// ----------------------------------------------------------------
// ContextMenu (Portal + Viewport Clamped + Keyboard Navigable)
// ----------------------------------------------------------------

export interface ContextMenuItem {
  id: string;
  label: string;
  icon?: React.ReactNode;
  shortcutHint?: string;
  danger?: boolean;
  disabled?: boolean;
  separatorBefore?: boolean;
  onSelect: () => void;
}

interface ContextMenuProps {
  open: boolean;
  anchorPoint?: { x: number; y: number } | null;
  anchorEl?: HTMLElement | null;
  items: ContextMenuItem[];
  onClose: () => void;
}

export const ContextMenu: React.FC<ContextMenuProps> = ({
  open,
  anchorPoint,
  anchorEl,
  items,
  onClose,
}) => {
  const menuRef = useRef<HTMLDivElement>(null);
  const prevFocusRef = useRef<HTMLElement | null>(null);
  const [coords, setCoords] = useState<{ top: number; left: number }>({
    top: 0,
    left: 0,
  });

  useLayoutEffect(() => {
    if (!open) return;
    prevFocusRef.current = document.activeElement as HTMLElement | null;

    const menuEl = menuRef.current;
    const menuWidth = menuEl?.offsetWidth || 192;
    const menuHeight = menuEl?.offsetHeight || 168;
    const pad = 8;

    let desiredLeft = pad;
    let desiredTop = pad;

    if (anchorPoint) {
      desiredLeft = anchorPoint.x;
      desiredTop = anchorPoint.y;
    } else if (anchorEl) {
      const rect = anchorEl.getBoundingClientRect();
      desiredLeft = rect.right - menuWidth;
      desiredTop = rect.bottom + 4;
      if (desiredTop + menuHeight > window.innerHeight - pad) {
        desiredTop = Math.max(pad, rect.top - menuHeight - 4);
      }
    }

    const clampedLeft = Math.max(
      pad,
      Math.min(desiredLeft, window.innerWidth - menuWidth - pad)
    );
    const clampedTop = Math.max(
      pad,
      Math.min(desiredTop, window.innerHeight - menuHeight - pad)
    );

    setCoords({ top: clampedTop, left: clampedLeft });

    // Focus first enabled menu item
    const firstBtn = menuEl?.querySelector<HTMLButtonElement>(
      'button[role="menuitem"]:not(:disabled)'
    );
    firstBtn?.focus();
  }, [open, anchorPoint, anchorEl, items.length]);

  useEffect(() => {
    if (!open) return;

    const handlePointerDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (menuRef.current?.contains(target)) return;
      if (anchorEl?.contains(target)) return;
      onClose();
    };

    const handleDismiss = () => onClose();

    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("resize", handleDismiss);
    window.addEventListener("scroll", handleDismiss, true);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("resize", handleDismiss);
      window.removeEventListener("scroll", handleDismiss, true);
    };
  }, [open, anchorEl, onClose]);

  const closeAndRestoreFocus = () => {
    onClose();
    requestAnimationFrame(() => {
      prevFocusRef.current?.focus?.();
    });
  };

  if (!open || typeof document === "undefined") return null;

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      tabIndex={-1}
      style={{ top: coords.top, left: coords.left }}
      onKeyDown={(e) => {
        const enabledItems = Array.from(
          menuRef.current?.querySelectorAll<HTMLButtonElement>(
            'button[role="menuitem"]:not(:disabled)'
          ) ?? []
        );
        const currentIdx = enabledItems.indexOf(
          document.activeElement as HTMLButtonElement
        );

        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          closeAndRestoreFocus();
        } else if (e.key === "ArrowDown") {
          e.preventDefault();
          const next =
            currentIdx < 0 ? 0 : (currentIdx + 1) % enabledItems.length;
          enabledItems[next]?.focus();
        } else if (e.key === "ArrowUp") {
          e.preventDefault();
          const prev =
            currentIdx <= 0 ? enabledItems.length - 1 : currentIdx - 1;
          enabledItems[prev]?.focus();
        } else if (e.key === "Home") {
          e.preventDefault();
          enabledItems[0]?.focus();
        } else if (e.key === "End") {
          e.preventDefault();
          enabledItems[enabledItems.length - 1]?.focus();
        } else if (e.key === "Tab") {
          closeAndRestoreFocus();
        }
      }}
      className="fixed z-50 min-w-[184px] max-w-[240px] rounded-df-lg bg-df-floating border border-df-strong shadow-df-menu p-1 select-none"
    >
      {items.map((item) => (
        <React.Fragment key={item.id}>
          {item.separatorBefore && (
            <div role="separator" className="h-px bg-df-subtle my-1 mx-1" />
          )}
          <button
            type="button"
            role="menuitem"
            disabled={item.disabled}
            onClick={() => {
              onClose();
              item.onSelect();
            }}
            className={clsx(
              "w-full flex items-center justify-between gap-3 px-2.5 h-7 rounded-df-sm text-[12.5px] text-left transition-colors duration-75",
              item.danger
                ? "text-df-danger hover:bg-df-danger-bg"
                : "text-df-primary hover:bg-df-hover active:bg-df-pressed",
              item.disabled && "opacity-40 pointer-events-none"
            )}
          >
            <span className="flex items-center gap-2 min-w-0 truncate">
              {item.icon && (
                <span
                  className={clsx(
                    "shrink-0",
                    item.danger ? "text-df-danger" : "text-df-secondary"
                  )}
                >
                  {item.icon}
                </span>
              )}
              <span className="truncate">{item.label}</span>
            </span>
            {item.shortcutHint && (
              <span className="text-[11px] text-df-muted shrink-0">
                {item.shortcutHint}
              </span>
            )}
          </button>
        </React.Fragment>
      ))}
    </div>,
    document.body
  );
};

// ----------------------------------------------------------------
// ModalDialog (Focus-Trapped, Escape-Dismissible, Focus-Restoring)
// ----------------------------------------------------------------

interface ModalDialogProps {
  open: boolean;
  title: string;
  description?: string;
  onClose: () => void;
  maxWidthClass?: string;
  children: React.ReactNode;
  footer?: React.ReactNode;
  onDragOver?: React.DragEventHandler<HTMLDivElement>;
  onDragLeave?: React.DragEventHandler<HTMLDivElement>;
  onDrop?: React.DragEventHandler<HTMLDivElement>;
  highlightDrop?: boolean;
}

export const ModalDialog: React.FC<ModalDialogProps> = ({
  open,
  title,
  description,
  onClose,
  maxWidthClass = "max-w-[456px]",
  children,
  footer,
  onDragOver,
  onDragLeave,
  onDrop,
  highlightDrop = false,
}) => {
  const titleId = useId();
  const descId = useId();
  const dialogRef = useRef<HTMLDivElement>(null);
  const prevFocusRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (!open) return;
    prevFocusRef.current = document.activeElement as HTMLElement | null;

    const timer = window.setTimeout(() => {
      const dialog = dialogRef.current;
      if (!dialog) return;
      if (dialog.contains(document.activeElement)) return;
      const autoTarget = dialog.querySelector<HTMLElement>(
        "[data-autofocus], input:not(:disabled), select:not(:disabled), button:not(:disabled)"
      );
      autoTarget?.focus();
    }, 20);

    return () => {
      window.clearTimeout(timer);
      requestAnimationFrame(() => {
        prevFocusRef.current?.focus?.();
      });
    };
  }, [open]);

  if (!open || typeof document === "undefined") return null;

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
      return;
    }
    if (e.key === "Tab" && dialogRef.current) {
      const focusable = Array.from(
        dialogRef.current.querySelectorAll<HTMLElement>(
          'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])'
        )
      ).filter((el) => el.offsetParent !== null);

      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      const active = document.activeElement as HTMLElement;

      if (e.shiftKey) {
        if (active === first || !dialogRef.current.contains(active)) {
          e.preventDefault();
          last.focus();
        }
      } else {
        if (active === last || !dialogRef.current.contains(active)) {
          e.preventDefault();
          first.focus();
        }
      }
    }
  };

  return createPortal(
    <div
      onDragOver={onDragOver}
      onDragLeave={onDragLeave}
      onDrop={onDrop}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          onClose();
        }
      }}
      className="fixed inset-0 z-50 flex items-center justify-center p-3.5 bg-black/50 select-none"
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={description ? descId : undefined}
        onKeyDown={handleKeyDown}
        className={clsx(
          "w-full rounded-df-lg bg-df-floating border shadow-df-dialog flex flex-col max-h-[calc(100vh-44px)] overflow-hidden text-df-primary",
          highlightDrop ? "border-df-accent" : "border-df-strong",
          maxWidthClass
        )}
      >
        <div className="px-4 py-3 border-b border-df-subtle flex items-start justify-between gap-3 shrink-0">
          <div className="min-w-0">
            <h2
              id={titleId}
              className="text-[14px] font-semibold text-df-primary leading-[20px]"
            >
              {title}
            </h2>
            {description && (
              <p
                id={descId}
                className="text-[12px] text-df-secondary leading-[16px] mt-0.5"
              >
                {description}
              </p>
            )}
          </div>
          <IconButton
            label="Close dialog"
            size="sm"
            onClick={onClose}
            className="-mr-1 -mt-0.5"
          >
            <X size={15} strokeWidth={1.75} />
          </IconButton>
        </div>

        <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
          {children}
        </div>

        {footer && (
          <div className="px-4 py-2.5 bg-df-subtle border-t border-df-subtle flex items-center justify-end gap-2 shrink-0">
            {footer}
          </div>
        )}
      </div>
    </div>,
    document.body
  );
};

// ----------------------------------------------------------------
// ConfirmDialog
// ----------------------------------------------------------------

interface ConfirmDialogProps {
  open: boolean;
  title: string;
  description: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
  loading?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export const ConfirmDialog: React.FC<ConfirmDialogProps> = ({
  open,
  title,
  description,
  confirmLabel = "Confirm",
  cancelLabel = "Cancel",
  danger = false,
  loading = false,
  onConfirm,
  onCancel,
}) => {
  return (
    <ModalDialog
      open={open}
      title={title}
      onClose={onCancel}
      maxWidthClass="max-w-[380px]"
      footer={
        <>
          <Button variant="secondary" onClick={onCancel} disabled={loading}>
            {cancelLabel}
          </Button>
          <Button
            data-autofocus
            variant={danger ? "danger" : "primary"}
            loading={loading}
            onClick={onConfirm}
          >
            {confirmLabel}
          </Button>
        </>
      }
    >
      <div className="px-4 py-3.5 text-[12.5px] text-df-secondary leading-[18px]">
        {description}
      </div>
    </ModalDialog>
  );
};

// ----------------------------------------------------------------
// ToastViewport
// ----------------------------------------------------------------

export interface ToastMessage {
  id: number;
  type: "success" | "error";
  message: string;
}

export const ToastViewport: React.FC<{
  toast: ToastMessage | null;
  onDismiss: () => void;
}> = ({ toast, onDismiss }) => {
  if (!toast) return null;

  return (
    <div
      role="status"
      aria-live="polite"
      className="fixed bottom-3.5 right-3.5 z-50 max-w-[320px] rounded-df-md bg-df-floating border border-df-strong shadow-df-menu px-3 py-2 flex items-center gap-2 text-[12px] text-df-primary"
    >
      {toast.type === "success" ? (
        <CheckCircle2
          size={15}
          className="text-df-success shrink-0"
          strokeWidth={1.85}
        />
      ) : (
        <AlertCircle
          size={15}
          className="text-df-danger shrink-0"
          strokeWidth={1.85}
        />
      )}
      <span className="flex-1 min-w-0 leading-[16px] break-words">
        {toast.message}
      </span>
      <button
        type="button"
        onClick={onDismiss}
        aria-label="Dismiss notification"
        className="w-5 h-5 rounded-[3px] flex items-center justify-center text-df-muted hover:text-df-primary hover:bg-df-hover shrink-0"
      >
        <X size={12.5} />
      </button>
    </div>
  );
};
