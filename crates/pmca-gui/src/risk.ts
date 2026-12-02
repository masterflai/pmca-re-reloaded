/**
 * The three risk levels on every action: badge, frame, tab dot and the
 * confirmation each level asks for. The level itself comes from the shared
 * table in `pmca-app` (`bindings/ActionRisk.ts`), never from the view.
 */

import type { Action } from "./bindings/Action";
import { ACTION_RISK } from "./bindings/ActionRisk";
import type { Risk } from "./bindings/Risk";
import { make, riskBadge } from "./dom";
import { tr, trFill } from "./i18n";
import { currentCameraModel } from "./nav";

export type { Action, Risk };
export { riskBadge };

const ORDER: Risk[] = ["safe", "change", "danger"];

export function riskOf(action: Action): Risk {
  return ACTION_RISK[action];
}

/** The higher of the levels, `null` when none is given. */
export function highestRisk(levels: Iterable<Risk>): Risk | null {
  let top = -1;
  for (const level of levels) top = Math.max(top, ORDER.indexOf(level));
  return top < 0 ? null : ORDER[top];
}

/** Actions that work without a camera: on files of this computer only. */
const OFFLINE: ReadonlySet<Action> = new Set<Action>(["file-tool", "diagnose", "library-delete", "memory-clear-own"]);

/**
 * A button framed in its action's colour, with the badge in front.
 *
 * The badge sits beside the button rather than inside it, because translating
 * the button replaces its whole text. The frame disappears with a hidden button.
 * Without a camera on the bus, a camera action is greyed out and says why; it
 * stays clickable, so a camera that the poll has not seen yet is not locked out.
 */
export function riskAction(action: Action, button: HTMLElement): HTMLElement {
  const risk = riskOf(action);
  const frame = make("span", { className: `risk-action risk-${risk}` }, riskBadge(risk), button);
  frame.dataset.risk = risk;
  if (!OFFLINE.has(action)) {
    frame.dataset.needsCamera = "";
    if (document.body.dataset.camera === "none") frame.title = tr("risk-needs-camera");
  }
  return frame;
}

/** Give camera actions their reason while no camera is on the bus, and take it away after. */
export function refreshCameraHints(): void {
  const none = document.body.dataset.camera === "none";
  for (const frame of document.querySelectorAll<HTMLElement>(".risk-action[data-needs-camera]")) {
    frame.title = none ? tr("risk-needs-camera") : "";
  }
}

/** The dot a tab carries for the highest level on its page; none for safe pages. */
export function riskDot(risk: Risk | null | undefined): HTMLElement | null {
  if (!risk || risk === "safe") return null;
  const dot = make("span", { className: `risk-dot risk-${risk}`, title: tr(`risk-${risk}`) });
  dot.setAttribute("role", "img");
  dot.dataset.i18nTitle = `risk-${risk}`;
  return dot;
}

/** What a confirmation shows. */
export interface RiskQuestion {
  /** The text that says what changes (and, for a change, how to take it back). */
  message: string;
  /** Label of the confirming button; names the step. */
  ok: string;
  /** Extra boxes to tick before a dangerous step, as catalogue keys. */
  checks?: string[];
  /** The model to type; defaults to the camera last read in this session. */
  model?: string | null;
}

/**
 * Ask before an action, as its level demands.
 *
 * Safe actions pass without a question. A change asks once. A danger needs
 * every box ticked and the model name typed (or, with no model known, the
 * confirmation word) before its button becomes active.
 */
export function askRisk(action: Action, question: RiskQuestion): Promise<boolean> {
  const risk = riskOf(action);
  if (risk === "safe") return Promise.resolve(true);
  return new Promise((resolve) => {
    const cancel = make("button", { i18n: "btn-cancel" });
    const ok = make("button", { className: "primary", textContent: question.ok });
    const body = make("div", { className: "risk-dialog-body" });
    for (const paragraph of question.message.split("\n\n")) {
      body.append(make("p", { className: "risk-dialog-text", textContent: paragraph }));
    }

    const ready: (() => boolean)[] = [];
    if (risk === "danger") {
      const list = make("div", { className: "risk-checks" });
      for (const key of ["risk-check-cable", "risk-check-own", ...(question.checks ?? [])]) {
        const box = make("input", { type: "checkbox" });
        box.addEventListener("change", update);
        ready.push(() => box.checked);
        list.append(make("label", { className: "row" }, box, make("span", { i18n: key })));
      }
      const model = question.model === undefined ? currentCameraModel() : question.model;
      const expected = model ?? tr("analysis-confirm-word");
      const typed = make("input", { type: "text", className: "risk-type" });
      typed.placeholder = expected;
      typed.spellcheck = false;
      typed.autocomplete = "off";
      typed.addEventListener("input", update);
      ready.push(() => matches(typed.value, expected));
      body.append(
        list,
        make("label", {
          className: "field-label",
          textContent: model
            ? trFill("risk-type-model", { model })
            : trFill("analysis-cli-confirm", { word: expected }),
        }),
        typed,
      );
    }

    const footer = make("div", { className: "row risk-dialog-actions" }, cancel, riskAction(action, ok));
    const dialog = make(
      "dialog",
      { className: `consent-dialog risk-dialog risk-${risk}` },
      make("div", { className: "risk-dialog-head", i18n: `risk-${risk}-header` }),
      body,
      footer,
    );
    if (risk === "danger") dialog.append(make("p", { className: "hint", i18n: "risk-danger-hint" }));

    function update(): void {
      ok.disabled = !ready.every((check) => check());
    }
    update();

    const finish = (result: boolean): void => {
      dialog.close();
      dialog.remove();
      resolve(result);
    };
    cancel.addEventListener("click", () => finish(false));
    ok.addEventListener("click", () => finish(!ok.disabled));
    dialog.addEventListener("cancel", (e) => {
      e.preventDefault();
      finish(false);
    });
    // Inside `.content` so the buttons get the window's button style.
    (document.querySelector(".content") ?? document.body).append(dialog);
    dialog.showModal();
    cancel.focus();
  });
}

/** Typed text against the expected name: case and surrounding spaces do not count. */
function matches(typed: string, expected: string): boolean {
  const a = typed.trim().toLowerCase();
  return a !== "" && (a === expected.trim().toLowerCase() || (expected === tr("analysis-confirm-word") && a === "yes"));
}
