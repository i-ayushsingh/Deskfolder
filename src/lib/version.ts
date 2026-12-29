// ============================================================
// DeskFolder — single source of truth for app version metadata
// ============================================================

/** Current app version. Must match package.json, tauri.conf.json, Cargo.toml. */
export const APP_VERSION = "0.2.1";

/** Minimum supported Windows 11 build (21H2). Soft-warn floor; hard block deferred. */
export const MIN_WIN_BUILD = 22000;

/** GitHub Releases page (manual updates — no auto-updater in 0.2.0). */
export const RELEASES_URL = "https://github.com/i-ayushsingh/Deskfolder/releases";
