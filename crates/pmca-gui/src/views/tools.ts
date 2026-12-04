/** File tools page. */

import { invoke } from "@tauri-apps/api/core";
import {
  card,
  clearStatusState,
  make,
  showBusy,
  showDone,
  showError,
  showErrorKey,
  statusLine,
} from "../dom";
import { browseButton, LIBRARY_ANY, libraryButton, registerDragDrop, setFileDrop } from "../drop";
import type { LibraryKind } from "../bindings/LibraryKind";
import type { ToolOutcome } from "../dto";
import { tr } from "../i18n";
import { riskAction } from "../risk";
import { pluginToolCards } from "./plugins";

/**
 * The file tools.
 *
 * Six operations that need no camera at all — they only ever read and write
 * files on this computer. They lived in the console alone because the console
 * used to be the only front-end, not because there was a reason for it.
 *
 * No gate: nothing here can reach a camera, so there is nothing to protect
 * against.
 */
export function viewTools(host: HTMLElement, scope: "all" | "apps" = "all"): void {
  const status = statusLine();
  const report = make("pre", { className: "shell-output" });

  /** The file dialog filter that suits each operation's input. */
  const INPUT_KIND: Record<string, string> = {
    apk2spk: "apk",
    spk2apk: "spk",
    "print-backup": "usage-log",
    "print-usagelog": "usage-log",
    "guess-firmware": "firmware",
    "xpd-checksum": "any",
  };

  const operation = make("select", { className: "field-select" });
  const operations = [
    ["apk2spk", "tools-apk2spk"],
    ["spk2apk", "tools-spk2apk"],
    ["print-backup", "tools-print-backup"],
    ["print-usagelog", "tools-print-usagelog"],
    ["guess-firmware", "tools-guess-firmware"],
    ["xpd-checksum", "tools-xpd-checksum"],
  ] as const;
  for (const [value, key] of scope === "apps" ? operations.slice(0, 2) : operations) {
    operation.append(make("option", { value, i18n: key }));
  }

  const inputPath = make("input", { type: "text", className: "path-input" });

  const browseInput = browseButton(
    status,
    () => invoke<string | null>("pick_file", { kind: INPUT_KIND[operation.value] ?? "any" }),
    (path) => {
      inputPath.value = path;
    },
  );
  const LIBRARY_KINDS: Record<string, LibraryKind[]> = {
    apk2spk: ["apk"],
    spk2apk: ["spk"],
    "print-backup": ["backup"],
    "print-usagelog": ["usagelog"],
    "guess-firmware": ["firmware"],
  };
  const fromLibrary = libraryButton(
    () => LIBRARY_KINDS[operation.value] ?? LIBRARY_ANY,
    (path) => {
      inputPath.value = path;
    },
  );

  // Drop suffixes per file kind; an empty string matches any name, for "any".
  const INPUT_SUFFIX: Record<string, string[]> = {
    apk: [".apk"],
    spk: [".spk"],
    "usage-log": [".bin"],
    firmware: [".dat"],
    any: [""],
  };
  const claimDrop = (): void =>
    setFileDrop({
      suffixes: INPUT_SUFFIX[INPUT_KIND[operation.value] ?? "any"] ?? [""],
      accept: (path) => {
        inputPath.value = path;
      },
    });
  operation.addEventListener("change", claimDrop);
  claimDrop();
  const dropzone = make(
    "div",
    { className: "dropzone tools-drop" },
    make("span", { className: "hint", i18n: "tools-drop-hint" }),
    make("div", { className: "row" }, browseInput, fromLibrary, inputPath),
  );
  void registerDragDrop(dropzone);

  // The two converters write an output file; the others only print a report.
  const CONVERTER: Record<string, { kind: string; ext: string }> = {
    apk2spk: { kind: "spk", ext: "spk" },
    spk2apk: { kind: "apk", ext: "apk" },
  };
  const outputPath = make("input", { type: "text", className: "path-input" });
  const outputBrowse = browseButton(
    status,
    () => {
      const conv = CONVERTER[operation.value];
      if (!conv) return Promise.resolve(null);
      const stem = (inputPath.value.trim().split(/[\\/]/).pop() ?? "").replace(/\.[^.]*$/, "");
      return invoke<string | null>("pick_save_path", {
        kind: conv.kind,
        name: `${stem || "output"}.${conv.ext}`,
      });
    },
    (path) => {
      outputPath.value = path;
    },
  );
  // Into the library by default: no dialog, and the result is found again where apps are kept.
  const toLibrary = make("input", { type: "checkbox", checked: true });
  const outputPicker = make("div", { className: "row" }, outputBrowse, outputPath);
  const outputLabel = make("label", { className: "field-label", i18n: "tools-output" });
  const outputField = make(
    "div",
    {},
    make("label", { className: "row" }, toLibrary, make("span", { i18n: "tools-to-library" })),
    outputLabel,
    outputPicker,
  );
  const updateOutput = (): void => {
    outputField.hidden = !CONVERTER[operation.value];
    outputLabel.hidden = toLibrary.checked;
    outputPicker.hidden = toLibrary.checked;
  };
  operation.addEventListener("change", updateOutput);
  toLibrary.addEventListener("change", updateOutput);
  updateOutput();

  const runButton = make("button", { className: "primary", i18n: "btn-service-run" });
  runButton.addEventListener("click", async () => {
    const input = inputPath.value.trim();
    if (input === "") {
      showErrorKey(status, "tools-file-required");
      return;
    }
    runButton.disabled = true;
    report.replaceChildren();
    showBusy(status, tr("msg-working"));
    try {
      // A converter's output: the library, the field when set, else the backend's dialog.
      const converter = CONVERTER[operation.value] !== undefined;
      const output = converter && toLibrary.checked ? "library:" : outputPath.value.trim() || null;
      const outcome = await invoke<ToolOutcome | null>("run_tool", {
        operation: operation.value,
        input,
        output,
      });
      if (outcome === null) {
        clearStatusState(status);
        status.textContent = "";
        return;
      }
      showDone(status, outcome.message);
      if (outcome.report !== null) report.textContent = outcome.report.trimEnd();
    } catch (e) {
      showError(status, e);
    } finally {
      runButton.disabled = false;
    }
  });

  host.append(
    card(
      make("h2", { i18n: scope === "apps" ? "page-apk-convert" : "nav-tools" }),
      make("p", { i18n: scope === "apps" ? "apk-convert-hint" : "tools-hint" }),
      make("label", { className: "field-label", i18n: "tools-operation" }),
      operation,
      make("label", { className: "field-label", i18n: "tools-input" }),
      dropzone,
      outputField,
      make("div", { className: "row" }, riskAction("file-tool", runButton)),
      status,
      report,
    ),
  );
  if (scope === "all") pluginToolCards(host);
}
