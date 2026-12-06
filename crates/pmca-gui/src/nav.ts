/** The navigation rail: pinning, the overlay, Ctrl+B and the camera card. */

import { invoke } from "@tauri-apps/api/core";
import type { CamsetCopy } from "./bindings/CamsetCopy";
import type { CameraPresence } from "./dto";
import { currentLocale, tr, trFill } from "./i18n";
import { hostPlatform } from "./platform";
import { refreshCameraHints } from "./risk";

// ---------------------------------------------------------------------------
// Pinning and the overlay
// ---------------------------------------------------------------------------

const PINNED_STORAGE_KEY = "pmca.nav.pinned";
/** Below this width the rail unpins itself; the stored choice is left alone. */
const narrowQuery = window.matchMedia("(max-width: 999px)");
/** Long enough that passing the pointer across the rail does not open it. */
const OPEN_DELAY_MS = 200;
const CLOSE_DELAY_MS = 300;

let pinned = readPinned();
/** Pinned by hand in a narrow window; dropped whenever the window crosses the width. */
let pinnedWhileNarrow = false;
let open = false;
/** Opened by the expand button: stays until dismissed instead of following the pointer. */
let sticky = false;
let timer: number | undefined;

function readPinned(): boolean {
  try {
    return localStorage.getItem(PINNED_STORAGE_KEY) !== "off";
  } catch {
    return true;
  }
}

function isPinned(): boolean {
  return narrowQuery.matches ? pinnedWhileNarrow : pinned;
}

function shell(): HTMLElement {
  return document.querySelector<HTMLElement>(".app")!;
}

function togglePinned(): void {
  if (narrowQuery.matches) {
    pinnedWhileNarrow = !pinnedWhileNarrow;
  } else {
    pinned = !pinned;
    try {
      localStorage.setItem(PINNED_STORAGE_KEY, pinned ? "on" : "off");
    } catch {
      /* the choice still applies to this session */
    }
  }
  setOpen(false);
  applyPinned();
}

function applyPinned(): void {
  shell().classList.toggle("nav-unpinned", !isPinned());
  if (isPinned()) setOpen(false);
  document.querySelector("#nav-pin use")?.setAttribute("href", isPinned() ? "#i-pin" : "#i-unpin");
  translatePin();
}

function setOpen(value: boolean, keep = false): void {
  window.clearTimeout(timer);
  open = value && !isPinned();
  sticky = open && keep;
  shell().classList.toggle("nav-open", open);
  document.querySelector("#nav-expand")?.setAttribute("aria-expanded", String(open));
}

function after(ms: number, action: () => void): void {
  window.clearTimeout(timer);
  timer = window.setTimeout(action, ms);
}

function translatePin(): void {
  const button = document.querySelector<HTMLButtonElement>("#nav-pin");
  const expand = document.querySelector<HTMLButtonElement>("#nav-expand");
  if (!button || !expand) return;
  const shortcut = hostPlatform === "macos" ? "⌘B" : "Ctrl+B";
  const label = `${tr(isPinned() ? "nav-unpin" : "nav-pin")} (${shortcut})`;
  button.title = label;
  button.setAttribute("aria-label", label);
  // Pinned, the program icon is only a picture.
  expand.disabled = isPinned();
  expand.title = isPinned() ? "" : tr("nav-expand");
  expand.setAttribute("aria-label", tr("nav-expand"));
}

/** The program name stands on its own line; below it what the translated title adds. */
function translateBrand(): void {
  const sub = document.querySelector<HTMLElement>("#nav-brand-sub");
  if (!sub) return;
  const title = tr("app-title");
  const rest = title.replace(/^PMCA-RE RELOADED\s*[–—-]\s*/, "");
  sub.textContent = rest === title ? "" : `${rest.charAt(0).toLocaleUpperCase(currentLocale)}${rest.slice(1)}`;
}

export function setupNav(): void {
  const rail = document.querySelector<HTMLElement>(".nav-rail")!;
  document.querySelector("#nav-pin")!.addEventListener("click", togglePinned);
  document.querySelector("#nav-expand")!.addEventListener("click", () => {
    if (open && sticky) setOpen(false);
    else setOpen(true, true);
  });

  // Hover is for the mouse only; touch and pen use the expand button.
  rail.addEventListener("pointerenter", (event) => {
    if (event.pointerType !== "mouse" || isPinned()) return;
    if (open) window.clearTimeout(timer);
    else after(OPEN_DELAY_MS, () => setOpen(true));
  });
  rail.addEventListener("pointerleave", (event) => {
    if (event.pointerType !== "mouse" || isPinned()) return;
    if (sticky) window.clearTimeout(timer);
    else after(CLOSE_DELAY_MS, () => setOpen(false));
  });

  // Keyboard focus opens the rail; a mouse click focuses too, but hover has that covered.
  rail.addEventListener("focusin", (event) => {
    if (!open && !isPinned() && (event.target as Element).matches(":focus-visible")) setOpen(true);
  });
  rail.addEventListener("focusout", (event) => {
    const next = event.relatedTarget as Node | null;
    if (open && !sticky && !rail.contains(next) && !rail.matches(":hover")) setOpen(false);
  });

  rail.addEventListener("click", (event) => {
    if ((event.target as Element).closest(".nav-item, .camera-card")) setOpen(false);
  });

  document.addEventListener("pointerdown", (event) => {
    if (open && !rail.contains(event.target as Node)) setOpen(false);
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && open) {
      setOpen(false);
      return;
    }
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === "b"
    ) {
      event.preventDefault();
      togglePinned();
    }
  });
  narrowQuery.addEventListener("change", () => {
    pinnedWhileNarrow = false;
    applyPinned();
  });

  applyPinned();
  void pollCameraPresence();
}

// ---------------------------------------------------------------------------
// Camera card
// ---------------------------------------------------------------------------

/** Often enough to follow a plug or unplug; the check opens no device. */
const PRESENCE_POLL_MS = 3000;

let presence: CameraPresence = "none";
/** The model last read in this session, until the camera leaves the bus. */
let cameraModel: string | null = null;
/** What the automatic settings read did, shown until the camera leaves. */
let cameraNote: string | null = null;

const CAMSET_AUTO_KEY = "pmca.camset.autoRead";

/** Whether the camera's settings are read into the library whenever it connects. */
export function camsetAutoRead(): boolean {
  try {
    return localStorage.getItem(CAMSET_AUTO_KEY) === "on";
  } catch {
    return false;
  }
}

export function setCamsetAutoRead(on: boolean): void {
  try {
    localStorage.setItem(CAMSET_AUTO_KEY, on ? "on" : "off");
  } catch {
    /* the choice lasts for this session only */
  }
}

/** Read the settings of a camera that just connected; quiet unless a new file was kept. */
async function readCamsetOnConnect(): Promise<void> {
  const copy = await invoke<CamsetCopy | null>("camset_read_camera", { quiet: true }).catch(() => null);
  if (!copy || copy.unchanged) return;
  cameraNote = trFill("camset-auto-saved", { name: copy.path.split(/[\\/]/).pop() ?? copy.path });
  renderCameraStatus();
  // The library page, if open, names the file instead of a bare "folder changed".
  window.dispatchEvent(new CustomEvent(CAMSET_SAVED_EVENT, { detail: { note: cameraNote, path: copy.path } }));
  lastAutoSaved = copy.path;
}

/** The settings file the automatic read kept last, while its note is shown. */
export function cameraNoteFile(): string | null {
  return cameraNote ? lastAutoSaved : null;
}

/** Sent with the note's text and the file's path when the automatic read kept a new settings file. */
export const CAMSET_SAVED_EVENT = "pmca:camset-saved";

/** The settings file the automatic read kept last, while its camera is connected. */
let lastAutoSaved: string | null = null;

/** Note a camera that has just answered, so the status can name it. */
export function rememberCameraModel(model: string | null): void {
  cameraModel = model;
  presence = "connected";
  renderCameraStatus();
}

/** The model last read in this session, `null` when none is known. */
export function currentCameraModel(): string | null {
  return cameraModel;
}

async function pollCameraPresence(): Promise<void> {
  try {
    const next = await invoke<CameraPresence>("camera_presence");
    // Another camera may be plugged in next; only a fresh read may name it.
    if (next === "none") {
      cameraModel = null;
      cameraNote = null;
    }
    if (next !== presence) {
      const arrived = next === "connected" && presence !== "connected";
      presence = next;
      renderCameraStatus();
      if (arrived && camsetAutoRead()) void readCamsetOnConnect();
    }
  } catch {
    /* keep the last answer */
  }
  window.setTimeout(() => void pollCameraPresence(), PRESENCE_POLL_MS);
}

function renderCameraStatus(): void {
  // Camera actions grey themselves out while nothing is on the bus (see risk.ts).
  document.body.dataset.camera = presence;
  refreshCameraHints();
  const box = document.querySelector<HTMLElement>("#camera-status");
  const text = document.querySelector<HTMLElement>("#camera-status-text");
  const hint = document.querySelector<HTMLElement>("#camera-status-hint");
  if (!box || !text || !hint) return;
  box.dataset.state = presence;
  text.textContent =
    presence === "connected"
      ? cameraModel
        ? trFill("nav-camera-model", { model: cameraModel })
        : tr("nav-camera-connected")
      : tr(presence === "waiting" ? "nav-camera-waiting" : "nav-camera-none");
  hint.textContent =
    presence === "connected" ? (cameraNote ?? tr("nav-camera-open-info")) : tr("nav-camera-none-hint");
  // The note of an automatic settings read opens that file in the library.
  hint.classList.toggle("camera-note-link", presence === "connected" && cameraNoteFile() !== null);
  // Closed to icons, the dot is all that shows; the tooltip says what it means.
  box.title = `${text.textContent} – ${hint.textContent}`;
}

/** Re-render the texts built here rather than from a `data-i18n` key. */
export function translateNav(): void {
  translatePin();
  translateBrand();
  renderCameraStatus();
}
