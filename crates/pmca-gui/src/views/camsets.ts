/**
 * Memory card page, settings section: the files a camera writes with MENU ›
 * Setup › Save/Load Settings (`CAMSET01.DAT` to `CAMSET10.DAT`, in a folder
 * per model). List them, copy them into the library or a folder, delete them,
 * and write files from the library or from disk under numbers the camera loads.
 *
 * Several files can be written at once. Each gets a number of its own: free
 * numbers are proposed in order; files beyond the free numbers are not
 * written unless a taken number is chosen for them, which replaces that file.
 */

import { invoke } from "@tauri-apps/api/core";
import type { CamsetCopy } from "../bindings/CamsetCopy";
import type { CamsetListing } from "../bindings/CamsetListing";
import type { CamsetRef } from "../bindings/CamsetRef";
import type { CardCamset } from "../bindings/CardCamset";
import { card, clearStatusState, make, showBusy, showDone, showError, statusLine } from "../dom";
import { tr, trFill } from "../i18n";
import { currentCameraModel } from "../nav";
import { askRisk, riskAction } from "../risk";
import type { CardPlace, CardSection } from "./card";
import { takeCardPreset } from "./card";
import { savedText, sizeText } from "./library/format";
import { openInLibraryButton } from "./library";
import type { LibraryView } from "./library/types";

/** How many settings files a camera keeps on one card (Sony Help Guides). */
const CAMERA_KEEPS = 10;
/** The number value that means "do not write this file". */
const SKIP = "";

/** A file that can be written: from the library or picked from disk. */
interface Source {
  key: string;
  id: string | null;
  file: string | null;
  name: string;
  model: string | null;
  saved: string | null;
  firmware: string | null;
  /** SHA-256 of the content, to find the same file on the card. */
  sha256: string | null;
  /** The titles its memory sets have in the library, in the file's order. */
  titles: string[];
}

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
  const pickFiles = make("button", { i18n: "btn-camset-pick-file" });
  const plan = make("table", { className: "camset-plan", hidden: true });
  const planNote = make("p", { className: "warning", hidden: true });
  const write = make("button", { className: "primary", i18n: "btn-camset-write" });
  const writeStatus = statusLine();
  const libraryStatus = statusLine();
  const writeResult = make("div");

  let listing: CamsetListing | null = null;
  let rows: { file: CardCamset; check: HTMLInputElement }[] = [];
  let sources: Source[] = [];
  const ticked = new Set<string>();
  /** The number chosen for each ticked source, `SKIP` for none. */
  const numbers = new Map<string, string>();
  let busy = false;

  const selected = (): CamsetRef[] =>
    rows.filter((row) => row.check.checked).map((row) => ({ folder: row.file.folder, name: row.file.name }));
  const chosen = (): Source[] => sources.filter((s) => ticked.has(s.key));

  /** The card's model folder a file of `model` goes to, as the backend picks it. */
  const folderFor = (model: string | null): string | null => {
    if (!listing?.card) return null;
    const byFile = listing.files.find((f) => f.model === model)?.folder;
    if (byFile) return byFile;
    if (model) {
      const upper = model.toUpperCase();
      const bySuffix = listing.folders.find((f) => upper.endsWith(f.toUpperCase()));
      if (bySuffix) return bySuffix;
    }
    return null;
  };
  /** Whether a file of `model` can go to the place chosen: a card needs its model folder. */
  const writable = (model: string | null): boolean => !listing?.card || folderFor(model) !== null;
  /** The file at number `n` in the place a file of `model` goes to. */
  const occupant = (model: string | null, n: number): CardCamset | undefined => {
    const folder = folderFor(model);
    return listing?.files.find((f) => f.number === n && f.folder === folder);
  };
  /** The number under which the place already holds this very file. */
  const twin = (source: Source): number | null => {
    if (!source.sha256 || !writable(source.model)) return null;
    const folder = folderFor(source.model);
    return listing?.files.find((f) => f.folder === folder && f.sha256 === source.sha256)?.number ?? null;
  };

  /** Free numbers go to the files in order; a file already on the card and the rest wait for a choice. */
  const proposeNumbers = (): void => {
    const used = new Set<string>();
    for (const source of chosen()) {
      // A file the card has no folder for cannot be written; it waits.
      if (!writable(source.model)) {
        numbers.set(source.key, SKIP);
        continue;
      }
      const kept = numbers.get(source.key);
      // The card has it already: not written again unless a number is chosen.
      if (kept === undefined && twin(source) !== null) {
        numbers.set(source.key, SKIP);
        continue;
      }
      // A choice made in the table stays, unless another file took that number since.
      if (kept === SKIP) continue;
      if (kept !== undefined && !used.has(`${folderFor(source.model)}:${kept}`)) {
        used.add(`${folderFor(source.model)}:${kept}`);
        continue;
      }
      let pick = SKIP;
      for (let n = 1; n <= CAMERA_KEEPS; n++) {
        const slot = `${folderFor(source.model)}:${n}`;
        if (!occupant(source.model, n) && !used.has(slot)) {
          pick = String(n);
          used.add(slot);
          break;
        }
      }
      numbers.set(source.key, pick);
    }
    for (const key of [...numbers.keys()]) if (!ticked.has(key)) numbers.delete(key);
  };

  const drawPlan = (): void => {
    const files = chosen();
    plan.hidden = files.length === 0;
    const camera = currentCameraModel();
    const body = make("tbody");
    for (const source of files) {
      const select = make("select", { className: "field-select" });
      select.append(make("option", { value: SKIP, textContent: tr("camset-number-skip") }));
      const taken = new Set(
        files.filter((other) => other.key !== source.key && folderFor(other.model) === folderFor(source.model)).map((other) => numbers.get(other.key)),
      );
      for (let n = 1; n <= CAMERA_KEEPS; n++) {
        const there = occupant(source.model, n);
        const number = String(n).padStart(2, "0");
        const label = there
          ? trFill("camset-number-replaces", { number, model: there.model ?? "?", saved: there.saved ? savedText(there.saved) : "?" })
          : trFill("camset-number-free", { number });
        select.append(make("option", { value: String(n), textContent: label, disabled: taken.has(String(n)) }));
      }
      select.value = numbers.get(source.key) ?? SKIP;
      select.disabled = !writable(source.model);
      select.addEventListener("change", () => {
        numbers.set(source.key, select.value);
        drawPlan();
        update();
      });
      const facts = [source.model, source.firmware, source.saved ? savedText(source.saved) : null].filter(Boolean).join(" · ");
      const name = make("th", { scope: "row" }, make("div", { textContent: source.name }), make("div", { className: "hint", textContent: facts }));
      if (source.titles.length > 0) name.append(make("div", { textContent: source.titles.join(" · ") }));
      // Sony: settings load only on the same model.
      const same = twin(source);
      if (!writable(source.model)) {
        name.append(make("div", { className: "warning", textContent: trFill("camset-no-folder", { model: source.model ?? "?" }) }));
      } else if (source.model && camera && source.model !== camera) {
        name.append(make("div", { className: "warning", textContent: trFill("camset-other-model", { model: source.model, camera }) }));
      }
      if (same !== null) {
        name.append(make("div", { className: "hint", textContent: trFill("camset-plan-on-card", { name: `CAMSET${String(same).padStart(2, "0")}.DAT` }) }));
      }
      body.append(make("tr", {}, name, make("td", {}, select)));
    }
    plan.replaceChildren(
      make("thead", {}, make("tr", {}, make("th", { scope: "col", i18n: "lut-col-name" }), make("th", { scope: "col", i18n: "camset-number" }))),
      body,
    );
    const skipped = files.filter((s) => writable(s.model) && twin(s) === null && (numbers.get(s.key) ?? SKIP) === SKIP).length;
    planNote.hidden = skipped === 0;
    planNote.textContent = skipped > 0 ? trFill("camset-plan-skipped", { count: skipped }) : "";
  };

  const update = (): void => {
    const count = selected().length;
    for (const button of [toLibrary, toFolder, remove]) button.disabled = busy || count === 0;
    selectAll.checked = count > 0 && count === rows.length;
    selectAll.indeterminate = count > 0 && count < rows.length;
    const toWrite = chosen().filter((s) => (numbers.get(s.key) ?? SKIP) !== SKIP).length;
    write.disabled = busy || toWrite === 0 || !place.root() || listing === null;
    pickFiles.disabled = busy;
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
      drawPlan();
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
    // Numbers proposed earlier may be taken now; choose them again.
    numbers.clear();
    proposeNumbers();
    drawPlan();
    update();
  };

  const drawSources = (): void => {
    sourceList.replaceChildren(
      ...sources.map((source) => {
        const check = make("input", { type: "checkbox" });
        check.checked = ticked.has(source.key);
        check.addEventListener("change", () => {
          if (check.checked) ticked.add(source.key);
          else ticked.delete(source.key);
          proposeNumbers();
          drawPlan();
          update();
        });
        const facts = [source.model, source.firmware, source.saved ? savedText(source.saved) : null].filter(Boolean).join(" · ");
        return make(
          "label",
          { className: "plugin-row row" },
          check,
          make("strong", { textContent: source.name }),
          make("span", { className: "hint", textContent: facts }),
        );
      }),
    );
    sourceEmpty.hidden = sources.length > 0;
  };

  const loadLibrary = async (): Promise<void> => {
    const view = await invoke<LibraryView>("library_list").catch(() => null);
    const library = (view?.listing.files ?? [])
      .filter((f) => f.kind === "camset")
      .sort((a, b) => (b.meta.saved ?? "").localeCompare(a.meta.saved ?? ""))
      .map<Source>((f) => ({
        key: `id:${f.id}`,
        id: f.id,
        file: null,
        name: f.name,
        model: f.meta.model,
        saved: f.meta.saved,
        firmware: f.meta.firmware,
        sha256: f.sha256,
        // M1 to M4 lie on the memory card, not in the file.
        titles: Object.entries(f.memoryTitles)
          .filter(([key]) => !key.startsWith("M"))
          .sort(([a], [b]) => Number(a) - Number(b))
          .flatMap(([, title]) => title ?? []),
      }));
    sources = [...library, ...sources.filter((s) => s.file !== null)];
    for (const key of [...ticked]) if (!sources.some((s) => s.key === key)) ticked.delete(key);
    // Sent here from the library's "Copy to memory card": those files are ticked.
    const wanted = takeCardPreset("camsets");
    for (const id of wanted) if (sources.some((s) => s.key === `id:${id}`)) ticked.add(`id:${id}`);
    drawSources();
    proposeNumbers();
    drawPlan();
    if (wanted.length > 0) plan.scrollIntoView({ block: "center" });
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
      if (copies.length > 0) result.append(make("div", { className: "row" }, openInLibraryButton(copies.map((c) => c.path))));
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
  pickFiles.addEventListener("click", () =>
    void work(async () => {
      const picked = await invoke<[string, CardCamset | null][] | null>("camset_pick_files");
      for (const [path, info] of picked ?? []) {
        const key = `file:${path}`;
        if (!sources.some((s) => s.key === key)) {
          sources.push({ key, id: null, file: path, name: path, model: info?.model ?? null, saved: info?.saved ?? null, firmware: info?.firmware ?? null, sha256: info?.sha256 ?? null, titles: [] });
        }
        ticked.add(key);
      }
      drawSources();
      proposeNumbers();
      drawPlan();
    }),
  );

  write.addEventListener("click", () =>
    void work(async () => {
      const jobs = chosen()
        .map((source) => ({ source, number: numbers.get(source.key) ?? SKIP }))
        .filter((job) => job.number !== SKIP);
      const replaced = jobs
        .map((job) => occupant(job.source.model, Number(job.number)))
        .filter((there): there is CardCamset => there !== undefined);
      const lines = jobs.map((job) => `CAMSET${job.number.padStart(2, "0")}.DAT ← ${job.source.name}`).join("\n");
      const replaces = replaced.length > 0 ? `\n\n${trFill("camset-write-replaces", { names: replaced.map((f) => f.name).join(", ") })}` : "";
      const question = {
        message: `${trFill("camset-write-confirm-many", { count: jobs.length, place: place.label() })}\n${lines}${replaces}\n\n${tr("camset-write-warning")}`,
        ok: tr("btn-camset-write"),
      };
      if (!(await askRisk("camset-write", question))) return;
      writeResult.replaceChildren();
      const written: string[] = [];
      try {
        for (const [index, job] of jobs.entries()) {
          showBusy(writeStatus, trFill("camset-writing-many", { current: index + 1, total: jobs.length }));
          const copy = await invoke<CamsetCopy>("camset_write", {
            root: place.root(),
            file: job.source.file,
            id: job.source.id,
            number: Number(job.number),
            // Choosing a taken number was the consent to replace it.
            overwrite: occupant(job.source.model, Number(job.number)) !== undefined,
          });
          written.push(trFill(copy.unchanged ? "lut-copy-unchanged" : "camset-written", { path: copy.path }));
        }
        showDone(writeStatus, trFill("camset-written-count", { count: written.length }));
        writeResult.replaceChildren(
          make("ul", {}, ...written.map((line) => make("li", { textContent: line }))),
          make("p", { className: "notice-block", i18n: "camset-load-steps" }),
        );
        for (const job of jobs) ticked.delete(job.source.key);
        drawSources();
      } catch (e) {
        showError(writeStatus, e);
        writeResult.replaceChildren(make("ul", {}, ...written.map((line) => make("li", { textContent: line }))));
      }
      await load();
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
      make("div", { className: "row" }, pickFiles),
      planNote,
      plan,
      make("div", { className: "row" }, riskAction("camset-write", write)),
      writeStatus,
      writeResult,
    ),
  );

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
