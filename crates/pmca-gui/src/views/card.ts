/**
 * Memory card (library area): what is exchanged with the camera through its
 * card. One place is chosen at the top, a card or a folder; a switch below
 * picks what to work on: LUTs, settings files (CAMSET) or a firmware update.
 */

import { invoke } from "@tauri-apps/api/core";
import { showView } from "../areas";
import type { LibraryFile } from "../bindings/LibraryFile";
import { card, make, showBusy, showDone, showError, showNotice, showStatus, statusLine, withProgressTarget } from "../dom";
import { errorText, tr, trFill } from "../i18n";
import { askRisk, riskAction } from "../risk";
import { camsetSection } from "./camsets";
import { isCardUpdate, modelsOf, sizeText } from "./library/format";
import type { Cards, LibraryView } from "./library/types";
import { lutSection } from "./luts";

/** The place the sections work on, and a way to keep it still while they do. */
export interface CardPlace {
  /** The card's top folder or the folder chosen; empty when there is none. */
  root(): string;
  /** The place as the list names it. */
  label(): string;
  /** Whether the place is a card the scan found, not a folder picked. */
  isCard(): boolean;
  lock(on: boolean): void;
}

/** One part of the page: its elements, and reading the place again. */
export interface CardSection {
  element: HTMLElement;
  reload(): Promise<void>;
}

type SectionId = "luts" | "camsets" | "firmware";
const SECTIONS: SectionId[] = ["luts", "camsets", "firmware"];

/** Folders the user picked in this session, offered next to the cards. */
const pickedFolders: string[] = [];
/** The section shown last, kept while the program runs. */
let current: SectionId = "luts";
/** A library file another page asked to write, waiting for its section. */
let preset: { section: SectionId; ids: string[] } | null = null;
/** How often the page looks for cards that came or went, in milliseconds. */
const POLL_MS = 3000;

/** Open this page on `section` with the library files `ids` chosen for writing. */
export function openCardWith(section: "luts" | "camsets", ids: string[]): void {
  preset = { section, ids };
  current = section;
  showView("card");
}

/** The library files waiting for `section`, taken once. */
export function takeCardPreset(section: SectionId): string[] {
  if (preset?.section !== section) return [];
  const ids = preset.ids;
  preset = null;
  return ids;
}

export function viewCard(host: HTMLElement): void {
  const status = statusLine();
  const select = make("select", { className: "field-select", id: "card-place" });
  const refresh = make("button", { i18n: "btn-library-refresh" });
  const chooseFolder = make("button", { i18n: "btn-lut-choose-folder" });
  const switchMode = make("button", { i18n: "btn-card-switch", hidden: true });
  let scanned: string[] = [];
  let locked = false;

  const lock = (on: boolean): void => {
    locked = on;
    for (const control of [select, refresh, chooseFolder, switchMode]) control.disabled = on;
  };
  const place: CardPlace = {
    root: () => select.value,
    label: () => select.options[select.selectedIndex]?.textContent ?? select.value,
    isCard: () => scanned.includes(select.value),
    lock,
  };

  const sections: Record<SectionId, CardSection> = {
    luts: lutSection(place),
    camsets: camsetSection(place),
    firmware: firmwareSection(place),
  };
  const stale = new Set<SectionId>(SECTIONS);
  const body = make("div");
  const switcher = make("div", { className: "library-chips card-switch" });

  const show = (id: SectionId): void => {
    current = id;
    for (const chip of switcher.children) {
      const on = (chip as HTMLElement).dataset.section === id;
      chip.classList.toggle("active", on);
      chip.setAttribute("aria-pressed", String(on));
    }
    body.replaceChildren(sections[id].element);
    if (stale.delete(id)) void sections[id].reload();
  };
  for (const id of SECTIONS) {
    const chip = make("button", { className: "library-chip", i18n: `card-section-${id}` });
    chip.dataset.section = id;
    chip.addEventListener("click", () => show(id));
    switcher.append(chip);
  }

  /** The places: cards in the camera first, then other cards, then folders picked. */
  const fillPlaces = async (keep?: string): Promise<void> => {
    const found = await invoke<Cards>("card_list");
    scanned = found.cards.map((c) => c.root);
    const previous = keep ?? select.value;
    select.replaceChildren();
    for (const c of found.cards) {
      const where = c.inCamera
        ? c.slot
          ? trFill("card-in-camera-slot", { slot: c.slot })
          : tr("card-in-camera")
        : tr("card-elsewhere");
      select.append(make("option", { value: c.root, textContent: `${where}: ${c.label || c.root} (${c.root})` }));
    }
    for (const folder of pickedFolders) select.append(make("option", { value: folder, textContent: folder }));
    if ([...select.options].some((o) => o.value === previous)) select.value = previous;
    const connected = (await invoke<string>("camera_presence").catch(() => "none")) === "connected";
    switchMode.hidden = found.cards.some((c) => c.inCamera) || found.cameraWithoutCard || !connected;
    if (select.options.length === 0) {
      showStatus(status, tr(found.cameraWithoutCard ? "card-camera-empty" : "lut-no-place"));
    } else {
      status.textContent = "";
      delete status.dataset.state;
    }
  };

  /** The place changed: every section reads it again when it is shown. */
  const placeChanged = (): void => {
    for (const id of SECTIONS) stale.add(id);
    show(current);
  };

  const guard = async (task: () => Promise<void>): Promise<void> => {
    lock(true);
    try {
      await task();
    } catch (e) {
      showError(status, e);
    } finally {
      lock(false);
    }
  };

  select.addEventListener("change", placeChanged);
  refresh.addEventListener("click", () =>
    void guard(async () => {
      await fillPlaces();
    }).then(placeChanged),
  );
  chooseFolder.addEventListener("click", () =>
    void guard(async () => {
      const folder = await invoke<string | null>("lut_pick_folder");
      if (!folder) return;
      if (!pickedFolders.includes(folder)) pickedFolders.push(folder);
      await fillPlaces(folder);
    }).then(placeChanged),
  );
  switchMode.addEventListener("click", () =>
    void guard(async () => {
      showBusy(status, tr("card-switching"));
      await withProgressTarget(status, () => invoke("switch_camera_mode"));
      for (let attempt = 0; attempt < 10; attempt++) {
        await new Promise((resolve) => setTimeout(resolve, 1000));
        await fillPlaces();
        if (select.options.length > 0) break;
      }
    }).then(placeChanged),
  );

  host.append(
    card(
      make("h2", { i18n: "card-heading" }),
      make("p", { className: "hint", i18n: "card-intro" }),
      make("label", { className: "field-label", htmlFor: "card-place", i18n: "lut-place" }),
      make("div", { className: "row" }, select, riskAction("lut-list", refresh), chooseFolder, riskAction("mass-storage", switchMode)),
      status,
      switcher,
    ),
    body,
  );
  void guard(() => fillPlaces()).then(() => show(current));

  // A camera switched to mass storage or a card put in a reader shows up by
  // itself: the drives are looked at every few seconds while the page is open.
  const watch = window.setInterval(async () => {
    if (!host.isConnected) {
      window.clearInterval(watch);
      return;
    }
    if (locked || document.visibilityState !== "visible") return;
    const found = await invoke<Cards>("card_list").catch(() => null);
    if (!found || locked) return;
    const roots = found.cards.map((c) => c.root);
    if (roots.join("|") === scanned.join("|")) return;
    const before = select.value;
    await fillPlaces();
    if (select.value !== before) placeChanged();
  }, POLL_MS);
}

/**
 * Firmware section: put a camera update from the library on the card as
 * `BODYDATA.DAT`, the way the library's "Copy to memory card" does.
 */
function firmwareSection(place: CardPlace): CardSection {
  const status = statusLine();
  const list = make("div", { className: "plugin-list" });
  const empty = make("p", { className: "hint", i18n: "card-firmware-none", hidden: true });
  const write = make("button", { className: "primary", i18n: "btn-card-write" });
  let files: LibraryFile[] = [];
  const chosen = (): LibraryFile | undefined => {
    const id = (list.querySelector("input:checked") as HTMLInputElement | null)?.value;
    return files.find((f) => f.id === id);
  };
  const update = (): void => {
    write.disabled = !chosen() || !place.root();
  };

  const run = async (file: LibraryFile, overwrite: boolean): Promise<void> => {
    showBusy(status, tr("card-writing-start"));
    try {
      const copy = await withProgressTarget(status, () =>
        invoke<{ path: string; verified: boolean; unchanged: boolean } | null>("library_copy_to_card", {
          id: file.id,
          card: place.root(),
          overwrite,
        }),
      );
      if (copy === null) return;
      showDone(status, trFill(copy.unchanged ? "card-unchanged" : "card-written", { path: copy.path }));
      showNotice(status, tr("card-next-steps"));
    } catch (e) {
      if (errorText(e).includes(tr("card-file-exists")) && (await askRisk("card-write", { message: tr("card-replace-ask"), ok: tr("btn-card-replace") }))) {
        await run(file, true);
        return;
      }
      showError(status, e);
    }
  };

  write.addEventListener("click", () => {
    const file = chosen();
    if (!file) return;
    const question = {
      message: `${trFill("card-confirm", {
        version: file.known?.version ?? file.meta.firmware ?? "?",
        model: modelsOf(file).join(", ") || "?",
        card: place.label(),
        where: place.isCard() ? tr("card-in-camera") : place.root(),
      })}\n\n${tr("card-warning")}`,
      ok: tr("btn-card-write"),
    };
    void (async () => {
      if (!(await askRisk("card-write", question))) return;
      place.lock(true);
      write.disabled = true;
      try {
        await run(file, false);
      } finally {
        place.lock(false);
        update();
      }
    })();
  });

  const element = card(
    make("h2", { i18n: "card-firmware-heading" }),
    make("p", { className: "hint", i18n: "card-firmware-intro" }),
    empty,
    list,
    make("div", { className: "row" }, riskAction("card-write", write)),
    status,
  );
  update();
  return {
    element,
    reload: async () => {
      const view = await invoke<LibraryView>("library_list").catch(() => null);
      files = (view?.listing.files ?? []).filter(isCardUpdate);
      files.sort((a, b) => (modelsOf(a).join() + a.name).localeCompare(modelsOf(b).join() + b.name));
      // The newest update is the one usually wanted.
      const first = files.find((f) => f.newest)?.id ?? files[0]?.id;
      list.replaceChildren(
        ...files.map((file) => {
          const radio = make("input", { type: "radio", name: "card-firmware", value: file.id });
          radio.checked = file.id === first;
          radio.addEventListener("change", update);
          const facts = [modelsOf(file).join(", "), file.known?.version ?? file.meta.firmware, sizeText(file.size)].filter(Boolean).join(" · ");
          return make(
            "label",
            { className: "plugin-row row" },
            radio,
            make("strong", { textContent: file.name }),
            make("span", { className: "hint", textContent: facts }),
          );
        }),
      );
      empty.hidden = files.length > 0;
      update();
    },
  };
}
