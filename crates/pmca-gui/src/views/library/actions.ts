/** Library page: loading the list and the actions on files (delete, protect, verify, write to card, batch bar). */

import { invoke } from "@tauri-apps/api/core";
import type { BinCheck } from "../../bindings/BinCheck";
import type { LibraryFile } from "../../bindings/LibraryFile";
import { clearStatusState, confirmed, make, showBusy, showDone, showError, showNotice, statusLine, withProgressTarget } from "../../dom";
import { showView } from "../../areas";
import { errorText, tr, trFill } from "../../i18n";
import { askRisk, riskAction } from "../../risk";
import { openCompareNext } from "../analysis";
import { openCardWith } from "../card";
import { presetCompareImages } from "../compare";
import { modelsOf, sizeText } from "./format";
import { placeDetail } from "./layout";
import { filters, type LibraryPage } from "./state";
import { draw } from "./table";
import { PROTECTED_KINDS, type Card, type Cards, type LibraryView, type VerifyReport } from "./types";

export async function load(page: LibraryPage): Promise<void> {
  const { status } = page;
  // Before the first list there is nothing to show, and an empty table would read
  // as an empty library: the table's place says that the list is being read.
  let target = status;
  if (!page.view) {
    target = statusLine();
    showBusy(target, tr("library-loading"));
    page.tableHost.replaceChildren(make("div", { className: "library-loading" }, target));
    page.chips.replaceChildren(make("span", { className: "hint", textContent: "…" }));
  }
  try {
    // New or changed files are read whole first; that can take a while and shows its progress.
    page.view = await withProgressTarget(target, () => invoke<LibraryView>("library_list"));
    if (status.dataset.state === "busy" && !page.busy) {
      clearStatusState(status);
      status.textContent = "";
    }
    page.fingerprint = await invoke<string>("library_fingerprint").catch(() => null);
    if (page.view.listing.indexReset) showNotice(status, tr("library-index-reset"));
    const ids = new Set(page.view.listing.files.map((f) => f.id));
    if (page.selected && !ids.has(page.selected)) page.selected = null;
    for (const id of [...page.checked]) if (!ids.has(id)) page.checked.delete(id);
    page.duplicateIds = new Set([...page.duplicateIds].filter((id) => ids.has(id)));
    placeDetail(page);
    draw(page);
    void offerProtection(page);
  } catch (e) {
    showError(target, e);
  }
}

/**
 * Show files by their absolute paths: on their tab, the first selected with
 * its detail open, several ticked as well; `focus` puts the cursor into the
 * note field, so a word about why the file was made goes with it at once.
 * Narrowings from an earlier visit are lifted by the caller before drawing.
 */
export function selectFiles(page: LibraryPage, paths: string[], focus = true): void {
  if (paths.length === 0 || !page.view) return;
  const norm = (path: string): string => path.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const root = norm(page.view.listing.root);
  const asked = new Set(paths.map(norm));
  const hits = page.view.listing.files.filter((f) => asked.has(`${root}/${f.path.toLowerCase()}`));
  if (hits.length === 0) return;
  filters.currentTab = hits[0].tab;
  page.search.value = "";
  if (hits.length > 1) for (const file of hits) page.checked.add(file.id);
  page.selected = hits[0].id;
  page.refocus = true;
  draw(page);
  if (!focus) return;
  window.requestAnimationFrame(() => {
    const note = page.detail.querySelector<HTMLTextAreaElement>("textarea.library-note");
    note?.scrollIntoView({ block: "center" });
    note?.focus();
  });
}

/** Offer once to protect firmware and backups that came in before protection was on. */
async function offerProtection(page: LibraryPage): Promise<void> {
  const { status } = page;
  if (page.protectAsked || !page.view) return;
  page.protectAsked = true;
  const key = `pmca.library.protect-asked:${page.view.listing.root}`;
  if (localStorage.getItem(key) === "1") return;
  const open = page.view.listing.files.filter((f) => PROTECTED_KINDS.includes(f.kind) && !f.protected);
  if (open.length === 0 || !(await invoke<boolean>("library_auto_protect").catch(() => false))) return;
  localStorage.setItem(key, "1");
  if (!(await confirmed(trFill("library-protect-existing", { count: open.length }), tr("btn-library-protect")))) return;
  await working(page, async () => {
    const count = await invoke<number>("library_protect", { ids: open.map((f) => f.id), on: true });
    showDone(status, trFill("library-protected-many", { count }));
    await load(page);
  });
}

/**
 * Run an action with the page marked busy, so the folder watch waits. The
 * list, the bar and the detail are dimmed and take no clicks meanwhile, so
 * a slow action in a large library shows at once that it runs; `label`
 * says which, in the status line, until the action reports something itself.
 */
export async function working(page: LibraryPage, work: () => Promise<void>, label?: string): Promise<void> {
  page.busy = true;
  const parts = [page.bulkBar, page.detail, page.tableHost];
  for (const part of parts) part.classList.add("library-working");
  if (label) showBusy(page.status, label);
  try {
    await work();
  } catch (e) {
    showError(page.status, e);
  } finally {
    page.busy = false;
    for (const part of parts) part.classList.remove("library-working");
    if (label && page.status.dataset.state === "busy" && page.status.textContent?.includes(label)) {
      clearStatusState(page.status);
      page.status.textContent = "";
    }
  }
}

/** Ask before deleting files; protected ones are named, and a deletion for good says so on its button. */
const confirmDelete = (message: string, protectedCount: number, permanently = false): Promise<boolean> =>
  askRisk("library-delete", {
    message:
      protectedCount > 0
        ? `${message}\n\n${trFill("library-delete-protected", { count: protectedCount })}`
        : message,
    ok: tr(permanently ? "btn-library-delete-permanently" : "btn-library-delete"),
  });

/**
 * Put a camera update on the memory card: the card in the connected camera
 * (slot 1), or, without one, a folder the user picks. A camera that is
 * connected but not as mass storage is offered the switch first.
 */
export async function copyToCard(page: LibraryPage, file: LibraryFile): Promise<void> {
  const { status } = page;
  let found = await invoke<Cards>("card_list");
  const pick = (cards: Cards): Card | null => {
    const inCamera = cards.cards.filter((c) => c.inCamera);
    return inCamera.length === 1 ? inCamera[0] : (inCamera.find((c) => c.slot === 1) ?? null);
  };
  let card = pick(found);
  if (card === null && !found.cameraWithoutCard && (await invoke<string>("camera_presence").catch(() => "none")) === "connected") {
    // A camera in MTP or app mode shows no card; mass storage does.
    if (await confirmed(tr("card-switch-ask"), tr("btn-card-switch"))) {
      await working(page, async () => {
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
  page.busy = true;
  try {
    await run(false);
  } finally {
    page.busy = false;
  }
}

/**
 * Delete files after asking; from the list, the bar, the detail or the Delete key.
 * They go to the recycle bin, or, when they do not fit there, for good after
 * a question that says so.
 */
export async function deleteFiles(page: LibraryPage, ids: string[]): Promise<void> {
  if (!page.view || ids.length === 0) return;
  const files = page.view.listing.files.filter((f) => ids.includes(f.id));
  const protectedCount = files.filter((f) => f.protected).length;
  // Windows will not take a selection larger than its recycle bin: it answers
  // with an error dialog per file. So that question is asked here instead.
  // The sizes are in the list already; the backend only knows the bin.
  const bytes = files.reduce((sum, f) => sum + f.size, 0);
  const bin = await invoke<BinCheck>("library_bin_check", { bytes }).catch(() => null);
  const permanently = bin !== null && !bin.fits;
  let message =
    files.length === 1
      ? trFill("library-delete-confirm", { name: files[0].name })
      : trFill("library-delete-many-confirm", { count: files.length });
  if (bin !== null && permanently) {
    const why = bin.off
      ? tr("library-bin-off")
      : trFill("library-bin-too-small", { size: sizeText(bin.bytes), capacity: sizeText(bin.capacity ?? 0) });
    message = `${why}\n\n${trFill("library-delete-permanently-confirm", { count: files.length })}`;
  }
  if (!(await confirmDelete(message, protectedCount, permanently))) return;
  let done = "";
  await working(
    page,
    async () => {
      const count = await withProgressTarget(page.status, () =>
        invoke<number>("library_delete_many", { ids, unprotect: protectedCount > 0, permanently }),
      );
      done = trFill(permanently ? "library-deleted-permanently" : "library-deleted-many", { count });
      // The rows go at once; the full list follows when it has been read again.
      if (page.view) page.view.listing.files = page.view.listing.files.filter((f) => !ids.includes(f.id));
      for (const id of ids) page.checked.delete(id);
      if (page.selected !== null && ids.includes(page.selected)) page.selected = null;
      placeDetail(page);
      draw(page);
      showDone(page.status, done);
    },
    tr("library-deleting"),
  );
  if (!done) return;
  await load(page);
  showDone(page.status, done);
}

/** The actions for the ticked files, shown while any are ticked. */
export function drawBulk(page: LibraryPage): void {
  const { bulkBar, checked, sidecar, status } = page;
  bulkBar.hidden = checked.size === 0;
  if (bulkBar.hidden || !page.view) return;
  const ids = [...checked];
  const files = page.view.listing.files.filter((f) => checked.has(f.id));
  const exportAll = make("button", { i18n: "btn-library-export" });
  exportAll.addEventListener("click", () =>
    void working(page, async () => {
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
  removeAll.addEventListener("click", () => void deleteFiles(page, ids));
  const protect = (on: boolean): HTMLElement => {
    const button = make("button", { i18n: on ? "btn-library-protect" : "btn-library-unprotect" });
    button.addEventListener("click", () =>
      void working(
        page,
        async () => {
          const count = await invoke<number>("library_protect", { ids, on });
          showDone(status, trFill(on ? "library-protected-many" : "library-unprotected-many", { count }));
          await load(page);
        },
        tr(on ? "library-protecting" : "library-unprotecting"),
      ),
    );
    return button;
  };
  const verify = make("button", { i18n: "btn-library-verify" });
  verify.addEventListener("click", () => void verifyFiles(page, ids));
  const backups = files.filter((f) => f.kind === "backup");
  const compare = make("button", { i18n: "btn-library-compare", disabled: backups.length !== 2 || files.length !== 2 });
  compare.title = tr("library-compare-hint");
  compare.addEventListener("click", () =>
    void working(page, async () => {
      const paths = await Promise.all(ids.map((id) => invoke<string>("library_path", { id })));
      presetCompareImages(paths);
      openCompareNext();
      showView("analysis");
    }),
  );
  const clear = make("button", { i18n: "btn-library-clear-selection" });
  clear.addEventListener("click", () => {
    checked.clear();
    draw(page);
  });
  // LUTs and settings files go to the card together, each kind on its own section.
  const luts = files.every((f) => f.kind === "lut");
  const camsets = files.every((f) => f.kind === "camset");
  const toCard = make("button", { i18n: "btn-card-write", disabled: !luts && !camsets });
  toCard.title = tr("library-to-card-hint");
  toCard.addEventListener("click", () => openCardWith(luts ? "luts" : "camsets", ids));
  // Camera-ready copies of several LUTs at once.
  const prepare = make("button", { i18n: "btn-lut-prepare", disabled: !luts });
  prepare.addEventListener("click", () =>
    void working(page, async () => {
      const done = await invoke<{ path: string }[]>("lut_prepare", { ids });
      await load(page);
      selectFiles(page, done.map((d) => d.path));
      showDone(status, trFill("lut-prepared-many", { count: done.length }));
    }),
  );
  bulkBar.replaceChildren(
    make("strong", { textContent: trFill("library-selected-count", { count: ids.length }) }),
    exportAll,
    toCard,
    ...(luts ? [riskAction("lut-prepare", prepare)] : []),
    riskAction("library-delete", removeAll),
    files.some((f) => !f.protected) ? protect(true) : protect(false),
    verify,
    compare,
    clear,
  );
}

/** Read files again, every byte; all of them when `ids` is empty. */
export function verifyFiles(page: LibraryPage, ids: string[]): Promise<void> {
  const { status, verifyAll } = page;
  return working(page, async () => {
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
      await load(page);
    } finally {
      verifyAll.disabled = false;
    }
  });
}
