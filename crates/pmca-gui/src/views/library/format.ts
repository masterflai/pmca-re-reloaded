/** Library page: how a file's size, time, kind, state and details are put into words and sorted. */

import type { LibraryFile } from "../../bindings/LibraryFile";
import type { LibraryKind } from "../../bindings/LibraryKind";
import type { LibraryTab } from "../../bindings/LibraryTab";
import { make } from "../../dom";
import { currentLocale, tr } from "../../i18n";
import { CATEGORIES } from "./types";

/** The platform this window runs on, in the terms of the firmware list. */
export function thisPlatform(): "windows" | "macos" | "linux" {
  const agent = navigator.userAgent;
  if (agent.includes("Windows")) return "windows";
  if (agent.includes("Mac")) return "macos";
  return "linux";
}

/** An update the camera installs from a memory card. */
export function isCardUpdate(file: LibraryFile): boolean {
  return file.kind === "firmware" && file.meta.container === "UFU";
}

export function sizeText(size: number): string {
  const units: [number, string][] = [
    [1 << 30, "GiB"],
    [1 << 20, "MiB"],
    [1 << 10, "KiB"],
  ];
  for (const [unit, name] of units) {
    if (size >= unit) return `${(size / unit).toFixed(1)} ${name}`;
  }
  return `${size} B`;
}

/** The Sony check's findings in words; "ok" when there are none. */
export function sonyText(issues: string[]): string {
  return issues.length === 0 ? tr("lut-sony-ok") : issues.map((id) => tr(`lut-issue-${id}`)).join(", ");
}

/** A camera's save time `YYYYMMDD_hhmmss` as `YYYY-MM-DD hh:mm`; other text as it is. */
export function savedText(saved: string): string {
  const m = /^(\d{4})(\d{2})(\d{2})_(\d{2})(\d{2})\d{2}$/.exec(saved);
  return m ? `${m[1]}-${m[2]}-${m[3]} ${m[4]}:${m[5]}` : saved;
}

export function metaValue(file: LibraryFile, field: string): string | null {
  // The Sony check is stored as ids; the list shows them in words.
  if (field === "sony" && file.meta.sony) return sonyText(file.meta.sony === "ok" ? [] : file.meta.sony.split(","));
  if (field === "saved" && file.meta.saved) return savedText(file.meta.saved);
  return (file.meta as Record<string, string | null>)[field] ?? null;
}

/** The first two details the file's group shows, for the "All" view. */
export function details(file: LibraryFile, columns: Record<LibraryTab, string[]>): string {
  return (columns[file.tab] ?? [])
    .map((field) => metaValue(file, field))
    .filter((v): v is string => v !== null)
    .slice(0, 2)
    .join(" · ");
}

export function kindLabel(kind: LibraryKind): HTMLElement {
  return make("span", { i18n: `library-kind-${kind}` });
}

/** The models a file names: its own words, or those of the official file it is. */
export function modelsOf(file: LibraryFile): string[] {
  if (file.known) return file.known.models;
  return file.meta.model ? file.meta.model.split(", ") : [];
}

/** Whether a file is for the camera that is connected now. */
export function forCamera(file: LibraryFile, model: string | null): boolean {
  return model !== null && modelsOf(file).some((m) => m.toLowerCase() === model.toLowerCase());
}

/** A time as the computer's clock shows it, in the window's language. */
export function localTime(iso: string | null | undefined): string {
  if (!iso) return "–";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return new Intl.DateTimeFormat(currentLocale, { dateStyle: "medium", timeStyle: "short" }).format(date);
}

/** A document's label in words: an offered one translated, the user's own as written. */
export function categoryText(category: string): string {
  return CATEGORIES.includes(category) ? tr(`library-category-${category}`) : category;
}

export function categoryOf(file: LibraryFile): string | null {
  return file.category ?? file.suggestedCategory ?? null;
}

/** Only what deviates is marked; "official", "newest" and "for my camera" are words. */
export function stateMarks(file: LibraryFile, model: string | null): HTMLElement {
  const marks = make("span", { className: "library-state" });
  const mark = (className: string, key: string, symbol: string): void => {
    const span = make("span", { className: `library-mark ${className}`, textContent: symbol, title: tr(key) });
    span.dataset.i18nTitle = key;
    span.setAttribute("role", "img");
    span.setAttribute("aria-label", tr(key));
    marks.append(span);
  };
  const badge = (className: string, key: string): void => {
    marks.append(make("span", { className: `library-badge ${className}`, i18n: key }));
  };
  if (file.integrity === "changed") mark("warn", "library-state-changed", "≠");
  else if (file.integrity === "new") mark("info", "library-state-new", "+");
  if (file.format === "damaged") mark("bad", "library-state-damaged", "✕");
  if (file.protected) mark("info", "library-state-protected", "⛉");
  if (file.note) mark("info", "library-field-note", "✎");
  if (file.known) badge("ok", file.known.step ? "library-badge-step" : "library-badge-official");
  if (file.newest) badge("ok", "library-badge-newest");
  if (file.twins.length > 0 && !(file.known && file.known.models.length > 1)) badge("warn", "library-duplicate");
  if (forCamera(file, model)) badge("accent", "library-badge-mine");
  // Only while the bytes are still the ones read from the camera.
  if (file.origin === "camera" && file.integrity === "unchanged") {
    const span = make("span", {
      className: "library-badge ok",
      i18n: "library-badge-from-camera",
      title: tr("library-badge-from-camera-hint"),
    });
    span.dataset.i18nTitle = "library-badge-from-camera-hint";
    marks.append(span);
  }
  return marks;
}

/** A value to sort by for a column. */
export function sortValue(file: LibraryFile, column: string): string | number {
  switch (column) {
    case "path":
      return file.name.toLowerCase();
    case "kind":
      return file.kind;
    case "size":
      return file.size;
    case "modified":
      return file.modified ?? "";
    case "id":
      return file.id;
    case "state":
      return `${file.integrity === "changed" ? 0 : 1}${file.format === "damaged" ? 0 : 1}${file.newest ? 0 : 1}${file.known ? 0 : 1}`;
    case "category":
      return categoryText(categoryOf(file) ?? "").toLowerCase();
    default:
      return (metaValue(file, column) ?? "").toLowerCase();
  }
}
