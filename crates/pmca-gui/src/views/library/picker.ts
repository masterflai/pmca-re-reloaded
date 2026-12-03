/** The "From the library…" picker other pages open to choose a library file. */

import { invoke } from "@tauri-apps/api/core";
import type { LibraryFile } from "../../bindings/LibraryFile";
import type { LibraryKind } from "../../bindings/LibraryKind";
import { make } from "../../dom";
import { trFill } from "../../i18n";
import { currentCameraModel } from "../../nav";
import { details, modelsOf } from "./format";
import type { LibraryView } from "./types";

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
