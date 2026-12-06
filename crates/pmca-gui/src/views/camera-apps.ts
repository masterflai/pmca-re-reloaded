/**
 * The apps a camera reported, as a table to act on (Community apps page):
 * back up some or all of them, see what is known about each, and install a
 * copy from the library again.
 *
 * The camera itself names only each package and its version. Everything else
 * comes from the sources' lists and from the copies in the library.
 */

import { invoke } from "@tauri-apps/api/core";
import type { CameraPackage } from "../bindings/CameraPackage";
import type { LibraryFile } from "../bindings/LibraryFile";
import { make, showBusy, showDone, showError, statusLine, withProgressTarget } from "../dom";
import type { CommunityApp, InstallOutcome } from "../dto";
import { tr, trFill } from "../i18n";
import { askRisk, riskAction } from "../risk";
import { backedUpPaths, runAppBackup } from "./app-backup";
import { openInLibraryButton } from "./library";
import { lowRiskCheck } from "./camera";
import { sizeText } from "./library/format";
import type { LibraryView } from "./library/types";
import { detailsPanel, disclosure, foldSection } from "./sources";

/** Installed apps by package, with the `versionName` the camera reports. */
export type CameraApps = Map<string, string | null>;

/**
 * The apps a camera lists in its report at the end of a task.
 *
 * `null` when the report has no such list, which is not the same as a camera
 * without apps.
 */
export function cameraApps(outcome: InstallOutcome): CameraApps | null {
  const raw = outcome.raw;
  if (typeof raw !== "object" || raw === null) return null;
  const list = (raw as Record<string, unknown>).applications;
  if (!Array.isArray(list)) return null;
  const apps: CameraApps = new Map();
  for (const entry of list as { name?: unknown; version?: unknown }[]) {
    if (typeof entry?.name !== "string") continue;
    apps.set(
      entry.name,
      typeof entry.version === "string" ? entry.version.replace(/^[vV](?=\d)/, "") : null,
    );
  }
  return apps;
}

/**
 * Packages the camera's own system brings: Android itself and Sony's
 * framework (`com.sony.scalar.*`). Sony's camera apps (`com.sony.imaging.app.*`)
 * are not among them; those could be installed and bought.
 */
export function isSystemApp(pkg: string): boolean {
  return pkg === "android" || pkg.startsWith("com.android.") || pkg.startsWith("com.sony.scalar.");
}

/**
 * Read the camera's own package list in service mode: no install task, no
 * app-install mode, so a backup can follow straight away. Every package is
 * in `apps` with no version name, which the list does not carry.
 */
export async function readCameraApps(
  status: HTMLElement,
): Promise<{ apps: CameraApps; listed: Map<string, CameraPackage> }> {
  showBusy(status, tr("store-batch-query"));
  const packages = await withProgressTarget(status, () =>
    invoke<CameraPackage[]>("camera_apps_service"),
  );
  const listed = new Map(packages.map((p) => [p.package, p]));
  const apps: CameraApps = new Map(packages.map((p) => [p.package, p.versionName]));
  const own = packages.filter((p) => !p.system).length;
  showDone(status, trFill("camera-apps-read", { count: own }));
  return { apps, listed };
}

/**
 * Read the camera's apps in service mode and `show` them. Should service mode
 * not work (no keys, a body that refuses), the reason is shown and `offer`
 * gets a button that asks the camera through an empty install task instead.
 */
export async function readOrOffer(
  status: HTMLElement,
  offer: HTMLElement,
  lock: (on: boolean) => void,
  show: (apps: CameraApps, listed?: Map<string, CameraPackage>) => void,
): Promise<void> {
  offer.replaceChildren();
  lock(true);
  try {
    const read = await readCameraApps(status);
    show(read.apps, read.listed);
    return;
  } catch (e) {
    showError(status, e);
  } finally {
    lock(false);
  }
  const button = make("button", { i18n: "btn-read-apps-install-mode" });
  button.addEventListener("click", async () => {
    lock(true);
    try {
      const apps = await queryCameraApps(status);
      if (apps) show(apps);
      offer.replaceChildren();
    } catch (e) {
      showError(status, e);
    } finally {
      lock(false);
    }
  });
  offer.append(
    make(
      "div",
      { className: "notice-block" },
      make("p", { i18n: "camera-apps-fallback" }),
      make("div", { className: "row" }, riskAction("camera-info", button)),
    ),
  );
}

/**
 * Ask the camera for its apps with an empty install task; `null` when its
 * report carries no list. The camera stays in app-install mode afterwards.
 */
export async function queryCameraApps(status: HTMLElement): Promise<CameraApps | null> {
  showBusy(status, tr("store-batch-query"));
  const outcome = await withProgressTarget(status, () =>
    invoke<InstallOutcome>("install_app", { apk: null }),
  );
  const apps = cameraApps(outcome);
  showDone(status, apps ? trFill("store-sync-camera", { count: apps.size }) : tr("install-done"));
  return apps;
}

/**
 * Install the library copy at `path` again, asking first; the camera's list
 * afterwards, or `null` when cancelled or the report carries none.
 */
export async function installLibraryCopy(status: HTMLElement, path: string): Promise<CameraApps | null> {
  const question = { message: tr("risk-install-confirm"), ok: tr("btn-reinstall") };
  if (!(await askRisk("app-install", question))) return null;
  if (!(await lowRiskCheck(status, "apps"))) return null;
  showBusy(status, tr("install-starting"));
  const outcome = await withProgressTarget(status, () =>
    invoke<InstallOutcome>("install_app", { apk: path }),
  );
  showDone(status, tr("install-done"));
  return cameraApps(outcome);
}

/** The APKs in the library, by package. */
export async function libraryApks(): Promise<Map<string, LibraryFile[]>> {
  const view = await invoke<LibraryView>("library_list");
  const byPackage = new Map<string, LibraryFile[]>();
  for (const file of view.listing.files) {
    const pkg = file.kind === "apk" ? file.meta.package : null;
    if (!pkg) continue;
    byPackage.set(pkg, [...(byPackage.get(pkg) ?? []), file]);
  }
  return byPackage;
}

/** The library copy that fits best: this version first, then one read from the camera. */
function bestCopy(files: LibraryFile[] | undefined, version: string | null): LibraryFile | null {
  if (!files || files.length === 0) return null;
  const score = (f: LibraryFile): number =>
    (f.meta.version === version ? 2 : 0) + (f.origin === "camera" ? 1 : 0);
  return [...files].sort((a, b) => score(b) - score(a))[0];
}

export interface CameraAppsPanel {
  element: HTMLElement;
  /**
   * Draw the table for `apps`; `entries` from the sources name and describe
   * them. `listed` is the camera's package list when it was read in service
   * mode: it tells system apps apart and gives the version code.
   */
  show(apps: CameraApps, entries: CommunityApp[], listed?: Map<string, CameraPackage>): Promise<void>;
  /** Block the panel's actions while a task runs elsewhere on the page. */
  lock(on: boolean): void;
  open(on: boolean): void;
}

interface Hooks {
  /** Block the rest of the page while the panel runs a task. */
  lock(on: boolean): void;
  /** Install the library copy at `path` again. */
  reinstall(path: string): Promise<void>;
  /** The library changed: a backup added files. */
  libraryChanged(): void;
}

interface Row {
  pkg: string;
  check: HTMLInputElement;
  tr: HTMLTableRowElement;
  detail: HTMLTableRowElement;
  system: boolean;
  install: HTMLButtonElement | null;
}

export function cameraAppsPanel(hooks: Hooks): CameraAppsPanel {
  const section = foldSection("store-camera-heading");
  const status = statusLine();
  const result = make("div");
  const showSystem = make("input", { type: "checkbox" });
  const replugHint = make("p", { className: "hint", i18n: "camera-backup-replug-hint" });
  const selectAll = make("input", { type: "checkbox" });
  const countLabel = make("span");
  const backupSelected = make(
    "button",
    { className: "primary" },
    make("span", { i18n: "btn-backup-selected" }),
    countLabel,
  );
  const backupAll = make("button", { i18n: "btn-backup-all" });
  /** "Open in the library", beside the buttons that saved, once they have. */
  const toLibrary = make("span");
  const tbody = make("tbody");
  const table = make(
    "table",
    { className: "store-table camera-app-table" },
    make(
      "thead",
      {},
      make(
        "tr",
        {},
        make(
          "th",
          { scope: "col" },
          make(
            "label",
            {},
            selectAll,
            make("span", { className: "visually-hidden", i18n: "store-select-all" }),
          ),
        ),
        ...["store-col-app", "store-col-camera", "store-col-source", "camera-col-library", "camera-col-action"].map(
          (key) => make("th", { scope: "col", i18n: key }),
        ),
      ),
    ),
    tbody,
  );
  section.body.append(
    make("label", { className: "row" }, showSystem, make("span", { i18n: "camera-show-system" })),
    make("div", { className: "store-list" }, table),
    replugHint,
    make(
      "div",
      { className: "row" },
      riskAction("app-backup", backupSelected),
      riskAction("app-backup", backupAll),
      toLibrary,
    ),
    status,
    result,
  );

  let rows: Row[] = [];
  let busy = false;
  let last: { apps: CameraApps; entries: CommunityApp[]; listed: Map<string, CameraPackage> | undefined } | null = null;

  const visible = (): Row[] => rows.filter((row) => !row.tr.hidden);
  const update = (): void => {
    const selectable = visible().filter((row) => !row.system);
    const count = selectable.filter((row) => row.check.checked).length;
    countLabel.textContent = count > 0 ? ` (${count})` : "";
    backupSelected.disabled = busy || count === 0;
    backupAll.disabled = busy || selectable.length === 0;
    selectAll.disabled = busy || selectable.length === 0;
    selectAll.checked = count > 0 && count === selectable.length;
    selectAll.indeterminate = count > 0 && count < selectable.length;
    for (const row of rows) {
      row.check.disabled = busy || row.system;
      if (row.install) row.install.disabled = busy;
    }
  };
  const lock = (on: boolean): void => {
    busy = on;
    showSystem.disabled = on;
    update();
  };
  const applySystem = (): void => {
    for (const row of rows) {
      row.tr.hidden = row.system && !showSystem.checked;
      row.detail.hidden = row.tr.hidden || !row.tr.classList.contains("expanded");
      if (row.tr.hidden) row.check.checked = false;
    }
    update();
  };
  showSystem.addEventListener("change", applySystem);
  selectAll.addEventListener("change", () => {
    for (const row of visible()) if (!row.system) row.check.checked = selectAll.checked;
    update();
  });

  const backUp = async (packages: string[]): Promise<void> => {
    lock(true);
    hooks.lock(true);
    result.replaceChildren();
    toLibrary.replaceChildren();
    try {
      const outcome = await runAppBackup(status, result, packages);
      if (outcome) {
        const paths = backedUpPaths(outcome);
        if (paths.length > 0) toLibrary.replaceChildren(openInLibraryButton(paths));
      }
      if (outcome && last) {
        hooks.libraryChanged();
        await show(last.apps, last.entries, last.listed);
      }
    } catch (e) {
      showError(status, e);
    } finally {
      hooks.lock(false);
      lock(false);
    }
  };
  backupSelected.addEventListener("click", () =>
    void backUp(rows.filter((row) => row.check.checked && !row.system).map((row) => row.pkg)),
  );
  backupAll.addEventListener("click", () =>
    void backUp(visible().filter((row) => !row.system).map((row) => row.pkg)),
  );

  const show = async (
    apps: CameraApps,
    entries: CommunityApp[],
    listed?: Map<string, CameraPackage>,
  ): Promise<void> => {
    last = { apps, entries, listed };
    // Only the install task's report leaves the camera in app-install mode.
    replugHint.hidden = listed !== undefined;
    const library = await libraryApks().catch(() => new Map<string, LibraryFile[]>());
    const bySource = new Map<string, CommunityApp[]>();
    for (const entry of entries) bySource.set(entry.package, [...(bySource.get(entry.package) ?? []), entry]);
    const checked = new Set(rows.filter((row) => row.check.checked).map((row) => row.pkg));

    const items = [...apps.entries()].map(([pkg, version]) => {
      const sources = bySource.get(pkg) ?? [];
      const known = listed?.get(pkg);
      return {
        pkg,
        version,
        code: known?.versionCode ?? null,
        size: known?.size ?? null,
        sources,
        name: sources[0]?.name ?? pkg,
        system: known?.system ?? isSystemApp(pkg),
      };
    });
    items.sort((a, b) => Number(a.system) - Number(b.system) || a.name.localeCompare(b.name));

    tbody.replaceChildren();
    rows = items.map((item, index) => {
      const id = `camera-app-${index}`;
      const check = make("input", { type: "checkbox", id });
      check.checked = checked.has(item.pkg);
      check.addEventListener("change", update);
      const copy = bestCopy(library.get(item.pkg), item.version);
      const entry = item.sources[0];

      const libraryCell = make("td");
      if (copy && item.version === null) {
        // The package list has no version name to compare the copy with.
        libraryCell.append(
          make("span", {
            className: "badge",
            textContent: trFill("camera-library-copy", { version: copy.meta.version ?? "?" }),
          }),
        );
      } else if (copy && copy.meta.version === item.version) {
        libraryCell.append(make("span", { className: "badge badge-ok", i18n: "camera-library-saved" }));
      } else if (copy) {
        libraryCell.append(
          make("span", {
            className: "badge",
            textContent: trFill("camera-library-other", { version: copy.meta.version ?? "?" }),
          }),
        );
      } else {
        libraryCell.append(make("span", { className: "hint", i18n: "camera-library-none" }));
      }

      let install: HTMLButtonElement | null = null;
      const actionCell = make("td");
      if (copy) {
        install = make("button", { i18n: "btn-reinstall" });
        install.title = copy.name;
        install.addEventListener("click", async () => {
          try {
            await hooks.reinstall(await invoke<string>("library_path", { id: copy.id }));
          } catch (e) {
            showError(status, e);
          }
        });
        // A bare button: the frame and badge do not fit a table cell; the question before installing names the risk.
        actionCell.append(install);
      }

      const lines: (Node | null)[] = [
        entry?.description ? make("p", { textContent: entry.description }) : null,
        entry?.author
          ? make("p", { className: "hint" }, make("span", { i18n: "plugin-author" }), `: ${entry.author}`)
          : null,
        make("p", { className: "hint" }, make("span", { i18n: "camera-detail-package" }), `: ${item.pkg}`),
        item.code
          ? make("p", {
              className: "hint",
              textContent: [
                trFill("camera-version-code", { code: item.code }),
                item.size === null ? null : sizeText(item.size),
              ]
                .filter((part) => part !== null)
                .join(" · "),
            })
          : null,
        copy
          ? make(
              "p",
              { className: "hint" },
              make("span", { i18n: "camera-detail-library" }),
              `: ${copy.name} · ${copy.meta.version ?? "?"} · ${sizeText(copy.size)}`,
              copy.origin === "camera" ? make("span", { className: "badge", i18n: "camera-detail-from-camera" }) : "",
            )
          : null,
        item.system ? make("p", { className: "hint", i18n: "camera-detail-system" }) : null,
      ];
      const panel = detailsPanel(lines, [
        { labelKey: "details-repository", url: entry?.repository },
        { labelKey: "details-homepage", url: entry?.homepage },
      ]);
      const detail = make("tr", { className: "store-detail-row" }, make("td", { colSpan: 6 }, panel));
      const nameCell = make(
        "th",
        { scope: "row" },
        make("label", { htmlFor: id, textContent: item.name }),
      );
      const row = make(
        "tr",
        { className: item.system ? "unavailable" : "" },
        make("td", {}, check),
        nameCell,
        make("td", {
          textContent:
            item.version ?? tr("store-version-unknown"),
        }),
        make("td", { textContent: item.sources.map((s) => s.source).join(", ") || "–" }),
        libraryCell,
        actionCell,
      );
      nameCell.append(disclosure(detail, false, (open) => row.classList.toggle("expanded", open)));
      tbody.append(row, detail);
      return { pkg: item.pkg, check, tr: row, detail, system: item.system, install };
    });
    section.setCount(items.filter((item) => !item.system).length || items.length);
    applySystem();
  };

  return { element: section.element, show, lock, open: section.open };
}
