/** Backing up the apps installed on the camera (Apps page). */

import { invoke } from "@tauri-apps/api/core";
import type { BackupSaveOutcome } from "../bindings/BackupSaveOutcome";
import {
  card,
  make,
  showBusy,
  showDone,
  showError,
  showStatus,
  statusLine,
  withProgressTarget,
} from "../dom";
import type { AppBackupOutcome } from "../dto";
import { tr, trFill } from "../i18n";
import { askRisk, riskAction } from "../risk";
import { IN_APP_INSTALL_MODE, identifyModel, supportText } from "./camera";
import { openInLibraryButton } from "./library";
import { foldSection } from "./sources";

const KEEP_SETTINGS_KEY = "pmca.updater.keepSettings";

/**
 * The box that asks to save the camera's settings before updater mode and
 * write them back afterwards. Ticked unless the user unticked it last time.
 */
export function keepSettingsBox(): { element: HTMLElement; input: HTMLInputElement } {
  const input = make("input", { type: "checkbox" });
  input.checked = localStorage.getItem(KEEP_SETTINGS_KEY) !== "off";
  input.addEventListener("change", () =>
    localStorage.setItem(KEEP_SETTINGS_KEY, input.checked ? "on" : "off"),
  );
  const element = make(
    "div",
    { className: "keep-settings" },
    make("label", { className: "row" }, input, make("span", { i18n: "updater-keep-settings" })),
    make("p", { className: "hint", i18n: "updater-keep-settings-hint" }),
  );
  return { element, input };
}

/**
 * Save the camera's settings into the library, before updater mode; the
 * path, or `null` when the save was dismissed.
 */
export async function saveSettingsFirst(status: HTMLElement): Promise<string | null> {
  showBusy(status, tr("updater-keep-settings-saving"));
  const saved = await withProgressTarget(status, () => invoke<BackupSaveOutcome | null>("backup_save"));
  return saved?.path ?? null;
}

/**
 * What to do once updater mode is over: switch the camera off and on, then
 * write the settings saved before back.
 */
export function restoreSettingsPanel(path: string): HTMLElement {
  const status = statusLine();
  const button = make("button", { className: "primary", i18n: "btn-restore-settings" });
  button.addEventListener("click", async () => {
    const question = { message: tr("updater-keep-settings-restore-confirm"), ok: tr("btn-restore-settings") };
    if (!(await askRisk("backup-restore", question))) return;
    button.disabled = true;
    try {
      showBusy(status, tr("msg-connecting"));
      await withProgressTarget(status, () => invoke("backup_restore", { path }));
      showDone(status, tr("updater-keep-settings-restored"));
      button.hidden = true;
    } catch (e) {
      showError(status, e);
      button.disabled = false;
    }
  });
  return make(
    "div",
    { className: "notice-block restore-settings" },
    make("p", { i18n: "updater-keep-settings-power-cycle" }),
    make("p", {}, make("code", { textContent: path })),
    make("div", { className: "row" }, riskAction("backup-restore", button)),
    status,
  );
}

/**
 * Copy apps off the camera through the updater payload: all of them, or
 * `packages`. With `keepSettings` the settings are saved first, and the panel
 * to write them back is added to `result` whatever happens after.
 *
 * `null` when the user cancelled; a failure is thrown.
 */
export async function runUpdaterAppBackup(
  status: HTMLElement,
  result: HTMLElement,
  packages: string[],
  keepSettings: boolean,
): Promise<AppBackupOutcome | null> {
  const model = await identifyModel(status, "updater");
  if (model === undefined || model === IN_APP_INSTALL_MODE) return null;
  const parts = [await supportText(model, "updater"), tr("app-backup-confirm")];
  if (keepSettings) parts.push(tr("updater-keep-settings-explained"));
  const question = { message: parts.join("\n\n"), ok: tr("btn-confirm-app-backup") };
  if (!(await askRisk("app-backup-updater", question))) {
    showStatus(status, tr("app-backup-cancelled"));
    return null;
  }
  const settings = keepSettings ? await saveSettingsFirst(status) : null;
  if (keepSettings && settings === null) {
    showStatus(status, tr("app-backup-cancelled"));
    return null;
  }
  try {
    showBusy(status, tr("msg-connecting"));
    const outcome = await withProgressTarget(status, () =>
      invoke<AppBackupOutcome>("backup_apps", { confirm: true, packages }),
    );
    showDone(status, doneText(outcome));
    result.append(...outcomeView(outcome));
    const paths = backedUpPaths(outcome);
    if (paths.length > 0) result.append(make("div", { className: "row" }, openInLibraryButton(paths)));
    return outcome;
  } finally {
    // Updater mode may have been reached before a failure, so the way back is offered either way.
    if (settings !== null) result.append(restoreSettingsPanel(settings));
  }
}

function doneText(outcome: AppBackupOutcome): string {
  return outcome.apps.length === 0
    ? tr("app-backup-none")
    : trFill("app-backup-done", { count: outcome.apps.length });
}

/**
 * Copy the named apps off the camera in service mode: nothing restarts and
 * nothing is reset. Apps the camera refuses to hand over are offered to
 * updater mode below the result, with the settings kept on request.
 *
 * `null` when the user cancelled; a failure is thrown.
 */
export async function runAppBackup(
  status: HTMLElement,
  result: HTMLElement,
  packages: string[],
): Promise<AppBackupOutcome | null> {
  // A camera still in app-install mode after the check is named here, with the way out.
  const model = await identifyModel(status, "updater");
  if (model === undefined || model === IN_APP_INSTALL_MODE) return null;
  const question = { message: tr("app-backup-service-confirm"), ok: tr("btn-confirm-app-backup") };
  if (!(await askRisk("app-backup", question))) {
    showStatus(status, tr("app-backup-cancelled"));
    return null;
  }
  showBusy(status, tr("msg-connecting"));
  const outcome = await withProgressTarget(status, () =>
    invoke<AppBackupOutcome>("backup_apps_service", { packages }),
  );
  showDone(status, doneText(outcome));
  result.append(...outcomeView(outcome));
  if (outcome.missing.length > 0) {
    result.append(
      make("p", { className: "hint", textContent: trFill("app-backup-missing", { packages: outcome.missing.join(", ") }) }),
    );
  }
  if (outcome.refused.length > 0) result.append(updaterFallback(outcome.refused));
  return outcome;
}

/** The apps service mode could not read, offered to updater mode. */
function updaterFallback(packages: string[]): HTMLElement {
  const status = statusLine();
  const result = make("div");
  const keep = keepSettingsBox();
  const button = make("button", { className: "primary", i18n: "btn-app-backup-updater" });
  button.addEventListener("click", async () => {
    button.disabled = true;
    result.replaceChildren();
    try {
      await runUpdaterAppBackup(status, result, packages, keep.input.checked);
    } catch (e) {
      showError(status, e);
    } finally {
      button.disabled = false;
    }
  });
  return make(
    "div",
    { className: "notice-block app-backup-fallback" },
    make("p", { textContent: trFill("app-backup-refused", { packages: packages.join(", ") }) }),
    keep.element,
    make("div", { className: "row" }, riskAction("app-backup-updater", button)),
    status,
    result,
  );
}

/**
 * Backing up the installed apps (Apps page).
 *
 * `camera` is the part that reads the camera's apps and backs up the chosen
 * ones in service mode. The folder setting and updater mode, which copies
 * every app without a list but restarts the camera, are folded away below:
 * most cameras need neither.
 */
export function cardAppBackup(camera: HTMLElement): HTMLElement {
  const status = statusLine();
  const result = make("div");
  const backup = make("button", { i18n: "btn-app-backup-updater-all" });
  const keep = keepSettingsBox();

  backup.addEventListener("click", async () => {
    backup.disabled = true;
    result.replaceChildren();
    try {
      await runUpdaterAppBackup(status, result, [], keep.input.checked);
    } catch (e) {
      showError(status, e);
    } finally {
      backup.disabled = false;
    }
  });

  const settings = foldSection("app-backup-settings-heading");
  settings.body.append(targetFolder(status));
  const updater = foldSection("app-backup-updater-heading");
  updater.body.append(
    make("p", { className: "hint", i18n: "app-backup-updater-intro" }),
    keep.element,
    make("div", { className: "row" }, riskAction("app-backup-updater", backup)),
    status,
    result,
  );
  for (const section of [settings, updater]) {
    section.element.hidden = false;
    section.open(false);
  }

  return card(
    make("h2", { i18n: "app-backup-heading" }),
    make("p", { i18n: "app-backup-intro" }),
    make("p", { className: "hint", i18n: "app-backup-own-camera" }),
    camera,
    updater.element,
    settings.element,
    make("p", { className: "hint", i18n: "app-backup-restore-hint" }),
  );
}

/** Where the next backup goes (Tauri shell); the backend remembers the choice. */
interface BackupFolder {
  path: string | null;
  chosen: boolean;
}

/** Whether the user chose a folder of their own, outside the library. */
let ownFolder = false;

/**
 * The folder the backups go to, with buttons to choose another or return to
 * the default. The dialog runs in the backend, so the window never names a
 * folder to write to.
 */
function targetFolder(status: HTMLElement): HTMLElement {
  const path = make("code");
  const choose = make("button", { i18n: "btn-choose-folder" });
  const reset = make("button", { i18n: "btn-default-folder", hidden: true });
  const show = (folder: BackupFolder): void => {
    path.textContent = folder.path ?? "";
    reset.hidden = !folder.chosen;
    ownFolder = folder.chosen;
  };
  invoke<BackupFolder>("backup_folder").then(show).catch(() => undefined);
  choose.addEventListener("click", async () => {
    try {
      const folder = await invoke<BackupFolder | null>("choose_backup_folder");
      if (folder) show(folder);
    } catch (e) {
      showError(status, e);
    }
  });
  reset.addEventListener("click", async () => {
    try {
      show(await invoke<BackupFolder>("reset_backup_folder"));
    } catch (e) {
      showError(status, e);
    }
  });
  return make(
    "div",
    { className: "row address-row" },
    make("span", { className: "hint", i18n: "app-backup-target" }),
    path,
    choose,
    reset,
  );
}

function outcomeView(outcome: AppBackupOutcome): Node[] {
  if (outcome.apps.length === 0) return [];
  const rows = outcome.apps.map((app) =>
    make(
      "tr",
      {},
      make("th", { scope: "row", textContent: app.package }),
      make("td", { textContent: app.version ?? "–" }),
      make("td", {}, make("code", { textContent: app.file })),
      make("td", { i18n: app.alreadySaved ? "app-backup-state-kept" : "app-backup-state-new" }),
    ),
  );
  const table = make(
    "table",
    { className: "store-table" },
    make(
      "thead",
      {},
      make(
        "tr",
        {},
        ...["store-col-app", "store-col-version", "app-backup-col-file", "store-col-status"].map(
          (key) => make("th", { scope: "col", i18n: key }),
        ),
      ),
    ),
    make("tbody", {}, ...rows),
  );
  // A folder of the user's own is only named; in the library the files are
  // one click away, from the button beside the one that saved them.
  const where = ownFolder ? [folderRow(outcome.folder)] : [];
  return [make("div", { className: "store-list" }, table), ...where];
}

/** Where the apps of `outcome` lie, when that is the library; none for a folder of the user's own. */
export function backedUpPaths(outcome: AppBackupOutcome): string[] {
  if (ownFolder) return [];
  const sep = outcome.folder.includes("\\") ? "\\" : "/";
  return outcome.apps.map((app) => `${outcome.folder}${sep}${app.file}`);
}

/** The backup folder with a copy button: the program opens no file manager. */
function folderRow(folder: string): HTMLElement {
  const status = statusLine();
  const copy = make("button", { i18n: "btn-copy-path" });
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(folder);
      showDone(status, tr("msg-path-copied"));
    } catch (e) {
      showError(status, e);
    }
  });
  return make(
    "div",
    {},
    make(
      "div",
      { className: "row address-row" },
      make("span", { className: "hint", i18n: "app-backup-folder" }),
      make("code", { textContent: folder }),
      copy,
    ),
    status,
  );
}
