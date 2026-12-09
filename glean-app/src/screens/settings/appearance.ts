// Light, dark, or whatever the Mac is set to (Look in Core/Prefs.swift). Applied with a data-theme attribute that
// settings/style.css turns into the shared colour tokens. Light is the default, as in the Swift app.
import { call } from "../../api";

export type Look = "light" | "dark" | "system";
export type Units = "decimal" | "binary";
const LOOK_KEY = "afterward.appearance";
const UNITS_KEY = "afterward.units";

export function applyAppearance(look: Look) {
  const root = document.documentElement;
  if (look === "system") root.removeAttribute("data-theme"); else root.setAttribute("data-theme", look);
  try { localStorage.setItem(LOOK_KEY, look); } catch { /* private mode: the setting still works for this run */ }
}

/** The units preference, for the shared formatter: "decimal" (1 GB = 1000 MB) or "binary" (1 GiB = 1024 MiB). */
export function storedUnits(): Units { try { return localStorage.getItem(UNITS_KEY) === "binary" ? "binary" : "decimal"; } catch { return "decimal"; } }
export function rememberUnits(u: Units) { try { localStorage.setItem(UNITS_KEY, u); } catch { /* ignore */ } }

/** Apply the last choice at once (no flash), then confirm it against the saved preferences. Safe to call more than once. */
let started = false;
export function initAppearance() {
  if (started || typeof document === "undefined") return;
  started = true;
  let look: Look = "light";
  try { const s = localStorage.getItem(LOOK_KEY); if (s === "dark" || s === "system" || s === "light") look = s; } catch { /* ignore */ }
  applyAppearance(look);
  call<{ appearance: Look; units: Units }>("settings", "get", undefined, () => ({ appearance: look, units: storedUnits() }))
    .then((r) => { if (!r.sample) { applyAppearance(r.data.appearance); rememberUnits(r.data.units); } }).catch(() => undefined);
}
