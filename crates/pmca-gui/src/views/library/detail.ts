/** Library page: the detail card of the selected file and what can be done with it. */

import { invoke } from "@tauri-apps/api/core";
import type { LibraryFile } from "../../bindings/LibraryFile";
import { card, confirmed, make, showDone, showError } from "../../dom";
import { presetFilePicker } from "../../drop";
import { showView } from "../../areas";
import { currentLocale, tr, trFill } from "../../i18n";
import { askRisk, riskAction } from "../../risk";
import { openCardWith } from "../card";
import { copyToCard, deleteFiles, load, verifyFiles, working } from "./actions";
import { camsetExtras, lutExtras } from "./extras";
import { categoryOf, categoryText, isCardUpdate, kindLabel, localTime, metaValue, sizeText, thisPlatform } from "./format";
import type { LibraryPage } from "./state";
import { CATEGORIES, USE_IN } from "./types";

/** How long "Note saved" stays beside the button. */
const NOTE_MARK_MS = 4000;
/** The note saved last; the detail is drawn anew after saving, so the mark is kept here. */
let lastNoteSaved: { id: string; at: number; cleared: boolean } | null = null;

/** Everything the file says about itself, and what can be done with it. */
export function detailCard(page: LibraryPage, file: LibraryFile): HTMLElement {
  const { status, sidecar } = page;
  const pairs = make("dl", { className: "fields" });
  const add = (key: string, value: string | null | undefined): void => {
    if (value) pairs.append(make("dt", { i18n: key }), make("dd", { textContent: value }));
  };
  pairs.append(make("dt", { i18n: "library-col-kind" }), make("dd", {}, kindLabel(file.kind)));
  add("library-col-path", file.path);
  add("library-col-size", `${sizeText(file.size)} (${file.size} B)`);
  add("library-col-modified", localTime(file.modified));
  add("library-col-id", file.id);
  if (file.known) {
    const key = file.known.step ? "library-known-step" : "library-known";
    add("library-field-known", trFill(key, { version: file.known.version, models: file.known.models.join(", ") }));
    add("library-field-platform", tr(`library-platform-${file.known.platform}`));
    if (file.known.released) add("library-field-released", new Date(file.known.released).toLocaleDateString(currentLocale));
    if (file.newest) add("library-field-release", tr("library-newest"));
    else if (file.known.step) {
      const later = page.view?.listing.files.find(
        (f) => f.newest && f.known && f.known.models.some((m) => file.known!.models.includes(m)),
      );
      add("library-field-release", later?.known ? trFill("library-step-before", { version: later.known.version }) : tr("library-step"));
    }
  }
  if (file.integrity) add("library-col-state", tr(`library-state-${file.integrity}`));
  if (file.format && file.format !== "not-applicable") add("library-field-format-check", tr(`library-format-${file.format}`));
  if (file.unrecognised) add("library-field-unrecognised", tr(`library-unrecognised-${file.unrecognised}`));
  for (const field of Object.keys(file.meta)) {
    if (field === "sha256" || (field === "platform" && file.known)) continue;
    const value = metaValue(file, field);
    add(`library-field-${field}`, field === "platform" && value ? tr(`library-platform-${value}`) : value);
    if (field === "camera" && value) pairs.append(make("dd", { className: "hint fields-note", i18n: "library-camera-hint" }));
  }
  add("library-field-sha256", file.sha256);
  add("library-field-added", file.added ? localTime(file.added) : null);
  add("library-field-verified", file.verified ? localTime(file.verified) : null);
  if (file.protected) add("library-field-protection", tr("library-state-protected"));

  const others = (page.view?.listing.files ?? []).filter((f) => file.twins.includes(f.id));
  const sharedOfficially = file.known !== null && file.known.models.length > 1;
  const twinNotice =
    others.length === 0
      ? null
      : make(
          "p",
          { className: sharedOfficially ? "hint" : "notice-block" },
          trFill(sharedOfficially ? "library-twins-official" : "library-twins-warning", {
            names: others.map((f) => f.name).join(", "),
          }),
        );

  /** Text documents and the changelog of a firmware's model open in place. */
  const textOf = (id: string, summaryKey: string): HTMLElement => {
    const pre = make("pre", { className: "library-text" });
    const box = make("details", { className: "library-text-box" }, make("summary", { i18n: summaryKey }), pre);
    box.addEventListener("toggle", () => {
      if (!box.open || pre.textContent !== "") return;
      invoke<string>("library_document_text", { id })
        .then((text) => (pre.textContent = text))
        .catch((e) => showError(status, e));
    });
    return box;
  };
  const texts: HTMLElement[] = [];
  if (file.changelog) texts.push(textOf(file.changelog, "library-show-changelog"));
  if (file.kind === "document" && /\.(md|markdown|txt)$/i.test(file.name)) texts.push(textOf(file.id, "library-show-text"));

  const categoryRow = make("div", { className: "row library-tags" });
  if (file.kind === "document") {
    const setCategory = (category: string | null): void =>
      void working(page, async () => {
        await invoke<LibraryFile>("library_category", { id: file.id, category });
        await load(page);
      });
    for (const category of CATEGORIES) {
      const active = categoryOf(file) === category;
      const chip = make("button", {
        className: active ? "library-chip active" : "library-chip",
        textContent: categoryText(category),
      });
      chip.setAttribute("aria-pressed", String(active));
      chip.addEventListener("click", () => setCategory(category));
      categoryRow.append(chip);
    }
    const own = make("input", { type: "text", className: "path-input library-tag-input", maxLength: 32 });
    own.placeholder = tr("library-category-own");
    own.dataset.i18nPlaceholder = "library-category-own";
    own.setAttribute("aria-label", tr("library-category-own"));
    if (file.category && !CATEGORIES.includes(file.category)) own.value = file.category;
    own.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && own.value.trim() !== "") setCategory(own.value.trim());
    });
    categoryRow.append(own);
    if (file.category === null && file.suggestedCategory) {
      categoryRow.append(
        make("span", { className: "hint", textContent: trFill("library-category-suggested", { label: categoryText(file.suggestedCategory) }) }),
      );
    }
  }

  const exportButton = make("button", { i18n: "btn-library-export", disabled: file.kind === "keyfile" });
  exportButton.addEventListener("click", () =>
    void working(page, async () => {
      const written = await invoke<string | null>("library_export", { id: file.id, sha256: sidecar.checked });
      if (written !== null) showDone(status, trFill("library-exported", { path: written }));
    }),
  );
  const copyPath = make("button", { i18n: "btn-library-copy-path" });
  copyPath.addEventListener("click", () =>
    void working(page, async () => {
      await navigator.clipboard.writeText(await invoke<string>("library_path", { id: file.id }));
      showDone(status, tr("library-copied"));
    }),
  );
  const reveal = make("button", { i18n: "btn-library-reveal" });
  reveal.addEventListener("click", () => void working(page, () => invoke("library_reveal", { id: file.id })));
  const remove = make("button", { i18n: "btn-library-delete" });
  remove.addEventListener("click", () => void deleteFiles(page, [file.id]));
  const protect = make("button", { i18n: file.protected ? "btn-library-unprotect" : "btn-library-protect" });
  protect.addEventListener("click", () =>
    void working(page, async () => {
      await invoke<number>("library_protect", { ids: [file.id], on: !file.protected });
      showDone(status, trFill(file.protected ? "library-unprotected-many" : "library-protected-many", { count: 1 }));
      await load(page);
    }),
  );
  const verify = make("button", { i18n: "btn-library-verify" });
  verify.addEventListener("click", () => void verifyFiles(page, [file.id]));

  const changed = file.integrity === "changed";
  const acceptButton = make("button", { i18n: "btn-library-accept" });
  acceptButton.addEventListener("click", async () => {
    const question = { message: trFill("library-accept-confirm", { name: file.name }), ok: tr("btn-library-accept") };
    if (!(await askRisk("library-accept", question))) return;
    await working(page, async () => {
      await invoke<LibraryFile>("library_accept", { id: file.id });
      showDone(status, trFill("library-accepted", { name: file.name }));
      await load(page);
    });
  });

  const newName = make("input", { type: "text", className: "path-input", value: file.name, disabled: file.protected });
  newName.setAttribute("aria-label", tr("library-rename-label"));
  const rename = make("button", { i18n: "btn-library-rename", disabled: file.protected });
  if (file.protected) rename.title = tr("library-protected-hint");
  const doRename = async (): Promise<void> => {
    const name = newName.value.trim();
    if (name === "" || name === file.name) return;
    const ext = (n: string): string => n.slice(n.lastIndexOf(".") + 1).toLowerCase();
    if (ext(name) !== ext(file.name) && !(await confirmed(tr("library-rename-extension"), tr("btn-library-rename")))) {
      return;
    }
    await working(page, async () => {
      const renamed = await invoke<LibraryFile>("library_rename", { id: file.id, name });
      showDone(status, trFill("library-renamed", { path: renamed.path, id: renamed.id }));
      page.selected = renamed.id;
      await load(page);
    });
  };
  rename.addEventListener("click", () => void doRename());
  newName.addEventListener("keydown", (event) => {
    if (event.key === "Enter") void doRename();
  });

  const note = make("textarea", { className: "library-note", value: file.note ?? "", rows: 3, maxLength: 2000 });
  note.placeholder = tr("library-note-placeholder");
  note.dataset.i18nPlaceholder = "library-note-placeholder";
  note.setAttribute("aria-label", tr("library-field-note"));
  const saveNote = make("button", { i18n: "btn-library-note-save" });
  // Active only while there is something to save, so the button tells whether the note is kept.
  const unchanged = (): boolean => note.value.trim() === (file.note ?? "").trim();
  saveNote.disabled = unchanged();
  // Said beside the button, where the eye is; the status line is at the top of the page.
  const noteMark = make("span", { className: "library-note-saved", hidden: true });
  if (lastNoteSaved && lastNoteSaved.id === file.id && Date.now() - lastNoteSaved.at < NOTE_MARK_MS) {
    noteMark.textContent = `✓ ${tr(lastNoteSaved.cleared ? "library-note-cleared" : "library-note-saved")}`;
    noteMark.hidden = false;
    window.setTimeout(() => (noteMark.hidden = true), NOTE_MARK_MS - (Date.now() - lastNoteSaved.at));
  }
  note.addEventListener("input", () => {
    saveNote.disabled = unchanged();
    noteMark.hidden = true;
  });
  const doSaveNote = (): void =>
    void working(page, async () => {
      const text = note.value.trim();
      await invoke<LibraryFile>("library_note", { id: file.id, note: text === "" ? null : text });
      lastNoteSaved = { id: file.id, at: Date.now(), cleared: text === "" };
      showDone(status, tr(text === "" ? "library-note-cleared" : "library-note-saved"));
      await load(page);
    });
  saveNote.addEventListener("click", doSaveNote);
  note.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && !unchanged()) {
      event.preventDefault();
      doSaveNote();
    }
  });

  const tagList = make("div", { className: "row library-tags" });
  for (const tag of file.tags) {
    const drop = make("button", { className: "link-button", textContent: "×" });
    drop.setAttribute("aria-label", trFill("library-tag-remove", { tag }));
    drop.addEventListener("click", () =>
      void working(page, async () => {
        await invoke<LibraryFile>("library_tag", { id: file.id, tag, add: false });
        await load(page);
      }),
    );
    tagList.append(make("span", { className: "library-tag" }, tag, " ", drop));
  }
  const newTag = make("input", { type: "text", className: "path-input library-tag-input", maxLength: 32 });
  newTag.placeholder = tr("library-tag-add");
  newTag.dataset.i18nPlaceholder = "library-tag-add";
  newTag.setAttribute("aria-label", tr("library-tag-add"));
  const addTag = make("button", { i18n: "btn-library-tag-add" });
  const doAddTag = (): void => {
    const tag = newTag.value.trim();
    if (tag === "") return;
    void working(page, async () => {
      await invoke<LibraryFile>("library_tag", { id: file.id, tag, add: true });
      await load(page);
    });
  };
  addTag.addEventListener("click", doAddTag);
  newTag.addEventListener("keydown", (event) => {
    if (event.key === "Enter") doAddTag();
  });

  const target = isCardUpdate(file) ? undefined : USE_IN[file.kind];
  const useIn = target ? make("button", { className: "primary", i18n: target.label }) : null;
  useIn?.addEventListener("click", () =>
    void working(page, async () => {
      presetFilePicker(target!.picker, await invoke<string>("library_path", { id: file.id }));
      showView(target!.view);
    }),
  );
  const toCard = isCardUpdate(file) ? make("button", { className: "primary", i18n: "btn-card-write" }) : null;
  toCard?.addEventListener("click", () => void copyToCard(page, file));
  // LUTs and settings files are written on the memory card page, where the card is chosen.
  const cardSection = file.kind === "lut" ? "luts" : file.kind === "camset" ? "camsets" : null;
  const toCardPage = cardSection ? make("button", { className: "primary", i18n: "btn-card-write" }) : null;
  toCardPage?.addEventListener("click", () => openCardWith(cardSection!, [file.id]));

  // What the update changes, in this project's words, and where Sony describes it.
  const changes: HTMLElement[] = [];
  if (file.known) {
    const notes = file.known.notes.filter((n) => n.code !== "not-stated");
    const list = make(
      "ul",
      { className: "library-notes" },
      ...(notes.length === 0
        ? [make("li", { i18n: "fw-note-not-stated" })]
        : notes.map((n) => make("li", { textContent: trFill(`fw-note-${n.code}`, { item: n.item ?? "" }) }))),
    );
    changes.push(make("h4", { i18n: "library-changes" }), list);
    if (file.known.platform !== "card" && file.known.platform !== thisPlatform()) {
      changes.push(
        make("p", { className: "hint", textContent: trFill("library-platform-other", { platform: tr(`library-platform-${file.known.platform}`) }) }),
      );
    }
    const sonyPage = file.known.page;
    if (sonyPage) {
      const copyLink = make("button", { i18n: "btn-library-sony-page" });
      copyLink.title = sonyPage;
      copyLink.addEventListener("click", () =>
        void working(page, async () => {
          await navigator.clipboard.writeText(sonyPage);
          showDone(status, tr("msg-url-copied-browser"));
        }),
      );
      changes.push(make("div", { className: "row" }, copyLink, make("span", { className: "hint", i18n: "library-sony-page-hint" })));
    }
  }

  return card(
    make("h3", { textContent: file.name }),
    ...(changed
      ? [
          make(
            "div",
            { className: "notice-block library-changed" },
            make("p", { i18n: "library-changed-hint" }),
            riskAction("library-accept", acceptButton),
          ),
        ]
      : []),
    ...(file.format === "damaged" ? [make("p", { className: "notice-block", i18n: "library-damaged-hint" })] : []),
    ...(twinNotice ? [twinNotice] : []),
    pairs,
    make(
      "div",
      { className: "row" },
      ...(useIn ? [useIn] : []),
      ...(toCard ? [riskAction("card-write", toCard)] : []),
      ...(toCardPage ? [toCardPage] : []),
      exportButton,
      reveal,
      copyPath,
      verify,
      protect,
      riskAction("library-delete", remove),
    ),
    ...changes,
    ...(file.kind === "lut" ? lutExtras(page, file) : []),
    ...(file.kind === "camset" ? camsetExtras(page, file) : []),
    ...texts,
    ...(file.kind === "document" ? [make("h4", { i18n: "library-field-category" }), categoryRow] : []),
    make("h4", { i18n: "library-field-note" }),
    note,
    make("div", { className: "row" }, saveNote, noteMark),
    make("h4", { i18n: "library-field-tags" }),
    tagList,
    make("div", { className: "row" }, newTag, addTag),
    make(
      "div",
      { className: "row library-rename" },
      make("label", { className: "field-label", i18n: "library-rename-label" }),
      newName,
      rename,
    ),
    make("p", { className: "hint", i18n: file.protected ? "library-protected-hint" : "library-rename-hint" }),
  );
}
