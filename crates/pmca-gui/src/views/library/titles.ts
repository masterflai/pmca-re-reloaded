/**
 * Library page: titles for the memory sets of a settings file.
 *
 * Most cameras cannot name what is registered under 1, 2 and 3 on the mode
 * dial, so the library keeps the names. They never reach the camera.
 */

import { invoke } from "@tauri-apps/api/core";
import type { LibraryFile } from "../../bindings/LibraryFile";
import type { MemoryPlace } from "../../bindings/MemoryPlace";
import type { MemoryPlaceGroup } from "../../bindings/MemoryPlaceGroup";
import type { MemoryTitles } from "../../bindings/MemoryTitles";
import { make, showDone } from "../../dom";
import { tr, trFill } from "../../i18n";
import { load, working } from "./actions";
import type { LibraryPage } from "./state";

/** The longest title, as the backend checks it. */
const TITLE_MAX = 40;
/** Models on which the order of the memory sets was measured; elsewhere it is assumed. */
const ORDER_MEASURED = ["ILCE-1M2", "ILCE-7CR"];

/** What a place is called: `Photo 2`, `Memory set 5`, `M3`. */
export function placeLabel(place: MemoryPlace): string {
  if (place.group === "card") return place.key;
  if (place.group === "set") return trFill("camset-section-memory", { number: place.number });
  return `${tr(`camset-group-${place.group}`)} ${place.number}`;
}

/** The title fields of a settings file, one row per shooting mode. */
export function titlesEditor(page: LibraryPage, file: LibraryFile, seen: MemoryTitles): HTMLElement {
  const fields = new Map<string, HTMLInputElement>();
  const save = make("button", { i18n: "btn-camset-titles-save" });
  const changed = (): boolean =>
    seen.places.some((place) => (fields.get(place.key)?.value.trim() ?? "") !== (place.title ?? ""));
  const update = (): void => {
    save.disabled = !changed();
  };
  const doSave = (): void =>
    void working(page, async () => {
      const titles = Object.fromEntries([...fields].map(([key, field]) => [key, field.value.trim()]));
      await invoke<LibraryFile>("camset_set_titles", { id: file.id, titles });
      showDone(page.status, tr("camset-titles-saved"));
      await load(page);
    });
  save.addEventListener("click", doSave);

  const cell = (place: MemoryPlace): HTMLElement => {
    const field = make("input", { type: "text", value: place.title ?? "", maxLength: TITLE_MAX });
    field.dataset.place = place.key;
    field.addEventListener("input", update);
    field.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && changed()) doSave();
    });
    fields.set(place.key, field);
    const box = make("div", { className: "camset-title" }, make("label", {}, make("span", { textContent: placeLabel(place) }), field));
    if (place.unused) box.append(make("span", { className: "hint", i18n: "camset-place-unused" }));
    const { suggestion } = place;
    if (suggestion !== null) {
      const take = make("button", { className: "link-button", textContent: trFill("btn-camset-title-take", { title: suggestion }) });
      take.addEventListener("click", () => {
        field.value = suggestion;
        update();
        field.focus();
      });
      box.append(take);
    }
    return box;
  };

  const rows = new Map<MemoryPlaceGroup, HTMLElement>();
  for (const place of seen.places) {
    let row = rows.get(place.group);
    if (!row) {
      row = make("div", { className: "camset-title-row" });
      rows.set(place.group, row);
    }
    row.append(cell(place));
  }
  update();

  const orderAssumed = seen.places.some((place) => place.group === "still") && !ORDER_MEASURED.includes(file.meta.model ?? "");
  const onCard = rows.has("card");
  const sources = [...new Set(seen.places.flatMap((place) => place.suggestedFrom ?? []))].join(", ");
  return make(
    "div",
    { className: "camset-titles" },
    make("p", { className: "hint", i18n: "camset-titles-hint" }),
    ...(orderAssumed ? [make("p", { className: "hint", i18n: "camset-titles-order-hint" })] : []),
    ...(onCard ? [make("p", { className: "hint", i18n: "camset-titles-card-hint" })] : []),
    ...(seen.readable ? [] : [make("p", { className: "hint", i18n: "camset-titles-unread" })]),
    ...(seen.takenFrom ? [make("p", { textContent: trFill("camset-titles-taken", { file: seen.takenFrom }) })] : []),
    ...(sources ? [make("p", { textContent: trFill("camset-titles-suggested-from", { file: sources }) })] : []),
    ...rows.values(),
    make("div", { className: "row" }, save),
  );
}
