/**
 * Library page: the parts of the detail card only some kinds of file have.
 *
 * LUTs: a preview of a test picture before and after the LUT, a camera-ready
 * copy, the user slot the user keeps it in (their own note, the camera does
 * not tell), and photos attached to it. Settings files: titles for their
 * memory sets, and what they hold, record by record, named where an installed
 * name table knows the record, and compared with another settings file.
 */

import { invoke } from "@tauri-apps/api/core";
import type { Attachment } from "../../bindings/Attachment";
import type { CamsetContents } from "../../bindings/CamsetContents";
import type { LibraryFile } from "../../bindings/LibraryFile";
import type { MemoryPlace } from "../../bindings/MemoryPlace";
import type { MemoryTitles } from "../../bindings/MemoryTitles";
import type { PreparedLut } from "../../bindings/PreparedLut";
import { make, showDone, showError, statusLine } from "../../dom";
import { tr, trFill } from "../../i18n";
import { riskAction } from "../../risk";
import { load, selectFiles, working } from "./actions";
import { savedText } from "./format";
import type { LibraryPage } from "./state";
import { placeLabel, titlesEditor } from "./titles";

/** Size of the preview pictures the backend draws. */
const PREVIEW = { width: 360, height: 216 };
/** The input encodings a preview can assume. */
const INPUTS = ["S-Log3", "S-Log2", "HLG", "sRGB"];
/** The tag that keeps a LUT's user slot: `User 3`. */
const SLOT_TAG = /^User (\d{1,2})$/;

/** The MIME type the first bytes of a picture show. */
function imageType(bytes: Uint8Array): string {
  if (bytes[0] === 0x89 && bytes[1] === 0x50) return "image/png";
  if (bytes[0] === 0x52 && bytes[8] === 0x57) return "image/webp";
  if (bytes[0] === 0x47 && bytes[1] === 0x49) return "image/gif";
  return "image/jpeg";
}

/** A data URL for picture bytes; the window's policy allows `data:` pictures only. */
function dataUrl(buffer: ArrayBuffer): Promise<string> {
  const bytes = new Uint8Array(buffer);
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(new Blob([bytes], { type: imageType(bytes) }));
  });
}

function drawRgb(canvas: HTMLCanvasElement, rgb: Uint8Array): void {
  canvas.width = PREVIEW.width;
  canvas.height = PREVIEW.height;
  const context = canvas.getContext("2d");
  if (!context) return;
  const image = context.createImageData(PREVIEW.width, PREVIEW.height);
  for (let i = 0, j = 0; i < rgb.length; i += 3, j += 4) {
    image.data[j] = rgb[i];
    image.data[j + 1] = rgb[i + 1];
    image.data[j + 2] = rgb[i + 2];
    image.data[j + 3] = 255;
  }
  context.putImageData(image, 0, 0);
}

/** Photos attached to `file`: thumbnails, adding and removing, a click shows one large. */
function photos(page: LibraryPage, file: LibraryFile): HTMLElement[] {
  const grid = make("div", { className: "library-photos" });
  const large = make("img", { className: "library-photo-large", hidden: true, alt: "" });
  large.addEventListener("click", () => (large.hidden = true));
  const add = make("button", { i18n: "btn-library-attach" });
  const status = statusLine();
  const draw = async (list: Attachment[]): Promise<void> => {
    grid.replaceChildren();
    for (const item of list) {
      const thumb = make("img", { className: "library-photo", alt: item.name, title: item.name });
      const remove = make("button", { className: "library-photo-remove", textContent: "×", title: tr("btn-remove") });
      remove.setAttribute("aria-label", `${tr("btn-remove")}: ${item.name}`);
      remove.addEventListener("click", () =>
        void working(page, async () => {
          await invoke("library_attachment_remove", { id: file.id, name: item.name });
          await draw(await invoke<Attachment[]>("library_attachments", { id: file.id }));
        }),
      );
      thumb.addEventListener("click", () => {
        large.src = thumb.src;
        large.hidden = false;
      });
      grid.append(make("figure", {}, thumb, remove));
      thumb.src = await dataUrl(await invoke<ArrayBuffer>("library_attachment_data", { id: file.id, name: item.name }));
    }
  };
  add.addEventListener("click", () =>
    void working(page, async () => {
      try {
        const list = await invoke<Attachment[] | null>("library_attach", { id: file.id });
        if (list) await draw(list);
      } catch (e) {
        showError(status, e);
      }
    }),
  );
  void invoke<Attachment[]>("library_attachments", { id: file.id })
    .then(draw)
    .catch((e) => showError(status, e));
  return [make("h4", { i18n: "library-photos-heading" }), grid, large, make("div", { className: "row" }, add), status];
}

/** What only a LUT's detail shows. */
export function lutExtras(page: LibraryPage, file: LibraryFile): HTMLElement[] {
  const status = statusLine();
  const issues = file.meta.sony && file.meta.sony !== "ok" ? file.meta.sony.split(",") : [];

  // Preview of the made-up test picture, before and after.
  const input = make("select", { className: "field-select" });
  for (const option of INPUTS) input.append(make("option", { value: option, textContent: option }));
  input.value = file.meta.input && INPUTS.includes(file.meta.input) ? file.meta.input : "sRGB";
  const before = make("canvas", { className: "lut-preview" });
  const after = make("canvas", { className: "lut-preview" });
  const drawPreview = async (): Promise<void> => {
    try {
      const buffer = await invoke<ArrayBuffer>("lut_preview", { id: file.id, input: input.value });
      const bytes = new Uint8Array(buffer);
      const half = PREVIEW.width * PREVIEW.height * 3;
      drawRgb(before, bytes.subarray(0, half));
      drawRgb(after, bytes.subarray(half));
    } catch (e) {
      showError(status, e);
    }
  };
  input.addEventListener("change", () => void drawPreview());
  void drawPreview();

  // A camera-ready copy, for a grid the camera refuses or a name it does not list.
  const fixable = issues.some((id) => ["grid", "name-characters", "name-too-long"].includes(id));
  const prepare = make("button", { className: "primary", i18n: "btn-lut-prepare" });
  prepare.addEventListener("click", () =>
    void working(page, async () => {
      const done = await invoke<PreparedLut[]>("lut_prepare", { ids: [file.id] });
      await load(page);
      selectFiles(page, done.map((d) => d.path));
      showDone(page.status, trFill("lut-prepared", { path: done[0].path, from: done[0].fromSize, to: done[0].toSize }));
    }),
  );

  // The user slot, kept as a tag; the camera does not say which LUT it holds where.
  const slot = make("select", { className: "field-select" });
  slot.append(make("option", { value: "", textContent: "—" }));
  for (let n = 1; n <= 16; n++) slot.append(make("option", { value: `User ${n}`, textContent: `User ${n}` }));
  const current = file.tags.find((t) => SLOT_TAG.test(t)) ?? "";
  slot.value = current;
  slot.addEventListener("change", () =>
    void working(page, async () => {
      if (current) await invoke("library_tag", { id: file.id, tag: current, add: false });
      if (slot.value) await invoke("library_tag", { id: file.id, tag: slot.value, add: true });
      await load(page);
    }),
  );

  return [
    make("h4", { i18n: "lut-preview-heading" }),
    make("div", { className: "row" }, make("label", { className: "field-label", i18n: "lut-preview-input" }), input),
    make(
      "div",
      { className: "lut-previews" },
      make("figure", {}, before, make("figcaption", { i18n: "lut-preview-before" })),
      make("figure", {}, after, make("figcaption", { i18n: "lut-preview-after" })),
    ),
    make("p", { className: "hint", i18n: "lut-preview-hint" }),
    ...(fixable
      ? [make("p", { className: "hint", i18n: "lut-prepare-hint" }), make("div", { className: "row" }, riskAction("lut-prepare", prepare))]
      : []),
    make("h4", { i18n: "lut-slot-label" }),
    make("div", { className: "row" }, slot),
    make("p", { className: "hint", i18n: "lut-slot-hint" }),
    ...photos(page, file),
    status,
  ];
}

/** What only a settings file's detail shows: titles for its memory sets, and its records on request. */
export function camsetExtras(page: LibraryPage, file: LibraryFile): HTMLElement[] {
  const status = statusLine();
  const titles = make("div");
  /** What each memory set is called, once the backend has told. */
  let places: MemoryPlace[] = [];
  const placesRead = invoke<MemoryTitles>("camset_titles", { id: file.id })
    .then((seen) => {
      places = seen.places;
      titles.replaceChildren(titlesEditor(page, file, seen));
    })
    .catch((e: unknown) => showError(status, e));
  const show = make("button", { i18n: "btn-camset-contents" });
  const against = make("select", { className: "field-select" });
  against.append(make("option", { value: "", textContent: tr("camset-compare-none") }));
  const others = (page.view?.listing.files ?? [])
    .filter((f) => f.kind === "camset" && f.id !== file.id)
    .sort((a, b) => Number(b.meta.model === file.meta.model) - Number(a.meta.model === file.meta.model));
  for (const other of others) {
    const facts = [other.meta.model, other.meta.saved ? savedText(other.meta.saved) : null].filter(Boolean).join(", ");
    against.append(make("option", { value: other.id, textContent: `${other.name} (${facts})` }));
  }
  const onlyDiff = make("input", { type: "checkbox" });
  const onlyNamed = make("input", { type: "checkbox" });
  const section = make("select", { className: "field-select" });
  const summary = make("p", { className: "hint" });
  const body = make("tbody");
  const table = make(
    "table",
    { className: "camset-contents", hidden: true },
    make(
      "thead",
      {},
      make(
        "tr",
        {},
        ...["camset-col-id", "camset-col-name", "camset-col-value", "camset-col-other"].map((key) => make("th", { scope: "col", i18n: key })),
      ),
    ),
    body,
  );
  const controls = make(
    "div",
    { hidden: true },
    make("div", { className: "row" }, make("label", { className: "field-label", i18n: "camset-compare-with" }), against),
    make("div", { className: "row" }, make("label", { className: "field-label", i18n: "camset-section" }), section),
    make(
      "div",
      { className: "row" },
      make("label", { className: "row" }, onlyDiff, make("span", { i18n: "camset-only-differences" })),
      make("label", { className: "row" }, onlyNamed, make("span", { i18n: "camset-only-named" })),
    ),
  );
  let contents: CamsetContents | null = null;

  /** `Photo 1: Birds`, and the other file's title where it is another. */
  const sectionLabel = (n: number): string => {
    const place = places.find((p) => p.key === String(n));
    const name = place ? placeLabel(place) : trFill("camset-section-memory", { number: n });
    const other = others.find((f) => f.id === against.value)?.memoryTitles[String(n)];
    const own = place?.title ?? null;
    const shown = [own, other && other !== own ? `↔ ${other}` : null].filter(Boolean).join(" ");
    return shown ? `${name}: ${shown}` : name;
  };

  const draw = (): void => {
    if (!contents) return;
    const wanted = Number(section.value || "0");
    const rows = contents.entries.filter(
      (e) => e.section === wanted && (!onlyDiff.checked || e.differs) && (!onlyNamed.checked || e.name !== null),
    );
    // A few thousand rows at most; the memory sets are shown one at a time.
    body.replaceChildren(
      ...rows.map((e) =>
        make(
          "tr",
          { className: e.differs ? "differs" : "" },
          make("td", { textContent: `0x${e.id.toString(16).padStart(4, "0")}`, title: e.property ?? "" }),
          make("td", { textContent: e.name ? e.name.name : "", title: e.name ? `${e.name.evidence} · ${e.name.table}` : "" }),
          make("td", { textContent: e.value }),
          make("td", { textContent: e.other ?? "" }),
        ),
      ),
    );
    table.hidden = false;
  };

  const read = async (): Promise<void> => {
    try {
      contents = await invoke<CamsetContents>("camset_contents", { id: file.id, against: against.value || null });
      await placesRead;
      const keep = section.value;
      section.replaceChildren(make("option", { value: "0", textContent: tr("camset-section-live") }));
      for (let n = 1; n <= contents.memorySets; n++) {
        section.append(make("option", { value: String(n), textContent: sectionLabel(n) }));
      }
      section.value = keep && [...section.options].some((o) => o.value === keep) ? keep : "0";
      const differing = contents.entries.filter((e) => e.differs).length;
      summary.textContent = [
        trFill("camset-named-summary", { named: contents.named, total: contents.entries.filter((e) => e.section === 0).length }),
        against.value ? trFill("camset-differences", { count: differing }) : "",
        contents.named === 0 ? tr("camset-no-names") : "",
      ]
        .filter(Boolean)
        .join(" ");
      onlyDiff.disabled = !against.value;
      if (!against.value) onlyDiff.checked = false;
      onlyNamed.disabled = contents.named === 0;
      controls.hidden = false;
      show.hidden = true;
      draw();
    } catch (e) {
      showError(status, e);
    }
  };
  show.addEventListener("click", () => void read());
  against.addEventListener("change", () => void read());
  for (const control of [section, onlyDiff, onlyNamed]) control.addEventListener("change", draw);

  return [
    make("h4", { i18n: "camset-titles-heading" }),
    titles,
    make("h4", { i18n: "camset-contents-heading" }),
    make("p", { className: "hint", i18n: "camset-contents-hint" }),
    make("div", { className: "row" }, show),
    controls,
    summary,
    make("div", { className: "store-list" }, table),
    status,
  ];
}
