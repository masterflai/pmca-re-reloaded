/**
 * Memory card page, settings section: the files a camera writes with MENU ›
 * Setup › Save/Load Settings (`CAMSET01.DAT` to `CAMSET10.DAT`, in a folder
 * per model). List them, copy them into the library or a folder, delete them,
 * and write one from the library or a file under a number the camera loads.
 */

import { invoke } from "@tauri-apps/api/core";
import type { CamsetCopy } from "../bindings/CamsetCopy";
import type { CamsetListing } from "../bindings/CamsetListing";
import type { CamsetRef } from "../bindings/CamsetRef";
import type { CardCamset } from "../bindings/CardCamset";
import type { LibraryFile } from "../bindings/LibraryFile";
import { card, clearStatusState, make, showBusy, showDone, showError, statusLine } from "../dom";
import { tr, trFill } from "../i18n";
import { currentCameraModel } from "../nav";
import { askRisk, riskAction } from "../risk";
import type { CardPlace, CardSection } from "./card";
import { takeCardPreset } from "./card";
import { savedText, sizeText } from "./library/format";
import type { LibraryView } from "./library/types";

/** How many settings files a camera keeps on one card (Sony Help Guides). */
const CAMERA_KEEPS = 10;

export function camsetSection(place: CardPlace): CardSection {
  const status = statusLine();
  const folderInfo = make("p", { className: "hint" });
  const selectAll = make("input", { type: "checkbox" });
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
        make("th", { scope: "col" }, make("label", {}, selectAll, make("span", { className: "visually-hidden", i18n: "camset-select-all" }))),
        ...["lut-col-name", "library-field-model", "library-field-firmware", "library-field-videoSystem", "library-field-saved", "library-col-size"].map(
          (key) => make("th", { scope: "col", i18n: key }),
        ),
      ),
    ),
    tbody,
  );
  const empty = make("p", { className: "hint", i18n: "camset-none", hidden: true });
  const listActions = make("div", { className: "row", hidden: true });
  const toLibrary = make("button", { className: "primary", i18n: "btn-lut-to-library" });
  const toFolder = make("button", { i18n: "btn-lut-to-folder" });
  const remove = make("button", { i18n: "btn-camset-delete" });
  const result = make("div");

  const sourceList = make("div", { className: "plugin-list" });
  const sourceEmpty = make("p", { className: "hint", i18n: "camset-library-none", hidden: true });
  const pickFile = make("button", { i18n: "btn-camset-pick-file" });
  const number = make("select", { className: "field-select", id: "camset-number" });
  const modelWarning = make("p", { className: "warning", hidden: true });
  const overwrite = make("input", { type: "checkbox" });
  const write = make("button", { className: "primary", i18n: "btn-camset-write" });
  const writeStatus = statusLine();
  const libraryStatus = statusLine();
  const writeResult = make("div");

  let listing: CamsetListing | null = null;
  let rows: { file: CardCamset; check: HTMLInputElement }[] = [];
  let libraryFiles: LibraryFile[] = [];
  let pickedFile: string | null = null;
  let busy = false;

  const selected = (): CamsetRef[] =>
    rows.filter((row) => row.check.checked).map((row) => ({ folder: row.file.folder, name: row.file.name }));

  /** The source chosen: a library id or a picked file. */
  const source = (): { id: string | null; file: string | null; model: string | null } | null => {
    const value = (sourceList.querySelector("input:checked") as HTMLInputElement | null)?.value;
    if (!value) return null;
    if (value === "picked") return pickedFile ? { id: null, file: pickedFile, model: null } : null;
    const found = libraryFiles.find((f) => f.id === value);
    return found ? { id: found.id, file: null, model: found.meta.model } : null;
  };

  const update = (): void => {
    const count = selected().length;
    for (const button of [toLibrary, toFolder, remove]) button.disabled = busy || count === 0;
    selectAll.checked = count > 0 && count === rows.length;
    selectAll.indeterminate = count > 0 && count < rows.length;
    const chosen = source();
    write.disabled = busy || chosen === null || !place.root() || listing === null;
    pickFile.disabled = busy;
    // Sony: settings load only on the same model.
    const camera = currentCameraModel();
    const other = chosen?.model && camera && chosen.model !== camera;
    modelWarning.hidden = !other;
    modelWarning.textContent = other ? trFill("camset-other-model", { model: chosen.model ?? "", camera: camera ?? "" }) : "";
  };
  selectAll.addEventListener("change", () => {
    for (const row of rows) row.check.checked = selectAll.checked;
    update();
  });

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

  /** Numbers 1 to 10, each saying what lies there now. */
  const fillNumbers = (): void => {
    const keep = number.value;
    number.replaceChildren();
    for (let n = 1; n <= CAMERA_KEEPS; n++) {
      const taken = listing?.files.find((f) => f.number === n);
      const label = taken
        ? trFill("camset-number-taken", { number: String(n).padStart(2, "0"), model: taken.model ?? "?", saved: taken.saved ? savedText(taken.saved) : "?" })
        : trFill("camset-number-free", { number: String(n).padStart(2, "0") });
      number.append(make("option", { value: String(n), textContent: label }));
    }
    const free = [...number.options].findIndex((_, i) => !listing?.files.some((f) => f.number === i + 1));
    number.value = keep && [...number.options].some((o) => o.value === keep) ? keep : String(free >= 0 ? free + 1 : 1);
  };

  const load = async (): Promise<void> => {
    const root = place.root();
    listing = null;
    rows = [];
    tbody.replaceChildren();
    table.hidden = true;
    empty.hidden = true;
    listActions.hidden = true;
    folderInfo.textContent = "";
    if (!root) {
      fillNumbers();
      update();
      return;
    }
    showBusy(status, tr("camset-reading"));
    listing = await invoke<CamsetListing>("camset_list", { root });
    clearStatusState(status);
    status.textContent = "";
    if (!listing.card) folderInfo.textContent = tr("camset-plain-folder");
    else if (listing.folders.length === 0) folderInfo.textContent = tr("camset-no-folder-yet");
    else folderInfo.textContent = trFill("camset-folders", { folders: listing.folders.join(", ") });
    rows = listing.files.map((file) => {
      const check = make("input", { type: "checkbox" });
      check.addEventListener("change", update);
      const name = make("th", { scope: "row" }, make("div", { textContent: file.name }));
      if (file.folder) name.append(make("div", { className: "hint", textContent: `SETTING/${file.folder}/CAMSET` }));
      tbody.append(
        make(
          "tr",
          {},
          make("td", {}, check),
          name,
          make("td", { textContent: file.model ?? "–" }),
          make("td", { textContent: file.firmware ?? "–" }),
          make("td", { textContent: file.videoSystem ?? "–" }),
          make("td", { textContent: file.saved ? savedText(file.saved) : "–" }),
          make("td", { textContent: sizeText(file.size) }),
        ),
      );
      return { file, check };
    });
    table.hidden = rows.length === 0;
    empty.hidden = rows.length > 0;
    listActions.hidden = rows.length === 0;
    fillNumbers();
    update();
  };

  const drawSources = (): void => {
    const keep = (sourceList.querySelector("input:checked") as HTMLInputElement | null)?.value;
    const option = (value: string, title: string, facts: string): HTMLElement => {
      const radio = make("input", { type: "radio", name: "camset-source", value });
      radio.checked = value === keep;
      radio.addEventListener("change", update);
      return make("label", { className: "plugin-row row" }, radio, make("strong", { textContent: title }), make("span", { className: "hint", textContent: facts }));
    };
    sourceList.replaceChildren(
      ...libraryFiles.map((f) => option(f.id, f.name, [f.meta.model, f.meta.firmware, f.meta.saved ? savedText(f.meta.saved) : null].filter(Boolean).join(" · "))),
      ...(pickedFile ? [option("picked", pickedFile, "")] : []),
    );
    sourceEmpty.hidden = libraryFiles.length > 0 || pickedFile !== null;
  };

  const loadLibrary = async (): Promise<void> => {
    const view = await invoke<LibraryView>("library_list").catch(() => null);
    libraryFiles = (view?.listing.files ?? []).filter((f) => f.kind === "camset");
    libraryFiles.sort((a, b) => (b.meta.saved ?? "").localeCompare(a.meta.saved ?? ""));
    drawSources();
    // Sent here from the library's "Copy to memory card": that file is chosen.
    const wanted = takeCardPreset("camsets")[0];
    const radio = wanted ? (sourceList.querySelector(`input[value="${CSS.escape(wanted)}"]`) as HTMLInputElement | null) : null;
    if (radio) {
      radio.checked = true;
      radio.scrollIntoView({ block: "center" });
    }
    update();
  };

  const copiesText = (copies: CamsetCopy[]): HTMLElement =>
    make(
      "ul",
      {},
      ...copies.map((copy) => make("li", { textContent: trFill(copy.unchanged ? "lut-copy-unchanged" : "lut-copy-done", { path: copy.path }) })),
    );

  toLibrary.addEventListener("click", () =>
    void work(async () => {
      result.replaceChildren();
      showBusy(status, tr("lut-copying"));
      const copies = await invoke<CamsetCopy[]>("camset_backup", { root: place.root(), picks: selected(), folder: null });
      showDone(status, trFill("camset-saved-library", { count: copies.length }));
      result.append(copiesText(copies));
      await loadLibrary();
    }),
  );
  toFolder.addEventListener("click", () =>
    void work(async () => {
      result.replaceChildren();
      const folder = await invoke<string | null>("lut_pick_folder");
      if (!folder) return;
      showBusy(status, tr("lut-copying"));
      const copies = await invoke<CamsetCopy[]>("camset_backup", { root: place.root(), picks: selected(), folder });
      showDone(status, trFill("camset-saved-folder", { count: copies.length }));
      result.append(copiesText(copies));
    }),
  );
  remove.addEventListener("click", () =>
    void work(async () => {
      const picks = selected();
      const question = {
        message: trFill("camset-delete-confirm", { count: picks.length, names: picks.map((p) => p.name).join(", ") }),
        ok: tr("btn-camset-delete"),
      };
      if (!(await askRisk("camset-delete", question))) return;
      const count = await invoke<number>("camset_delete", { root: place.root(), picks });
      showDone(status, trFill("camset-deleted", { count }));
      await load();
    }),
  );
  pickFile.addEventListener("click", () =>
    void work(async () => {
      const file = await invoke<string | null>("camset_pick_file");
      if (!file) return;
      pickedFile = file;
      drawSources();
      (sourceList.querySelector('input[value="picked"]') as HTMLInputElement | null)?.click();
    }),
  );

  const runWrite = async (overwriteNow: boolean): Promise<void> => {
    const chosen = source();
    if (!chosen) return;
    try {
      const copy = await invoke<CamsetCopy>("camset_write", {
        root: place.root(),
        file: chosen.file,
        id: chosen.id,
        number: Number(number.value),
        overwrite: overwriteNow,
      });
      showDone(writeStatus, trFill(copy.unchanged ? "lut-copy-unchanged" : "camset-written", { path: copy.path }));
      writeResult.replaceChildren(make("p", { className: "notice-block", i18n: "camset-load-steps" }));
      await load();
    } catch (e) {
      showError(writeStatus, e);
    }
  };
  write.addEventListener("click", () =>
    void work(async () => {
      const question = {
        message: `${trFill("camset-write-confirm", { number: number.value.padStart(2, "0"), place: place.label() })}\n\n${tr("camset-write-warning")}`,
        ok: tr("btn-camset-write"),
      };
      if (!(await askRisk("camset-write", question))) return;
      writeResult.replaceChildren();
      showBusy(writeStatus, tr("camset-writing"));
      await runWrite(overwrite.checked);
    }),
  );

  listActions.append(riskAction("camset-backup", toLibrary), toFolder, riskAction("camset-delete", remove));
  const element = make(
    "div",
    {},
    card(
      make("h2", { i18n: "camset-heading" }),
      make("p", { i18n: "camset-intro" }),
      folderInfo,
      status,
      empty,
      make("div", { className: "store-list" }, table),
      listActions,
      result,
    ),
    card(
      make("h2", { i18n: "camset-write-heading" }),
      make("p", { className: "hint", i18n: "camset-write-intro" }),
      libraryStatus,
      sourceEmpty,
      sourceList,
      make("div", { className: "row" }, pickFile),
      make("label", { className: "field-label", htmlFor: "camset-number", i18n: "camset-number" }),
      make("div", { className: "row" }, number),
      modelWarning,
      make("label", { className: "row" }, overwrite, make("span", { i18n: "camset-overwrite" })),
      make("div", { className: "row" }, riskAction("camset-write", write)),
      writeStatus,
    ),
  );

  fillNumbers();
  update();
  return {
    element,
    reload: async () => {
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
