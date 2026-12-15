/** Memory view: every value of one camera's settings store, with its names and meanings. */

import { invoke } from "@tauri-apps/api/core";
import type {
  DumpSummary,
  MemoryDetail,
  MemoryGroup,
  MemoryInfo,
  MemoryPage,
  MemoryRow,
  MemorySlot,
  OwnName,
} from "../dto";
import {
  cameraAnswers,
  card,
  clearStatusState,
  make,
  showBusy,
  showDone,
  showError,
  showErrorKey,
  statusLine,
  told,
  withProgressTarget,
} from "../dom";
import { filePicker, libraryButton } from "../drop";
import { tr, trFill } from "../i18n";
import { offerInLibrary } from "./library";
import { hiddenValue, includeSwitch, revealSensitive, revealSwitch, sensitiveNotice, shownMark } from "../privacy";
import { askRisk, riskAction } from "../risk";
import { layoutMap, linksExplanation } from "./image-map";
import { fetchNames, fwNameLabel, settingLabel, tablesText } from "./names";
import { addReferenceEntry } from "./reference";

/** Rows fetched per page of a group. */
const PAGE = 200;

/** Groups opened by themselves when no more rows than this match. */
const AUTO_OPEN = 200;

type Source = "camera" | "file";

/** How a value is shown. */
type Display = "auto" | "hex" | "uint" | "int" | "bits" | "text" | "bcd";
const DISPLAYS: Display[] = ["auto", "hex", "uint", "int", "bits", "text", "bcd"];

/** What the memory view can ask of the page around it. */
export interface MemoryActions {
  /** Open the reference check, where a finding was just added. */
  openReference: () => void;
}

/** The memory actions, and a report when an own name was added or removed. */
interface RowActions extends MemoryActions {
  ownChanged: (had: boolean, has: boolean) => void;
}

/** Read a camera into a dump in the default folder; its path, or null. */
async function readCamera(status: HTMLElement): Promise<string | null> {
  if (!(await cameraAnswers())) {
    await told(tr("compare-camera-off"), tr("btn-ok"), true);
    return null;
  }
  const folder =
    (await invoke<string | null>("compare_default_folder")) ??
    (await invoke<string | null>("compare_pick_folder"));
  if (folder === null) return null;
  const summary = await withProgressTarget(status, () =>
    invoke<DumpSummary>("compare_dump_camera", {
      folder,
      keepImage: false,
      // The file is written with them replaced; this session can still show them.
      includeSensitive: false,
    }),
  );
  void offerInLibrary(status, [summary.path]);
  return summary.path;
}

export function viewMemory(host: HTMLElement, actions: MemoryActions): void {
  let source: Source | null = null;
  let chosenFile: string | null = null;
  const status = statusLine();
  const result = make("div");
  const open = make("button", { className: "primary", i18n: "btn-memory-open" });
  const filePanel = make("div", { className: "cmp-panel" });

  const apply = (): void => {
    filePanel.hidden = source !== "file";
    open.disabled = source === null || (source === "file" && chosenFile === null);
  };
  const picker = filePicker(status, "dump", [".json", ".bin"], "tools-drop-hint", (path) => {
    chosenFile = path === "" ? null : path;
    apply();
  });
  filePanel.append(picker.element);

  const radios = ([
    ["camera", "memory-source-camera", "memory-source-camera-hint"],
    ["file", "memory-source-file", "memory-source-file-hint"],
  ] as const).map(([value, labelKey, hintKey]) => {
    const radio = make("input", { type: "radio", name: "memory-source", value });
    radio.addEventListener("change", () => {
      if (!radio.checked) return;
      source = value;
      apply();
    });
    return make(
      "label",
      { className: "cmp-choice" },
      make("span", { className: "row cmp-choice-head" }, radio, make("span", { className: "cmp-choice-title", i18n: labelKey })),
      make("span", { className: "hint cmp-choice-hint", i18n: hintKey }),
    );
  });

  /** Open `path`; with `after`, over the store on screen so changes show. */
  const show = async (path: string, after: boolean, fromCamera: boolean): Promise<void> => {
    showBusy(status, tr("msg-working"));
    const info = await invoke<MemoryInfo>("memory_open", { path, after, reveal: revealSensitive() });
    if (fromCamera) showDone(status, trFill("compare-saved-to", { path }));
    else {
      clearStatusState(status);
      status.textContent = "";
    }
    result.replaceChildren(...memoryResult(info, actions, show));
  };

  open.addEventListener("click", async () => {
    if (source === null) return;
    if (source === "file" && chosenFile === null) {
      showErrorKey(status, "compare-file-required");
      return;
    }
    open.disabled = true;
    try {
      const path = source === "camera" ? await readCamera(status) : chosenFile;
      if (path !== null) await show(path, false, source === "camera");
    } catch (e) {
      showError(status, e);
    } finally {
      apply();
    }
  });

  apply();
  host.append(
    card(
      make("h2", { i18n: "memory-heading" }),
      make("p", { i18n: "memory-intro" }),
      make("label", { className: "field-label", i18n: "compare-source-question" }),
      ...radios,
      filePanel,
      make("div", { className: "cmp-spaced" }, riskAction("backup-dump", open)),
      status,
    ),
    result,
  );
}

type Reopen = (path: string, after: boolean, fromCamera: boolean) => Promise<void>;

/** The camera, its names, the tools for the whole store, the filters and the groups. */
function memoryResult(info: MemoryInfo, actions: MemoryActions, reopen: Reopen): Node[] {
  const c = info.camera;
  const title = [c.model ?? "?", c.region, c.firmware ? `FW ${c.firmware}` : null, c.build]
    .filter((part) => part)
    .join(" · ");
  const status = statusLine();
  // Side information: a failure here removes the placeholder and leaves the page as it is.
  const mapHost = make("div");
  invoke<DumpSummary>("compare_inspect", { path: info.file })
    .then((summary) => mapHost.replaceWith(layoutMap(summary, true)))
    .catch(() => mapHost.remove());

  const head: Node[] = [
    make("h2", { textContent: title }),
    make("p", { className: "hint cmp-mono", textContent: info.file }),
    make("p", { className: "hint", textContent: tablesText(info.tables) }),
  ];
  let ownCount = info.own;
  const ownLine = make("p", { className: "hint" });
  const clearOwn = make("button", { i18n: "btn-memory-own-clear" });
  const showOwn = (): void => {
    ownLine.textContent = trFill("memory-own-count", { count: ownCount });
    ownLine.hidden = ownCount === 0;
    clearOwn.hidden = ownCount === 0;
  };
  showOwn();
  head.push(ownLine);
  if (info.tables.length === 0) head.push(make("p", { i18n: "memory-no-names" }), fetchNames(true));
  if (info.changed !== null) {
    head.push(make("p", { className: "memory-changed-note", textContent: trFill("memory-changed-count", { count: info.changed }) }));
    if (info.sameCamera === false) head.push(make("p", { className: "warning", i18n: "memory-other-camera" }));
  }
  // Errors of the list's own buttons show under the list, not up at the source.
  const listStatus = statusLine();

  const reread = make("button", { i18n: "btn-memory-reread" });
  reread.addEventListener("click", async () => {
    reread.disabled = true;
    try {
      const path = await readCamera(status);
      if (path !== null) await reopen(path, true, true);
    } catch (e) {
      showError(status, e);
    } finally {
      reread.disabled = false;
    }
  });
  const reopenFile = make("button", { i18n: "btn-memory-reopen" });
  reopenFile.addEventListener("click", async () => {
    try {
      const path = await invoke<string | null>("pick_file", { kind: "dump" });
      if (path !== null) await reopen(path, true, false);
    } catch (e) {
      showError(status, e);
    }
  });
  const reopenFromLibrary = libraryButton(["backup"], (path) => {
    reopen(path, true, false).catch((e: unknown) => showError(status, e));
  });

  const search = make("input", { type: "search", className: "path-input" });
  const display = make("select", { className: "field-select" });
  for (const d of DISPLAYS) display.append(make("option", { value: d, i18n: `memory-display-${d}` }));
  const hideEmpty = make("input", { type: "checkbox", checked: true });
  const onlyNamed = make("input", { type: "checkbox" });
  const onlyTouched = make("input", { type: "checkbox" });
  const onlyWritable = make("input", { type: "checkbox" });
  const onlyChanged = make("input", { type: "checkbox", checked: info.changed !== null && info.changed > 0 });
  const further = make("input", { type: "checkbox" });
  const groups = make("div", { className: "memory-groups" });
  const count = make("p", { className: "hint" });

  const query = () => ({
    text: search.value,
    hideEmpty: hideEmpty.checked,
    onlyNamed: onlyNamed.checked,
    onlyTouched: onlyTouched.checked,
    onlyWritable: onlyWritable.checked,
    onlyChanged: onlyChanged.checked,
    further: further.checked,
  });
  const mode = (): Display => display.value as Display;
  const rowActions: RowActions = {
    ...actions,
    ownChanged: (had, has) => {
      ownCount += Number(has) - Number(had);
      showOwn();
    },
  };

  let generation = 0;
  const reload = async (): Promise<void> => {
    const mine = ++generation;
    try {
      const list = await invoke<MemoryGroup[]>("memory_groups", { query: query() });
      if (mine !== generation) return;
      const total = list.reduce((sum, g) => sum + g.total, 0);
      count.textContent = trFill("memory-match-count", { total, groups: list.length });
      const openAll = list.length === 1 || total <= AUTO_OPEN;
      groups.replaceChildren(...list.map((g) => groupNode(g, query, mode, rowActions, openAll)));
    } catch (e) {
      showError(listStatus, e);
    }
  };

  const csv = make("button", { i18n: "btn-memory-csv" });
  const csvInclude = includeSwitch();
  csv.addEventListener("click", async () => {
    try {
      const path = await invoke<string | null>("memory_export_csv", {
        query: query(),
        includeSensitive: csvInclude.checked(),
      });
      if (path !== null) showDone(listStatus, trFill("compare-saved-to", { path }));
    } catch (e) {
      showError(listStatus, e);
    }
  });
  const exportNames = make("button", { i18n: "btn-memory-export-names" });
  exportNames.addEventListener("click", async () => {
    try {
      const path = await invoke<string | null>("memory_export_names");
      if (path !== null) showDone(listStatus, trFill("compare-saved-to", { path }));
    } catch (e) {
      showError(listStatus, e);
    }
  });
  clearOwn.addEventListener("click", async () => {
    const message = trFill("memory-own-clear-confirm", { count: ownCount, model: c.model ?? "?" });
    if (!(await askRisk("memory-clear-own", { message, ok: tr("btn-memory-own-clear-ok") }))) return;
    try {
      const count = await invoke<number>("memory_clear_own");
      ownCount = 0;
      showOwn();
      showDone(listStatus, trFill("memory-own-cleared", { count }));
      await reload();
    } catch (e) {
      showError(listStatus, e);
    }
  });

  let typing: number | undefined;
  search.addEventListener("input", () => {
    window.clearTimeout(typing);
    typing = window.setTimeout(() => void reload(), 250);
  });
  for (const box of [hideEmpty, onlyNamed, onlyTouched, onlyWritable, onlyChanged, further]) {
    box.addEventListener("change", () => void reload());
  }
  display.addEventListener("change", () => void reload());
  void reload();

  const filter = (box: HTMLInputElement, key: string): HTMLElement =>
    make("label", { className: "row" }, box, make("span", { i18n: key }));
  const filters = [
    filter(hideEmpty, "memory-hide-empty"),
    filter(onlyNamed, "memory-only-named"),
    filter(onlyTouched, "memory-only-touched"),
    filter(onlyWritable, "memory-only-writable"),
  ];
  if (info.changed !== null) filters.push(filter(onlyChanged, "memory-only-changed"));
  if (info.further > 0) filters.push(filter(further, "memory-further"));

  const privacy: Node[] = [sensitiveNotice()];
  if (info.sensitive > 0) {
    privacy.push(
      make("p", { className: "hint", textContent: trFill("sensitive-count", { count: info.sensitive }) }),
      revealSwitch(async () => {
        try {
          await invoke("memory_reveal", { on: revealSensitive() });
          await reload();
        } catch (e) {
          showError(listStatus, e);
        }
      }),
    );
  }

  return [
    card(...head, make("div", { className: "row memory-actions" }, riskAction("backup-dump", reread), reopenFile, reopenFromLibrary), status),
    card(mapHost, linksExplanation()),
    card(
      ...privacy,
      make("label", { className: "field-label", i18n: "memory-search" }),
      search,
      make("label", { className: "field-label", i18n: "memory-display" }),
      display,
      make("div", { className: "row memory-filters" }, ...filters),
      make("div", { className: "row memory-actions" }, csv, exportNames, riskAction("memory-clear-own", clearOwn)),
      csvInclude.element,
      listStatus,
      count,
      groups,
    ),
  ];
}

/** One subsystem, folded; its rows are fetched when it is opened. */
function groupNode(
  group: MemoryGroup,
  query: () => Record<string, unknown>,
  mode: () => Display,
  actions: RowActions,
  open: boolean,
): HTMLElement {
  const summary = make(
    "summary",
    {},
    make("span", { className: "cmp-mono", textContent: group.key }),
    group.label ? ` · ${group.label}` : "",
    make("span", { className: "hint", textContent: ` — ${trFill("memory-group-count", { total: group.total, named: group.named })}` }),
  );
  if (group.changed > 0) {
    summary.append(" ", make("span", { className: "memory-changed-tag", textContent: trFill("memory-group-changed", { count: group.changed }) }));
  }
  const details = make("details", { className: "memory-group" }, summary);
  const body = make("tbody");
  const more = make("button", { i18n: "btn-memory-more" });
  const status = statusLine();
  let shown = 0;
  let loaded = false;

  const load = async (): Promise<void> => {
    try {
      const page = await invoke<MemoryPage>("memory_page", {
        query: { ...query(), group: group.key, offset: shown, limit: PAGE },
      });
      body.append(...page.rows.flatMap((row) => rowNodes(row, mode(), actions)));
      shown += page.rows.length;
      more.hidden = shown >= page.total;
    } catch (e) {
      showError(status, e);
    }
  };
  more.hidden = true;
  more.addEventListener("click", () => void load());
  details.addEventListener("toggle", () => {
    if (!details.open || loaded) return;
    loaded = true;
    void load();
  });

  details.append(
    make(
      "table",
      { className: "analysis-table memory-table" },
      make(
        "thead",
        {},
        make(
          "tr",
          {},
          make("th", { i18n: "compare-col-id" }),
          make("th", { i18n: "compare-col-name" }),
          make("th", { i18n: "compare-col-size" }),
          make("th", { i18n: "memory-col-value" }),
          make("th", { i18n: "memory-col-attr" }),
        ),
      ),
      body,
    ),
    make("div", { className: "row" }, more),
    status,
  );
  details.open = open;
  return details;
}

/** A row, and the folded detail row below it. */
function rowNodes(row: MemoryRow, mode: Display, actions: RowActions): HTMLElement[] {
  const name = make("td", {}, ...nameNodes(row));
  const setOwn = (own: OwnName | null): void => {
    actions.ownChanged(row.own !== undefined, own !== null);
    if (own === null) delete row.own;
    else row.own = own;
    name.replaceChildren(...nameNodes(row));
  };
  const bytes = bytesOf(row.value);
  const valueText = (): string => render(mode, bytes, row) + (row.truncated ? " …" : "");
  const value = row.redacted
    ? make("td", {}, hiddenValue(row.sensitive))
    : make("td", {
        className: "cmp-mono",
        textContent: valueText(),
        title: row.value,
      });
  const mark = (): void => {
    if (!row.redacted && row.sensitive !== undefined) value.append(" ", shownMark(row.sensitive));
  };
  mark();
  const setOwnValue = (label: string | null): void => {
    if (label === null) delete row.ownValue;
    else row.ownValue = label;
    if (!row.redacted) {
      value.textContent = valueText();
      mark();
    }
  };
  const tr_ = make(
    "tr",
    { className: ["memory-row", row.touched ? "memory-touched" : "", row.changed ? "memory-changed" : ""].join(" ").trim() },
    make("td", { className: "cmp-mono addr", textContent: row.id }),
    name,
    make("td", { textContent: String(row.size) }),
    value,
    make("td", { className: "hint", textContent: attrList(row.attrNames, false) }),
  );
  const detailCell = make("td", { colSpan: 5 });
  const detailRow = make("tr", { className: "memory-detail", hidden: true }, detailCell);
  tr_.addEventListener("click", async () => {
    detailRow.hidden = !detailRow.hidden;
    if (detailRow.hidden || detailCell.childElementCount > 0) return;
    try {
      const detail = await invoke<MemoryDetail | null>("memory_detail", { id: row.id });
      if (detail !== null) detailCell.append(...detailNodes(detail, actions, setOwn, setOwnValue));
    } catch (e) {
      const s = statusLine();
      detailCell.append(s);
      showError(s, e);
    }
  });
  return [tr_, detailRow];
}

/** `firmwareUnknown` as `firmware-unknown`. */
function kebabOf(token: string): string {
  return token.replace(/([a-z0-9])([A-Z])/g, "$1-$2").toLowerCase();
}

/** The toolkit's name, the firmware's name and the user's own, as far as known. */
function nameNodes(row: MemoryRow): Node[] {
  const nodes: Node[] = [];
  if (row.name) nodes.push(make("div", { textContent: settingLabel(row.name), title: row.name }));
  const fw = fwNameLabel(row.fwName);
  if (fw !== null) nodes.push(make("div", {}, fw));
  if (row.own?.name) {
    nodes.push(make("div", { className: "memory-own", textContent: row.own.name, title: row.own.note }));
  }
  if (row.memorySet) nodes.push(make("span", { className: "cmp-tag", i18n: "memory-tag-sets", title: tr("memory-slots-explain") }));
  return nodes;
}

/** The elements of a memory-set array, element 0 first, and which slots the working copy matches. */
function slotNodes(slots: MemorySlot[]): Node[] {
  const current = slots.find((s) => s.index === 0);
  const matches = slots.filter((s) => s.index > 0 && s.hex === current?.hex).map((s) => s.index);
  return [
    make(
      "table",
      { className: "analysis-table" },
      ...slots.map((slot) =>
        make(
          "tr",
          {},
          make("th", { textContent: slot.index === 0 ? tr("memory-slot-current") : trFill("memory-slot", { slot: slot.index }) }),
          make("td", { className: "cmp-mono", textContent: slot.hex }),
        ),
      ),
    ),
    make("p", {
      className: "hint",
      textContent: matches.length > 0 ? trFill("memory-slots-working", { slots: matches.join(", ") }) : tr("memory-slots-working-none"),
    }),
  ];
}

/** Everything about one property, its own name to edit, and what to do next. */
function detailNodes(
  d: MemoryDetail,
  actions: MemoryActions,
  setOwn: (own: OwnName | null) => void,
  setOwnValue: (label: string | null) => void,
): Node[] {
  const bytes = bytesOf(d.hex);
  const status = statusLine();
  const facts: [string, string][] = [
    [tr("memory-detail-offset"), `${d.offset} · ${trFill("memory-detail-size", { size: d.row.size, max: d.maxSize })}`],
  ];
  if (d.reset !== null && !d.row.redacted) facts.push([tr("memory-detail-factory"), d.reset]);
  if (d.before !== null && !d.row.redacted) facts.push([tr("memory-detail-before"), d.before]);
  if (d.row.attrNames.length > 0) facts.push([tr("memory-col-attr"), attrList(d.row.attrNames, true)]);
  if (d.row.fwName) {
    const fw = d.row.fwName;
    const origin = fw.conflict ? tr("names-conflict") : tr(`names-evidence-${fw.evidence}`);
    facts.push([tr("memory-detail-fw"), `${fw.name} · ${origin} · ${fw.table}`]);
  }
  if (d.row.fwValue) {
    const v = d.row.fwValue;
    facts.push([tr("memory-detail-fw-value"), `${v.name} · ${tr(`names-evidence-${v.evidence}`)} · ${v.table}`]);
  }
  if (d.partner && !d.partner.memorySets) facts.push([tr("memory-detail-setting"), `${d.partner.id} · ${d.partner.hex}`]);
  if (d.origin) {
    const o = d.origin;
    const state = o.doubt ? tr(`memory-detail-origin-doubt-${kebabOf(o.doubt)}`) : tr("memory-detail-origin-settled");
    facts.push([tr("memory-detail-origin"), `${settingLabel(o.key)} (${o.key}) · ${state}`]);
    for (const seen of o.observations) {
      const where = [seen.model, seen.firmware].filter((s) => s && s !== "*").join(" ");
      facts.push(["", [tr(`memory-detail-origin-method-${seen.method}`), where, seen.source].filter(Boolean).join(" · ")]);
    }
  }
  const factTable = make(
    "table",
    { className: "analysis-table" },
    ...facts.map(([k, v]) => make("tr", {}, make("th", { textContent: k }), make("td", { className: "cmp-mono", textContent: v }))),
  );
  const views = make(
    "table",
    { className: "analysis-table" },
    ...DISPLAYS.filter((m) => m !== "auto" && m !== "hex").map((m) =>
      make("tr", {}, make("th", { i18n: `memory-display-${m}` }), make("td", { className: "cmp-mono", textContent: render(m, bytes, d.row, true) })),
    ),
  );

  const nodes: Node[] = d.row.redacted
    ? [make("div", { className: "notice-block memory-redacted-note" }, make("p", { i18n: "memory-redacted" })), factTable]
    : [
        make("pre", { className: "shell-output memory-dump", textContent: hexDump(bytes) }),
        make("h4", { i18n: "memory-detail-views" }),
        views,
        factTable,
      ];
  if (d.memorySets !== undefined) {
    nodes.push(
      make("h4", { i18n: "memory-slots-heading" }),
      make("p", { className: "hint", i18n: "memory-slots-explain" }),
      ...slotNodes(d.memorySets),
    );
  }
  if (d.partner?.memorySets) {
    nodes.push(
      make("h4", { textContent: trFill("memory-sets-of-setting", { id: d.partner.id }) }),
      make("p", { className: "hint", i18n: "memory-slots-explain" }),
      ...slotNodes(d.partner.memorySets),
    );
  }

  const copy = make("button", { i18n: "btn-memory-copy-id" });
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(d.row.id);
      showDone(status, tr("msg-url-copied"));
    } catch (e) {
      showError(status, e);
    }
  });
  const buttons: HTMLElement[] = [copy];

  // Own names and findings belong to the first image, the one that is written.
  if (!d.row.id.includes(":")) {
    const ownName = make("input", { type: "text", className: "path-input", value: d.row.own?.name ?? "" });
    const ownNote = make("input", { type: "text", className: "path-input", value: d.row.own?.note ?? "" });
    const save = make("button", { i18n: "btn-memory-own-save" });
    const remove = make("button", { i18n: "btn-memory-own-delete", hidden: !d.row.own });
    const store = async (name: string, note: string, done: string): Promise<void> => {
      try {
        await invoke("memory_set_own", { id: d.row.id, name, note });
        // The backend trims, and drops a name whose fields are both empty.
        const own: OwnName | null =
          name.trim() || note.trim()
            ? { name: name.trim(), note: note.trim(), evidence: "camera", values: d.row.own?.values ?? {} }
            : null;
        if (own === null) delete d.row.own;
        else d.row.own = own;
        ownName.value = own?.name ?? "";
        ownNote.value = own?.note ?? "";
        remove.hidden = own === null;
        setOwn(own);
        showDone(status, tr(own === null ? "memory-own-deleted" : done));
      } catch (e) {
        showError(status, e);
      }
    };
    save.addEventListener("click", () => void store(ownName.value, ownNote.value, "memory-own-saved"));
    remove.addEventListener("click", () => void store("", "", "memory-own-deleted"));
    nodes.push(
      make("h4", { i18n: "memory-own-heading" }),
      make("label", { className: "field-label", i18n: "memory-own-name" }),
      ownName,
      make("label", { className: "field-label", i18n: "memory-own-note" }),
      ownNote,
      make("div", { className: "row" }, save, remove),
    );

    // A stored value read as a number can be named by what the camera showed for it;
    // not one that may be sensitive, since the name goes into a plugin made to be shared.
    if (!d.row.redacted && d.row.sensitive === undefined && [1, 2, 4, 8].includes(bytes.length)) {
      const code = integer(bytes, false).toString();
      const valueName = make("input", { type: "text", className: "path-input", value: d.row.ownValue ?? "" });
      const saveValue = make("button", { i18n: "btn-memory-own-value-save" });
      saveValue.addEventListener("click", async () => {
        const label = valueName.value.trim();
        try {
          await invoke("memory_set_value", { id: d.row.id, label });
          if (label === "") delete d.row.ownValue;
          else d.row.ownValue = label;
          setOwnValue(label === "" ? null : label);
          showDone(status, tr(label === "" ? "memory-own-value-deleted" : "memory-own-value-saved"));
        } catch (e) {
          showError(status, e);
        }
      });
      nodes.push(
        make("label", { className: "field-label", textContent: trFill("memory-own-value", { code }) }),
        make("p", { className: "hint", i18n: "memory-own-value-hint" }),
        valueName,
        make("div", { className: "row" }, saveValue),
      );
    }

    const check = make("button", { i18n: "btn-memory-check-elsewhere" });
    check.addEventListener("click", () => {
      const label = d.row.own?.name || (d.row.name ? settingLabel(d.row.name) : "") || d.row.fwName?.name || d.row.id;
      addReferenceEntry({ id: d.row.id, label, variants: [{ label: tr("memory-current-value"), hex: d.hex }] });
      actions.openReference();
    });
    buttons.push(check);
    // A withheld value cannot be carried over: only its stand-in zeros are known.
    check.hidden = d.row.redacted;
  }
  nodes.push(make("div", { className: "row" }, ...buttons), status);
  return nodes;
}

/** Attribute bits in words. */
function attrText(name: string): string {
  const key = name.toLowerCase().replace(/_/g, "-");
  const text = tr(`memory-attr-${key}`);
  return text === `memory-attr-${key}` ? name : text;
}

/** The four bits that each mean "a factory value follows". */
const RESET_BITS: Record<string, string> = {
  HAS_RESET_1: "0x04",
  HAS_RESET_2: "0x10",
  HAS_RESET_3: "0x20",
  HAS_RESET_4: "0x40",
};

/**
 * The attribute bits as one line: the factory-value bits named once, with the
 * raw bits in `detail`. Arrays never carry a factory value, so there the bits
 * keep their raw names.
 */
function attrList(names: string[], detail: boolean): string {
  const resets = names.filter((n) => n in RESET_BITS);
  const parts = names.filter((n) => !(n in RESET_BITS)).map(attrText);
  if (resets.length > 0) {
    if (names.includes("ARRAY_DATA")) {
      parts.push(`${resets.join(", ")} (${tr("memory-attr-reset-array")})`);
    } else {
      const bits = detail ? ` (${resets.map((n) => RESET_BITS[n]).join(", ")})` : "";
      parts.push(`${tr("memory-attr-has-reset")}${bits}`);
    }
  }
  return parts.join(", ");
}

function bytesOf(hex: string): number[] {
  return hex
    .split(/\s+/)
    .filter((b) => b !== "")
    .map((b) => parseInt(b, 16));
}

/** Little-endian integer of 1 to 8 bytes. */
function integer(bytes: number[], signed: boolean): bigint {
  let value = 0n;
  bytes.forEach((b, i) => {
    value |= BigInt(b) << BigInt(8 * i);
  });
  const bits = BigInt(8 * bytes.length);
  if (signed && bytes.length > 0 && (bytes[bytes.length - 1] & 0x80) !== 0) value -= 1n << bits;
  return value;
}

function asNumber(bytes: number[], signed: boolean): string {
  if ([1, 2, 4, 8].includes(bytes.length)) return integer(bytes, signed).toString();
  return bytes.map((b) => (signed && b > 127 ? b - 256 : b).toString()).join(" ");
}

function asText(bytes: number[]): string {
  let end = bytes.length;
  while (end > 0 && bytes[end - 1] === 0) end--;
  const text = bytes
    .slice(0, end)
    .map((b) => (b >= 0x20 && b < 0x7f) || b >= 0xa0 ? String.fromCharCode(b) : "·")
    .join("");
  return `“${text}”`;
}

function asBcd(bytes: number[]): string {
  return bytes.map((b) => [b >> 4, b & 15].map((n) => (n > 9 ? "?" : String(n))).join("")).join(" ");
}

/** Whether the bytes read as text: printable, then nothing but zeros. */
function looksLikeText(bytes: number[]): boolean {
  let end = bytes.length;
  while (end > 0 && bytes[end - 1] === 0) end--;
  if (end < 3) return false;
  return bytes.slice(0, end).every((b) => b >= 0x20 && b < 0x7f);
}

/** A value in one display mode; `full` shows long values whole. */
function render(mode: Display, bytes: number[], row: MemoryRow, full = false): string {
  const cut = full ? bytes : bytes.slice(0, 16);
  const more = !full && bytes.length > 16 ? " …" : "";
  switch (mode) {
    case "hex":
      return row.value === "" ? "–" : bytes.map((b) => b.toString(16).padStart(2, "0")).join(" ");
    case "uint":
      return asNumber(cut, false) + more;
    case "int":
      return asNumber(cut, true) + more;
    case "bits":
      return cut.map((b) => b.toString(2).padStart(8, "0")).join(" ") + more;
    case "text":
      return asText(bytes);
    case "bcd":
      return asBcd(cut) + more;
    case "auto":
      if (row.meaning) return meaningText(row.meaning);
      if (row.ownValue) return row.ownValue;
      if (row.fwValue) return row.fwValue.name;
      if (looksLikeText(bytes)) return asText(bytes);
      if ([1, 2, 4].includes(bytes.length)) return asNumber(bytes, false);
      return render("hex", bytes, row);
  }
}

function meaningText(meaning: string): string {
  if (meaning === "on") return tr("memory-meaning-on");
  if (meaning === "off") return tr("memory-meaning-off");
  return meaning;
}

/** 16 bytes a line: offset, hex, and the bytes as text. */
function hexDump(bytes: number[]): string {
  const lines: string[] = [];
  for (let at = 0; at < bytes.length; at += 16) {
    const line = bytes.slice(at, at + 16);
    const hex = line.map((b) => b.toString(16).padStart(2, "0")).join(" ").padEnd(47, " ");
    const text = line.map((b) => (b >= 0x20 && b < 0x7f ? String.fromCharCode(b) : ".")).join("");
    lines.push(`${at.toString(16).padStart(4, "0")}  ${hex}  ${text}`);
  }
  return lines.join("\n");
}
