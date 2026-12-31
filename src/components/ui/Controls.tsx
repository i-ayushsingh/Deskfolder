// ============================================================
// DeskFolder — Shared Windows Fluent Controls
// ============================================================

import React, {
  forwardRef,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import clsx from "clsx";
import {
  ArrowLeft,
  Check,
  ChevronDown,
  Loader2,
  Search,
  X,
} from "lucide-react";

// ----------------------------------------------------------------
// Button
// ----------------------------------------------------------------

export type ButtonVariant = "primary" | "secondary" | "subtle" | "danger";
export type ButtonSize = "sm" | "md";

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  loading?: boolean;
  icon?: React.ReactNode;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(
  (
    {
      variant = "secondary",
      size = "md",
      loading = false,
      icon,
      disabled,
      className,
      children,
      type = "button",
      ...rest
    },
    ref
  ) => {
    const isDisabled = disabled || loading;

    return (
      <button
        ref={ref}
        type={type}
        disabled={isDisabled}
        className={clsx(
          "inline-flex items-center justify-center gap-1.5 rounded-df-sm font-medium select-none shrink-0",
          size === "sm" ? "h-7 px-2.5 text-[12px]" : "h-8 px-3 text-[13px]",
          variant === "primary" &&
            "bg-df-accent text-df-accent-fg hover:bg-df-accent-hover active:bg-df-accent-pressed border border-transparent",
          variant === "secondary" &&
            "bg-df-control text-df-primary border border-df-strong hover:bg-df-control-hover active:bg-df-pressed",
          variant === "subtle" &&
            "bg-transparent text-df-secondary hover:text-df-primary hover:bg-df-hover active:bg-df-pressed border border-transparent",
          variant === "danger" &&
            "bg-df-danger-bg text-df-danger border border-df-danger-border hover:bg-df-danger hover:text-white active:opacity-90",
          isDisabled && "opacity-45 pointer-events-none",
          className
        )}
        {...rest}
      >
        {loading ? (
          <Loader2 size={14} className="animate-spin shrink-0" />
        ) : (
          icon && <span className="shrink-0 flex items-center">{icon}</span>
        )}
        {children && <span className="truncate">{children}</span>}
      </button>
    );
  }
);
Button.displayName = "Button";

// ----------------------------------------------------------------
// IconButton
// ----------------------------------------------------------------

export interface IconButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  /** Mandatory accessible name & tooltip */
  label: string;
  size?: "sm" | "md";
  variant?: "subtle" | "secondary" | "danger";
  active?: boolean;
}

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(
  (
    {
      label,
      size = "md",
      variant = "subtle",
      active = false,
      disabled,
      className,
      children,
      type = "button",
      ...rest
    },
    ref
  ) => {
    return (
      <button
        ref={ref}
        type={type}
        disabled={disabled}
        aria-label={label}
        title={label}
        className={clsx(
          "inline-flex items-center justify-center rounded-df-sm shrink-0 select-none",
          size === "sm" ? "w-7 h-7" : "w-8 h-8",
          variant === "subtle" &&
            (active
              ? "bg-df-pressed text-df-primary"
              : "text-df-secondary hover:text-df-primary hover:bg-df-hover active:bg-df-pressed"),
          variant === "secondary" &&
            "bg-df-control border border-df-strong text-df-secondary hover:text-df-primary hover:bg-df-control-hover active:bg-df-pressed",
          variant === "danger" &&
            "text-df-secondary hover:text-df-danger hover:bg-df-danger-bg active:opacity-85",
          disabled && "opacity-40 pointer-events-none",
          className
        )}
        {...rest}
      >
        {children}
      </button>
    );
  }
);
IconButton.displayName = "IconButton";

// ----------------------------------------------------------------
// BackButton
// ----------------------------------------------------------------

interface BackButtonProps {
  label?: string;
  onClick: () => void;
}

export const BackButton: React.FC<BackButtonProps> = ({
  label = "Folders",
  onClick,
}) => (
  <button
    type="button"
    onClick={onClick}
    aria-label={`Back to ${label}`}
    className="inline-flex items-center gap-1.5 h-7 px-2 -ml-2 rounded-df-sm text-[12px] font-medium text-df-secondary hover:text-df-primary hover:bg-df-hover active:bg-df-pressed select-none shrink-0"
  >
    <ArrowLeft size={15} strokeWidth={1.75} />
    <span>{label}</span>
  </button>
);

// ----------------------------------------------------------------
// SearchInput
// ----------------------------------------------------------------

export interface SearchInputProps
  extends Omit<React.InputHTMLAttributes<HTMLInputElement>, "onChange"> {
  value: string;
  onChange: (value: string) => void;
  containerClassName?: string;
}

export const SearchInput = forwardRef<HTMLInputElement, SearchInputProps>(
  (
    {
      value,
      onChange,
      placeholder = "Search…",
      containerClassName,
      className,
      onKeyDown,
      ...rest
    },
    ref
  ) => {
    return (
      <div className={clsx("relative flex items-center", containerClassName)}>
        <Search
          size={15}
          strokeWidth={1.75}
          className="absolute left-2.5 text-df-muted pointer-events-none"
        />
        <input
          ref={ref}
          type="text"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape" && value) {
              e.stopPropagation();
              onChange("");
              return;
            }
            onKeyDown?.(e);
          }}
          placeholder={placeholder}
          className={clsx(
            "w-full h-8 pl-8 pr-7 rounded-df-sm text-[13px] bg-df-surface text-df-primary placeholder:text-df-muted",
            "border border-df-strong focus:border-df-accent focus:outline-none",
            className
          )}
          {...rest}
        />
        {value && (
          <button
            type="button"
            onClick={() => onChange("")}
            aria-label="Clear search"
            title="Clear search"
            className="absolute right-1.5 w-5 h-5 rounded-[3px] flex items-center justify-center text-df-muted hover:text-df-primary hover:bg-df-hover"
          >
            <X size={13} strokeWidth={1.75} />
          </button>
        )}
      </div>
    );
  }
);
SearchInput.displayName = "SearchInput";

// ----------------------------------------------------------------
// TextInput
// ----------------------------------------------------------------

export interface TextInputProps
  extends React.InputHTMLAttributes<HTMLInputElement> {
  label?: string;
  labelRight?: React.ReactNode;
  hint?: string;
  error?: string | null;
  mono?: boolean;
  rightSlot?: React.ReactNode;
  containerClassName?: string;
}

export const TextInput = forwardRef<HTMLInputElement, TextInputProps>(
  (
    {
      label,
      labelRight,
      hint,
      error,
      mono = false,
      rightSlot,
      containerClassName,
      className,
      id,
      ...rest
    },
    ref
  ) => {
    return (
      <div className={clsx("flex flex-col gap-1", containerClassName)}>
        {(label || labelRight) && (
          <div className="flex items-center justify-between gap-2">
            {label && (
              <label
                htmlFor={id}
                className="text-[12px] font-medium text-df-secondary select-none"
              >
                {label}
              </label>
            )}
            {labelRight}
          </div>
        )}
        <div className="relative flex items-center">
          <input
            ref={ref}
            id={id}
            className={clsx(
              "w-full h-8 px-2.5 rounded-df-sm bg-df-surface text-df-primary placeholder:text-df-muted",
              mono ? "font-mono text-[12px]" : "text-[13px]",
              "border focus:outline-none",
              error
                ? "border-df-danger focus:border-df-danger"
                : "border-df-strong focus:border-df-accent",
              rightSlot && "pr-9",
              className
            )}
            {...rest}
          />
          {rightSlot && (
            <div className="absolute right-1.5 flex items-center">
              {rightSlot}
            </div>
          )}
        </div>
        {error ? (
          <span role="alert" className="text-[11.5px] text-df-danger">
            {error}
          </span>
        ) : hint ? (
          <span className="text-[11.5px] text-df-muted">{hint}</span>
        ) : null}
      </div>
    );
  }
);
TextInput.displayName = "TextInput";

// ----------------------------------------------------------------
// Select (Fluent Themed Combobox — Zero OS Double-Chevron / Theme Mismatch)
// ----------------------------------------------------------------

export interface SelectOption {
  value: string | number;
  label: string;
}

export interface SelectProps {
  value: string | number;
  options: SelectOption[];
  onChange: (value: string) => void;
  "aria-label"?: string;
  disabled?: boolean;
  className?: string;
}

export const Select: React.FC<SelectProps> = ({
  value,
  options,
  onChange,
  "aria-label": ariaLabel,
  disabled = false,
  className,
}) => {
  const [open, setOpen] = useState(false);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [coords, setCoords] = useState<{
    top: number;
    left: number;
    minWidth: number;
  }>({ top: 0, left: 0, minWidth: 140 });

  const selectedIndex = Math.max(
    0,
    options.findIndex((o) => String(o.value) === String(value))
  );
  const selectedLabel = options[selectedIndex]?.label ?? String(value);

  useLayoutEffect(() => {
    if (!open || !triggerRef.current) return;
    const rect = triggerRef.current.getBoundingClientRect();
    const listEl = listRef.current;
    const menuWidth = Math.max(rect.width, listEl?.offsetWidth || 156);
    const menuHeight = listEl?.offsetHeight || options.length * 30 + 8;
    const pad = 8;

    let top = rect.bottom + 4;
    if (top + menuHeight > window.innerHeight - pad) {
      top = Math.max(pad, rect.top - menuHeight - 4);
    }
    const left = Math.max(
      pad,
      Math.min(rect.right - menuWidth, window.innerWidth - menuWidth - pad)
    );

    setCoords({ top, left, minWidth: rect.width });

    const optionButtons =
      listEl?.querySelectorAll<HTMLButtonElement>('button[role="option"]');
    optionButtons?.[selectedIndex]?.focus();
  }, [open, options.length, selectedIndex]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (triggerRef.current?.contains(target)) return;
      if (listRef.current?.contains(target)) return;
      setOpen(false);
    };
    const onDismiss = () => setOpen(false);
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("resize", onDismiss);
    window.addEventListener("scroll", onDismiss, true);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("resize", onDismiss);
      window.removeEventListener("scroll", onDismiss, true);
    };
  }, [open]);

  const closeAndFocusTrigger = () => {
    setOpen(false);
    requestAnimationFrame(() => {
      triggerRef.current?.focus();
    });
  };

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setOpen(true);
          }
        }}
        className={clsx(
          "inline-flex items-center justify-between gap-2.5 h-8 pl-2.5 pr-2 rounded-df-sm text-[12.5px] font-normal bg-df-control text-df-primary",
          "border border-df-strong hover:bg-df-control-hover active:bg-df-pressed select-none shrink-0",
          disabled && "opacity-45 pointer-events-none",
          className
        )}
      >
        <span className="truncate">{selectedLabel}</span>
        <ChevronDown
          size={14}
          strokeWidth={1.75}
          className="text-df-secondary shrink-0"
        />
      </button>

      {open &&
        typeof document !== "undefined" &&
        createPortal(
          <div
            ref={listRef}
            role="listbox"
            aria-label={ariaLabel}
            style={{
              top: coords.top,
              left: coords.left,
              minWidth: coords.minWidth,
            }}
            onKeyDown={(e) => {
              const btns = Array.from(
                listRef.current?.querySelectorAll<HTMLButtonElement>(
                  'button[role="option"]'
                ) ?? []
              );
              const idx = btns.indexOf(
                document.activeElement as HTMLButtonElement
              );
              if (e.key === "Escape") {
                e.preventDefault();
                e.stopPropagation();
                closeAndFocusTrigger();
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                btns[(idx + 1) % btns.length]?.focus();
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                btns[(idx - 1 + btns.length) % btns.length]?.focus();
              } else if (e.key === "Home") {
                e.preventDefault();
                btns[0]?.focus();
              } else if (e.key === "End") {
                e.preventDefault();
                btns[btns.length - 1]?.focus();
              } else if (e.key === "Tab") {
                closeAndFocusTrigger();
              }
            }}
            className="fixed z-50 rounded-df-lg bg-df-floating border border-df-strong shadow-df-menu p-1 select-none"
          >
            {options.map((opt) => {
              const isSelected = String(opt.value) === String(value);
              return (
                <button
                  key={String(opt.value)}
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  onClick={() => {
                    onChange(String(opt.value));
                    closeAndFocusTrigger();
                  }}
                  className={clsx(
                    "w-full flex items-center justify-between gap-3 px-2.5 h-7 rounded-df-sm text-[12.5px] text-left",
                    isSelected
                      ? "bg-df-selected text-df-primary font-medium"
                      : "text-df-primary hover:bg-df-hover active:bg-df-pressed"
                  )}
                >
                  <span className="truncate">{opt.label}</span>
                  {isSelected && (
                    <Check
                      size={13}
                      strokeWidth={2.2}
                      className="text-df-accent shrink-0"
                    />
                  )}
                </button>
              );
            })}
          </div>,
          document.body
        )}
    </>
  );
};

// ----------------------------------------------------------------
// Checkbox
// ----------------------------------------------------------------

export interface CheckboxProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  label?: string;
  ariaLabel?: string;
  className?: string;
}

export const Checkbox: React.FC<CheckboxProps> = ({
  checked,
  onChange,
  disabled = false,
  label,
  ariaLabel,
  className,
}) => {
  return (
    <label
      className={clsx(
        "inline-flex items-center gap-2 select-none",
        disabled ? "opacity-45 cursor-not-allowed" : "cursor-pointer",
        className
      )}
    >
      <span className="relative inline-flex items-center justify-center w-4 h-4 shrink-0">
        <input
          type="checkbox"
          checked={checked}
          disabled={disabled}
          aria-label={ariaLabel || label}
          onChange={(e) => onChange(e.target.checked)}
          className="peer sr-only"
        />
        <span
          className={clsx(
            "w-4 h-4 rounded-[4px] border flex items-center justify-center",
            "peer-focus-visible:outline peer-focus-visible:outline-2 peer-focus-visible:outline-offset-1 peer-focus-visible:outline-df-accent",
            checked
              ? "bg-df-accent border-df-accent text-df-accent-fg"
              : "bg-df-control border-df-strong hover:bg-df-control-hover"
          )}
        >
          {checked && <Check size={11.5} strokeWidth={2.6} />}
        </span>
      </span>
      {label && (
        <span className="text-[12.5px] text-df-primary leading-tight">
          {label}
        </span>
      )}
    </label>
  );
};

// ----------------------------------------------------------------
// ToggleSwitch
// ----------------------------------------------------------------

export interface ToggleSwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  label: string;
}

export const ToggleSwitch: React.FC<ToggleSwitchProps> = ({
  checked,
  onChange,
  disabled = false,
  label,
}) => {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={clsx(
        "relative inline-flex h-5 w-10 shrink-0 items-center rounded-full border",
        checked
          ? "bg-df-accent border-df-accent"
          : "bg-df-control border-df-strong hover:bg-df-control-hover",
        disabled && "opacity-45 pointer-events-none"
      )}
    >
      <span
        className={clsx(
          "pointer-events-none inline-block h-3 w-3 rounded-full transition-transform duration-150",
          checked
            ? "translate-x-[22px] bg-df-accent-fg"
            : "translate-x-[3px] bg-df-secondary"
        )}
      />
    </button>
  );
};
