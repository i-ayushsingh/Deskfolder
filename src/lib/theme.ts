// ============================================================
// DeskFolder — Theme, Windows Accent & Motion Preferences
// ============================================================

import { create } from "zustand";
import {
  broadcastPreferences,
  getSystemAccent,
  onPreferencesUpdated,
} from "./tauri";

export type ThemePreference = "system" | "dark" | "light";
export type ResolvedTheme = "dark" | "light";
export type MotionPreference = "system" | "reduce";

const STORAGE_KEY = "deskfolder.preferences";

interface StoredPreferences {
  theme?: ThemePreference;
  motion?: MotionPreference;
}

function readStoredPreferences(): Required<StoredPreferences> {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { theme: "system", motion: "system" };
    const parsed = JSON.parse(raw) as StoredPreferences;
    const theme: ThemePreference =
      parsed.theme === "dark" || parsed.theme === "light" || parsed.theme === "system"
        ? parsed.theme
        : "system";
    const motion: MotionPreference =
      parsed.motion === "reduce" || parsed.motion === "system" ? parsed.motion : "system";
    return { theme, motion };
  } catch {
    return { theme: "system", motion: "system" };
  }
}

function writeStoredPreferences(prefs: Required<StoredPreferences>) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // Ignore storage quota errors
  }
}

function getSystemColorScheme(): ResolvedTheme {
  if (typeof window === "undefined") return "dark";
  return window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

function getSystemReducedMotion(): boolean {
  if (typeof window === "undefined") return false;
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function hexToRgb(hex: string): [number, number, number] | null {
  const clean = hex.trim().replace(/^#/, "");
  if (!/^[0-9a-fA-F]{6}$/.test(clean)) return null;
  return [
    parseInt(clean.slice(0, 2), 16),
    parseInt(clean.slice(2, 4), 16),
    parseInt(clean.slice(4, 6), 16),
  ];
}

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  return (
    "#" +
    [clamp(r), clamp(g), clamp(b)]
      .map((n) => n.toString(16).padStart(2, "0"))
      .join("")
  );
}

function relativeLuminance(r: number, g: number, b: number): number {
  const channel = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

function mixRgb(
  base: [number, number, number],
  target: [number, number, number],
  weight: number
): [number, number, number] {
  return [
    base[0] * (1 - weight) + target[0] * weight,
    base[1] * (1 - weight) + target[1] * weight,
    base[2] * (1 - weight) + target[2] * weight,
  ];
}

function applyAccentVariables(rawAccentHex: string | null, resolvedTheme: ResolvedTheme) {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  const parsed = rawAccentHex ? hexToRgb(rawAccentHex) : null;

  if (!parsed) {
    root.style.removeProperty("--df-accent");
    root.style.removeProperty("--df-accent-hover");
    root.style.removeProperty("--df-accent-pressed");
    root.style.removeProperty("--df-accent-fg");
    root.style.removeProperty("--df-accent-subtle");
    return;
  }

  let accent = parsed;
  const lum = relativeLuminance(accent[0], accent[1], accent[2]);

  if (resolvedTheme === "dark") {
    // Lighten dark Windows accents so buttons and focus rings stay crisp on #181818/#202020
    if (lum < 0.28) {
      accent = mixRgb(accent, [255, 255, 255], 0.36);
    }
    const hover = mixRgb(accent, [255, 255, 255], 0.14);
    const pressed = mixRgb(accent, [0, 0, 0], 0.12);
    const finalLum = relativeLuminance(accent[0], accent[1], accent[2]);
    const fg = finalLum > 0.34 ? "#0f1419" : "#ffffff";

    root.style.setProperty("--df-accent", rgbToHex(...accent));
    root.style.setProperty("--df-accent-hover", rgbToHex(...hover));
    root.style.setProperty("--df-accent-pressed", rgbToHex(...pressed));
    root.style.setProperty("--df-accent-fg", fg);
    root.style.setProperty(
      "--df-accent-subtle",
      `rgba(${Math.round(accent[0])}, ${Math.round(accent[1])}, ${Math.round(accent[2])}, 0.14)`
    );
  } else {
    // Darken bright accents slightly in light theme so white foreground text has strong contrast
    if (lum > 0.36) {
      accent = mixRgb(accent, [0, 0, 0], 0.28);
    }
    const hover = mixRgb(accent, [0, 0, 0], 0.12);
    const pressed = mixRgb(accent, [0, 0, 0], 0.22);
    const finalLum = relativeLuminance(accent[0], accent[1], accent[2]);
    const fg = finalLum > 0.42 ? "#141414" : "#ffffff";

    root.style.setProperty("--df-accent", rgbToHex(...accent));
    root.style.setProperty("--df-accent-hover", rgbToHex(...hover));
    root.style.setProperty("--df-accent-pressed", rgbToHex(...pressed));
    root.style.setProperty("--df-accent-fg", fg);
    root.style.setProperty(
      "--df-accent-subtle",
      `rgba(${Math.round(accent[0])}, ${Math.round(accent[1])}, ${Math.round(accent[2])}, 0.10)`
    );
  }
}

function applyDomPreferences(
  resolvedTheme: ResolvedTheme,
  shouldReduceMotion: boolean,
  accentHex: string | null
) {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  root.classList.remove("dark", "light");
  root.classList.add(resolvedTheme);
  root.classList.toggle("reduce-motion", shouldReduceMotion);
  applyAccentVariables(accentHex, resolvedTheme);
}

interface PreferencesState {
  theme: ThemePreference;
  resolvedTheme: ResolvedTheme;
  motion: MotionPreference;
  prefersReducedMotion: boolean;
  systemAccent: string | null;
  initPreferences: () => () => void;
  setTheme: (theme: ThemePreference) => void;
  setMotion: (motion: MotionPreference) => void;
}

const initialPrefs = readStoredPreferences();
const initialResolvedTheme: ResolvedTheme =
  initialPrefs.theme === "system" ? getSystemColorScheme() : initialPrefs.theme;
const initialReduceMotion =
  initialPrefs.motion === "reduce" || getSystemReducedMotion();

export const usePreferencesStore = create<PreferencesState>((set, get) => ({
  theme: initialPrefs.theme,
  resolvedTheme: initialResolvedTheme,
  motion: initialPrefs.motion,
  prefersReducedMotion: initialReduceMotion,
  systemAccent: null,

  initPreferences() {
    const state = get();
    applyDomPreferences(
      state.resolvedTheme,
      state.prefersReducedMotion,
      state.systemAccent
    );

    let active = true;
    getSystemAccent()
      .then((hex) => {
        if (!active || !hex) return;
        set({ systemAccent: hex });
        const cur = get();
        applyDomPreferences(cur.resolvedTheme, cur.prefersReducedMotion, hex);
      })
      .catch(() => {});

    const schemeMql = window.matchMedia("(prefers-color-scheme: light)");
    const motionMql = window.matchMedia("(prefers-reduced-motion: reduce)");

    const onSchemeChange = () => {
      const cur = get();
      if (cur.theme === "system") {
        const nextResolved = getSystemColorScheme();
        set({ resolvedTheme: nextResolved });
        applyDomPreferences(nextResolved, cur.prefersReducedMotion, cur.systemAccent);
      }
    };

    const onMotionChange = () => {
      const cur = get();
      const nextReduce = cur.motion === "reduce" || getSystemReducedMotion();
      set({ prefersReducedMotion: nextReduce });
      applyDomPreferences(cur.resolvedTheme, nextReduce, cur.systemAccent);
    };

    schemeMql.addEventListener("change", onSchemeChange);
    motionMql.addEventListener("change", onMotionChange);

    // Cross-window preference sync (Dashboard <-> Overlay)
    const onStorage = (ev: StorageEvent) => {
      if (ev.key !== STORAGE_KEY) return;
      const stored = readStoredPreferences();
      const nextResolved: ResolvedTheme =
        stored.theme === "system" ? getSystemColorScheme() : stored.theme;
      const nextReduce = stored.motion === "reduce" || getSystemReducedMotion();
      set({
        theme: stored.theme,
        resolvedTheme: nextResolved,
        motion: stored.motion,
        prefersReducedMotion: nextReduce,
      });
      applyDomPreferences(nextResolved, nextReduce, get().systemAccent);
    };
    window.addEventListener("storage", onStorage);

    let unsubPrefs: (() => void) | null = null;
    onPreferencesUpdated((prefs) => {
      if (!active) return;
      const theme: ThemePreference =
        prefs.theme === "dark" ||
        prefs.theme === "light" ||
        prefs.theme === "system"
          ? prefs.theme
          : "system";
      const motion: MotionPreference =
        prefs.motion === "reduce" || prefs.motion === "system"
          ? prefs.motion
          : "system";
      const nextResolved: ResolvedTheme =
        theme === "system" ? getSystemColorScheme() : theme;
      const nextReduce = motion === "reduce" || getSystemReducedMotion();
      set({
        theme,
        resolvedTheme: nextResolved,
        motion,
        prefersReducedMotion: nextReduce,
      });
      applyDomPreferences(nextResolved, nextReduce, get().systemAccent);
    })
      .then((fn) => {
        if (!active) fn();
        else unsubPrefs = fn;
      })
      .catch(() => {});

    return () => {
      active = false;
      schemeMql.removeEventListener("change", onSchemeChange);
      motionMql.removeEventListener("change", onMotionChange);
      window.removeEventListener("storage", onStorage);
      if (unsubPrefs) unsubPrefs();
    };
  },

  setTheme(theme) {
    const cur = get();
    const nextResolved: ResolvedTheme =
      theme === "system" ? getSystemColorScheme() : theme;
    writeStoredPreferences({ theme, motion: cur.motion });
    set({ theme, resolvedTheme: nextResolved });
    applyDomPreferences(nextResolved, cur.prefersReducedMotion, cur.systemAccent);
    broadcastPreferences(theme, cur.motion).catch(() => {});
  },

  setMotion(motion) {
    const cur = get();
    const nextReduce = motion === "reduce" || getSystemReducedMotion();
    writeStoredPreferences({ theme: cur.theme, motion });
    set({ motion, prefersReducedMotion: nextReduce });
    applyDomPreferences(cur.resolvedTheme, nextReduce, cur.systemAccent);
    broadcastPreferences(cur.theme, motion).catch(() => {});
  },
}));
