/** Checking the settings catalogue against the camera or a backup, read-only. */

import { invoke } from "@tauri-apps/api/core";
import type { CatalogCheck } from "../bindings/CatalogCheck";
import type { RemoteCheck } from "../bindings/RemoteCheck";
import { card, confirmed, make, showBusy, showDone, showError, statusLine, withProgressTarget } from "../dom";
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

/** The remote check: per setting the values tried and the places that changed. */
function remoteNodes(report: RemoteCheck, status: HTMLElement): Node[] {
  const confirmedCount = report.rows.filter((r) => r.changed.some((c) => c.key)).length;
  const other = report.rows.filter((r) => r.changed.length > 0 && r.changed.every((c) => !c.key)).length;
  const none = report.rows.filter((r) => !r.error && r.changed.length === 0).length;
  const table = make(
    "table",
    { className: "analysis-table" },
    make(
      "tr",
      {},
      make("th", { i18n: "catalog-check-col-remote" }),
      make("th", { i18n: "catalog-check-col-values" }),
      make("th", { i18n: "catalog-check-col-changed" }),
    ),
    ...report.rows.map((r) => {
      const places = r.error
        ? r.error
        : r.changed.length === 0
          ? tr("remote-check-nothing")
          : r.changed.map((c) => `${c.id} ${c.key ? (c.label ?? settingLabel(c.key)) : "?"}`).join(", ");
      const restored = r.restored ? "" : ` · ${tr("catalog-check-remote-not-restored")}`;
      return make(
        "tr",
        {},
        make("td", { textContent: r.name ?? r.code, title: r.code }),
        make("td", { className: "cmp-mono", textContent: `${r.from} → ${r.to}` }),
        make("td", { textContent: `${places}${restored}` }),
      );
    }),
  );
  const copy = make("button", { i18n: "catalog-check-remote-copy" });
  copy.addEventListener("click", async () => {
    try {
      const text = await invoke<string>("catalog_remote_contribution", { report });
      await navigator.clipboard.writeText(text);
      showDone(status, tr("catalog-check-remote-copied"));
    } catch (e) {
      showError(status, e);
    }
  });
  return [
    make("h3", { textContent: `${report.model} · FW ${report.firmware}` }),
    make("p", {
      textContent: trFill("remote-check-summary", {
        tried: report.rows.length,
        confirmed: confirmedCount,
        other,
        none,
      }),
    }),
    table,
    make("div", { className: "row" }, copy),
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
  const remote = make("button", { i18n: "catalog-check-remote" });
  remote.addEventListener("click", async () => {
    if (!(await confirmed(tr("catalog-check-remote-confirm"), tr("catalog-check-remote")))) return;
    showBusy(status, tr("remote-check-running"));
    result.replaceChildren();
    try {
      const report = await withProgressTarget(status, () => invoke<RemoteCheck>("catalog_check_remote"));
      showDone(status, tr("catalog-check-done"));
      result.replaceChildren(...remoteNodes(report, status));
    } catch (e) {
      showError(status, e);
    }
  });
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
      make("p", { className: "hint", i18n: "catalog-check-remote-hint" }),
      make("div", { className: "row" }, remote),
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
