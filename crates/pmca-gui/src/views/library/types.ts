/** Library page: the shapes the backend answers with, and the constants the page parts share. */

import type { LibraryFile } from "../../bindings/LibraryFile";
import type { LibraryKind } from "../../bindings/LibraryKind";
import type { LibraryListing } from "../../bindings/LibraryListing";
import type { LibraryRelocated } from "../../bindings/LibraryRelocated";
import type { LibraryTab } from "../../bindings/LibraryTab";

/** What `library_list` answers: the files and the columns of each group. */
export interface LibraryView {
  listing: LibraryListing;
  columns: Record<LibraryTab, string[]>;
}

export interface LibraryFolder {
  path: string | null;
  chosen: boolean;
}

/** The folder in use after a change, and what was carried into it. */
export interface LibraryMoved {
  folder: LibraryFolder;
  relocated: LibraryRelocated;
}

export type Transfer = "move" | "copy" | "leave";

/** What importing one file did; `file` is null when its `.sha256` disagreed. */
export interface FileImport {
  file: LibraryFile | null;
  sidecar: "none" | "match" | "mismatch";
  source: string;
}

/** What a dropped or picked path brought in: one file, or a folder's counts. */
export interface Imported {
  file: FileImport | null;
  folder: { imported: number; skipped: number; verified: number; mismatched: string[] } | null;
}

export interface VerifyReport {
  checked: number;
  changed: number;
  damaged: number;
  unreadable: number;
}

export const TABS: LibraryTab[] = ["firmware", "camset", "backup", "apps", "luts", "memory", "logs", "keys", "documents", "other"];

/** The labels offered for documents; mirrors `CATEGORIES` in `pmca-app`. */
export const CATEGORIES = ["general", "manual", "service-manual", "changelog"];

/** The kinds worth protecting from the start; mirrors `protected_kind` in `pmca-app`. */
export const PROTECTED_KINDS: LibraryKind[] = ["firmware", "updater", "backup"];

/** A memory card the computer sees; mirrors `pmca_app::card::Card`. */
export interface Card {
  root: string;
  label: string;
  inCamera: boolean;
  slot: number | null;
  free: number | null;
  total: number | null;
  readOnly: boolean;
  hasUpdateFile: boolean;
}

export interface Cards {
  cards: Card[];
  cameraWithoutCard: boolean;
}

/** Sorting and grouping, kept across sessions. */
export const SORT_KEY = "pmca.library.sort";
export const GROUP_KEY = "pmca.library.group";
export const SIDECAR_KEY = "pmca.library.sha256";
/** `right` or `below` once the user chose; absent means decided by the number of files. */
export const PLACE_KEY = "pmca.library.detailPlace";
export const WIDTH_KEY = "pmca.library.detailWidth";
/** Up to this many files the details go below the list unless the user chose otherwise. */
export const FEW_FILES = 20;

export interface Sort {
  column: string;
  descending: boolean;
}

export function storedSort(): Sort {
  try {
    const parsed = JSON.parse(localStorage.getItem(SORT_KEY) ?? "null") as Sort | null;
    if (parsed && typeof parsed.column === "string") return parsed;
  } catch {
    // An unreadable value falls back to the default.
  }
  return { column: "path", descending: false };
}

/** How often the folder is looked at for changes made outside the program. */
export const POLL_MS = 5000;

/** Where a file of a kind can be put to use: the page, its picker and the button text. */
export const USE_IN: Partial<Record<LibraryKind, { view: string; picker: string; label: string }>> = {
  backup: { view: "backup", picker: "backup", label: "btn-library-use-backup" },
  firmware: { view: "firmware", picker: "firmware", label: "btn-library-use-firmware" },
  apk: { view: "install-file", picker: "apk", label: "btn-library-use-apk" },
};
