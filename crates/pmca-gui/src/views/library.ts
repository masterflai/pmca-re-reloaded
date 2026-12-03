/** The library page and the "From the library…" picker. */

import { invoke } from "@tauri-apps/api/core";
import type { LibraryFile } from "../bindings/LibraryFile";
import type { LibraryKind } from "../bindings/LibraryKind";
import type { LibraryListing } from "../bindings/LibraryListing";
import type { LibraryRelocated } from "../bindings/LibraryRelocated";
import type { LibraryTab } from "../bindings/LibraryTab";
import { card, clearStatusState, confirmed, make, showBusy, showDone, showError, showNotice, statusLine, withProgressTarget } from "../dom";
import { presetFilePicker, registerDragDrop, setFileDrop } from "../drop";
import { showView } from "../areas";
import { currentLocale, errorText, tr, trFill } from "../i18n";
import { currentCameraModel } from "../nav";
import { askRisk, riskAction } from "../risk";
import { openCompareNext } from "./analysis";
import { presetCompareImages } from "./compare";

/** What `library_list` answers: the files and the columns of each group. */
interface LibraryView {
  listing: LibraryListing;
  columns: Record<LibraryTab, string[]>;
}

interface LibraryFolder {
  path: string | null;
  chosen: boolean;
}

/** The folder in use after a change, and what was carried into it. */
interface LibraryMoved {
  folder: LibraryFolder;
  relocated: LibraryRelocated;
}

type Transfer = "move" | "copy" | "leave";

/** Ask what becomes of the `count` files when the library folder changes; `null` cancels. */
function askTransfer(count: number): Promise<Transfer | null> {
  return new Promise((resolve) => {
    const buttons = make("div", { className: "row" });
    const dialog = make(
      "dialog",
      { className: "consent-dialog library-dialog" },
      make("h2", { i18n: "library-relocate-heading" }),
      make("p", { textContent: trFill("library-relocate-question", { count }) }),
      make("ul", {},
        make("li", { i18n: "library-relocate-move-hint" }),
        make("li", { i18n: "library-relocate-copy-hint" }),
        make("li", { i18n: "library-relocate-leave-hint" }),
      ),
      buttons,
    );
    const finish = (choice: Transfer | null): void => {
      dialog.close();
      dialog.remove();
      resolve(choice);
    };
    for (const [choice, key] of [
      ["move", "btn-library-relocate-move"],
      ["copy", "btn-library-relocate-copy"],
      ["leave", "btn-library-relocate-leave"],
    ] as const) {
      const button = make("button", { i18n: key });
      button.addEventListener("click", () => finish(choice));
      buttons.append(button);
    }
    const cancel = make("button", { i18n: "btn-cancel" });
    cancel.addEventListener("click", () => finish(null));
    buttons.append(cancel);
    dialog.addEventListener("cancel", (e) => {
      e.preventDefault();
      finish(null);
    });
    (document.querySelector(".content") ?? document.body).append(dialog);
    dialog.showModal();
    cancel.focus();
  });
}

/** What importing one file did; `file` is null when its `.sha256` disagreed. */
interface FileImport {
  file: LibraryFile | null;
  sidecar: "none" | "match" | "mismatch";
  source: string;
}

/** What a dropped or picked path brought in: one file, or a folder's counts. */
interface Imported {
  file: FileImport | null;
  folder: { imported: number; skipped: number; verified: number; mismatched: string[] } | null;
}

interface VerifyReport {
  checked: number;
  changed: number;
  damaged: number;
  unreadable: number;
}

const TABS: LibraryTab[] = ["firmware", "camset", "backup", "apps", "memory", "logs", "keys", "documents", "other"];

/** The labels offered for documents; mirrors `CATEGORIES` in `pmca-app`. */
const CATEGORIES = ["general", "manual", "service-manual", "changelog"];

/** The kinds worth protecting from the start; mirrors `protected_kind` in `pmca-app`. */
const PROTECTED_KINDS: LibraryKind[] = ["firmware", "updater", "backup"];

/** The filter chosen last, kept while the program runs. */
let currentTab: LibraryTab | "all" = "all";

/** The document label the documents tab is narrowed to, if any. */
let currentCategory: string | null = null;

/** Show only files for the connected camera. */
let onlyMine = false;

/** The platform the firmware tab is narrowed to, if any. */
let currentPlatform: string | null = null;

/** A memory card the computer sees; mirrors `pmca_app::card::Card`. */
interface Card {
  root: string;
  label: string;
  inCamera: boolean;
  slot: number | null;
  free: number | null;
  total: number | null;
  readOnly: boolean;
  hasUpdateFile: boolean;
}

interface Cards {
  cards: Card[];
  cameraWithoutCard: boolean;
}

/** The platform this window runs on, in the terms of the firmware list. */
function thisPlatform(): "windows" | "macos" | "linux" {
  const agent = navigator.userAgent;
  if (agent.includes("Windows")) return "windows";
  if (agent.includes("Mac")) return "macos";
  return "linux";
}

/** An update the camera installs from a memory card. */
function isCardUpdate(file: LibraryFile): boolean {
  return file.kind === "firmware" && file.meta.container === "UFU";
}

/** The tag the list is narrowed to, if any. */
let currentTag: string | null = null;

/** Show only files whose content changed. */
let onlyChanged = false;

/** Sorting and grouping, kept across sessions. */
const SORT_KEY = "pmca.library.sort";
const GROUP_KEY = "pmca.library.group";
const SIDECAR_KEY = "pmca.library.sha256";
/** `right` or `below` once the user chose; absent means decided by the number of files. */
const PLACE_KEY = "pmca.library.detailPlace";
const WIDTH_KEY = "pmca.library.detailWidth";
/** Up to this many files the details go below the list unless the user chose otherwise. */
const FEW_FILES = 20;

interface Sort {
  column: string;
  descending: boolean;
}

function storedSort(): Sort {
  try {
    const parsed = JSON.parse(localStorage.getItem(SORT_KEY) ?? "null") as Sort | null;
    if (parsed && typeof parsed.column === "string") return parsed;
  } catch {
    // An unreadable value falls back to the default.
  }
  return { column: "path", descending: false };
}

/** How often the folder is looked at for changes made outside the program. */
const POLL_MS = 5000;

/** Where a file of a kind can be put to use: the page, its picker and the button text. */
const USE_IN: Partial<Record<LibraryKind, { view: string; picker: string; label: string }>> = {
  backup: { view: "backup", picker: "backup", label: "btn-library-use-backup" },
  firmware: { view: "firmware", picker: "firmware", label: "btn-library-use-firmware" },
  apk: { view: "install-file", picker: "apk", label: "btn-library-use-apk" },
};

function sizeText(size: number): string {
  const units: [number, string][] = [
    [1 << 30, "GiB"],
    [1 << 20, "MiB"],
    [1 << 10, "KiB"],
  ];
  for (const [unit, name] of units) {
    if (size >= unit) return `${(size / unit).toFixed(1)} ${name}`;
  }
  return `${size} B`;
}

function metaValue(file: LibraryFile, field: string): string | null {
  return (file.meta as Record<string, string | null>)[field] ?? null;
}

/** The first two details the file's group shows, for the "All" view. */
function details(file: LibraryFile, columns: Record<LibraryTab, string[]>): string {
  return (columns[file.tab] ?? [])
    .map((field) => metaValue(file, field))
    .filter((v): v is string => v !== null)
    .slice(0, 2)
    .join(" · ");
}

function kindLabel(kind: LibraryKind): HTMLElement {
  return make("span", { i18n: `library-kind-${kind}` });
}

/** The models a file names: its own words, or those of the official file it is. */
function modelsOf(file: LibraryFile): string[] {
  if (file.known) return file.known.models;
  return file.meta.model ? file.meta.model.split(", ") : [];
}

/** Whether a file is for the camera that is connected now. */
function forCamera(file: LibraryFile, model: string | null): boolean {
  return model !== null && modelsOf(file).some((m) => m.toLowerCase() === model.toLowerCase());
}

/** A time as the computer's clock shows it, in the window's language. */
function localTime(iso: string | null | undefined): string {
  if (!iso) return "–";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return new Intl.DateTimeFormat(currentLocale, { dateStyle: "medium", timeStyle: "short" }).format(date);
}

/** A document's label in words: an offered one translated, the user's own as written. */
function categoryText(category: string): string {
  return CATEGORIES.includes(category) ? tr(`library-category-${category}`) : category;
}

function categoryOf(file: LibraryFile): string | null {
  return file.category ?? file.suggestedCategory ?? null;
}

/** Only what deviates is marked; "official", "newest" and "for my camera" are words. */
function stateMarks(file: LibraryFile, model: string | null): HTMLElement {
  const marks = make("span", { className: "library-state" });
  const mark = (className: string, key: string, symbol: string): void => {
    const span = make("span", { className: `library-mark ${className}`, textContent: symbol, title: tr(key) });
    span.dataset.i18nTitle = key;
    span.setAttribute("role", "img");
    span.setAttribute("aria-label", tr(key));
    marks.append(span);
  };
  const badge = (className: string, key: string): void => {
    marks.append(make("span", { className: `library-badge ${className}`, i18n: key }));
  };
  if (file.integrity === "changed") mark("warn", "library-state-changed", "≠");
  else if (file.integrity === "new") mark("info", "library-state-new", "+");
  if (file.format === "damaged") mark("bad", "library-state-damaged", "✕");
  if (file.protected) mark("info", "library-state-protected", "⛉");
  if (file.note) mark("info", "library-field-note", "✎");
  if (file.known) badge("ok", file.known.step ? "library-badge-step" : "library-badge-official");
  if (file.newest) badge("ok", "library-badge-newest");
  if (file.twins.length > 0 && !(file.known && file.known.models.length > 1)) badge("warn", "library-duplicate");
  if (forCamera(file, model)) badge("accent", "library-badge-mine");
  // Only while the bytes are still the ones read from the camera.
  if (file.origin === "camera" && file.integrity === "unchanged") {
    const span = make("span", {
      className: "library-badge ok",
      i18n: "library-badge-from-camera",
      title: tr("library-badge-from-camera-hint"),
    });
    span.dataset.i18nTitle = "library-badge-from-camera-hint";
    marks.append(span);
  }
  return marks;
}

/** A value to sort by for a column. */
function sortValue(file: LibraryFile, column: string): string | number {
  switch (column) {
    case "path":
      return file.name.toLowerCase();
    case "kind":
      return file.kind;
    case "size":
      return file.size;
    case "modified":
      return file.modified ?? "";
    case "id":
      return file.id;
    case "state":
      return `${file.integrity === "changed" ? 0 : 1}${file.format === "damaged" ? 0 : 1}${file.newest ? 0 : 1}${file.known ? 0 : 1}`;
    case "category":
      return categoryText(categoryOf(file) ?? "").toLowerCase();
    default:
      return (metaValue(file, column) ?? "").toLowerCase();
  }
}

export function viewLibrary(host: HTMLElement): void {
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
  const tableHost = make("div", { className: "library-table-host" });
  const detail = make("div", { className: "library-detail" });
  const findDuplicates = make("button", { i18n: "btn-library-duplicates" });
  const verifyAll = make("button", { i18n: "btn-library-verify-all" });
  const groupBy = make("input", { type: "checkbox", checked: localStorage.getItem(GROUP_KEY) === "1" });
  const changedOnly = make("input", { type: "checkbox", checked: onlyChanged });
  const mineOnly = make("input", { type: "checkbox", checked: onlyMine });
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
  let view: LibraryView | null = null;
  let selected: string | null = null;
  let sort = storedSort();
  /** The folder's state the list was drawn from, to notice outside changes. */
  let fingerprint: string | null = null;
  /** Set while an action runs, so the folder watch does not redraw under it. */
  let busy = false;
  /** The camera model the list was drawn for. */
  let shownModel: string | null = currentCameraModel();
  /** Put the keyboard focus back on the selected row after the next drawing. */
  let refocus = false;
  /** Asked once per library folder whether to protect files that came in unprotected. */
  let protectAsked = false;
  /** Files ticked for a batch action. */
  const checked = new Set<string>();
  /** Ids found to have the same content as another file. */
  let duplicateIds = new Set<string>();

  const showFolder = (folder: LibraryFolder): void => {
    folderPath.textContent = folder.path ?? "";
    defaultFolder.hidden = !folder.chosen;
  };

  const load = async (): Promise<void> => {
    try {
      // New or changed files are read whole first; that can take a while and shows its progress.
      view = await withProgressTarget(status, () => invoke<LibraryView>("library_list"));
      if (status.dataset.state === "busy" && !busy) {
        clearStatusState(status);
        status.textContent = "";
      }
      fingerprint = await invoke<string>("library_fingerprint").catch(() => null);
      if (view.listing.indexReset) showNotice(status, tr("library-index-reset"));
      const ids = new Set(view.listing.files.map((f) => f.id));
      if (selected && !ids.has(selected)) selected = null;
      for (const id of [...checked]) if (!ids.has(id)) checked.delete(id);
      duplicateIds = new Set([...duplicateIds].filter((id) => ids.has(id)));
      placeDetail();
      draw();
      void offerProtection();
    } catch (e) {
      showError(status, e);
    }
  };

  /** Offer once to protect firmware and backups that came in before protection was on. */
  const offerProtection = async (): Promise<void> => {
    if (protectAsked || !view) return;
    protectAsked = true;
    const key = `pmca.library.protect-asked:${view.listing.root}`;
    if (localStorage.getItem(key) === "1") return;
    const open = view.listing.files.filter((f) => PROTECTED_KINDS.includes(f.kind) && !f.protected);
    if (open.length === 0 || !(await invoke<boolean>("library_auto_protect").catch(() => false))) return;
    localStorage.setItem(key, "1");
    if (!(await confirmed(trFill("library-protect-existing", { count: open.length }), tr("btn-library-protect")))) return;
    await working(async () => {
      const count = await invoke<number>("library_protect", { ids: open.map((f) => f.id), on: true });
      showDone(status, trFill("library-protected-many", { count }));
      await load();
    });
  };

  const draw = (): void => {
    if (!view) return;
    const files = view.listing.files;
    chips.replaceChildren(
      ...(["all", ...TABS] as const).map((tab) => {
        const inTab = tab === "all" ? files : files.filter((f) => f.tab === tab);
        const bytes = inTab.reduce((sum, f) => sum + f.size, 0);
        const chip = make(
          "button",
          { className: tab === currentTab ? "library-chip active" : "library-chip" },
          make("span", { i18n: `library-tab-${tab}` }),
          ` ${inTab.length}`,
          ...(inTab.length > 0 ? [make("span", { className: "library-chip-size", textContent: ` · ${sizeText(bytes)}` })] : []),
        );
        chip.setAttribute("aria-pressed", String(tab === currentTab));
        chip.addEventListener("click", () => {
          currentTab = tab;
          draw();
        });
        return chip;
      }),
    );
    const tags = [...new Set(files.flatMap((f) => f.tags))].sort((a, b) => a.localeCompare(b));
    if (currentTag !== null && !tags.includes(currentTag)) currentTag = null;
    tagChips.hidden = tags.length === 0;
    tagChips.replaceChildren(
      make("span", { className: "field-label", i18n: "library-tags-filter" }),
      ...tags.map((tag) => {
        const chip = make("button", {
          className: tag === currentTag ? "library-chip active" : "library-chip",
          textContent: tag,
        });
        chip.setAttribute("aria-pressed", String(tag === currentTag));
        chip.addEventListener("click", () => {
          currentTag = currentTag === tag ? null : tag;
          draw();
        });
        return chip;
      }),
    );
    cleanupRow.hidden = currentTab !== "backup";
    if (currentTab !== "firmware") currentPlatform = null;
    platformChips.hidden = currentTab !== "firmware";
    platformChips.replaceChildren(
      make("span", { className: "field-label", i18n: "library-field-platform" }),
      ...["windows", "macos", "card"].map((platform) => {
        const count = files.filter((f) => f.tab === "firmware" && (f.known?.platform ?? f.meta.platform) === platform).length;
        const chip = make("button", {
          className: platform === currentPlatform ? "library-chip active" : "library-chip",
          textContent: `${tr(`library-platform-${platform}`)} ${count}`,
        });
        chip.setAttribute("aria-pressed", String(platform === currentPlatform));
        chip.addEventListener("click", () => {
          currentPlatform = currentPlatform === platform ? null : platform;
          draw();
        });
        return chip;
      }),
    );
    const documents = files.filter((f) => f.kind === "document");
    const categories = [...new Set([...CATEGORIES, ...documents.map((f) => categoryOf(f) ?? "")])].filter((c) => c !== "");
    if (currentTab !== "documents") currentCategory = null;
    categoryChips.hidden = currentTab !== "documents";
    categoryChips.replaceChildren(
      make("span", { className: "field-label", i18n: "library-field-category" }),
      ...categories.map((category) => {
        const count = documents.filter((f) => categoryOf(f) === category).length;
        const chip = make("button", {
          className: category === currentCategory ? "library-chip active" : "library-chip",
          textContent: `${categoryText(category)} ${count}`,
        });
        chip.setAttribute("aria-pressed", String(category === currentCategory));
        chip.addEventListener("click", () => {
          currentCategory = currentCategory === category ? null : category;
          draw();
        });
        return chip;
      }),
    );
    const model = currentCameraModel();
    shownModel = model;
    mineOnly.disabled = model === null;
    mineOnly.parentElement?.setAttribute("title", model === null ? tr("library-mine-none") : trFill("library-mine-hint", { model }));
    const text = search.value.trim().toLowerCase();
    const shown = files.filter(
      (f) =>
        (currentTab === "all" || f.tab === currentTab) &&
        (currentTag === null || f.tags.includes(currentTag)) &&
        (currentCategory === null || categoryOf(f) === currentCategory) &&
        (currentPlatform === null || (f.known?.platform ?? f.meta.platform) === currentPlatform) &&
        (!onlyChanged || f.integrity === "changed" || f.format === "damaged") &&
        (!onlyMine || forCamera(f, model)) &&
        (text === "" ||
          f.name.toLowerCase().includes(text) ||
          f.path.toLowerCase().includes(text) ||
          f.id.includes(text) ||
          (f.note ?? "").toLowerCase().includes(text) ||
          f.tags.some((t) => t.toLowerCase().includes(text))),
    );
    const direction = sort.descending ? -1 : 1;
    shown.sort((a, b) => {
      const x = sortValue(a, sort.column);
      const y = sortValue(b, sort.column);
      const order = typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y));
      return order * direction || a.path.localeCompare(b.path);
    });
    const extra = currentTab === "all" ? [] : (view.columns[currentTab] ?? []);
    const all = make("input", { type: "checkbox" });
    all.setAttribute("aria-label", tr("library-select-all"));
    all.checked = shown.length > 0 && shown.every((f) => checked.has(f.id));
    all.indeterminate = !all.checked && shown.some((f) => checked.has(f.id));
    all.addEventListener("change", () => {
      for (const f of shown) {
        if (all.checked) checked.add(f.id);
        else checked.delete(f.id);
      }
      draw();
    });
    /** A column heading that sorts by its column when clicked. */
    const sortable = (column: string, key: string): HTMLElement => {
      const th = make("th", { scope: "col" });
      const button = make("button", { className: "library-sort", i18n: key });
      const active = sort.column === column;
      th.setAttribute("aria-sort", active ? (sort.descending ? "descending" : "ascending") : "none");
      if (active) button.dataset.arrow = sort.descending ? "▼" : "▲";
      button.addEventListener("click", () => {
        sort = { column, descending: active ? !sort.descending : false };
        localStorage.setItem(SORT_KEY, JSON.stringify(sort));
        draw();
      });
      th.append(button);
      return th;
    };
    const head = make(
      "tr",
      {},
      make("th", { scope: "col", className: "check" }, all),
      sortable("kind", "library-col-kind"),
      sortable("path", "library-col-name"),
      sortable("state", "library-col-state"),
      ...(currentTab === "documents" ? [sortable("category", "library-field-category")] : []),
      ...extra.map((field) => sortable(field, `library-field-${field}`)),
      ...(currentTab === "all" ? [make("th", { scope: "col", i18n: "library-col-details" })] : []),
      sortable("size", "library-col-size"),
      sortable("modified", "library-col-modified"),
    );
    const columnCount = 6 + extra.length + (currentTab === "all" || currentTab === "documents" ? 1 : 0);
    const body = make("tbody");
    /** Arrow keys move through the rows, Space ticks, Delete deletes. */
    const onKey = (event: KeyboardEvent, file: LibraryFile, index: number): void => {
      const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
      if (step !== 0) {
        event.preventDefault();
        const next = shown[Math.min(shown.length - 1, Math.max(0, index + step))];
        selected = next.id;
        refocus = true;
        draw();
      } else if (event.key === " ") {
        event.preventDefault();
        if (checked.has(file.id)) checked.delete(file.id);
        else checked.add(file.id);
        refocus = true;
        draw();
      } else if (event.key === "Enter") {
        selected = file.id;
        refocus = true;
        draw();
      } else if (event.key === "Delete") {
        event.preventDefault();
        const ids = checked.size > 0 ? [...checked] : [file.id];
        void deleteFiles(ids);
      }
    };
    const row = (file: LibraryFile, index: number): HTMLElement => {
      const tick = make("input", { type: "checkbox", checked: checked.has(file.id) });
      tick.setAttribute("aria-label", file.name);
      tick.addEventListener("click", (event) => event.stopPropagation());
      tick.addEventListener("change", () => {
        if (tick.checked) checked.add(file.id);
        else checked.delete(file.id);
        draw();
      });
      const name = make("td", { textContent: file.name, title: file.path });
      if (duplicateIds.has(file.id)) {
        name.append(" ", make("span", { className: "library-dup", i18n: "library-duplicate" }));
      }
      for (const tag of file.tags) name.append(" ", make("span", { className: "library-tag", textContent: tag }));
      const classes = [file.id === selected ? "selected" : "", forCamera(file, model) ? "mine" : ""].join(" ").trim();
      const tr_ = make(
        "tr",
        { className: classes, tabIndex: 0 },
        make("td", { className: "check" }, tick),
        make("td", { className: "nowrap" }, kindLabel(file.kind)),
        name,
        make("td", {}, stateMarks(file, model)),
        ...(currentTab === "documents" ? [make("td", { textContent: categoryText(categoryOf(file) ?? "") })] : []),
        ...extra.map((field) => make("td", { textContent: metaValue(file, field) ?? "–" })),
        ...(currentTab === "all"
          ? [make("td", { textContent: details(file, view!.columns) || "–" })]
          : []),
        make("td", { className: "num", textContent: sizeText(file.size) }),
        make("td", { className: "date", textContent: localTime(file.modified) }),
      );
      tr_.dataset.id = file.id;
      const pick = (): void => {
        selected = file.id;
        draw();
      };
      tr_.addEventListener("click", pick);
      tr_.addEventListener("keydown", (event) => onKey(event, file, index));
      return tr_;
    };
    if (groupBy.checked) {
      const groups = new Map<string, LibraryFile[]>();
      for (const file of shown) {
        const key = modelsOf(file).join(", ");
        groups.set(key, [...(groups.get(key) ?? []), file]);
      }
      const keys = [...groups.keys()].sort((a, b) => (a === "" ? 1 : b === "" ? -1 : a.localeCompare(b)));
      for (const key of keys) {
        const heading = make("th", { colSpan: columnCount, scope: "rowgroup" });
        if (key === "") heading.append(make("span", { i18n: "library-group-none" }));
        else heading.textContent = key;
        heading.append(` (${groups.get(key)!.length})`);
        body.append(make("tr", { className: "library-group" }, heading));
        for (const file of groups.get(key)!) body.append(row(file, shown.indexOf(file)));
      }
    } else {
      shown.forEach((file, index) => body.append(row(file, index)));
    }
    tableHost.replaceChildren(
      shown.length === 0
        ? make("p", { className: "hint", i18n: files.length === 0 ? "library-dialog-none" : "library-none-match" })
        : make("table", { className: "library-table" }, make("thead", {}, head), body),
    );
    if (currentTab === "keys") tableHost.prepend(make("p", { className: "hint", i18n: "library-keys-note" }));
    drawBulk();
    const file = files.find((f) => f.id === selected) ?? null;
    detail.replaceChildren(file ? detailCard(file) : make("p", { className: "hint", i18n: "library-select-hint" }));
    if (refocus) {
      refocus = false;
      const target = tableHost.querySelector<HTMLElement>(`tr[data-id="${selected ?? ""}"]`);
      target?.focus();
      target?.scrollIntoView({ block: "nearest" });
    }
  };

  /** Run an action with the page marked busy, so the folder watch waits. */
  const working = async (work: () => Promise<void>): Promise<void> => {
    busy = true;
    try {
      await work();
    } catch (e) {
      showError(status, e);
    } finally {
      busy = false;
    }
  };

  /** Ask before moving files to the recycle bin; protected ones are named. */
  const confirmDelete = (message: string, protectedCount: number): Promise<boolean> =>
    askRisk("library-delete", {
      message:
        protectedCount > 0
          ? `${message}\n\n${trFill("library-delete-protected", { count: protectedCount })}`
          : message,
      ok: tr("btn-library-delete"),
    });

  /**
   * Put a camera update on the memory card: the card in the connected camera
   * (slot 1), or, without one, a folder the user picks. A camera that is
   * connected but not as mass storage is offered the switch first.
   */
  const copyToCard = async (file: LibraryFile): Promise<void> => {
    let found = await invoke<Cards>("card_list");
    const pick = (cards: Cards): Card | null => {
      const inCamera = cards.cards.filter((c) => c.inCamera);
      return inCamera.length === 1 ? inCamera[0] : (inCamera.find((c) => c.slot === 1) ?? null);
    };
    let card = pick(found);
    if (card === null && !found.cameraWithoutCard && (await invoke<string>("camera_presence").catch(() => "none")) === "connected") {
      // A camera in MTP or app mode shows no card; mass storage does.
      if (await confirmed(tr("card-switch-ask"), tr("btn-card-switch"))) {
        await working(async () => {
          showBusy(status, tr("card-switching"));
          await withProgressTarget(status, () => invoke("switch_camera_mode"));
          for (let attempt = 0; attempt < 10 && card === null; attempt++) {
            await new Promise((resolve) => setTimeout(resolve, 1000));
            found = await invoke<Cards>("card_list");
            card = pick(found);
          }
          clearStatusState(status);
          status.textContent = "";
        });
      }
    }
    if (card === null) {
      const key = found.cameraWithoutCard ? "card-camera-empty-ask" : "card-no-camera-ask";
      if (!(await confirmed(tr(key), tr("btn-card-choose-folder")))) return;
    } else {
      if (card.readOnly) {
        showError(status, tr("card-read-only"));
        return;
      }
      // An existing BODYDATA.DAT is replaced, so its space counts as free; the backend checks the rest.
      if (card.free !== null && !card.hasUpdateFile && card.free < file.size) {
        showError(status, trFill("card-too-small", { need: sizeText(file.size), free: sizeText(card.free) }));
        return;
      }
      const where = card.slot ? trFill("card-in-camera-slot", { slot: card.slot }) : tr("card-in-camera");
      const question = {
        message: `${trFill("card-confirm", {
          version: file.known?.version ?? file.meta.firmware ?? "?",
          model: modelsOf(file).join(", ") || "?",
          card: `${card.label} (${card.root})`,
          where,
        })}\n\n${tr("card-warning")}`,
        ok: tr("btn-card-write"),
      };
      if (!(await askRisk("card-write", question))) return;
    }
    const run = async (overwrite: boolean): Promise<void> => {
      showBusy(status, tr("card-writing-start"));
      try {
        const copy = await withProgressTarget(status, () =>
          invoke<{ path: string; verified: boolean; unchanged: boolean } | null>("library_copy_to_card", {
            id: file.id,
            card: card?.root ?? null,
            overwrite,
          }),
        );
        if (copy === null) {
          clearStatusState(status);
          status.textContent = "";
          return;
        }
        showDone(status, trFill(copy.unchanged ? "card-unchanged" : "card-written", { path: copy.path }));
        showNotice(status, tr("card-next-steps"));
      } catch (e) {
        if (errorText(e).includes(tr("card-file-exists")) && (await confirmed(tr("card-replace-ask"), tr("btn-card-replace")))) {
          await run(true);
          return;
        }
        showError(status, e);
      }
    };
    busy = true;
    try {
      await run(false);
    } finally {
      busy = false;
    }
  };

  /**
  /** Move files to the recycle bin after asking; from the list, the bar, the detail or the Delete key. */
  const deleteFiles = async (ids: string[]): Promise<void> => {
    if (!view || ids.length === 0) return;
    const files = view.listing.files.filter((f) => ids.includes(f.id));
    const protectedCount = files.filter((f) => f.protected).length;
    const message =
      files.length === 1
        ? trFill("library-delete-confirm", { name: files[0].name })
        : trFill("library-delete-many-confirm", { count: files.length });
    if (!(await confirmDelete(message, protectedCount))) return;
    await working(async () => {
      const count = await invoke<number>("library_delete_many", { ids, unprotect: protectedCount > 0 });
      showDone(status, trFill("library-deleted-many", { count }));
      for (const id of ids) checked.delete(id);
      if (selected !== null && ids.includes(selected)) selected = null;
      await load();
    });
  };

  /** The actions for the ticked files, shown while any are ticked. */
  const drawBulk = (): void => {
    bulkBar.hidden = checked.size === 0;
    if (bulkBar.hidden || !view) return;
    const ids = [...checked];
    const files = view.listing.files.filter((f) => checked.has(f.id));
    const exportAll = make("button", { i18n: "btn-library-export" });
    exportAll.addEventListener("click", () =>
      void working(async () => {
        const done = await invoke<{ exported: number; keysSkipped: number } | null>("library_export_many", {
          ids,
          sha256: sidecar.checked,
        });
        if (done) {
          showDone(status, trFill("library-exported-many", { count: done.exported, keys: done.keysSkipped }));
        }
      }),
    );
    const removeAll = make("button", { i18n: "btn-library-delete" });
    removeAll.addEventListener("click", () => void deleteFiles(ids));
    const protect = (on: boolean): HTMLElement => {
      const button = make("button", { i18n: on ? "btn-library-protect" : "btn-library-unprotect" });
      button.addEventListener("click", () =>
        void working(async () => {
          const count = await invoke<number>("library_protect", { ids, on });
          showDone(status, trFill(on ? "library-protected-many" : "library-unprotected-many", { count }));
          await load();
        }),
      );
      return button;
    };
    const verify = make("button", { i18n: "btn-library-verify" });
    verify.addEventListener("click", () => void verifyFiles(ids));
    const backups = files.filter((f) => f.kind === "backup");
    const compare = make("button", { i18n: "btn-library-compare", disabled: backups.length !== 2 || files.length !== 2 });
    compare.title = tr("library-compare-hint");
    compare.addEventListener("click", () =>
      void working(async () => {
        const paths = await Promise.all(ids.map((id) => invoke<string>("library_path", { id })));
        presetCompareImages(paths);
        openCompareNext();
        showView("analysis");
      }),
    );
    const clear = make("button", { i18n: "btn-library-clear-selection" });
    clear.addEventListener("click", () => {
      checked.clear();
      draw();
    });
    bulkBar.replaceChildren(
      make("strong", { textContent: trFill("library-selected-count", { count: ids.length }) }),
      exportAll,
      riskAction("library-delete", removeAll),
      files.some((f) => !f.protected) ? protect(true) : protect(false),
      verify,
      compare,
      clear,
    );
  };

  /** Read files again, every byte; all of them when `ids` is empty. */
  const verifyFiles = (ids: string[]): Promise<void> =>
    working(async () => {
      verifyAll.disabled = true;
      showBusy(status, tr("library-verify-start"));
      try {
        const report = await withProgressTarget(status, () => invoke<VerifyReport>("library_verify", { ids }));
        const message = trFill("library-verified", { ...report });
        if (report.changed > 0 || report.damaged > 0 || report.unreadable > 0) {
          showDone(status, message);
          showNotice(status, tr("library-verify-attention"));
        } else {
          showDone(status, message);
        }
        await load();
      } finally {
        verifyAll.disabled = false;
      }
    });
  verifyAll.addEventListener("click", () => void verifyFiles([]));

  cleanupButton.addEventListener("click", () =>
    void working(async () => {
      const ids = await invoke<string[]>("library_cleanup", { keep: Math.max(1, keep.valueAsNumber || 3) });
      checked.clear();
      for (const id of ids) checked.add(id);
      showDone(status, ids.length === 0 ? tr("library-cleanup-nothing") : trFill("library-cleanup-found", { count: ids.length }));
      draw();
    }),
  );
  groupBy.addEventListener("change", () => {
    localStorage.setItem(GROUP_KEY, groupBy.checked ? "1" : "0");
    draw();
  });
  changedOnly.addEventListener("change", () => {
    onlyChanged = changedOnly.checked;
    draw();
  });
  sidecar.addEventListener("change", () => localStorage.setItem(SIDECAR_KEY, sidecar.checked ? "1" : "0"));

  findDuplicates.addEventListener("click", async () => {
    findDuplicates.disabled = true;
    showBusy(status, tr("library-duplicates-searching"));
    try {
      const groups = await invoke<string[][]>("library_duplicates");
      duplicateIds = new Set(groups.flat());
      checked.clear();
      // Every copy but the oldest of each group is ticked, ready to be deleted.
      for (const group of groups) for (const id of group.slice(1)) checked.add(id);
      showDone(
        status,
        groups.length === 0
          ? tr("library-no-duplicates")
          : trFill("library-duplicates-found", { groups: groups.length, count: checked.size }),
      );
      draw();
    } catch (e) {
      showError(status, e);
    } finally {
      findDuplicates.disabled = false;
    }
  });

  /** Everything the file says about itself, and what can be done with it. */
  const detailCard = (file: LibraryFile): HTMLElement => {
    const pairs = make("dl", { className: "fields" });
    const add = (key: string, value: string | null | undefined): void => {
      if (value) pairs.append(make("dt", { i18n: key }), make("dd", { textContent: value }));
    };
    pairs.append(make("dt", { i18n: "library-col-kind" }), make("dd", {}, kindLabel(file.kind)));
    add("library-col-path", file.path);
    add("library-col-size", `${sizeText(file.size)} (${file.size} B)`);
    add("library-col-modified", localTime(file.modified));
    add("library-col-id", file.id);
    if (file.known) {
      const key = file.known.step ? "library-known-step" : "library-known";
      add("library-field-known", trFill(key, { version: file.known.version, models: file.known.models.join(", ") }));
      add("library-field-platform", tr(`library-platform-${file.known.platform}`));
      if (file.known.released) add("library-field-released", new Date(file.known.released).toLocaleDateString(currentLocale));
      if (file.newest) add("library-field-release", tr("library-newest"));
      else if (file.known.step) {
        const later = view?.listing.files.find(
          (f) => f.newest && f.known && f.known.models.some((m) => file.known!.models.includes(m)),
        );
        add("library-field-release", later?.known ? trFill("library-step-before", { version: later.known.version }) : tr("library-step"));
      }
    }
    if (file.integrity) add("library-col-state", tr(`library-state-${file.integrity}`));
    if (file.format && file.format !== "not-applicable") add("library-field-format-check", tr(`library-format-${file.format}`));
    if (file.unrecognised) add("library-field-unrecognised", tr(`library-unrecognised-${file.unrecognised}`));
    for (const field of Object.keys(file.meta)) {
      if (field === "sha256" || (field === "platform" && file.known)) continue;
      const value = metaValue(file, field);
      add(`library-field-${field}`, field === "platform" && value ? tr(`library-platform-${value}`) : value);
      if (field === "camera" && value) pairs.append(make("dd", { className: "hint fields-note", i18n: "library-camera-hint" }));
    }
    add("library-field-sha256", file.sha256);
    add("library-field-added", file.added ? localTime(file.added) : null);
    add("library-field-verified", file.verified ? localTime(file.verified) : null);
    if (file.protected) add("library-field-protection", tr("library-state-protected"));

    const others = (view?.listing.files ?? []).filter((f) => file.twins.includes(f.id));
    const sharedOfficially = file.known !== null && file.known.models.length > 1;
    const twinNotice =
      others.length === 0
        ? null
        : make(
            "p",
            { className: sharedOfficially ? "hint" : "notice-block" },
            trFill(sharedOfficially ? "library-twins-official" : "library-twins-warning", {
              names: others.map((f) => f.name).join(", "),
            }),
          );

    /** Text documents and the changelog of a firmware's model open in place. */
    const textOf = (id: string, summaryKey: string): HTMLElement => {
      const pre = make("pre", { className: "library-text" });
      const box = make("details", { className: "library-text-box" }, make("summary", { i18n: summaryKey }), pre);
      box.addEventListener("toggle", () => {
        if (!box.open || pre.textContent !== "") return;
        invoke<string>("library_document_text", { id })
          .then((text) => (pre.textContent = text))
          .catch((e) => showError(status, e));
      });
      return box;
    };
    const texts: HTMLElement[] = [];
    if (file.changelog) texts.push(textOf(file.changelog, "library-show-changelog"));
    if (file.kind === "document" && /\.(md|markdown|txt)$/i.test(file.name)) texts.push(textOf(file.id, "library-show-text"));

    const categoryRow = make("div", { className: "row library-tags" });
    if (file.kind === "document") {
      const setCategory = (category: string | null): void =>
        void working(async () => {
          await invoke<LibraryFile>("library_category", { id: file.id, category });
          await load();
        });
      for (const category of CATEGORIES) {
        const active = categoryOf(file) === category;
        const chip = make("button", {
          className: active ? "library-chip active" : "library-chip",
          textContent: categoryText(category),
        });
        chip.setAttribute("aria-pressed", String(active));
        chip.addEventListener("click", () => setCategory(category));
        categoryRow.append(chip);
      }
      const own = make("input", { type: "text", className: "path-input library-tag-input", maxLength: 32 });
      own.placeholder = tr("library-category-own");
      own.dataset.i18nPlaceholder = "library-category-own";
      own.setAttribute("aria-label", tr("library-category-own"));
      if (file.category && !CATEGORIES.includes(file.category)) own.value = file.category;
      own.addEventListener("keydown", (event) => {
        if (event.key === "Enter" && own.value.trim() !== "") setCategory(own.value.trim());
      });
      categoryRow.append(own);
      if (file.category === null && file.suggestedCategory) {
        categoryRow.append(
          make("span", { className: "hint", textContent: trFill("library-category-suggested", { label: categoryText(file.suggestedCategory) }) }),
        );
      }
    }

    const exportButton = make("button", { i18n: "btn-library-export", disabled: file.kind === "keyfile" });
    exportButton.addEventListener("click", () =>
      void working(async () => {
        const written = await invoke<string | null>("library_export", { id: file.id, sha256: sidecar.checked });
        if (written !== null) showDone(status, trFill("library-exported", { path: written }));
      }),
    );
    const copyPath = make("button", { i18n: "btn-library-copy-path" });
    copyPath.addEventListener("click", () =>
      void working(async () => {
        await navigator.clipboard.writeText(await invoke<string>("library_path", { id: file.id }));
        showDone(status, tr("library-copied"));
      }),
    );
    const reveal = make("button", { i18n: "btn-library-reveal" });
    reveal.addEventListener("click", () => void working(() => invoke("library_reveal", { id: file.id })));
    const remove = make("button", { i18n: "btn-library-delete" });
    remove.addEventListener("click", () => void deleteFiles([file.id]));
    const protect = make("button", { i18n: file.protected ? "btn-library-unprotect" : "btn-library-protect" });
    protect.addEventListener("click", () =>
      void working(async () => {
        await invoke<number>("library_protect", { ids: [file.id], on: !file.protected });
        showDone(status, trFill(file.protected ? "library-unprotected-many" : "library-protected-many", { count: 1 }));
        await load();
      }),
    );
    const verify = make("button", { i18n: "btn-library-verify" });
    verify.addEventListener("click", () => void verifyFiles([file.id]));

    const changed = file.integrity === "changed";
    const acceptButton = make("button", { i18n: "btn-library-accept" });
    acceptButton.addEventListener("click", async () => {
      const question = { message: trFill("library-accept-confirm", { name: file.name }), ok: tr("btn-library-accept") };
      if (!(await askRisk("library-accept", question))) return;
      await working(async () => {
        await invoke<LibraryFile>("library_accept", { id: file.id });
        showDone(status, trFill("library-accepted", { name: file.name }));
        await load();
      });
    });

    const newName = make("input", { type: "text", className: "path-input", value: file.name, disabled: file.protected });
    newName.setAttribute("aria-label", tr("library-rename-label"));
    const rename = make("button", { i18n: "btn-library-rename", disabled: file.protected });
    if (file.protected) rename.title = tr("library-protected-hint");
    const doRename = async (): Promise<void> => {
      const name = newName.value.trim();
      if (name === "" || name === file.name) return;
      const ext = (n: string): string => n.slice(n.lastIndexOf(".") + 1).toLowerCase();
      if (ext(name) !== ext(file.name) && !(await confirmed(tr("library-rename-extension"), tr("btn-library-rename")))) {
        return;
      }
      await working(async () => {
        const renamed = await invoke<LibraryFile>("library_rename", { id: file.id, name });
        showDone(status, trFill("library-renamed", { path: renamed.path, id: renamed.id }));
        selected = renamed.id;
        await load();
      });
    };
    rename.addEventListener("click", () => void doRename());
    newName.addEventListener("keydown", (event) => {
      if (event.key === "Enter") void doRename();
    });

    const note = make("textarea", { className: "library-note", value: file.note ?? "", rows: 3, maxLength: 2000 });
    note.placeholder = tr("library-note-placeholder");
    note.dataset.i18nPlaceholder = "library-note-placeholder";
    note.setAttribute("aria-label", tr("library-field-note"));
    const saveNote = make("button", { i18n: "btn-library-note-save" });
    saveNote.addEventListener("click", () =>
      void working(async () => {
        const text = note.value.trim();
        await invoke<LibraryFile>("library_note", { id: file.id, note: text === "" ? null : text });
        showDone(status, tr(text === "" ? "library-note-cleared" : "library-note-saved"));
        await load();
      }),
    );

    const tagList = make("div", { className: "row library-tags" });
    for (const tag of file.tags) {
      const drop = make("button", { className: "link-button", textContent: "×" });
      drop.setAttribute("aria-label", trFill("library-tag-remove", { tag }));
      drop.addEventListener("click", () =>
        void working(async () => {
          await invoke<LibraryFile>("library_tag", { id: file.id, tag, add: false });
          await load();
        }),
      );
      tagList.append(make("span", { className: "library-tag" }, tag, " ", drop));
    }
    const newTag = make("input", { type: "text", className: "path-input library-tag-input", maxLength: 32 });
    newTag.placeholder = tr("library-tag-add");
    newTag.dataset.i18nPlaceholder = "library-tag-add";
    newTag.setAttribute("aria-label", tr("library-tag-add"));
    const addTag = make("button", { i18n: "btn-library-tag-add" });
    const doAddTag = (): void => {
      const tag = newTag.value.trim();
      if (tag === "") return;
      void working(async () => {
        await invoke<LibraryFile>("library_tag", { id: file.id, tag, add: true });
        await load();
      });
    };
    addTag.addEventListener("click", doAddTag);
    newTag.addEventListener("keydown", (event) => {
      if (event.key === "Enter") doAddTag();
    });

    const target = isCardUpdate(file) ? undefined : USE_IN[file.kind];
    const useIn = target ? make("button", { className: "primary", i18n: target.label }) : null;
    useIn?.addEventListener("click", () =>
      void working(async () => {
        presetFilePicker(target!.picker, await invoke<string>("library_path", { id: file.id }));
        showView(target!.view);
      }),
    );
    const toCard = isCardUpdate(file) ? make("button", { className: "primary", i18n: "btn-card-write" }) : null;
    toCard?.addEventListener("click", () => void copyToCard(file));

    // What the update changes, in this project's words, and where Sony describes it.
    const changes: HTMLElement[] = [];
    if (file.known) {
      const notes = file.known.notes.filter((n) => n.code !== "not-stated");
      const list = make(
        "ul",
        { className: "library-notes" },
        ...(notes.length === 0
          ? [make("li", { i18n: "fw-note-not-stated" })]
          : notes.map((n) => make("li", { textContent: trFill(`fw-note-${n.code}`, { item: n.item ?? "" }) }))),
      );
      changes.push(make("h4", { i18n: "library-changes" }), list);
      if (file.known.platform !== "card" && file.known.platform !== thisPlatform()) {
        changes.push(
          make("p", { className: "hint", textContent: trFill("library-platform-other", { platform: tr(`library-platform-${file.known.platform}`) }) }),
        );
      }
      const page = file.known.page;
      if (page) {
        const copyLink = make("button", { i18n: "btn-library-sony-page" });
        copyLink.title = page;
        copyLink.addEventListener("click", () =>
          void working(async () => {
            await navigator.clipboard.writeText(page);
            showDone(status, tr("msg-url-copied-browser"));
          }),
        );
        changes.push(make("div", { className: "row" }, copyLink, make("span", { className: "hint", i18n: "library-sony-page-hint" })));
      }
    }

    return card(
      make("h3", { textContent: file.name }),
      ...(changed
        ? [
            make(
              "div",
              { className: "notice-block library-changed" },
              make("p", { i18n: "library-changed-hint" }),
              riskAction("library-accept", acceptButton),
            ),
          ]
        : []),
      ...(file.format === "damaged" ? [make("p", { className: "notice-block", i18n: "library-damaged-hint" })] : []),
      ...(twinNotice ? [twinNotice] : []),
      pairs,
      make(
        "div",
        { className: "row" },
        ...(useIn ? [useIn] : []),
        ...(toCard ? [riskAction("card-write", toCard)] : []),
        exportButton,
        reveal,
        copyPath,
        verify,
        protect,
        riskAction("library-delete", remove),
      ),
      ...changes,
      ...texts,
      ...(file.kind === "document" ? [make("h4", { i18n: "library-field-category" }), categoryRow] : []),
      make("h4", { i18n: "library-field-note" }),
      note,
      make("div", { className: "row" }, saveNote),
      make("h4", { i18n: "library-field-tags" }),
      tagList,
      make("div", { className: "row" }, newTag, addTag),
      make(
        "div",
        { className: "row library-rename" },
        make("label", { className: "field-label", i18n: "library-rename-label" }),
        newName,
        rename,
      ),
      make("p", { className: "hint", i18n: file.protected ? "library-protected-hint" : "library-rename-hint" }),
    );
  };

  const imported = (file: LibraryFile): void => {
    showDone(status, trFill("library-imported", { id: file.id, path: file.path, kind: tr(`library-kind-${file.kind}`) }));
    selected = file.id;
  };

  /** Take one file's outcome; a `.sha256` that disagrees is put to the user. */
  const importedFile = async (result: FileImport): Promise<void> => {
    const name = result.source.split(/[\\/]/).pop() ?? result.source;
    if (result.file === null) {
      const anyway = await confirmed(trFill("library-sidecar-ask", { name }), tr("btn-library-import-anyway"));
      if (!anyway) {
        showDone(status, trFill("library-sidecar-not-imported", { name }));
        return;
      }
      const again = await invoke<Imported>("library_import_path", { path: result.source, force: true });
      if (again.file?.file) imported(again.file.file);
      showNotice(status, trFill("library-sidecar-mismatch", { name }));
      return;
    }
    imported(result.file);
    if (result.sidecar === "match") showNotice(status, trFill("library-sidecar-match", { name }));
  };

  const importedAny = async (result: Imported): Promise<void> => {
    if (result.file) await importedFile(result.file);
    if (result.folder) {
      showDone(
        status,
        trFill("library-imported-folder", { count: result.folder.imported, skipped: result.folder.skipped }),
      );
      const lines: string[] = [];
      if (result.folder.verified > 0) lines.push(trFill("library-sidecar-verified", { count: result.folder.verified }));
      for (const name of result.folder.mismatched) lines.push(trFill("library-sidecar-mismatch", { name }));
      if (lines.length > 0) showNotice(status, lines.join("\n"));
    }
    await load();
  };

  importFolder.addEventListener("click", async () => {
    try {
      const folder = await invoke<string | null>("compare_pick_folder");
      if (folder !== null) await runImport(folder);
    } catch (e) {
      showError(status, e);
    }
  });

  /**
   * Import a dropped or chosen path while the page shows that it is busy.
   *
   * The list refreshes itself afterwards; nothing else has to be pressed.
   */
  const runImport = async (path: string): Promise<void> => {
    const controls = [importButton, importFolder, reload, chooseFolder, defaultFolder];
    for (const control of controls) control.disabled = true;
    busy = true;
    showBusy(status, tr("library-importing-start"));
    try {
      const result = await withProgressTarget(status, () => invoke<Imported>("library_import_path", { path }));
      busy = false;
      await importedAny(result);
    } catch (e) {
      showError(status, e);
    } finally {
      busy = false;
      for (const control of controls) control.disabled = false;
    }
  };

  importButton.addEventListener("click", () =>
    void working(async () => {
      const result = await invoke<FileImport | null>("library_import");
      if (result) {
        busy = false;
        await importedAny({ file: result, folder: null });
      }
    }),
  );
  /** Move to another folder (`choose`) or back to the default one, asking first what becomes of the files. */
  const relocate = async (choose: boolean): Promise<void> => {
    const count = await invoke<number>("library_file_count").catch(() => 0);
    const transfer = count === 0 ? "leave" : await askTransfer(count);
    if (transfer === null) return;
    await working(async () => {
      showBusy(status, tr("msg-working"));
      const moved = await withProgressTarget(status, () =>
        choose
          ? invoke<LibraryMoved | null>("library_choose_folder", { transfer })
          : invoke<LibraryMoved>("library_reset_folder", { transfer }),
      );
      if (moved === null) {
        clearStatusState(status);
        status.textContent = "";
        return;
      }
      showFolder(moved.folder);
      busy = false;
      await load();
      const { files, renamed } = moved.relocated;
      showDone(
        status,
        transfer === "leave"
          ? tr("library-relocated-leave")
          : trFill(transfer === "move" ? "library-relocated-move" : "library-relocated-copy", { files, renamed }),
      );
    });
  };
  chooseFolder.addEventListener("click", () => void relocate(true));
  defaultFolder.addEventListener("click", () => void relocate(false));
  reload.addEventListener("click", () => {
    clearStatusState(status);
    status.textContent = "";
    void load();
  });
  search.addEventListener("input", draw);

  // A file or folder dropped anywhere on this page is imported.
  setFileDrop({
    suffixes: [""],
    accept: (path) => void runImport(path),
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

  // Details beside the list or below it: the user's choice once made, else by the number of files.
  const layoutSwitch = make("div", { className: "library-layout" });
  layoutSwitch.setAttribute("role", "group");
  layoutSwitch.dataset.i18nTitle = "library-detail-layout";
  layoutSwitch.title = tr("library-detail-layout");
  const layoutButtons = (
    [
      ["auto", "library-detail-auto", '<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M5.5 11 8 5l2.5 6M6.4 9h3.2"/>'],
      ["right", "library-detail-beside", '<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M9.5 2.5v11"/>'],
      ["below", "library-detail-below", '<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M1.5 9h13"/>'],
    ] as const
  ).map(([place, key, shape]) => {
    const button = make("button", { className: "library-layout-button" });
    button.dataset.place = place;
    button.dataset.i18nTitle = key;
    button.title = tr(key);
    // Fixed markup from this file, never user data.
    button.innerHTML = `<svg viewBox="0 0 16 16" aria-hidden="true">${shape}</svg>`;
    button.addEventListener("click", () => {
      if (place === "auto") localStorage.removeItem(PLACE_KEY);
      else localStorage.setItem(PLACE_KEY, place);
      placeDetail();
    });
    layoutSwitch.append(button);
    return button;
  });
  const handle = make("div", { className: "library-split-handle" });
  handle.setAttribute("role", "separator");
  handle.setAttribute("aria-orientation", "vertical");
  handle.dataset.i18nTitle = "library-detail-resize";
  handle.title = tr("library-detail-resize");
  const placeDetail = (): void => {
    const chosen = localStorage.getItem(PLACE_KEY);
    const right = chosen ? chosen === "right" : (view?.listing.files.length ?? 0) > FEW_FILES;
    for (const button of layoutButtons) {
      const on = button.dataset.place === (chosen ?? "auto");
      button.classList.toggle("active", on);
      button.setAttribute("aria-pressed", String(on));
    }
    // Under "auto", the layout it picked is marked too, more quietly.
    layoutButtons[1].classList.toggle("implied", !chosen && right);
    layoutButtons[2].classList.toggle("implied", !chosen && !right);
    handle.parentElement?.classList.toggle("below", !right);
  };
  const savedWidth = Number(localStorage.getItem(WIDTH_KEY));
  const setWidth = (px: number): void => {
    const split = handle.parentElement;
    if (!split) return;
    const max = Math.max(260, Math.min(split.clientWidth * 0.7, split.clientWidth - 480));
    const width = Math.round(Math.min(max, Math.max(260, px)));
    split.style.setProperty("--detail-width", `${width}px`);
    localStorage.setItem(WIDTH_KEY, String(width));
  };
  handle.addEventListener("pointerdown", (down) => {
    const split = handle.parentElement;
    if (!split) return;
    down.preventDefault();
    handle.setPointerCapture(down.pointerId);
    const right = split.getBoundingClientRect().right;
    const move = (e: PointerEvent): void => setWidth(right - e.clientX);
    const up = (): void => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  });
  handle.addEventListener("dblclick", () => {
    localStorage.removeItem(WIDTH_KEY);
    handle.parentElement?.style.removeProperty("--detail-width");
  });
  handle.tabIndex = 0;
  handle.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    setWidth(detail.getBoundingClientRect().width + (e.key === "ArrowLeft" ? 24 : -24));
  });
  mineOnly.addEventListener("change", () => {
    onlyMine = mineOnly.checked;
    draw();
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
  placeDetail();
  invoke<LibraryFolder>("library_folder").then(showFolder).catch(() => undefined);
  void load();

  // Changes made outside the program show up by themselves: the folder is
  // looked at every few seconds while this page is on screen.
  const watch = window.setInterval(async () => {
    if (!host.isConnected) {
      window.clearInterval(watch);
      return;
    }
    if (busy || document.visibilityState !== "visible" || fingerprint === null) return;
    // A camera read since the last drawing changes what "for my camera" means.
    if (currentCameraModel() !== shownModel) draw();
    // Text being typed in the detail is not swept away by a redraw.
    if (detail.contains(document.activeElement) && document.activeElement !== document.body) return;
    const now = await invoke<string>("library_fingerprint").catch(() => null);
    if (now === null || now === fingerprint || busy) return;
    await load();
    showDone(status, tr("library-folder-changed"));
  }, POLL_MS);
}

/** Library kinds a file picker of `kind` accepts; empty when the library has none to offer. */
export function libraryKindsFor(kind: string): LibraryKind[] {
  const map: Record<string, LibraryKind[]> = {
    apk: ["apk"],
    firmware: ["firmware"],
    backup: ["backup"],
    dump: ["backup"],
    "usage-log": ["usagelog"],
    spk: ["spk"],
  };
  return map[kind] ?? [];
}

/**
 * Choose a library file of the given kinds; its absolute path, or `null`.
 *
 * Files that name the connected camera's model come first; files that name
 * another model are greyed out with the reason. Only what a file itself
 * names is compared.
 */
export function pickFromLibrary(
  kinds: LibraryKind[],
  options: { current?: string; browseKind?: string | undefined } = {},
): Promise<string | null> {
  return new Promise((resolve) => {
    const list = make("div", { className: "library-pick" });
    const cancel = make("button", { i18n: "btn-cancel" });
    const buttons = make("div", { className: "row" });
    const dialog = make(
      "dialog",
      { className: "consent-dialog library-dialog" },
      make("h2", { i18n: "library-dialog-heading" }),
      list,
      buttons,
    );
    const finish = (path: string | null): void => {
      dialog.close();
      dialog.remove();
      resolve(path);
    };
    // The way out when the library holds nothing else that fits.
    if (options.browseKind) {
      const browse = make("button", { i18n: "btn-browse" });
      browse.addEventListener("click", async () => {
        const path = await invoke<string | null>("pick_file", { kind: options.browseKind }).catch(() => null);
        if (path !== null) finish(path);
      });
      buttons.append(browse);
    }
    buttons.append(cancel);
    cancel.addEventListener("click", () => finish(null));
    dialog.addEventListener("cancel", (e) => {
      e.preventDefault();
      finish(null);
    });
    const norm = (p: string): string => p.replace(/[\\/]+/g, "/").toLowerCase();
    const current = options.current ? norm(options.current) : "";

    const model = currentCameraModel();
    invoke<LibraryView>("library_list")
      .then((view) => {
        const files = view.listing.files.filter((f) => kinds.includes(f.kind));
        const isCurrent = (f: LibraryFile): boolean =>
          current !== "" && norm(`${view.listing.root}/${f.path}`) === current;
        const other = (f: LibraryFile): boolean => {
          const models = modelsOf(f);
          return model !== null && models.length > 0 && !models.some((m) => m.toLowerCase() === model.toLowerCase());
        };
        files.sort((a, b) => Number(other(a)) - Number(other(b)));
        if (files.length === 0) list.append(make("p", { className: "hint", i18n: "library-dialog-none" }));
        else if (files.every(isCurrent)) list.append(make("p", { className: "hint", i18n: "library-dialog-only-current" }));
        for (const file of files) {
          const chosen = isCurrent(file);
          const use = make("button", { i18n: chosen ? "library-dialog-current" : "btn-library-use" });
          use.disabled = chosen;
          use.addEventListener("click", async () => {
            try {
              finish(await invoke<string>("library_path", { id: file.id }));
            } catch {
              finish(null);
            }
          });
          const row = make(
            "div",
            { className: other(file) ? "library-pick-row muted" : "library-pick-row" },
            make("span", { className: "library-pick-name", textContent: file.path }),
            make("span", { className: "hint", textContent: details(file, view.columns) }),
            use,
          );
          if (other(file)) {
            row.append(
              make("span", { className: "hint", textContent: trFill("library-other-model", { model: file.meta.model ?? "" }) }),
            );
          }
          list.append(row);
        }
      })
      .catch(() => list.append(make("p", { className: "hint", i18n: "library-dialog-none" })));

    (document.querySelector(".content") ?? document.body).append(dialog);
    dialog.showModal();
    cancel.focus();
  });
}
