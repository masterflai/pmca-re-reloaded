/** Library page: the filter chips, the sortable file table and its keyboard handling. */

import type { LibraryFile } from "../../bindings/LibraryFile";
import { make } from "../../dom";
import { tr, trFill } from "../../i18n";
import { currentCameraModel } from "../../nav";
import { deleteFiles, drawBulk } from "./actions";
import { detailCard } from "./detail";
import { categoryOf, categoryText, details, forCamera, kindLabel, localTime, metaValue, modelsOf, sizeText, sortValue, stateMarks } from "./format";
import { filters, type LibraryPage } from "./state";
import { CATEGORIES, SORT_KEY, TABS } from "./types";

export function draw(page: LibraryPage): void {
  const { chips, tagChips, cleanupRow, platformChips, categoryChips, mineOnly, search, checked, groupBy, tableHost, detail } = page;
  if (!page.view) return;
  const files = page.view.listing.files;
  chips.replaceChildren(
    ...(["all", ...TABS] as const).map((tab) => {
      const inTab = tab === "all" ? files : files.filter((f) => f.tab === tab);
      const bytes = inTab.reduce((sum, f) => sum + f.size, 0);
      const chip = make(
        "button",
        { className: tab === filters.currentTab ? "library-chip active" : "library-chip" },
        make("span", { i18n: `library-tab-${tab}` }),
        ` ${inTab.length}`,
        ...(inTab.length > 0 ? [make("span", { className: "library-chip-size", textContent: ` · ${sizeText(bytes)}` })] : []),
      );
      chip.setAttribute("aria-pressed", String(tab === filters.currentTab));
      chip.addEventListener("click", () => {
        filters.currentTab = tab;
        draw(page);
      });
      return chip;
    }),
  );
  const tags = [...new Set(files.flatMap((f) => f.tags))].sort((a, b) => a.localeCompare(b));
  if (filters.currentTag !== null && !tags.includes(filters.currentTag)) filters.currentTag = null;
  tagChips.hidden = tags.length === 0;
  tagChips.replaceChildren(
    make("span", { className: "field-label", i18n: "library-tags-filter" }),
    ...tags.map((tag) => {
      const chip = make("button", {
        className: tag === filters.currentTag ? "library-chip active" : "library-chip",
        textContent: tag,
      });
      chip.setAttribute("aria-pressed", String(tag === filters.currentTag));
      chip.addEventListener("click", () => {
        filters.currentTag = filters.currentTag === tag ? null : tag;
        draw(page);
      });
      return chip;
    }),
  );
  cleanupRow.hidden = filters.currentTab !== "backup";
  page.camsetRow.hidden = filters.currentTab !== "camset";
  if (filters.currentTab !== "firmware") filters.currentPlatform = null;
  platformChips.hidden = filters.currentTab !== "firmware";
  platformChips.replaceChildren(
    make("span", { className: "field-label", i18n: "library-field-platform" }),
    ...["windows", "macos", "card"].map((platform) => {
      const count = files.filter((f) => f.tab === "firmware" && (f.known?.platform ?? f.meta.platform) === platform).length;
      const chip = make("button", {
        className: platform === filters.currentPlatform ? "library-chip active" : "library-chip",
        textContent: `${tr(`library-platform-${platform}`)} ${count}`,
      });
      chip.setAttribute("aria-pressed", String(platform === filters.currentPlatform));
      chip.addEventListener("click", () => {
        filters.currentPlatform = filters.currentPlatform === platform ? null : platform;
        draw(page);
      });
      return chip;
    }),
  );
  const documents = files.filter((f) => f.kind === "document");
  const categories = [...new Set([...CATEGORIES, ...documents.map((f) => categoryOf(f) ?? "")])].filter((c) => c !== "");
  if (filters.currentTab !== "documents") filters.currentCategory = null;
  categoryChips.hidden = filters.currentTab !== "documents";
  categoryChips.replaceChildren(
    make("span", { className: "field-label", i18n: "library-field-category" }),
    ...categories.map((category) => {
      const count = documents.filter((f) => categoryOf(f) === category).length;
      const chip = make("button", {
        className: category === filters.currentCategory ? "library-chip active" : "library-chip",
        textContent: `${categoryText(category)} ${count}`,
      });
      chip.setAttribute("aria-pressed", String(category === filters.currentCategory));
      chip.addEventListener("click", () => {
        filters.currentCategory = filters.currentCategory === category ? null : category;
        draw(page);
      });
      return chip;
    }),
  );
  const model = currentCameraModel();
  page.shownModel = model;
  mineOnly.disabled = model === null;
  mineOnly.parentElement?.setAttribute("title", model === null ? tr("library-mine-none") : trFill("library-mine-hint", { model }));
  const text = search.value.trim().toLowerCase();
  const shown = files.filter(
    (f) =>
      (filters.currentTab === "all" || f.tab === filters.currentTab) &&
      (filters.currentTag === null || f.tags.includes(filters.currentTag)) &&
      (filters.currentCategory === null || categoryOf(f) === filters.currentCategory) &&
      (filters.currentPlatform === null || (f.known?.platform ?? f.meta.platform) === filters.currentPlatform) &&
      (!filters.onlyChanged || f.integrity === "changed" || f.format === "damaged") &&
      (!filters.onlyMine || forCamera(f, model)) &&
      (text === "" ||
        f.name.toLowerCase().includes(text) ||
        f.path.toLowerCase().includes(text) ||
        f.id.includes(text) ||
        (f.note ?? "").toLowerCase().includes(text) ||
        Object.values(f.memoryTitles).some((t) => t?.toLowerCase().includes(text)) ||
        f.tags.some((t) => t.toLowerCase().includes(text))),
  );
  const direction = page.sort.descending ? -1 : 1;
  shown.sort((a, b) => {
    const x = sortValue(a, page.sort.column);
    const y = sortValue(b, page.sort.column);
    const order = typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y));
    return order * direction || a.path.localeCompare(b.path);
  });
  const extra = filters.currentTab === "all" ? [] : (page.view.columns[filters.currentTab] ?? []);
  const all = make("input", { type: "checkbox" });
  all.setAttribute("aria-label", tr("library-select-all"));
  all.checked = shown.length > 0 && shown.every((f) => checked.has(f.id));
  all.indeterminate = !all.checked && shown.some((f) => checked.has(f.id));
  all.addEventListener("change", () => {
    for (const f of shown) {
      if (all.checked) checked.add(f.id);
      else checked.delete(f.id);
    }
    draw(page);
  });
  /** A column heading that sorts by its column when clicked. */
  const sortable = (column: string, key: string): HTMLElement => {
    const th = make("th", { scope: "col" });
    const button = make("button", { className: "library-sort", i18n: key });
    const active = page.sort.column === column;
    th.setAttribute("aria-sort", active ? (page.sort.descending ? "descending" : "ascending") : "none");
    if (active) button.dataset.arrow = page.sort.descending ? "▼" : "▲";
    button.addEventListener("click", () => {
      page.sort = { column, descending: active ? !page.sort.descending : false };
      localStorage.setItem(SORT_KEY, JSON.stringify(page.sort));
      draw(page);
    });
    th.append(button);
    return th;
  };
  const head = make(
    "tr",
    {},
    make("th", { scope: "col", className: "check" }, all),
    sortable("kind", "library-col-kind"),
    sortable("path", "library-col-name"),
    sortable("state", "library-col-state"),
    ...(filters.currentTab === "documents" ? [sortable("category", "library-field-category")] : []),
    ...extra.map((field) => sortable(field, `library-field-${field}`)),
    ...(filters.currentTab === "all" ? [make("th", { scope: "col", i18n: "library-col-details" })] : []),
    sortable("size", "library-col-size"),
    sortable("modified", "library-col-modified"),
  );
  const columnCount = 6 + extra.length + (filters.currentTab === "all" || filters.currentTab === "documents" ? 1 : 0);
  const body = make("tbody");
  /** Arrow keys move through the rows, Space ticks, Delete deletes. */
  const onKey = (event: KeyboardEvent, file: LibraryFile, index: number): void => {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step !== 0) {
      event.preventDefault();
      const next = shown[Math.min(shown.length - 1, Math.max(0, index + step))];
      page.selected = next.id;
      page.refocus = true;
      draw(page);
    } else if (event.key === " ") {
      event.preventDefault();
      if (checked.has(file.id)) checked.delete(file.id);
      else checked.add(file.id);
      page.refocus = true;
      draw(page);
    } else if (event.key === "Enter") {
      page.selected = file.id;
      page.refocus = true;
      draw(page);
    } else if (event.key === "Delete") {
      event.preventDefault();
      const ids = checked.size > 0 ? [...checked] : [file.id];
      void deleteFiles(page, ids);
    }
  };
  const row = (file: LibraryFile, index: number): HTMLElement => {
    const tick = make("input", { type: "checkbox", checked: checked.has(file.id) });
    tick.setAttribute("aria-label", file.name);
    tick.addEventListener("click", (event) => event.stopPropagation());
    tick.addEventListener("change", () => {
      if (tick.checked) checked.add(file.id);
      else checked.delete(file.id);
      draw(page);
    });
    const name = make("td", { textContent: file.name, title: file.path });
    if (page.duplicateIds.has(file.id)) {
      name.append(" ", make("span", { className: "library-dup", i18n: "library-duplicate" }));
    }
    for (const tag of file.tags) name.append(" ", make("span", { className: "library-tag", textContent: tag }));
    const classes = [file.id === page.selected ? "selected" : "", forCamera(file, model) ? "mine" : ""].join(" ").trim();
    const tr_ = make(
      "tr",
      { className: classes, tabIndex: 0 },
      make("td", { className: "check" }, tick),
      make("td", { className: "nowrap" }, kindLabel(file.kind)),
      name,
      make("td", {}, stateMarks(file, model)),
      ...(filters.currentTab === "documents" ? [make("td", { textContent: categoryText(categoryOf(file) ?? "") })] : []),
      ...extra.map((field) => make("td", { textContent: metaValue(file, field) ?? "–" })),
      ...(filters.currentTab === "all"
        ? [make("td", { textContent: details(file, page.view!.columns) || "–" })]
        : []),
      make("td", { className: "num", textContent: sizeText(file.size) }),
      make("td", { className: "date", textContent: localTime(file.modified) }),
    );
    tr_.dataset.id = file.id;
    const pick = (): void => {
      page.selected = file.id;
      draw(page);
    };
    tr_.addEventListener("click", pick);
    tr_.addEventListener("keydown", (event) => onKey(event, file, index));
    return tr_;
  };
  if (groupBy.checked) {
    const groups = new Map<string, LibraryFile[]>();
    for (const file of shown) {
      const key = modelsOf(file).join(", ");
      groups.set(key, [...(groups.get(key) ?? []), file]);
    }
    const keys = [...groups.keys()].sort((a, b) => (a === "" ? 1 : b === "" ? -1 : a.localeCompare(b)));
    for (const key of keys) {
      const heading = make("th", { colSpan: columnCount, scope: "rowgroup" });
      if (key === "") heading.append(make("span", { i18n: "library-group-none" }));
      else heading.textContent = key;
      heading.append(` (${groups.get(key)!.length})`);
      body.append(make("tr", { className: "library-group" }, heading));
      for (const file of groups.get(key)!) body.append(row(file, shown.indexOf(file)));
    }
  } else {
    shown.forEach((file, index) => body.append(row(file, index)));
  }
  tableHost.replaceChildren(
    shown.length === 0
      ? make("p", { className: "hint", i18n: files.length === 0 ? "library-dialog-none" : "library-none-match" })
      : make("table", { className: "library-table" }, make("thead", {}, head), body),
  );
  if (filters.currentTab === "keys") tableHost.prepend(make("p", { className: "hint", i18n: "library-keys-note" }));
  drawBulk(page);
  const file = files.find((f) => f.id === page.selected) ?? null;
  detail.replaceChildren(file ? detailCard(page, file) : make("p", { className: "hint", i18n: "library-select-hint" }));
  if (page.refocus) {
    page.refocus = false;
    const target = tableHost.querySelector<HTMLElement>(`tr[data-id="${page.selected ?? ""}"]`);
    target?.focus();
    target?.scrollIntoView({ block: "nearest" });
  }
}
