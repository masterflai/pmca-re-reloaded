/** Backup page: save the camera's Backup.bin to a file and write one back. */

import { invoke } from "@tauri-apps/api/core";
import type { BackupRestoreOutcome } from "../bindings/BackupRestoreOutcome";
import type { BackupSaveOutcome } from "../bindings/BackupSaveOutcome";
import type { DumpSummary } from "../bindings/DumpSummary";
import {
  card,
  clearStatusState,
  confirmed,
  connectingText,
  make,
  RECOVERY_ALLOW_OTHER_CAMERA,
  showBusy,
  showDone,
  showError,
  showErrorKey,
  statusLine,
  withProgressTarget,
} from "../dom";
import { filePicker } from "../drop";
import { isCommandError, tr, trFill } from "../i18n";
import { sensitiveNotice } from "../privacy";
import { askRisk, riskAction } from "../risk";
import { layoutMap } from "./image-map";
import { openInLibraryButton } from "./library";

export function viewBackup(host: HTMLElement): void {
  host.append(
    card(
      make("h2", { i18n: "backup-title" }),
      make(
        "div",
        { className: "notice-block" },
        make("p", { i18n: "backup-intro" }),
        make("p", { className: "hint", i18n: "backup-own-camera" }),
      ),
    ),
    createCard(),
    restoreCard(),
  );
}

/** Save the whole backup image into the library. */
function createCard(): HTMLElement {
  const status = statusLine();
  const mapHost = make("div");
  const next = make("div", { className: "row" });
  const button = make("button", { className: "primary", i18n: "btn-backup-save" });
  button.addEventListener("click", async () => {
    button.disabled = true;
    mapHost.replaceChildren();
    next.replaceChildren();
    try {
      showBusy(status, connectingText());
      const outcome = await withProgressTarget(status, () =>
        invoke<BackupSaveOutcome | null>("backup_save"),
      );
      if (outcome === null) {
        clearStatusState(status);
        status.textContent = "";
      } else {
        showDone(status, trFill("backup-saved-at", { bytes: outcome.bytes, path: outcome.path }));
        // Straight to the file, to note why it was made.
        next.replaceChildren(openInLibraryButton([outcome.path]));
        // The map is extra: a file that cannot be read here leaves the saved backup as it is.
        invoke<DumpSummary>("compare_inspect", { path: outcome.path })
          .then((summary) => mapHost.replaceChildren(layoutMap(summary, true)))
          .catch(() => {});
      }
    } catch (e) {
      showError(status, e);
    } finally {
      button.disabled = false;
    }
  });
  return card(
    make("h3", { i18n: "backup-create-heading" }),
    make("p", { i18n: "backup-create-intro" }),
    make("p", { className: "warning", i18n: "sensitive-backup-complete" }),
    sensitiveNotice(),
    make("div", { className: "row" }, riskAction("backup-save", button)),
    status,
    next,
    mapHost,
  );
}

/** Write a backup image the user picks back to the connected camera. */
function restoreCard(): HTMLElement {
  const status = statusLine();
  const file = filePicker(status, "backup", [".bin"], "backup-drop-hint");
  const button = make("button", { i18n: "btn-backup-restore" });
  button.addEventListener("click", async () => {
    const path = file.path();
    if (path === "") {
      showErrorKey(status, "backup-restore-no-file");
      return;
    }
    // Writing a whole image is the most invasive thing the program does.
    const message = `${trFill("backup-restore-confirm", { path })}\n\n${tr("backup-restore-confirm-2")}`;
    if (
      !(await askRisk("backup-restore", {
        message,
        ok: tr("btn-backup-restore"),
        checks: ["risk-check-backup-own"],
      }))
    ) {
      return;
    }
    button.disabled = true;
    const restore = (allowOtherCamera: boolean) =>
      withProgressTarget(status, () =>
        invoke<BackupRestoreOutcome>("backup_restore", { path, allowOtherCamera }),
      );
    try {
      showBusy(status, connectingText());
      let outcome: BackupRestoreOutcome;
      try {
        outcome = await restore(false);
      } catch (e) {
        // Another body or region: nothing was written, and the message is the
        // whole warning. Going on stays the user's decision.
        if (!(isCommandError(e) && e.recovery === RECOVERY_ALLOW_OTHER_CAMERA)) throw e;
        if (!(await confirmed(e.message, tr("btn-backup-restore-anyway")))) {
          clearStatusState(status);
          status.textContent = "";
          return;
        }
        showBusy(status, connectingText());
        outcome = await restore(true);
      }
      showDone(status, trFill("backup-restored-done", { bytes: outcome.bytes }));
      if (outcome.safetyCopy !== null) {
        status.append(
          " ",
          make("span", {
            className: "hint",
            textContent: trFill("backup-safety-copy", { path: outcome.safetyCopy }),
          }),
        );
      }
    } catch (e) {
      showError(status, e);
    } finally {
      button.disabled = false;
    }
  });
  return card(
    make("h3", { i18n: "backup-restore-heading" }),
    make("p", { i18n: "backup-restore-intro" }),
    make("p", { className: "warning", i18n: "backup-restore-warning" }),
    file.element,
    make("div", { className: "row" }, riskAction("backup-restore", button)),
    status,
  );
}
