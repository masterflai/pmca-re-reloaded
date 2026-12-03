/** Library page: importing files and folders, and moving the library to another folder. */

import { invoke } from "@tauri-apps/api/core";
import type { LibraryFile } from "../../bindings/LibraryFile";
import { clearStatusState, confirmed, make, showBusy, showDone, showError, showNotice, withProgressTarget } from "../../dom";
import { tr, trFill } from "../../i18n";
import { load, working } from "./actions";
import type { LibraryPage } from "./state";
import type { FileImport, Imported, LibraryFolder, LibraryMoved, Transfer } from "./types";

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

export function showFolder(page: LibraryPage, folder: LibraryFolder): void {
  page.folderPath.textContent = folder.path ?? "";
  page.defaultFolder.hidden = !folder.chosen;
}

function imported(page: LibraryPage, file: LibraryFile): void {
  showDone(page.status, trFill("library-imported", { id: file.id, path: file.path, kind: tr(`library-kind-${file.kind}`) }));
  page.selected = file.id;
}

/** Take one file's outcome; a `.sha256` that disagrees is put to the user. */
async function importedFile(page: LibraryPage, result: FileImport): Promise<void> {
  const { status } = page;
  const name = result.source.split(/[\\/]/).pop() ?? result.source;
  if (result.file === null) {
    const anyway = await confirmed(trFill("library-sidecar-ask", { name }), tr("btn-library-import-anyway"));
    if (!anyway) {
      showDone(status, trFill("library-sidecar-not-imported", { name }));
      return;
    }
    const again = await invoke<Imported>("library_import_path", { path: result.source, force: true });
    if (again.file?.file) imported(page, again.file.file);
    showNotice(status, trFill("library-sidecar-mismatch", { name }));
    return;
  }
  imported(page, result.file);
  if (result.sidecar === "match") showNotice(status, trFill("library-sidecar-match", { name }));
}

export async function importedAny(page: LibraryPage, result: Imported): Promise<void> {
  const { status } = page;
  if (result.file) await importedFile(page, result.file);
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
  await load(page);
}

/**
 * Import a dropped or chosen path while the page shows that it is busy.
 *
 * The list refreshes itself afterwards; nothing else has to be pressed.
 */
export async function runImport(page: LibraryPage, path: string): Promise<void> {
  const { status } = page;
  const controls = [page.importButton, page.importFolder, page.reload, page.chooseFolder, page.defaultFolder];
  for (const control of controls) control.disabled = true;
  page.busy = true;
  showBusy(status, tr("library-importing-start"));
  try {
    const result = await withProgressTarget(status, () => invoke<Imported>("library_import_path", { path }));
    page.busy = false;
    await importedAny(page, result);
  } catch (e) {
    showError(status, e);
  } finally {
    page.busy = false;
    for (const control of controls) control.disabled = false;
  }
}

/** Move to another folder (`choose`) or back to the default one, asking first what becomes of the files. */
export async function relocate(page: LibraryPage, choose: boolean): Promise<void> {
  const { status } = page;
  const count = await invoke<number>("library_file_count").catch(() => 0);
  const transfer = count === 0 ? "leave" : await askTransfer(count);
  if (transfer === null) return;
  await working(page, async () => {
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
    showFolder(page, moved.folder);
    page.busy = false;
    await load(page);
    const { files, renamed } = moved.relocated;
    showDone(
      status,
      transfer === "leave"
        ? tr("library-relocated-leave")
        : trFill(transfer === "move" ? "library-relocated-move" : "library-relocated-copy", { files, renamed }),
    );
  });
}
