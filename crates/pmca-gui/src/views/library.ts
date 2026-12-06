/** The library page and the "From the library…" picker. */

import { invoke } from "@tauri-apps/api/core";
import { showView } from "../areas";
import type { CamsetCopy } from "../bindings/CamsetCopy";
import { card, make, showBusy, showDone, showError, statusLine } from "../dom";
import { registerDragDrop, setFileDrop } from "../drop";
import { tr, trFill } from "../i18n";
import { CAMSET_SAVED_EVENT, camsetAutoRead, currentCameraModel, setCamsetAutoRead } from "../nav";
import { load, selectFiles, verifyFiles, working } from "./library/actions";
import { importedAny, relocate, runImport, showFolder } from "./library/import";
import { makeLayout, placeDetail } from "./library/layout";
import { filters, type LibraryPage } from "./library/state";
import { draw } from "./library/table";
import { GROUP_KEY, POLL_MS, SIDECAR_KEY, storedSort, type FileImport, type LibraryFolder } from "./library/types";

export { libraryKindsFor, pickFromLibrary } from "./library/picker";

/**
 * Open the library on files just saved, by their absolute paths: the first
 * selected with its detail open and the note field focused, so a word about
 * why it was made goes with it at once; several are ticked as well.
 */
export function openInLibrary(paths: string[]): void {
  filters.presetFiles = paths;
  filters.presetSearch = "";
  showView("files");
}

/** A button for a result that went into the library: opens it there, see [`openInLibrary`]. */
export function openInLibraryButton(paths: string[]): HTMLButtonElement {
  const button = make("button", { i18n: "btn-open-in-library" });
  button.title = tr("open-in-library-hint");
  button.addEventListener("click", () => openInLibrary(paths));
  return button;
}

const OFFER_CLASS = "open-in-library-row";

/**
 * Put the button behind `after` (a status line), replacing one an earlier
 * result left there; only when the files lie in the library, since a dump or
 * a backup can also go to a folder of the user's own.
 */
export async function offerInLibrary(after: HTMLElement, paths: string[]): Promise<void> {
  const old = after.nextElementSibling;
  if (old?.classList.contains(OFFER_CLASS)) old.remove();
  const folder = await invoke<LibraryFolder>("library_folder").catch(() => null);
  const norm = (path: string): string => path.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const root = folder?.path ? `${norm(folder.path)}/` : null;
  if (!root || paths.length === 0 || !paths.every((p) => norm(p).startsWith(root))) return;
  after.after(make("div", { className: `row ${OFFER_CLASS}` }, openInLibraryButton(paths)));
}

/** Select the files another page asked for, once the list is there; `focus` puts the cursor into the note. */
function applyPresetFiles(page: LibraryPage, focus = true): void {
  const wanted = filters.presetFiles;
  filters.presetFiles = null;
  if (wanted) selectFiles(page, wanted, focus);
}

export function viewLibrary(host: HTMLElement): void {
  if (filters.presetFiles) {
    filters.currentTag = null;
    filters.currentCategory = null;
    filters.currentPlatform = null;
    filters.onlyChanged = false;
    filters.onlyMine = false;
  }
  const status = statusLine();
  const folderPath = make("code");
  const chooseFolder = make("button", { i18n: "btn-library-choose-folder" });
  const defaultFolder = make("button", { i18n: "btn-library-default-folder", hidden: true });
  const reload = make("button", { i18n: "btn-library-refresh" });
  const importButton = make("button", { className: "primary", i18n: "btn-library-import" });
  const importFolder = make("button", { i18n: "btn-library-import-folder" });
  const chips = make("div", { className: "library-chips" });
  const search = make("input", { type: "search", className: "path-input" });
  search.placeholder = tr("library-search");
  search.dataset.i18nPlaceholder = "library-search";
  if (filters.presetSearch !== null) {
    search.value = filters.presetSearch;
    filters.presetSearch = null;
  }
  const tableHost = make("div", { className: "library-table-host" });
  const detail = make("div", { className: "library-detail" });
  const findDuplicates = make("button", { i18n: "btn-library-duplicates" });
  const verifyAll = make("button", { i18n: "btn-library-verify-all" });
  const groupBy = make("input", { type: "checkbox", checked: localStorage.getItem(GROUP_KEY) === "1" });
  const changedOnly = make("input", { type: "checkbox", checked: filters.onlyChanged });
  const mineOnly = make("input", { type: "checkbox", checked: filters.onlyMine });
  const categoryChips = make("div", { className: "library-chips library-tag-chips", hidden: true });
  const platformChips = make("div", { className: "library-chips library-tag-chips", hidden: true });
  const sidecar = make("input", { type: "checkbox", checked: localStorage.getItem(SIDECAR_KEY) !== "0" });
  const tagChips = make("div", { className: "library-chips library-tag-chips" });
  const keep = make("input", { type: "number", min: "1", max: "99", value: "3", className: "cmp-number" });
  keep.setAttribute("aria-label", tr("library-cleanup-keep"));
  const cleanupButton = make("button", { i18n: "btn-library-cleanup" });
  const cleanupRow = make(
    "div",
    { className: "row library-cleanup", hidden: true },
    make("span", { className: "field-label", i18n: "library-cleanup-keep" }),
    keep,
    cleanupButton,
  );
  const bulkBar = make("div", { className: "row library-bulk", hidden: true });
  const readCamera = make("button", { i18n: "btn-camset-read-camera" });
  const autoRead = make("input", { type: "checkbox", checked: camsetAutoRead() });
  const camsetRow = make(
    "div",
    { className: "library-cleanup", hidden: true },
    make(
      "div",
      { className: "row" },
      readCamera,
      make("label", { className: "row library-toggle" }, autoRead, make("span", { i18n: "camset-auto-read" })),
    ),
    make("p", { className: "hint", i18n: "camset-read-camera-hint" }),
  );
  const page: LibraryPage = {
    status,
    folderPath,
    chooseFolder,
    defaultFolder,
    reload,
    importButton,
    importFolder,
    chips,
    search,
    tableHost,
    detail,
    verifyAll,
    groupBy,
    mineOnly,
    categoryChips,
    platformChips,
    sidecar,
    tagChips,
    cleanupRow,
    camsetRow,
    bulkBar,
    layout: makeLayout(detail, () => placeDetail(page)),
    view: null,
    selected: null,
    sort: storedSort(),
    fingerprint: null,
    busy: false,
    shownModel: currentCameraModel(),
    refocus: false,
    protectAsked: false,
    checked: new Set<string>(),
    duplicateIds: new Set<string>(),
  };
  const { checked } = page;
  const { layoutSwitch, handle, savedWidth } = page.layout;

  verifyAll.addEventListener("click", () => void verifyFiles(page, []));

  readCamera.addEventListener("click", () =>
    void working(page, async () => {
      showBusy(status, tr("camset-reading-camera"));
      const copy = await invoke<CamsetCopy | null>("camset_read_camera", { quiet: false });
      page.busy = false;
      await load(page);
      if (copy) {
        // The file is there to be described: selected, its note field ready.
        filters.presetFiles = [copy.path];
        applyPresetFiles(page);
        showDone(status, trFill(copy.unchanged ? "lut-copy-unchanged" : "camset-read-done", { path: copy.path }));
      }
    }),
  );
  autoRead.addEventListener("change", () => setCamsetAutoRead(autoRead.checked));
  const onCamsetSaved = (event: Event): void => {
    if (!host.isConnected) {
      window.removeEventListener(CAMSET_SAVED_EVENT, onCamsetSaved);
      return;
    }
    const { note, path } = (event as CustomEvent<{ note: string; path: string }>).detail;
    // Said at once; reading the list can take a while in a large library and
    // shows its progress in the same line, so the note is repeated afterwards.
    showDone(status, note);
    void working(page, async () => {
      page.busy = false;
      await load(page);
      // Selected, but the cursor stays where the user is typing.
      filters.presetFiles = [path];
      applyPresetFiles(page, false);
      showDone(status, note);
    });
  };
  window.addEventListener(CAMSET_SAVED_EVENT, onCamsetSaved);

  cleanupButton.addEventListener("click", () =>
    void working(page, async () => {
      const ids = await invoke<string[]>("library_cleanup", { keep: Math.max(1, keep.valueAsNumber || 3) });
      checked.clear();
      for (const id of ids) checked.add(id);
      showDone(status, ids.length === 0 ? tr("library-cleanup-nothing") : trFill("library-cleanup-found", { count: ids.length }));
      draw(page);
    }),
  );
  groupBy.addEventListener("change", () => {
    localStorage.setItem(GROUP_KEY, groupBy.checked ? "1" : "0");
    draw(page);
  });
  changedOnly.addEventListener("change", () => {
    filters.onlyChanged = changedOnly.checked;
    draw(page);
  });
  sidecar.addEventListener("change", () => localStorage.setItem(SIDECAR_KEY, sidecar.checked ? "1" : "0"));

  findDuplicates.addEventListener("click", async () => {
    findDuplicates.disabled = true;
    showBusy(status, tr("library-duplicates-searching"));
    try {
      const groups = await invoke<string[][]>("library_duplicates");
      page.duplicateIds = new Set(groups.flat());
      checked.clear();
      // Every copy but the oldest of each group is ticked, ready to be deleted.
      for (const group of groups) for (const id of group.slice(1)) checked.add(id);
      showDone(
        status,
        groups.length === 0
          ? tr("library-no-duplicates")
          : trFill("library-duplicates-found", { groups: groups.length, count: checked.size }),
      );
      draw(page);
    } catch (e) {
      showError(status, e);
    } finally {
      findDuplicates.disabled = false;
    }
  });

  importFolder.addEventListener("click", async () => {
    try {
      const folder = await invoke<string | null>("compare_pick_folder");
      if (folder !== null) await runImport(page, folder);
    } catch (e) {
      showError(status, e);
    }
  });

  importButton.addEventListener("click", () =>
    void working(page, async () => {
      const result = await invoke<FileImport | null>("library_import");
      if (result) {
        page.busy = false;
        await importedAny(page, { file: result, folder: null });
      }
    }),
  );

  chooseFolder.addEventListener("click", () => void relocate(page, true));
  defaultFolder.addEventListener("click", () => void relocate(page, false));
  reload.addEventListener("click", () => {
    showBusy(status, tr("library-loading"));
    void load(page);
  });
  search.addEventListener("input", () => draw(page));

  // A file or folder dropped anywhere on this page is imported.
  setFileDrop({
    suffixes: [""],
    accept: (path) => void runImport(page, path),
  });
  const zone = make(
    "div",
    { className: "row library-folder" },
    make("span", { className: "field-label", i18n: "library-folder-label" }),
    folderPath,
    chooseFolder,
    defaultFolder,
  );
  void registerDragDrop(zone);

  const toggle = (input: HTMLInputElement, key: string): HTMLElement =>
    make("label", { className: "row library-toggle" }, input, make("span", { i18n: key }));

  mineOnly.addEventListener("change", () => {
    filters.onlyMine = mineOnly.checked;
    draw(page);
  });

  // Folder, import and help on one line; the explanations wait behind a click.
  const help = make(
    "details",
    { className: "library-help" },
    make("summary", { i18n: "library-help" }),
    make("p", { className: "hint", i18n: "library-import-hint" }),
    make("p", { className: "hint", i18n: "library-refresh-hint" }),
    make("p", { className: "hint", i18n: "library-keyboard-hint" }),
  );
  const listCard = card(
    chips,
    tagChips,
    categoryChips,
    platformChips,
    make("div", { className: "row library-list-tools" }, search, reload, findDuplicates, verifyAll, layoutSwitch),
    make(
      "div",
      { className: "row library-list-tools" },
      toggle(mineOnly, "library-only-mine"),
      toggle(groupBy, "library-group-by-model"),
      toggle(changedOnly, "library-only-changed"),
      toggle(sidecar, "library-sidecar-export"),
    ),
    cleanupRow,
    camsetRow,
    bulkBar,
    tableHost,
  );
  host.append(
    card(
      make("div", { className: "row library-top" }, importButton, importFolder, zone),
      help,
      status,
    ),
    make("div", { className: "library-split" }, listCard, handle, detail),
  );
  if (savedWidth > 0) handle.parentElement?.style.setProperty("--detail-width", `${savedWidth}px`);
  placeDetail(page);
  invoke<LibraryFolder>("library_folder").then((folder) => showFolder(page, folder)).catch(() => undefined);
  void load(page).then(() => applyPresetFiles(page));

  // Changes made outside the program show up by themselves: the folder is
  // looked at every few seconds while this page is on screen.
  const watch = window.setInterval(async () => {
    if (!host.isConnected) {
      window.clearInterval(watch);
      return;
    }
    if (page.busy || document.visibilityState !== "visible" || page.fingerprint === null) return;
    // A camera read since the last drawing changes what "for my camera" means.
    if (currentCameraModel() !== page.shownModel) draw(page);
    // Text being typed in the detail is not swept away by a redraw.
    if (detail.contains(document.activeElement) && document.activeElement !== document.body) return;
    const now = await invoke<string>("library_fingerprint").catch(() => null);
    if (now === null || now === page.fingerprint || page.busy) return;
    await load(page);
    showDone(status, tr("library-folder-changed"));
  }, POLL_MS);
}
