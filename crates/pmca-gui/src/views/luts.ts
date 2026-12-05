/**
 * LUTs on memory cards (library area): list what a card or folder holds, copy
 * LUTs into the library or a folder, delete them from the card, and write
 * LUTs from the library or from files into the card's import folder.
 *
 * The camera imports from that folder itself (MENU › Manage User LUTs ›
 * Import, where it asks for the card); it cannot hand its user LUTs back.
 */

import { invoke } from "@tauri-apps/api/core";
import type { CardLayout } from "../bindings/CardLayout";
import type { CardLut } from "../bindings/CardLut";
import type { LibraryFile } from "../bindings/LibraryFile";
import type { LutCopy } from "../bindings/LutCopy";
import type { LutListing } from "../bindings/LutListing";
import type { LutRef } from "../bindings/LutRef";
import {
  card,
  clearStatusState,
  make,
  showBusy,
  showDone,
  showError,
  showStatus,
  statusLine,
  withProgressTarget,
} from "../dom";
import { tr, trFill } from "../i18n";
import { askRisk, riskAction } from "../risk";
import { sizeText, sonyText } from "./library/format";
import type { Cards, LibraryView } from "./library/types";
import { foldSection } from "./sources";

/** Folders the user picked in this session, offered next to the cards. */
const pickedFolders: string[] = [];

export function viewLuts(host: HTMLElement): void {
  const status = statusLine();
  const place = make("select", { className: "field-select", id: "lut-place" });
  const refresh = make("button", { i18n: "btn-library-refresh" });
  const chooseFolder = make("button", { i18n: "btn-lut-choose-folder" });
  const switchMode = make("button", { i18n: "btn-card-switch", hidden: true });
  const layoutInfo = make("p", { className: "hint" });
  const layoutChoice = make("div", { className: "row", hidden: true });
  const sd = make("input", { type: "radio", name: "lut-layout", value: "sd" });
  const cfexpress = make("input", { type: "radio", name: "lut-layout", value: "cfexpress" });
  layoutChoice.append(
    make("span", { i18n: "lut-layout-ask" }),
    make("label", { className: "row" }, sd, make("span", { textContent: "SD" })),
    make("label", { className: "row" }, cfexpress, make("span", { textContent: "CFexpress Type A" })),
  );

  const selectAll = make("input", { type: "checkbox" });
  const tbody = make("tbody");
  const table = make(
    "table",
    { className: "store-table lut-table", hidden: true },
    make(
      "thead",
      {},
      make(
        "tr",
        {},
        make("th", { scope: "col" }, make("label", {}, selectAll, make("span", { className: "visually-hidden", i18n: "lut-select-all" }))),
        ...["lut-col-name", "library-field-lut", "library-field-input", "lut-col-folder", "library-field-sony", "library-col-size"].map(
          (key) => make("th", { scope: "col", i18n: key }),
        ),
      ),
    ),
    tbody,
  );
  const empty = make("p", { className: "hint", i18n: "lut-none", hidden: true });
  const listActions = make("div", { className: "row", hidden: true });
  const limitHint = make("p", { className: "warning", hidden: true });
  const toLibrary = make("button", { className: "primary", i18n: "btn-lut-to-library" });
  const toFolder = make("button", { i18n: "btn-lut-to-folder" });
  const remove = make("button", { i18n: "btn-lut-delete" });
  const result = make("div");

  // Writing: LUTs from the library, ticked, and files picked from disk.
  const librarySection = foldSection("lut-library-heading");
  const libraryList = make("div", { className: "plugin-list" });
  librarySection.body.append(libraryList);
  const pickFiles = make("button", { i18n: "btn-lut-pick-files" });
  const pickedList = make("div", { className: "plugin-list" });
  const overwrite = make("input", { type: "checkbox" });
  const write = make("button", { className: "primary", i18n: "btn-lut-write" });
  const writeStatus = statusLine();
  const writeResult = make("div");

  let listing: LutListing | null = null;
  let rows: { lut: CardLut; check: HTMLInputElement }[] = [];
  const libraryChecks = new Map<string, { file: LibraryFile; check: HTMLInputElement }>();
  const pickedFiles: string[] = [];
  let busy = false;

  const chosenLayout = (): CardLayout | null => {
    if (!listing) return null;
    if (listing.layout) return listing.layout;
    if (sd.checked) return "sd";
    if (cfexpress.checked) return "cfexpress";
    return null;
  };

  const selected = (): LutRef[] =>
    rows.filter((row) => row.check.checked).map((row) => ({ folder: row.lut.folder, name: row.lut.name }));

  const update = (): void => {
    const count = selected().length;
    for (const button of [toLibrary, toFolder, remove]) button.disabled = busy || count === 0;
    selectAll.checked = count > 0 && count === rows.length;
    selectAll.indeterminate = count > 0 && count < rows.length;
    const sources = pickedFiles.length + [...libraryChecks.values()].filter((v) => v.check.checked).length;
    const target = listing !== null && (!listing.card || chosenLayout() !== null);
    write.disabled = busy || sources === 0 || !target;
    for (const control of [place, refresh, chooseFolder, pickFiles, selectAll]) control.disabled = busy;
  };
  selectAll.addEventListener("change", () => {
    for (const row of rows) row.check.checked = selectAll.checked;
    update();
  });
  for (const radio of [sd, cfexpress]) radio.addEventListener("change", update);

  const work = async (task: () => Promise<void>): Promise<void> => {
    busy = true;
    update();
    try {
      await task();
    } catch (e) {
      showError(status, e);
    } finally {
      busy = false;
      update();
    }
  };

  /** The places: cards in the camera first, then other cards, then folders picked. */
  const fillPlaces = async (keep?: string): Promise<void> => {
    const found = await invoke<Cards>("card_list");
    const previous = keep ?? place.value;
    place.replaceChildren();
    for (const c of found.cards) {
      const where = c.inCamera
        ? c.slot
          ? trFill("card-in-camera-slot", { slot: c.slot })
          : tr("card-in-camera")
        : tr("card-elsewhere");
      place.append(make("option", { value: c.root, textContent: `${where}: ${c.label || c.root} (${c.root})` }));
    }
    for (const folder of pickedFolders) place.append(make("option", { value: folder, textContent: folder }));
    if ([...place.options].some((o) => o.value === previous)) place.value = previous;
    const connected = (await invoke<string>("camera_presence").catch(() => "none")) === "connected";
    switchMode.hidden = found.cards.some((c) => c.inCamera) || found.cameraWithoutCard || !connected;
    if (place.options.length === 0) {
      showStatus(status, tr(found.cameraWithoutCard ? "card-camera-empty" : "lut-no-place"));
    }
  };

  const describeLayout = (): void => {
    if (!listing) return;
    layoutChoice.hidden = !(listing.card && listing.layout === null);
    if (!listing.card) {
      layoutInfo.textContent = tr("lut-plain-folder");
    } else if (listing.layout) {
      layoutInfo.textContent = trFill("lut-layout-found", {
        layout: listing.layout === "sd" ? "SD" : "CFexpress Type A",
        folder: listing.layout === "sd" ? "PRIVATE/SONY/PRO/LUT" : "SONY/PRO/LUT",
      });
    } else {
      layoutInfo.textContent = "";
    }
  };

  const load = async (): Promise<void> => {
    const root = place.value;
    listing = null;
    rows = [];
    tbody.replaceChildren();
    table.hidden = true;
    empty.hidden = true;
    listActions.hidden = true;
    limitHint.hidden = true;
    if (!root) {
      update();
      return;
    }
    showBusy(status, tr("lut-reading"));
    listing = await invoke<LutListing>("lut_list", { root });
    clearStatusState(status);
    status.textContent = "";
    describeLayout();
    rows = listing.files.map((lut) => {
      const check = make("input", { type: "checkbox" });
      check.addEventListener("change", update);
      const name = make("th", { scope: "row" }, make("div", { textContent: lut.name }));
      if (lut.title && lut.title !== lut.name) name.append(make("div", { className: "hint", textContent: lut.title }));
      const sony = make("td", { textContent: sonyText(lut.issues) });
      if (lut.issues.length > 0) sony.className = "warning";
      tbody.append(
        make(
          "tr",
          {},
          make("td", {}, check),
          name,
          make("td", { textContent: lut.lut }),
          make("td", { textContent: lut.input ?? "–" }),
          make("td", { i18n: `lut-folder-${lut.folder}` }),
          sony,
          make("td", { textContent: sizeText(lut.size) }),
        ),
      );
      return { lut, check };
    });
    table.hidden = rows.length === 0;
    empty.hidden = rows.length > 0;
    listActions.hidden = rows.length === 0;
    const unlisted = listing.files.filter((f) => f.issues.includes("not-listed")).length;
    limitHint.hidden = unlisted === 0;
    limitHint.textContent = unlisted > 0 ? trFill("lut-not-listed-count", { count: String(unlisted) }) : "";
    update();
  };

  const loadLibrary = async (): Promise<void> => {
    const view = await invoke<LibraryView>("library_list").catch(() => null);
    const luts = view?.listing.files.filter((f) => f.kind === "lut") ?? [];
    const ticked = new Set([...libraryChecks.entries()].filter(([, v]) => v.check.checked).map(([id]) => id));
    libraryChecks.clear();
    libraryList.replaceChildren();
    for (const file of luts.sort((a, b) => a.name.localeCompare(b.name))) {
      const check = make("input", { type: "checkbox" });
      check.checked = ticked.has(file.id);
      check.addEventListener("change", update);
      const all = file.meta.sony && file.meta.sony !== "ok" ? file.meta.sony.split(",") : [];
      // Written to a card, such a name is changed to one the camera lists.
      const renamed = all.some((id) => id === "name-characters" || id === "name-too-long");
      const issues = all.filter((id) => id !== "name-characters" && id !== "name-too-long");
      const head = make(
        "label",
        { className: "row" },
        check,
        make("strong", { textContent: file.name }),
        make("span", { className: "hint", textContent: [file.meta.lut, file.meta.input, sizeText(file.size)].filter(Boolean).join(" · ") }),
      );
      if (issues.length > 0) head.append(make("span", { className: "badge warning", textContent: sonyText(issues) }));
      if (renamed) head.append(make("span", { className: "hint", i18n: "lut-renamed-on-card" }));
      libraryList.append(make("div", { className: "plugin-row" }, head));
      libraryChecks.set(file.id, { file, check });
    }
    librarySection.setCount(luts.length);
    if (luts.length > 0) librarySection.element.hidden = false;
    update();
  };

  const drawPicked = (): void => {
    pickedList.replaceChildren(
      ...pickedFiles.map((path, index) => {
        const drop = make("button", { i18n: "btn-remove" });
        drop.addEventListener("click", () => {
          pickedFiles.splice(index, 1);
          drawPicked();
          update();
        });
        return make("div", { className: "plugin-row" }, make("div", { className: "row" }, make("span", { className: "lut-path", textContent: path }), drop));
      }),
    );
  };

  const copiesView = (copies: LutCopy[]): HTMLElement =>
    make(
      "ul",
      { className: "lut-copies" },
      ...copies.map((copy) =>
        make(
          "li",
          {},
          make("span", {
            textContent: copy.unchanged
              ? trFill("lut-copy-unchanged", { path: copy.path })
              : copy.renamedFrom
                ? trFill("lut-copy-renamed", { path: copy.path, original: copy.renamedFrom })
                : trFill("lut-copy-done", { path: copy.path }),
          }),
          copy.issues.length > 0
            ? make("span", { className: "warning", textContent: ` — ${trFill("lut-sony-issues", { issues: sonyText(copy.issues) })}` })
            : "",
        ),
      ),
    );

  place.addEventListener("change", () => void work(load));
  refresh.addEventListener("click", () =>
    void work(async () => {
      await fillPlaces();
      await load();
      await loadLibrary();
    }),
  );
  chooseFolder.addEventListener("click", () =>
    void work(async () => {
      const folder = await invoke<string | null>("lut_pick_folder");
      if (!folder) return;
      if (!pickedFolders.includes(folder)) pickedFolders.push(folder);
      await fillPlaces(folder);
      await load();
    }),
  );
  switchMode.addEventListener("click", () =>
    void work(async () => {
      showBusy(status, tr("card-switching"));
      await withProgressTarget(status, () => invoke("switch_camera_mode"));
      for (let attempt = 0; attempt < 10; attempt++) {
        await new Promise((resolve) => setTimeout(resolve, 1000));
        await fillPlaces();
        if (place.options.length > 0) break;
      }
      await load();
    }),
  );

  toLibrary.addEventListener("click", () =>
    void work(async () => {
      result.replaceChildren();
      showBusy(status, tr("lut-copying"));
      const copies = await invoke<LutCopy[]>("lut_backup", { root: place.value, picks: selected(), folder: null });
      showDone(status, trFill("lut-saved-library", { count: copies.length }));
      result.append(copiesView(copies));
      await loadLibrary();
    }),
  );
  toFolder.addEventListener("click", () =>
    void work(async () => {
      result.replaceChildren();
      const folder = await invoke<string | null>("lut_pick_folder");
      if (!folder) return;
      showBusy(status, tr("lut-copying"));
      const copies = await invoke<LutCopy[]>("lut_backup", { root: place.value, picks: selected(), folder });
      showDone(status, trFill("lut-saved-folder", { count: copies.length }));
      result.append(copiesView(copies));
    }),
  );
  remove.addEventListener("click", () =>
    void work(async () => {
      const picks = selected();
      const question = {
        message: trFill("lut-delete-confirm", { count: picks.length, names: picks.map((p) => p.name).join(", ") }),
        ok: tr("btn-lut-delete"),
      };
      if (!(await askRisk("lut-delete", question))) return;
      const count = await invoke<number>("lut_delete", { root: place.value, picks });
      showDone(status, trFill("lut-deleted", { count }));
      await load();
    }),
  );

  pickFiles.addEventListener("click", () =>
    void work(async () => {
      const files = await invoke<string[] | null>("lut_pick_files");
      for (const file of files ?? []) if (!pickedFiles.includes(file)) pickedFiles.push(file);
      drawPicked();
    }),
  );

  const runWrite = async (overwriteNow: boolean): Promise<void> => {
    const ids = [...libraryChecks.entries()].filter(([, v]) => v.check.checked).map(([id]) => id);
    const layout = listing?.card ? chosenLayout() : null;
    try {
      const copies = await withProgressTarget(writeStatus, () =>
        invoke<LutCopy[]>("lut_write", { root: place.value, layout, files: pickedFiles, ids, overwrite: overwriteNow }),
      );
      showDone(writeStatus, trFill("lut-written", { count: copies.length }));
      writeResult.replaceChildren(copiesView(copies));
      if (layout) writeResult.append(make("p", { className: "notice-block", i18n: "lut-import-steps" }));
      await load();
    } catch (e) {
      showError(writeStatus, e);
    }
  };
  write.addEventListener("click", () =>
    void work(async () => {
      writeResult.replaceChildren();
      const layout = listing?.card ? chosenLayout() : null;
      const folder = layout === "sd" ? "PRIVATE/SONY/PRO/LUT" : layout === "cfexpress" ? "SONY/PRO/LUT" : "";
      const count = pickedFiles.length + [...libraryChecks.values()].filter((v) => v.check.checked).length;
      const question = {
        message: `${trFill("lut-write-confirm", { count, place: place.options[place.selectedIndex]?.textContent ?? place.value, folder: folder || place.value })}\n\n${tr("lut-write-warning")}`,
        ok: tr("btn-lut-write"),
      };
      if (!(await askRisk("lut-write", question))) return;
      showBusy(writeStatus, tr("lut-writing-start"));
      await runWrite(overwrite.checked);
    }),
  );

  listActions.append(riskAction("lut-backup", toLibrary), toFolder, riskAction("lut-delete", remove));
  host.append(
    card(
      make("h2", { i18n: "lut-heading" }),
      make("p", { i18n: "lut-intro" }),
      make("label", { className: "field-label", htmlFor: "lut-place", i18n: "lut-place" }),
      make("div", { className: "row" }, place, riskAction("lut-list", refresh), chooseFolder, riskAction("mass-storage", switchMode)),
      layoutInfo,
      layoutChoice,
      status,
      empty,
      limitHint,
      make("div", { className: "store-list" }, table),
      listActions,
      result,
    ),
    card(
      make("h2", { i18n: "lut-write-heading" }),
      make("p", { className: "hint", i18n: "lut-write-intro" }),
      librarySection.element,
      make("div", { className: "row" }, pickFiles),
      pickedList,
      make("label", { className: "row" }, overwrite, make("span", { i18n: "lut-overwrite" })),
      make("div", { className: "row" }, riskAction("lut-write", write)),
      writeStatus,
      writeResult,
    ),
  );

  update();
  void work(async () => {
    await fillPlaces();
    await load();
    await loadLibrary();
  });
}
