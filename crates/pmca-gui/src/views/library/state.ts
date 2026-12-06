/** Library page: the filters kept while the program runs, and the elements and state one page shares. */

import type { LibraryTab } from "../../bindings/LibraryTab";
import type { Layout } from "./layout";
import type { LibraryView, Sort } from "./types";

/** The list filters; module-wide, so they outlive one visit to the page. */
export const filters = {
  /** The filter chosen last, kept while the program runs. */
  currentTab: "all" as LibraryTab | "all",
  /** The document label the documents tab is narrowed to, if any. */
  currentCategory: null as string | null,
  /** Show only files for the connected camera. */
  onlyMine: false,
  /** The platform the firmware tab is narrowed to, if any. */
  currentPlatform: null as string | null,
  /** The tag the list is narrowed to, if any. */
  currentTag: null as string | null,
  /** Show only files whose content changed. */
  onlyChanged: false,
  /** Search text for the next visit to the page, set by another page. */
  presetSearch: null as string | null,
  /** Files to show on the next visit, by absolute path: the first is selected
   * with its note field focused, several are ticked. Set by another page. */
  presetFiles: null as string[] | null,
};

/** The elements of one library page and the state its parts read and change. */
export interface LibraryPage {
  status: HTMLElement;
  folderPath: HTMLElement;
  chooseFolder: HTMLButtonElement;
  defaultFolder: HTMLButtonElement;
  reload: HTMLButtonElement;
  importButton: HTMLButtonElement;
  importFolder: HTMLButtonElement;
  chips: HTMLElement;
  search: HTMLInputElement;
  tableHost: HTMLElement;
  detail: HTMLElement;
  verifyAll: HTMLButtonElement;
  groupBy: HTMLInputElement;
  mineOnly: HTMLInputElement;
  categoryChips: HTMLElement;
  platformChips: HTMLElement;
  sidecar: HTMLInputElement;
  tagChips: HTMLElement;
  cleanupRow: HTMLElement;
  /** The settings tab's row: read from the camera, and the automatic read. */
  camsetRow: HTMLElement;
  bulkBar: HTMLElement;
  layout: Layout;
  view: LibraryView | null;
  selected: string | null;
  sort: Sort;
  /** The folder's state the list was drawn from, to notice outside changes. */
  fingerprint: string | null;
  /** Set while an action runs, so the folder watch does not redraw under it. */
  busy: boolean;
  /** The camera model the list was drawn for. */
  shownModel: string | null;
  /** Put the keyboard focus back on the selected row after the next drawing. */
  refocus: boolean;
  /** Asked once per library folder whether to protect files that came in unprotected. */
  protectAsked: boolean;
  /** Files ticked for a batch action. */
  checked: Set<string>;
  /** Ids found to have the same content as another file. */
  duplicateIds: Set<string>;
}
