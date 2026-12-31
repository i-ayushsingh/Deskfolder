// ============================================================
// DeskFolder — Shared Layout, Section, Banner & State Primitives
// ============================================================

import React from "react";
import clsx from "clsx";
import { AlertCircle, AlertTriangle, Loader2, X } from "lucide-react";
import { BackButton } from "./Controls";

// ----------------------------------------------------------------
// PageHeader
// ----------------------------------------------------------------

interface PageHeaderProps {
  title: string;
  subtitle?: string;
  backLabel?: string;
  onBack?: () => void;
  actions?: React.ReactNode;
  className?: string;
}

export const PageHeader: React.FC<PageHeaderProps> = ({
  title,
  subtitle,
  backLabel,
  onBack,
  actions,
  className,
}) => {
  return (
    <div
      className={clsx(
        "px-4 pt-3 pb-2.5 flex items-center justify-between gap-3 shrink-0",
        className
      )}
    >
      <div className="flex flex-col min-w-0">
        {onBack && (
          <div className="mb-1">
            <BackButton label={backLabel} onClick={onBack} />
          </div>
        )}
        <div className="flex items-baseline gap-2 min-w-0">
          <h1 className="text-[16px] leading-[22px] font-semibold text-df-primary truncate">
            {title}
          </h1>
          {subtitle && (
            <span className="text-[12px] text-df-secondary truncate shrink-0">
              {subtitle}
            </span>
          )}
        </div>
      </div>

      {actions && (
        <div className="flex items-center gap-1.5 shrink-0">{actions}</div>
      )}
    </div>
  );
};

// ----------------------------------------------------------------
// SectionHeader
// ----------------------------------------------------------------

interface SectionHeaderProps {
  title: string;
  description?: string;
  action?: React.ReactNode;
  className?: string;
}

export const SectionHeader: React.FC<SectionHeaderProps> = ({
  title,
  description,
  action,
  className,
}) => (
  <div
    className={clsx(
      "flex items-center justify-between gap-2 mb-2",
      className
    )}
  >
    <div className="min-w-0">
      <h2 className="text-[13px] font-semibold text-df-primary leading-[18px]">
        {title}
      </h2>
      {description && (
        <p className="text-[12px] text-df-secondary leading-[16px] mt-0.5">
          {description}
        </p>
      )}
    </div>
    {action && <div className="shrink-0">{action}</div>}
  </div>
);

// ----------------------------------------------------------------
// StickyFooter
// ----------------------------------------------------------------

interface StickyFooterProps {
  left?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}

export const StickyFooter: React.FC<StickyFooterProps> = ({
  left,
  children,
  className,
}) => (
  <footer
    className={clsx(
      "px-4 py-2.5 bg-df-subtle border-t border-df-subtle flex items-center justify-between gap-3 shrink-0",
      className
    )}
  >
    <div className="min-w-0 text-[12px] text-df-secondary truncate">{left}</div>
    <div className="flex items-center gap-2 shrink-0">{children}</div>
  </footer>
);

// ----------------------------------------------------------------
// StatusBanner
// ----------------------------------------------------------------

interface StatusBannerProps {
  tone?: "warning" | "error";
  message: React.ReactNode;
  actions?: React.ReactNode;
  onDismiss?: () => void;
  className?: string;
}

export const StatusBanner: React.FC<StatusBannerProps> = ({
  tone = "warning",
  message,
  actions,
  onDismiss,
  className,
}) => {
  const isError = tone === "error";
  return (
    <div
      role={isError ? "alert" : "status"}
      className={clsx(
        "rounded-df-md border px-3 py-2 flex items-start gap-2.5 text-[12px]",
        isError
          ? "bg-df-danger-bg border-df-danger-border text-df-primary"
          : "bg-df-warning-bg border-df-warning-border text-df-primary",
        className
      )}
    >
      {isError ? (
        <AlertCircle
          size={15}
          className="text-df-danger shrink-0 mt-0.5"
          strokeWidth={1.75}
        />
      ) : (
        <AlertTriangle
          size={15}
          className="text-df-warning shrink-0 mt-0.5"
          strokeWidth={1.75}
        />
      )}
      <div className="flex-1 min-w-0 leading-[17px] break-words">{message}</div>
      {actions && (
        <div className="flex items-center gap-1.5 shrink-0">{actions}</div>
      )}
      {onDismiss && (
        <button
          type="button"
          onClick={onDismiss}
          aria-label="Dismiss notice"
          title="Dismiss"
          className="w-6 h-6 -my-0.5 -mr-1 rounded-df-sm flex items-center justify-center text-df-secondary hover:text-df-primary hover:bg-df-hover shrink-0"
        >
          <X size={13} />
        </button>
      )}
    </div>
  );
};

// ----------------------------------------------------------------
// EmptyState / LoadingState / ErrorState
// ----------------------------------------------------------------

interface EmptyStateProps {
  icon?: React.ReactNode;
  title: string;
  description?: string;
  action?: React.ReactNode;
  className?: string;
}

export const EmptyState: React.FC<EmptyStateProps> = ({
  icon,
  title,
  description,
  action,
  className,
}) => (
  <div
    className={clsx(
      "flex flex-col items-center justify-center text-center px-6 py-10 select-none",
      className
    )}
  >
    {icon && <div className="mb-3 text-df-secondary">{icon}</div>}
    <h3 className="text-[13.5px] font-semibold text-df-primary leading-[19px]">
      {title}
    </h3>
    {description && (
      <p className="text-[12px] text-df-secondary leading-[17px] max-w-[300px] mt-1">
        {description}
      </p>
    )}
    {action && <div className="mt-4">{action}</div>}
  </div>
);

export const LoadingState: React.FC<{ label?: string; className?: string }> = ({
  label = "Loading…",
  className,
}) => (
  <div
    role="status"
    className={clsx(
      "flex flex-col items-center justify-center gap-2 py-12 text-[12px] text-df-secondary",
      className
    )}
  >
    <Loader2 size={18} className="animate-spin text-df-secondary" />
    <span>{label}</span>
  </div>
);

export const ErrorState: React.FC<{
  title?: string;
  message: string;
  action?: React.ReactNode;
  className?: string;
}> = ({
  title = "Unable to load configuration",
  message,
  action,
  className,
}) => (
  <div
    role="alert"
    className={clsx(
      "flex flex-col items-center justify-center text-center px-6 py-10",
      className
    )}
  >
    <AlertCircle size={22} className="text-df-danger mb-2.5" strokeWidth={1.75} />
    <h3 className="text-[13.5px] font-semibold text-df-primary">{title}</h3>
    <p className="text-[12px] text-df-secondary max-w-[320px] mt-1 break-words">
      {message}
    </p>
    {action && <div className="mt-4">{action}</div>}
  </div>
);

// ----------------------------------------------------------------
// Tooltip (Native + Keyboard Accessible Title Wrapper)
// ----------------------------------------------------------------

export const Tooltip: React.FC<{
  content: string;
  children: React.ReactElement;
}> = ({ content, children }) => {
  return React.cloneElement(children, {
    title: content,
  });
};
