/**
 * Memory card page, LUT section: list what a card or folder holds, copy LUTs
 * into the library or a folder, delete them from the card, and write LUTs
 * from the library or from files into the card's import folder.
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
import type { LutOrder } from "../bindings/LutOrder";
import type { LutRef } from "../bindings/LutRef";
import { card, clearStatusState, make, showBusy, showDone, showError, statusLine, withProgressTarget } from "../dom";
import { tr, trFill } from "../i18n";
import { askRisk, riskAction } from "../risk";
import type { CardPlace, CardSection } from "./card";
import { takeCardPreset } from "./card";
import { sizeText, sonyText } from "./library/format";
import { openInLibraryButton } from "./library";
import type { LibraryView } from "./library/types";
import { foldSection } from "./sources";

export function lutSection(place: CardPlace): CardSection {
  const status = statusLine();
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
  const toFront = make("button", { i18n: "btn-lut-order" });
  // Narrow both lists to the LUTs for one camera profile.
  const filter = make("select", { className: "field-select", id: "lut-filter" });
  for (const [value, key] of [["", "lut-filter-all"], ["S-Log3", ""], ["S-Log2", ""], ["HLG", ""], ["-", "lut-filter-none"]]) {
    filter.append(make("option", key ? { value, i18n: key } : { value, textContent: value }));
  }
  const fits = (input: string | null): boolean =>
    filter.value === "" || (filter.value === "-" ? input === null : input === filter.value);
  /** Show the library LUTs the profile filter and the search let through; ticked ones always stay. */
  function filterLibrary(): void {
    const words = librarySearch.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    let shown = 0;
    for (const { file, check } of libraryChecks.values()) {
      const entry = check.closest(".plugin-row") as HTMLElement | null;
      if (!entry) continue;
      const text = `${file.name} ${file.meta.title ?? ""} ${file.tags.join(" ")}`.toLowerCase();
      const visible = check.checked || (fits(file.meta.input) && words.every((w) => text.includes(w)));
      entry.hidden = !visible;
      if (visible) shown++;
    }
    const total = libraryChecks.size;
    libraryShown.textContent = shown < total ? trFill("lut-library-shown", { shown, total }) : "";
  }
  const result = make("div");

  // Writing: LUTs from the library, ticked, and files picked from disk.
  const librarySection = foldSection("lut-library-heading");
  const libraryList = make("div", { className: "plugin-list" });
  // Many LUTs: a search by name or title narrows the list, with the profile filter.
  const librarySearch = make("input", { type: "search", className: "path-input lut-library-search" });
  librarySearch.placeholder = tr("lut-library-search");
  librarySearch.dataset.i18nPlaceholder = "lut-library-search";
  librarySearch.setAttribute("aria-label", tr("lut-library-search"));
  const libraryShown = make("p", { className: "hint" });
  librarySection.body.append(librarySearch, libraryShown, libraryList);
  const pickFiles = make("button", { i18n: "btn-lut-pick-files" });
  const pickedList = make("div", { className: "plugin-list" });
  const overwrite = make("input", { type: "checkbox" });
  // The 33-point form made for the card is kept in the library too, unless unticked.
  const keepCopy = make("input", { type: "checkbox", checked: true });
  const write = make("button", { className: "primary", i18n: "btn-lut-write" });
  const writeStatus = statusLine();
  const writeResult = make("div");
  const libraryStatus = statusLine();

  let listing: LutListing | null = null;
  let rows: { lut: CardLut; check: HTMLInputElement; row: HTMLElement }[] = [];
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
    toFront.disabled = busy || !listing?.card || !rows.some((r) => r.check.checked && r.lut.folder === "import");
    selectAll.checked = count > 0 && count === rows.length;
    selectAll.indeterminate = count > 0 && count < rows.length;
    const sources = pickedFiles.length + [...libraryChecks.values()].filter((v) => v.check.checked).length;
    const target = listing !== null && (!listing.card || chosenLayout() !== null);
    write.disabled = busy || sources === 0 || !target;
    for (const control of [pickFiles, selectAll]) control.disabled = busy;
  };
  selectAll.addEventListener("change", () => {
    for (const row of rows) row.check.checked = selectAll.checked;
    update();
  });
  for (const radio of [sd, cfexpress]) radio.addEventListener("change", update);

  const work = async (task: () => Promise<void>): Promise<void> => {
    busy = true;
    place.lock(true);
    update();
    try {
      await task();
    } catch (e) {
      showError(status, e);
    } finally {
      busy = false;
      place.lock(false);
      update();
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
    const root = place.root();
    listing = null;
    rows = [];
    tbody.replaceChildren();
    table.hidden = true;
    empty.hidden = true;
    listActions.hidden = true;
    limitHint.hidden = true;
    layoutInfo.textContent = "";
    layoutChoice.hidden = true;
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
      const row = make(
          "tr",
          {},
          make("td", {}, check),
          name,
          make("td", { textContent: lut.lut }),
          make("td", { textContent: lut.input ?? "–" }),
          make("td", { i18n: `lut-folder-${lut.folder}` }),
          sony,
          make("td", { textContent: sizeText(lut.size) }),
        );
      row.hidden = !fits(lut.input);
      tbody.append(row);
      return { lut, check, row };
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
      // Written to a card, such a name is changed to one the camera lists and
      // such a grid interpolated to 33 points; a table without three
      // dimensions or incomplete is not written at all.
      const renamed = all.some((id) => id === "name-characters" || id === "name-too-long");
      const resampled = all.includes("grid");
      const unusable = all.some((id) => id === "not-3d" || id === "incomplete");
      const issues = all.filter((id) => !["name-characters", "name-too-long", "grid"].includes(id));
      const head = make(
        "label",
        { className: "row" },
        check,
        make("strong", { textContent: file.name }),
        make("span", { className: "hint", textContent: [file.meta.lut, file.meta.input, sizeText(file.size)].filter(Boolean).join(" · ") }),
      );
      if (issues.length > 0) head.append(make("span", { className: "badge warning", textContent: sonyText(issues) }));
      if (unusable) head.append(make("span", { className: "badge warning", i18n: "lut-not-written-on-card" }));
      else if (resampled) head.append(make("span", { className: "hint", i18n: "lut-resampled-on-card" }));
      else if (renamed) head.append(make("span", { className: "hint", i18n: "lut-renamed-on-card" }));
      const entry = make("div", { className: "plugin-row" }, head);
      libraryList.append(entry);
      libraryChecks.set(file.id, { file, check });
    }
    librarySection.setCount(luts.length);
    filterLibrary();
    if (luts.length > 0) librarySection.element.hidden = false;
    // Sent here from the library's "Copy to memory card": those LUTs are ticked.
    const wanted = takeCardPreset("luts")
      .map((id) => libraryChecks.get(id))
      .filter((entry) => entry !== undefined);
    for (const entry of wanted) entry.check.checked = true;
    wanted[0]?.check.closest(".plugin-row")?.scrollIntoView({ block: "center" });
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
            className: copy.skipped ? "warning" : "",
            textContent: copy.skipped
              ? trFill("lut-copy-skipped", { name: copy.renamedFrom ?? copy.name })
              : copy.unchanged
                ? trFill("lut-copy-unchanged", { path: copy.path })
                : copy.resampledFrom !== null
                  ? trFill("lut-copy-resampled", { path: copy.path, from: copy.resampledFrom })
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

  toLibrary.addEventListener("click", () =>
    void work(async () => {
      result.replaceChildren();
      showBusy(status, tr("lut-copying"));
      const copies = await invoke<LutCopy[]>("lut_backup", { root: place.root(), picks: selected(), folder: null });
      showDone(status, trFill("lut-saved-library", { count: copies.length }));
      result.append(copiesView(copies));
      const kept = copies.filter((c) => c.path !== "").map((c) => c.path);
      if (kept.length > 0) result.append(make("div", { className: "row" }, openInLibraryButton(kept)));
      await loadLibrary();
    }),
  );
  toFolder.addEventListener("click", () =>
    void work(async () => {
      result.replaceChildren();
      const folder = await invoke<string | null>("lut_pick_folder");
      if (!folder) return;
      showBusy(status, tr("lut-copying"));
      const copies = await invoke<LutCopy[]>("lut_backup", { root: place.root(), picks: selected(), folder });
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
      const count = await invoke<number>("lut_delete", { root: place.root(), picks });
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
        invoke<LutCopy[]>("lut_write", { root: place.root(), layout, files: pickedFiles, ids, overwrite: overwriteNow, keepCopy: keepCopy.checked }),
      );
      showDone(writeStatus, trFill("lut-written", { count: copies.filter((c) => !c.skipped).length }));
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
      // Said before writing: which LUTs go in another form, and which not at all.
      const ticked = [...libraryChecks.values()].filter((v) => v.check.checked).map((v) => v.file);
      const sony = (f: LibraryFile): string[] => (f.meta.sony && f.meta.sony !== "ok" ? f.meta.sony.split(",") : []);
      const skipped = layout ? ticked.filter((f) => sony(f).some((id) => id === "not-3d" || id === "incomplete")) : [];
      const resampled = layout ? ticked.filter((f) => !skipped.includes(f) && sony(f).includes("grid")) : [];
      const notes = [
        resampled.length > 0 ? trFill("lut-write-resample-note", { names: resampled.map((f) => f.name).join(", ") }) : "",
        skipped.length > 0 ? trFill("lut-write-skip-note", { names: skipped.map((f) => f.name).join(", ") }) : "",
      ].filter(Boolean);
      const question = {
        message: `${trFill("lut-write-confirm", { count, place: place.label(), folder: folder || place.root() })}${notes.map((n) => `\n\n${n}`).join("")}\n\n${tr("lut-write-warning")}`,
        ok: tr("btn-lut-write"),
      };
      if (!(await askRisk("lut-write", question))) return;
      showBusy(writeStatus, tr("lut-writing-start"));
      await runWrite(overwrite.checked);
    }),
  );

  filter.addEventListener("change", () => {
    for (const r of rows) r.row.hidden = !fits(r.lut.input);
    filterLibrary();
  });
  librarySearch.addEventListener("input", filterLibrary);
  toFront.addEventListener("click", () =>
    void work(async () => {
      const first = rows.filter((r) => r.check.checked && r.lut.folder === "import").map((r) => r.lut.name);
      const question = {
        message: `${trFill("lut-order-confirm", { count: first.length })}\n\n${tr("lut-order-warning")}`,
        ok: tr("btn-lut-order"),
      };
      if (!(await askRisk("lut-order", question))) return;
      showBusy(status, tr("lut-ordering"));
      const order = await invoke<LutOrder>("lut_reorder", { root: place.root(), first });
      await load();
      if (order.kept) showDone(status, trFill("lut-order-done", { count: first.length }));
      else showError(status, tr("lut-order-not-kept"));
    }),
  );
  listActions.append(riskAction("lut-backup", toLibrary), toFolder, riskAction("lut-order", toFront), riskAction("lut-delete", remove));
  const element = make(
    "div",
    {},
    card(
      make("h2", { i18n: "lut-heading" }),
      make("p", { i18n: "lut-intro" }),
      make("div", { className: "row" }, make("label", { className: "field-label", htmlFor: "lut-filter", i18n: "lut-filter-input" }), filter),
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
      libraryStatus,
      librarySection.element,
      make("div", { className: "row" }, pickFiles),
      pickedList,
      make("label", { className: "row" }, overwrite, make("span", { i18n: "lut-overwrite" })),
      make("label", { className: "row" }, keepCopy, make("span", { i18n: "lut-keep-copy" })),
      make("div", { className: "row" }, riskAction("lut-write", write)),
      writeStatus,
      writeResult,
    ),
  );

  update();
  return {
    element,
    reload: async () => {
      // The card's list comes first and can be used at once; the library's
      // LUTs for writing follow, with their own note while they are read.
      await work(load);
      showBusy(libraryStatus, tr("library-loading"));
      try {
        await loadLibrary();
        clearStatusState(libraryStatus);
        libraryStatus.textContent = "";
      } catch (e) {
        showError(libraryStatus, e);
      }
    },
  };
}
