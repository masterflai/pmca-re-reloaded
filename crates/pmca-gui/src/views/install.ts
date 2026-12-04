/** App installation page. */

import { invoke } from "@tauri-apps/api/core";
import {
  card,
  chosen,
  confirmed,
  fieldList,
  make,
  RECOVERY_ALLOW_NON_BITMAP_ICON,
  showBusy,
  showDone,
  showError,
  showStateKey,
  showStatus,
  statusLine,
  withProgressTarget,
} from "../dom";
import { filePicker, setFileDrop } from "../drop";
import type {
  CommunityApp,
  CommunityList,
  DownloadedApp,
  InstallOutcome,
  InstalledDevice,
  SourceFailure,
  SourcesState,
} from "../dto";
import { currentLocale, errorText, isCommandError, tr, trFill } from "../i18n";
import { askRisk, riskAction } from "../risk";
import { cardAppBackup } from "./app-backup";
import { capableDevices, lowRiskCheck } from "./camera";
import {
  type CameraApps,
  cameraApps,
  cameraAppsPanel,
  installLibraryCopy,
  libraryApks,
  queryCameraApps,
  readCameraApps,
} from "./camera-apps";
import type { CameraPackage } from "../bindings/CameraPackage";
import { sizeText } from "./library/format";
import { deviceToggle } from "./network";
import { disclosure, entryDetails, foldSection, sourceRepo, sourceSearch, starsBadge } from "./sources";

/** The dangerous override's question: installing anyway can boot-loop the camera. */
function confirmUnsafeIcon(): Promise<boolean> {
  return askRisk("app-install-unsafe-icon", {
    message: tr("apk-icon-non-bitmap-confirm"),
    ok: tr("btn-install-anyway"),
  });
}

export function viewInstall(host: HTMLElement, part: "store" | "file" = "store"): void {
  const status = statusLine();
  const details = make("div");

  // Sony retired the official store; every one of its endpoints answers 404.
  // Say so up front instead of offering a button that cannot work.
  const officialNotice = make(
    "div",
    {},
    make("p", { i18n: "store-discontinued" }),
    make("p", { i18n: "store-use-own-apk" }),
  );

  // Tauri hands us real filesystem paths for dropped files, so an .apk can be
  // installed straight from disk without copying it through the IPC channel.
  const apkFile = filePicker(status, "apk", [".apk"], "install-drop-hint");

  /** Render the result of installing an .apk file. */
  const showOutcome = (outcome: InstallOutcome): void => {
    showDone(status, tr("install-done"));
    details.replaceChildren();
    if (outcome.apk) {
      details.append(fieldList([["apk-package", outcome.apk.package]]));
    }
    if (outcome.device) details.append(deviceFields(outcome.device));
  };

  const install = make("button", { className: "primary", i18n: "btn-install-file" });
  const appDevices = capableDevices("apps", "devices-note");

  /** Run the install task, offering the non-bitmap-icon override below a refusal. */
  const runInstall = async (apk: string, allowNonBitmapIcon: boolean): Promise<void> => {
    try {
      showBusy(status, tr("install-starting"));
      const outcome = await invoke<InstallOutcome>("install_app", {
        apk: apk === "" ? null : apk,
        allowNonBitmapIcon,
      });
      showOutcome(outcome);
      const apps = cameraApps(outcome);
      if (apps) showInstalled(apps);
    } catch (e) {
      showError(status, e);
      if (isCommandError(e) && e.recovery === RECOVERY_ALLOW_NON_BITMAP_ICON) {
        offerNonBitmapOverride(apk);
      }
    }
  };

  /**
   * Offer installing anyway below a non-bitmap-icon refusal.
   *
   * Never taken on its own: the refusal installed nothing, and the override
   * recreates the exact crash Sony's launcher has, so it needs a click and a
   * confirmation of its own.
   */
  function offerNonBitmapOverride(apk: string): void {
    const button = make("button", { i18n: "btn-install-anyway" });
    button.addEventListener("click", async () => {
      if (!(await confirmUnsafeIcon())) return;
      lock(true);
      try {
        await runInstall(apk, true);
      } finally {
        lock(false);
      }
    });
    status.after(make("div", { className: "recovery" }, riskAction("app-install-unsafe-icon", button)));
  }

  install.addEventListener("click", async () => {
    const apk = apkFile.path();
    const question = { message: tr("risk-install-confirm"), ok: tr("btn-install-file") };
    if (apk !== "" && !(await askRisk("app-install", question))) return;
    lock(true);
    details.replaceChildren();
    try {
      // Without a file the camera is only served an empty task: nothing to check.
      if (apk !== "" && !(await lowRiskCheck(status, "apps"))) return;
      await runInstall(apk, false);
    } finally {
      lock(false);
    }
  });

  // Community store: a table to pick any number of apps from, installed one
  // after the other with a status of its own per row.
  const storeStatus = statusLine();
  const storeDetails = make("div");
  const loadCommunity = make("button", { i18n: "btn-load-apps" });
  // A source added from here is read at once, so its apps join the list.
  const search = sourceSearch(true, () => {
    if (!running) loadCommunity.click();
  });
  const sync = make("button", { i18n: "btn-store-sync" });
  // Reads the camera's package list in service mode; no app-install mode, so backing up can follow.
  const readApps = make("button", { i18n: "btn-read-camera-apps" });
  /** The camera's package list from the last read in service mode. */
  let listed: Map<string, CameraPackage> | undefined;
  // Sources the last load could not read, each with a way to drop it.
  const failedSection = foldSection("store-failed-heading", "fold-warning");
  // Every app the camera reported, including those no source lists, to back up or reinstall.
  const cameraPanel = cameraAppsPanel({
    lock: (on) => lock(on),
    reinstall: (path) => reinstallFromLibrary(path),
    libraryChanged: () => void markLibraryCopies(),
  });
  const countLabel = make("span");
  const installSelected = make(
    "button",
    { className: "primary", disabled: true },
    make("span", { i18n: "btn-install-selected" }),
    countLabel,
  );
  const stop = make("button", { i18n: "btn-store-stop", hidden: true });
  const retry = make("button", { i18n: "btn-store-retry", hidden: true });
  const selectAll = make("input", { type: "checkbox", disabled: true });
  const sourceFilter = make("select", { className: "field-select", id: "store-source-filter" });
  // Only worth offering once the list comes from more than one source.
  const filterBlock = make(
    "div",
    { hidden: true },
    make("label", {
      className: "field-label",
      htmlFor: "store-source-filter",
      i18n: "store-filter-source",
    }),
    sourceFilter,
  );
  const tbody = make("tbody");
  const table = make(
    "table",
    { className: "store-table", hidden: true },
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
        ...[
          "store-col-app",
          "store-col-version",
          "store-col-author",
          "store-col-source",
          "store-col-camera",
          "store-col-status",
        ].map((key) => make("th", { scope: "col", i18n: key })),
      ),
    ),
    tbody,
  );

  /** How the last batch ended for one app. */
  type BatchResult = "done" | "failed" | "skipped" | "not-run";

  interface StoreRow {
    app: CommunityApp;
    check: HTMLInputElement;
    version: HTMLTableCellElement;
    camera: HTMLTableCellElement;
    status: HTMLElement;
    result: BatchResult | null;
    appRow: HTMLTableRowElement;
    detailRow: HTMLTableRowElement;
    name: HTMLTableCellElement;
  }

  let rows: StoreRow[] = [];
  let running = false;
  let stopRequested = false;
  /** The camera's installed apps, once a task has reported them. */
  let known: CameraApps | null = null;
  /** Bumped on every list load, so a lookup for an older list stops. */
  let listGeneration = 0;

  /**
   * Look up each app's newest store version, one app at a time.
   *
   * The list itself does not carry versions; most apps publish on GitHub,
   * whose API is rate-limited, so the lookups run in sequence rather than all
   * at once. The backend keeps the answers, and a later download reuses them.
   */
  const fillVersions = async (generation: number): Promise<void> => {
    for (const row of rows) {
      if (generation !== listGeneration) return;
      if (row.app.installable) {
        try {
          const version = await invoke<string>("community_app_version", {
            source: row.app.source,
            package: row.app.package,
          });
          if (generation === listGeneration && row.version.textContent === "…") {
            row.version.textContent = version;
          }
        } catch (e) {
          if (generation !== listGeneration) return;
          row.version.textContent = "–";
          row.version.title = errorText(e);
        }
      }
      await markArchived(row, generation);
    }
  };

  /** Flag an app whose GitHub repository its developer has archived. */
  const markArchived = async (row: StoreRow, generation: number): Promise<void> => {
    const id = row.app.repository?.replace(/^https:\/\/github\.com\//i, "");
    if (!id) return;
    const repo = await sourceRepo(id);
    if (generation !== listGeneration || !repo?.archived) return;
    const badge = make("span", { className: "archived-badge", i18n: "sources-archived" });
    row.name.querySelector("label")?.after(badge);
    const note = row.detailRow.querySelector<HTMLElement>(".archived-note");
    if (note) note.hidden = false;
  };

  /** Fill the camera's version column from the last report. */
  const showInstalled = (apps: CameraApps, list?: Map<string, CameraPackage>): void => {
    known = apps;
    listed = list;
    for (const row of rows) setCameraCell(row);
    void cameraPanel.show(
      apps,
      rows.map((row) => row.app),
      list,
    );
  };

  /** Mark the apps the library holds a copy of. */
  const markLibraryCopies = async (): Promise<void> => {
    const library = await libraryApks().catch(() => null);
    if (!library) return;
    for (const row of rows) {
      row.name.querySelector(".store-library-badge")?.remove();
      if (!library.has(row.app.package)) continue;
      const badge = make("span", { className: "badge store-library-badge", i18n: "store-in-library" });
      row.name.querySelector("label")?.after(badge);
    }
  };

  /** Install a copy kept in the library, as the camera table offers it. */
  const reinstallFromLibrary = async (path: string): Promise<void> => {
    lock(true);
    storeDetails.replaceChildren();
    try {
      const apps = await installLibraryCopy(storeStatus, path);
      if (apps) showInstalled(apps);
    } catch (e) {
      showError(storeStatus, e);
    } finally {
      lock(false);
    }
  };

  /** Show the sources the last load could not read, folded away. */
  const showFailures = (failures: SourceFailure[]): void => {
    failedSection.body.replaceChildren();
    const update = (): void =>
      failedSection.setCount(failedSection.body.querySelectorAll(".plugin-row").length);
    for (const failure of failures) {
      const remove = make("button", { i18n: "btn-remove" });
      const entry = make(
        "div",
        { className: "plugin-row" },
        make("div", { className: "row" }, make("strong", { textContent: failure.source }), remove),
        make("p", { className: "error-text", textContent: failure.reason }),
      );
      remove.addEventListener("click", async () => {
        if (running) return;
        const question = trFill("sources-remove-confirm", { source: failure.source });
        if (!(await confirmed(question, tr("btn-remove")))) return;
        try {
          await invoke("sources_remove", { id: failure.source });
          entry.remove();
          update();
          showDone(storeStatus, trFill("sources-removed", { source: failure.source }));
        } catch (e) {
          showError(storeStatus, e);
        }
      });
      failedSection.body.append(entry);
    }
    update();
    failedSection.open(false);
  };

  const setCameraCell = (row: StoreRow): void => {
    const cell = row.camera;
    delete cell.dataset.i18n;
    cell.textContent = "";
    if (!known) return;
    const version = known.get(row.app.package);
    if (version === undefined) {
      cell.dataset.i18n = "store-camera-absent";
      cell.textContent = tr("store-camera-absent");
    } else if (version === null) {
      cell.dataset.i18n = "store-state-installed";
      cell.textContent = tr("store-state-installed");
    } else {
      cell.textContent = version;
    }
  };

  const updateSelection = (): void => {
    const selectable = rows.filter((row) => row.app.installable && !row.appRow.hidden);
    const count = selectable.filter((row) => row.check.checked).length;
    countLabel.textContent = count > 0 ? ` (${count})` : "";
    installSelected.disabled = running || count === 0;
    selectAll.checked = count > 0 && count === selectable.length;
    selectAll.indeterminate = count > 0 && count < selectable.length;
  };

  /** Show only the rows of the chosen source; a hidden row is deselected. */
  const applyFilter = (): void => {
    const wanted = sourceFilter.value;
    for (const row of rows) {
      const hide = wanted !== "" && row.app.source !== wanted;
      row.appRow.hidden = hide;
      row.detailRow.hidden = hide || !row.appRow.classList.contains("expanded");
      if (hide) row.check.checked = false;
    }
    lock(running);
  };
  sourceFilter.addEventListener("change", applyFilter);

  /** Block every install while one is running, in either card. */
  const lock = (on: boolean): void => {
    running = on;
    install.disabled = on;
    loadCommunity.disabled = on;
    search.button.disabled = on;
    sourceFilter.disabled = on;
    sync.disabled = on;
    readApps.disabled = on;
    selectAll.disabled = on || !rows.some((row) => row.app.installable && !row.appRow.hidden);
    for (const row of rows) row.check.disabled = on || !row.app.installable;
    cameraPanel.lock(on);
    updateSelection();
  };

  selectAll.addEventListener("change", () => {
    for (const row of rows) {
      if (row.app.installable && !row.appRow.hidden) row.check.checked = selectAll.checked;
    }
    updateSelection();
  });

  loadCommunity.addEventListener("click", async () => {
    lock(true);
    storeDetails.replaceChildren();
    retry.hidden = true;
    showBusy(storeStatus, tr("store-loading"));
    tbody.replaceChildren();
    rows = [];
    table.hidden = true;
    filterBlock.hidden = true;
    showFailures([]);
    try {
      const state = await invoke<SourcesState>("sources_list");
      if (state.sources.length === 0) {
        // Nothing to list yet: offer the suggestions one by one, this program's own list first.
        const accepted: string[] = [];
        for (const suggestion of state.suggestions) {
          const yes = await chosen(
            trFill(suggestion.promptKey, { source: suggestion.source.id }),
            tr("btn-activate-list"),
            tr("btn-cancel"),
          );
          if (yes) accepted.push(suggestion.source.id);
        }
        if (accepted.length === 0) {
          showStatus(storeStatus, tr("store-no-sources"));
          return;
        }
        showBusy(storeStatus, tr("sources-adding"));
        for (const id of accepted) await invoke("sources_add", { spec: id });
        showBusy(storeStatus, tr("store-loading"));
      }
      const list = await invoke<CommunityList>("list_community_apps");
      const apps = list.entries;
      showFailures(list.failed);
      // An empty list is not a success worth ticking off — nothing was found.
      if (apps.length === 0) {
        showStatus(storeStatus, tr("msg-no-apps"));
      } else {
        showDone(storeStatus, trFill("msg-apps-found", { count: apps.length }));
      }
      apps.forEach((app, index) => {
        const id = `store-app-${index}`;
        const check = make("input", { type: "checkbox", id });
        check.addEventListener("change", updateSelection);
        const status = make("p", { className: "status row-status" });
        if (!app.installable) showStateKey(status, "idle", "store-not-installable");
        const version = make("td", { textContent: app.installable ? "…" : "–" });
        const camera = make("td");
        const detailRow = make(
          "tr",
          { className: "store-detail-row" },
          make("td", { colSpan: 7 }, entryDetails(app)),
        );
        const nameCell = make(
          "th",
          { scope: "row" },
          make("label", { htmlFor: id, textContent: app.name, title: app.description ?? "" }),
        );
        const appRow = make(
          "tr",
          { className: app.installable ? "" : "unavailable" },
          make("td", {}, check),
          nameCell,
          version,
          make("td", { textContent: app.author ?? "" }),
          make("td", {}, `${app.source} `, starsBadge(app.source)),
          camera,
          make("td", {}, status),
        );
        // The row's rule would otherwise cut the app off from its own details.
        nameCell.append(disclosure(detailRow, false, (open) => appRow.classList.toggle("expanded", open)));
        tbody.append(appRow, detailRow);
        const row: StoreRow = {
          app,
          check,
          version,
          camera,
          status,
          result: null,
          appRow,
          detailRow,
          name: nameCell,
        };
        setCameraCell(row);
        rows.push(row);
      });
      const sources = [...new Set(apps.map((app) => app.source))];
      sourceFilter.replaceChildren(
        make("option", { value: "", i18n: "store-filter-all" }),
        ...sources.map((source) => make("option", { value: source, textContent: source })),
      );
      filterBlock.hidden = sources.length < 2;
      table.hidden = apps.length === 0;
      // Names from the fresh list replace bare package names.
      if (known) void cameraPanel.show(known, apps, listed);
      void markLibraryCopies();
      void fillVersions(++listGeneration);
    } catch (e) {
      showError(storeStatus, e);
    } finally {
      lock(false);
    }
  });

  readApps.addEventListener("click", async () => {
    lock(true);
    storeDetails.replaceChildren();
    try {
      const read = await readCameraApps(storeStatus);
      showInstalled(read.apps, read.listed);
      cameraPanel.open(true);
    } catch (e) {
      showError(storeStatus, e);
    } finally {
      lock(false);
    }
  });

  sync.addEventListener("click", async () => {
    lock(true);
    storeDetails.replaceChildren();
    showBusy(storeStatus, tr("store-batch-query"));
    try {
      const outcome = await withProgressTarget(storeStatus, () =>
        invoke<InstallOutcome>("install_app", { apk: null }),
      );
      const apps = cameraApps(outcome);
      if (apps) {
        showInstalled(apps);
        cameraPanel.open(true);
        if (rows.length === 0) {
          showDone(storeStatus, trFill("store-sync-camera", { count: apps.size }));
        } else {
          const count = rows.filter((row) => apps.has(row.app.package)).length;
          showDone(storeStatus, trFill("store-sync-done", { count }));
        }
      } else {
        showDone(storeStatus, tr("install-done"));
      }
      if (outcome.device) storeDetails.append(deviceFields(outcome.device));
    } catch (e) {
      showError(storeStatus, e);
    } finally {
      lock(false);
    }
  });

  stop.addEventListener("click", () => {
    stopRequested = true;
    stop.disabled = true;
    stop.dataset.i18n = "btn-store-stopping";
    stop.textContent = tr("btn-store-stopping");
  });

  /** Run the install task for one already-downloaded row. */
  const installDownloadedApp = (row: StoreRow, allowNonBitmapIcon: boolean) =>
    withProgressTarget(row.status, () =>
      invoke<InstallOutcome>("install_downloaded_app", {
        source: row.app.source,
        package: row.app.package,
        allowNonBitmapIcon,
      }),
    );

  /**
   * Install the given apps one after the other.
   *
   * Every app is downloaded before the camera is touched, so a network failure
   * cannot leave it stranded in app-install mode. A failed download only costs
   * that app; a failure on the camera stops the run, because the next app
   * would meet the same camera in the same state. A refused non-bitmap icon is
   * the one exception: it is caught before the camera is touched, so it costs
   * only its own row.
   */
  const runBatch = async (selected: StoreRow[]): Promise<void> => {
    lock(true);
    stopRequested = false;
    stop.dataset.i18n = "btn-store-stop";
    stop.textContent = tr("btn-store-stop");
    stop.disabled = false;
    stop.hidden = false;
    retry.hidden = true;
    storeDetails.replaceChildren();
    for (const row of rows) {
      row.result = null;
      if (!row.app.installable) continue;
      if (selected.includes(row)) showStateKey(row.status, "queued", "store-state-queued");
      else showStatus(row.status, "");
    }

    const versions = new Map<StoreRow, string>();
    let current: StoreRow | null = null;
    let cameraError: unknown = null;
    let device: InstalledDevice | null = null;

    try {
      for (const [index, row] of selected.entries()) {
        if (stopRequested) break;
        showBusy(
          storeStatus,
          trFill("store-batch-downloading", { current: index + 1, total: selected.length }),
          Math.round((index / selected.length) * 100),
        );
        showBusy(row.status, tr("store-loading"));
        try {
          const download = await withProgressTarget(row.status, () =>
            invoke<DownloadedApp>("download_community_app", {
              source: row.app.source,
              package: row.app.package,
            }),
          );
          versions.set(row, download.version);
          // The APK's own versionName, which is what the camera will report.
          row.version.textContent = download.version;
          row.version.removeAttribute("title");
          showStateKey(row.status, "queued", "store-state-queued");
        } catch (e) {
          row.result = "failed";
          showError(row.status, e);
        }
      }

      const pending = selected.filter((row) => versions.has(row));
      if (pending.length > 0 && !stopRequested) {
        // The camera only lists its apps at the end of a task, so the
        // reinstall check below needs one empty task up front.
        showBusy(storeStatus, tr("store-batch-query"));
        const outcome = await withProgressTarget(storeStatus, () =>
          invoke<InstallOutcome>("install_app", { apk: null, series: true }),
        );
        device = outcome.device;
        const apps = cameraApps(outcome);
        if (apps) showInstalled(apps);
      }

      for (const [index, row] of pending.entries()) {
        if (stopRequested) break;
        showBusy(
          storeStatus,
          trFill("store-batch-installing", {
            current: index + 1,
            total: pending.length,
            name: row.app.name,
          }),
          Math.round((index / pending.length) * 100),
        );
        const installed = known?.get(row.app.package);
        if (installed !== undefined) {
          const proceed = await chosen(
            trFill("store-reinstall-confirm", {
              name: row.app.name,
              installed: installed ?? tr("store-version-unknown"),
              store: versions.get(row) ?? tr("store-version-unknown"),
            }),
            tr("btn-reinstall"),
            tr("btn-skip"),
          );
          if (!proceed) {
            row.result = "skipped";
            showStateKey(row.status, "skipped", "store-state-skipped");
            continue;
          }
        }
        current = row;
        showBusy(row.status, tr("install-starting"));
        let outcome: InstallOutcome;
        try {
          outcome = await installDownloadedApp(row, false);
        } catch (e) {
          // Refused over the icon alone: the camera was never touched, so this
          // row can be retried or skipped without stopping the rest of the
          // batch, unlike every other failure here.
          if (!(isCommandError(e) && e.recovery === RECOVERY_ALLOW_NON_BITMAP_ICON)) throw e;
          showError(row.status, e);
          if (!(await confirmUnsafeIcon())) {
            current = null;
            row.result = "failed";
            continue;
          }
          // The backend drops the cached bytes on every outcome, so retrying
          // needs a fresh download before the camera can be handed the APK.
          showBusy(row.status, tr("store-loading"));
          await withProgressTarget(row.status, () =>
            invoke<DownloadedApp>("download_community_app", {
              source: row.app.source,
              package: row.app.package,
            }),
          );
          showBusy(row.status, tr("install-starting"));
          outcome = await installDownloadedApp(row, true);
        }
        current = null;
        row.result = "done";
        device = outcome.device ?? device;
        const apps = cameraApps(outcome) ?? new Map(known ?? []);
        // Should the camera's report predate the install, the app is still on it.
        if (!apps.has(row.app.package)) apps.set(row.app.package, versions.get(row) ?? null);
        showInstalled(apps);
        showStateKey(row.status, "ok", "store-state-installed");
      }
    } catch (e) {
      cameraError = e;
      if (current) {
        current.result = "failed";
        showStateKey(current.status, "error", "store-state-failed");
        current.status.title = errorText(e);
      }
    }

    for (const row of selected) {
      if (row.result !== null) continue;
      row.result = "not-run";
      showStateKey(row.status, "idle", "store-state-not-run");
    }
    await invoke("discard_downloads").catch(() => undefined);
    // The tasks above leave the camera in app-install mode, which is where the
    // next one finds it. Only the end of the batch waits for it to leave, so
    // a camera that stays there is reported once, here, rather than per app.
    await withProgressTarget(storeStatus, () => invoke("finish_install_series")).catch(
      () => undefined,
    );

    const count = (result: BatchResult): number =>
      selected.filter((row) => row.result === result).length;
    const summary = trFill("store-batch-summary", {
      done: count("done"),
      failed: count("failed"),
      skipped: count("skipped"),
      notrun: count("not-run"),
    });
    if (cameraError !== null) {
      showError(storeStatus, cameraError);
      storeDetails.append(make("p", { className: "hint", textContent: summary }));
    } else if (count("done") === selected.length) {
      showDone(storeStatus, summary);
    } else {
      showStatus(storeStatus, summary);
    }
    if (device) storeDetails.append(deviceFields(device));

    stop.hidden = true;
    retry.hidden = count("failed") + count("not-run") === 0;
    lock(false);
  };

  installSelected.addEventListener("click", async () => {
    const question = { message: tr("risk-install-confirm"), ok: tr("btn-install-selected") };
    if (!(await askRisk("app-install", question))) return;
    lock(true);
    storeDetails.replaceChildren();
    const go = await lowRiskCheck(storeStatus, "apps");
    lock(false);
    if (go) void runBatch(rows.filter((row) => row.app.installable && row.check.checked));
  });

  retry.addEventListener("click", async () => {
    const question = { message: tr("risk-install-confirm"), ok: tr("btn-store-retry") };
    if (!(await askRisk("app-install", question))) return;
    const again = rows.filter((row) => row.result === "failed" || row.result === "not-run");
    for (const row of rows) row.check.checked = again.includes(row);
    void runBatch(again);
  });

  if (part === "store") {
    // The file card is built but not shown; its picker must not take dropped files.
    setFileDrop(null);
    host.append(
      card(
        make("h2", { i18n: "store-heading" }),
        make("p", { className: "hint", i18n: "store-sources-hint" }),
        // Stays in view while the page scrolls, so no action is out of reach.
        make(
          "div",
          { className: "store-actions" },
          make(
            "div",
            { className: "row" },
            loadCommunity,
            riskAction("app-list", readApps),
            riskAction("camera-info", sync),
            search.button,
            make("span", { className: "store-actions-gap" }),
            riskAction("app-install", installSelected),
            stop,
            retry,
          ),
          storeStatus,
        ),
        search.status,
        search.results,
        failedSection.element,
        cameraPanel.element,
        storeDetails,
        filterBlock,
        make("div", { className: "store-list" }, table),
      ),
    );
    return;
  }
  host.append(
    card(
      make("h2", { i18n: "install-file-heading" }),
      officialNotice,
      make("label", { className: "field-label", i18n: "install-apk-path" }),
      apkFile.element,
      libraryQuickPick(apkFile.choose),
      make("div", { className: "row" }, riskAction("app-install", install), deviceToggle(appDevices)),
      status,
      details,
      appDevices,
    ),
  );
}

/**
 * The APKs in the library, each one click away from the file box: backups
 * read from the camera, downloads and converted packages alike.
 */
function libraryQuickPick(choose: (path: string) => void): HTMLElement {
  const section = foldSection("install-library-heading");
  void libraryApks()
    .then((byPackage) => {
      const files = [...byPackage.values()].flat().sort((a, b) => a.name.localeCompare(b.name));
      const list = make("div", { className: "plugin-list" });
      for (const file of files) {
        const pick = make("button", { i18n: "btn-choose-this" });
        pick.addEventListener("click", async () => choose(await invoke<string>("library_path", { id: file.id })));
        const head = make(
          "div",
          { className: "row" },
          make("strong", { textContent: file.name }),
          make("span", { className: "hint", textContent: `${file.meta.version ?? ""} · ${sizeText(file.size)}` }),
        );
        if (file.origin === "camera") head.append(make("span", { className: "badge", i18n: "camera-detail-from-camera" }));
        head.append(pick);
        list.append(make("div", { className: "plugin-row" }, head));
      }
      section.body.append(list);
      section.setCount(files.length);
      section.open(files.length <= 5);
    })
    .catch(() => undefined);
  return section.element;
}

/**
 * Backing up the installed apps, a page of its own: ask the camera for its
 * apps, then back up the chosen ones in service mode; updater mode below.
 */
export function viewAppBackup(host: HTMLElement): void {
  const status = statusLine();
  const read = make("button", { className: "primary", i18n: "btn-read-camera-apps" });
  const query = make("button", { i18n: "btn-store-sync" });
  let busy = false;
  const lock = (on: boolean): void => {
    busy = on;
    read.disabled = on;
    query.disabled = on;
    panel.lock(on);
  };
  const show = (apps: CameraApps, listed?: Map<string, CameraPackage>): void => {
    void panel.show(apps, [], listed);
    panel.open(true);
  };
  const panel = cameraAppsPanel({
    lock,
    reinstall: async (path) => {
      lock(true);
      try {
        const apps = await installLibraryCopy(status, path);
        if (apps) show(apps);
      } catch (e) {
        showError(status, e);
      } finally {
        lock(false);
      }
    },
    libraryChanged: () => undefined,
  });
  read.addEventListener("click", async () => {
    if (busy) return;
    lock(true);
    try {
      const found = await readCameraApps(status);
      show(found.apps, found.listed);
    } catch (e) {
      showError(status, e);
    } finally {
      lock(false);
    }
  });
  query.addEventListener("click", async () => {
    if (busy) return;
    lock(true);
    try {
      const apps = await queryCameraApps(status);
      if (apps) show(apps);
    } catch (e) {
      showError(status, e);
    } finally {
      lock(false);
    }
  });
  const camera = make(
    "div",
    {},
    make("p", { i18n: "app-backup-query-hint" }),
    make("div", { className: "row" }, riskAction("app-list", read), riskAction("camera-info", query)),
    status,
    panel.element,
  );
  host.append(cardAppBackup(camera));
}

/** The camera identity reported at the end of an installation. */
function deviceFields(device: InstalledDevice): HTMLElement {
  return fieldList([
    ["info-model", device.name],
    ["info-product-code", device.productCode],
    ["info-serial", device.deviceId],
    ["info-firmware", device.firmwareVersion],
    ["info-app-storage", storageText(device)],
  ]);
}

/** Used and free app storage, as the camera reports it. */
function storageText(device: InstalledDevice): string | null {
  const { freeSpace: free, totalSpace: total } = device;
  if (free === null || total === null || free > total) return null;
  const mb = (bytes: number): string =>
    (bytes / (1024 * 1024)).toLocaleString(currentLocale, {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
    });
  return trFill("info-app-storage-value", {
    used: mb(total - free),
    free: mb(free),
    total: mb(total),
  });
}
