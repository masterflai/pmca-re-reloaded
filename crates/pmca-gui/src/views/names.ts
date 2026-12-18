/** Firmware names that plugins bring: how they are shown, and where more are fetched. */

import { invoke } from "@tauri-apps/api/core";
import { make } from "../dom";
import type { FwName, NameTableInfo } from "../dto";
import { tr, trFill } from "../i18n";
import { pluginSources } from "./plugins";

/** How a name is known, in the window's language. */
function evidenceText(fw: FwName): string {
  return fw.conflict ? tr("names-conflict") : tr(`names-evidence-${fw.evidence}`);
}

/**
 * A firmware name beside a property, with where it comes from on hover.
 *
 * Set apart from the toolkit's own names: it is only shown, never acted on.
 */
export function fwNameLabel(fw: FwName | undefined): HTMLElement | null {
  if (fw === undefined) return null;
  return make("span", {
    className: fw.conflict ? "fw-name conflict" : "fw-name",
    textContent: fw.name,
    title: `${evidenceText(fw)} · ${fw.table}`,
  });
}

/** English labels of the catalogue's settings, by key; loaded once at start. */
let englishLabels: Record<string, string> = {};

/** Fetch the English labels of the catalogue. */
export async function loadSettingLabels(): Promise<void> {
  englishLabels = await invoke<Record<string, string>>("catalog_labels").catch(() => ({}));
}

/**
 * The label of one of the program's own setting keys, or the key itself where there is none.
 *
 * Always English, whatever the window's language: memory cells read the same as
 * the catalogue and the tables they are compared with.
 */
export function settingLabel(key: string): string {
  return englishLabels[key] ?? key;
}

/** Installed tables as one line, `plugin/table (977)`; none at all says nothing. */
export function tablesText(tables: NameTableInfo[]): string | null {
  if (tables.length === 0) return null;
  const list = tables.map((t) => `${t.plugin}/${t.id} (${t.entries})`).join(", ");
  return trFill("names-line", { tables: list });
}

/** The installed name tables in one line, filled in once the backend answers. */
export function namesLine(): HTMLElement {
  const line = make("p", { className: "hint" });
  invoke<NameTableInfo[]>("names_tables", { model: null })
    .then((tables) => {
      const text = tablesText(tables);
      if (text === null) line.remove();
      else line.textContent = text;
    })
    .catch(() => line.remove());
  return line;
}

/** A fold-away, optional list of the plugins the user's sources offer, for further names. */
export function fetchNames(open = false): HTMLDetailsElement {
  const details = make(
    "details",
    { className: "analysis-info", open },
    make("summary", { i18n: "names-fetch" }),
    make("p", { className: "hint", i18n: "names-optional" }),
    make("p", { className: "hint", i18n: "names-fetch-hint" }),
  );
  let filled = false;
  const fill = (): void => {
    if (filled || !details.open) return;
    filled = true;
    details.append(...pluginSources(() => undefined));
  };
  details.addEventListener("toggle", fill);
  fill();
  return details;
}
