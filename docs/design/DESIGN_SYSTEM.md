# DeskFolder Design System

DeskFolder uses a restrained, Windows 11-native utility aesthetic designed to feel like a built-in part of the operating system rather than a web dashboard. Applications and folders remain the primary visual content; management chrome stays quiet, compact, and purposeful.

---

## 1. Visual Principles

- **Windows-native utility**: Flat or subtly layered neutral surfaces, hairline 1px borders, compact row density, and standard Windows caption geometry.
- **Content first**: Real extracted application icons and generated folder icons provide color; controls stay neutral except for the restrained system accent on primary actions and focus/selection indicators.
- **No nested card clutter**: Prefer clean list rows separated by subtle 1px dividers or a single flat list container over cards inside cards.
- **Zero decorative noise**: No gradient backdrops, oversized marketing headings, badges/stats widgets, permanent sidebars, or fake window controls inside dialogs.

---

## 2. Semantic Color Tokens

All components reference semantic CSS custom properties (exposed to Tailwind utility classes), supporting **System**, **Dark**, and **Light** appearance modes plus Windows High Contrast (`forced-colors: active` / `prefers-contrast: more`).

| Semantic Token | CSS Variable | Dark Value | Light Value | Purpose |
| --- | --- | --- | --- | --- |
| Window background | `--df-bg-window` | `#181818` | `#F3F3F3` | Root management window canvas |
| Primary surface | `--df-bg-surface` | `#202020` | `#FFFFFF` | Primary list containers, active panels, inputs |
| Secondary surface | `--df-bg-subtle` | `#242424` | `#F9F9F9` | Subtle elevated sections, headers/footers, preview wells |
| Floating surface | `--df-bg-floating` | `#262626` | `#FFFFFF` | Menus, dialogs, tooltips |
| Hover surface | `--df-bg-hover` | `#292929` | `#EDEDED` | Row and control hover fill |
| Pressed surface | `--df-bg-pressed` | `#303030` | `#E5E5E5` | Active/pressed row and button fill |
| Selected surface | `--df-bg-selected` | `rgba(96, 205, 255, 0.12)` | `rgba(0, 120, 212, 0.09)` | Selected multi-pick rows & active tabs |
| Subtle border | `--df-border-subtle` | `#303030` | `#E5E5E5` | Standard 1px container and divider lines |
| Strong border | `--df-border-strong` | `#3B3B3B` | `#CCCCCC` | Input borders, emphasized control outlines, hover strokes |
| Primary text | `--df-text-primary` | `#F2F2F2` | `#1A1A1A` | Folder names, app names, primary labels (AAA/AA contrast) |
| Secondary text | `--df-text-secondary` | `#A7A7A7` | `#5C5C5C` | Descriptions, counts, secondary metadata ($\ge 4.5:1$ contrast) |
| Muted text | `--df-text-muted` | `#858585` | `#737373` | Placeholders, disabled hints, subtle captions |
| Accent | `--df-accent` | System accent (adjusted for dark contrast, fallback `#4CC2FF`) | System accent (adjusted for light contrast, fallback `#0067C0`) | Primary CTA fill, active switch, focus ring, selection check |
| Accent foreground | `--df-accent-fg` | `#0F1419` or `#FFFFFF` (computed by luminance) | `#FFFFFF` | Readable text/icon on `--df-accent` |
| Status warning | `--df-warning` / `--df-warning-bg` | `#F7C948` / `rgba(247, 201, 72, 0.10)` | `#9D5D00` / `rgba(157, 93, 0, 0.08)` | Missing target or deleted desktop shortcut notice |
| Status danger | `--df-danger` / `--df-danger-bg` | `#FF8080` / `rgba(255, 128, 128, 0.10)` | `#C42B1C` / `rgba(196, 43, 28, 0.08)` | Destructive confirmation & validation error text |
| Status success | `--df-success` | `#6CCB5F` | `#0F7B0F` | Verified target / healthy status |

---

## 3. Typography

- **UI Font Stack**: `"Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI", system-ui, -apple-system, sans-serif`
- **Monospace Font Stack**: `"Cascadia Mono", "Cascadia Code", Consolas, ui-monospace, monospace` (restricted strictly to file paths, CLI arguments, and working directories)

### Type Scale
| Role | Size / Line Height | Weight | Usage |
| --- | --- | --- | --- |
| Page Title | `16px` / `22px` | `600` (Semibold) | Top view header (`Folders`, `Edit folder`, `Settings`) |
| Section Header | `13px` / `18px` | `600` (Semibold) | Logical group title (sentence case — never all-caps) |
| Row Title / Control | `13px` / `18px` | `500` (Medium) or `400` | Folder names, app names, button & input text |
| Secondary / Caption | `12px` / `16px` | `400` (Regular) | Descriptions, app counts, status labels, helper text |
| Technical / Path | `11.5px` / `16px` | `400` (Monospace) | Executable paths, launch arguments, working directories |
| Window Title | `12px` / `16px` | `400`–`500` | Title bar application title (`DeskFolder`) |

---

## 4. Geometry, Spacing & Iconography

- **Spacing Scale**: `4px`, `8px`, `12px`, `16px`, `20px`, `24px`.
  - Window horizontal padding: `16px` (`20px` on wide layouts).
  - Control height: `32px` standard (`28px` compact toolbar/row action).
  - List row height: `44px–52px` for application rows; `56px` for folder rows.
- **Corner Radii**:
  - Small controls (buttons, inputs, selects, checkboxes, menu items): `5px` (`--df-radius-sm`).
  - Standard surfaces (list containers, banners, preview panels): `7px` (`--df-radius-md`).
  - Floating surfaces (dialogs, context menus, toasts): `8px` (`--df-radius-lg`).
- **Icons**:
  - Interface icons: `16px` (`1.75` stroke width) consistently across buttons, menus, and inputs (`14px` only inside compact `24px–28px` inline badges/chips).
  - Application icons: `24px` in compact picker rows, `28px` in editor application rows, `40px` composite folder preview in dashboard rows and editor header.
- **Borders & Shadows**:
  - 1px solid borders (`--df-border-subtle`); no heavy drop shadows on in-window elements.
  - Restrained elevation shadow only on floating menus, modal dialogs, and toast notifications.

---

## 5. Interaction States & Accessibility

- **Focus Ring**: `2px solid var(--df-accent)` with `1px` offset via `:focus-visible` on every interactive control, row action, switch, checkbox, tab, and menu item.
- **Pointer & Keyboard Parity**:
  - Every action available on a row is reachable via keyboard (`Tab`, `Enter`/`Space`, context menu button, and Move Up / Move Down reordering actions alongside `@dnd-kit` pointer drag).
  - No hover-only critical controls.
  - Icon-only buttons always carry an explicit `aria-label` and concise tooltip.
- **Motion**:
  - Snappy, low-amplitude transitions (`100ms–140ms` cubic-bezier `(0.1, 0.9, 0.2, 1)`), automatically disabled when `prefers-reduced-motion: reduce` or the in-app Reduced Motion preference is active.

---

## 6. Shared Component Inventory (`src/components/ui/`)

- `TitleBar`: `32px` native-feeling Windows caption bar with real window drag hit-testing, double-click maximize/restore, and authentic `46×32px` Minimize / Maximize-Restore / Close caption buttons.
- `PageHeader` & `BackButton`: Compact view header with contextual back navigation, title, subtitle/count, and primary/secondary action slot.
- `Button` & `IconButton`: Primary (accent), Secondary (bordered surface), Subtle/Ghost, and Danger-subtle variants with loading/disabled states.
- `SearchInput` & `TextInput`: `32px` Fluent text/search inputs with clear button, inline validation state, and monospace option.
- `Select`: `32px` native-accessible styled select control.
- `Checkbox` & `ToggleSwitch`: Accessible `role="checkbox"` and `role="switch"` controls.
- `ContextMenu`: Keyboard-navigable (`ArrowUp`/`ArrowDown`/`Home`/`End`/`Escape`) floating menu anchored within viewport bounds, supporting right-click and menu button triggers.
- `ConfirmDialog` & `ModalDialog`: Focus-trapped, Escape-dismissible, focus-restoring dialog primitive reserved strictly for confirmations, unsaved-change prompts, and the focused application picker.
- `FolderIconPreview`: Accurate live renderer of the `2x2` or `3x3` composite desktop folder icon.
- `EmptyState`, `StatusBanner`, `Toast`, `SectionHeader`, `StickyFooter`.
