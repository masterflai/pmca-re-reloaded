/** Checking the settings catalogue against the camera or a backup, read-only. */

import { invoke } from "@tauri-apps/api/core";
import type { CatalogCheck } from "../bindings/CatalogCheck";
import { card, make, showBusy, showDone, showError, statusLine, withProgressTarget } from "../dom";
import { tr, trFill } from "../i18n";
import { settingLabel } from "./names";

/** The outcome of one place in the window's language. */
function outcomeText(outcome: string): string {
  const key = outcome.replace(/([a-z0-9])([A-Z])/g, "$1-$2").toLowerCase();
  return tr(`catalog-check-${key}`);
}

/** The report: a summary and the places that did not fit, or all of them. */
function reportNodes(report: CatalogCheck): Node[] {
  const showAll = make("input", { type: "checkbox" });
  const table = make("table", { className: "analysis-table" });
  const fill = (): void => {
    const rows = report.rows.filter((r) => showAll.checked || r.outcome !== "consistent");
    table.replaceChildren(
      make(
        "tr",
        {},
        make("th", { i18n: "catalog-check-col-id" }),
        make("th", { i18n: "catalog-check-col-setting" }),
        make("th", { i18n: "catalog-check-col-result" }),
      ),
      ...rows.map((r) => {
        const doubt = r.doubt ? ` · ${tr(`memory-detail-origin-doubt-${r.doubt.replace(/([a-z])([A-Z])/g, "$1-$2").toLowerCase()}`)}` : "";
        return make(
          "tr",
          {},
          make("td", { className: "cmp-mono", textContent: r.id }),
          make("td", { textContent: r.label ?? settingLabel(r.key), title: r.key }),
          make("td", { textContent: `${outcomeText(r.outcome)}${doubt}` }),
        );
      }),
    );
  };
  showAll.addEventListener("change", fill);
  fill();
  const head = `${report.model ?? "?"} · FW ${report.firmware ?? "?"}`;
  return [
    make("h3", { textContent: head }),
    make("p", {
      textContent: trFill("catalog-check-summary", {
        total: report.rows.length,
        consistent: report.consistent,
        failed: report.failed,
      }),
    }),
    make("label", { className: "app-entry" }, showAll, make("span", { i18n: "catalog-check-show-all" })),
    table,
  ];
}

/** The check: from the connected camera, or from a backup file and its firmware version. */
export function viewCatalogCheck(host: HTMLElement): void {
  const status = statusLine();
  const result = make("div");
  const run = async (work: () => Promise<CatalogCheck>): Promise<void> => {
    showBusy(status, tr("catalog-check-running"));
    result.replaceChildren();
    try {
      const report = await withProgressTarget(status, work);
      showDone(status, tr("catalog-check-done"));
      result.replaceChildren(...reportNodes(report));
    } catch (e) {
      showError(status, e);
    }
  };
  const camera = make("button", { className: "primary", i18n: "catalog-check-camera" });
  camera.addEventListener("click", () => void run(() => invoke<CatalogCheck>("catalog_check_camera")));
  const firmware = make("input", { type: "text", className: "path-input", placeholder: "2.01" });
  const file = make("button", { i18n: "catalog-check-file" });
  file.addEventListener("click", async () => {
    const path = await invoke<string | null>("pick_file", { kind: "backup" }).catch(() => null);
    if (path) void run(() => invoke<CatalogCheck>("catalog_check_file", { path, firmware: firmware.value }));
  });
  host.append(
    card(
      make("h2", { i18n: "catalog-check-heading" }),
      make("p", { className: "hint", i18n: "catalog-check-intro" }),
      make("div", { className: "row" }, camera),
      make(
        "div",
        { className: "row" },
        file,
        make("label", { className: "app-entry" }, make("span", { i18n: "catalog-check-firmware" }), firmware),
      ),
      status,
      result,
    ),
  );
}
