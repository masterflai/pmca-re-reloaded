/** Library page: details beside or below the list, and the handle that sets their width. */

import { make } from "../../dom";
import { tr } from "../../i18n";
import type { LibraryPage } from "./state";
import { FEW_FILES, PLACE_KEY, WIDTH_KEY } from "./types";

/** The layout switch, its buttons, the split handle and the width saved last time. */
export interface Layout {
  layoutSwitch: HTMLElement;
  layoutButtons: HTMLButtonElement[];
  handle: HTMLElement;
  savedWidth: number;
}

/** Build the layout switch and the split handle; `relayout` lays the page out again. */
export function makeLayout(detail: HTMLElement, relayout: () => void): Layout {
  // Details beside the list or below it: the user's choice once made, else by the number of files.
  const layoutSwitch = make("div", { className: "library-layout" });
  layoutSwitch.setAttribute("role", "group");
  layoutSwitch.dataset.i18nTitle = "library-detail-layout";
  layoutSwitch.title = tr("library-detail-layout");
  const layoutButtons = (
    [
      ["auto", "library-detail-auto", '<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M5.5 11 8 5l2.5 6M6.4 9h3.2"/>'],
      ["right", "library-detail-beside", '<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M9.5 2.5v11"/>'],
      ["below", "library-detail-below", '<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M1.5 9h13"/>'],
    ] as const
  ).map(([place, key, shape]) => {
    const button = make("button", { className: "library-layout-button" });
    button.dataset.place = place;
    button.dataset.i18nTitle = key;
    button.title = tr(key);
    // Fixed markup from this file, never user data.
    button.innerHTML = `<svg viewBox="0 0 16 16" aria-hidden="true">${shape}</svg>`;
    button.addEventListener("click", () => {
      if (place === "auto") localStorage.removeItem(PLACE_KEY);
      else localStorage.setItem(PLACE_KEY, place);
      relayout();
    });
    layoutSwitch.append(button);
    return button;
  });
  const handle = make("div", { className: "library-split-handle" });
  handle.setAttribute("role", "separator");
  handle.setAttribute("aria-orientation", "vertical");
  handle.dataset.i18nTitle = "library-detail-resize";
  handle.title = tr("library-detail-resize");
  const savedWidth = Number(localStorage.getItem(WIDTH_KEY));
  const setWidth = (px: number): void => {
    const split = handle.parentElement;
    if (!split) return;
    const max = Math.max(260, Math.min(split.clientWidth * 0.7, split.clientWidth - 480));
    const width = Math.round(Math.min(max, Math.max(260, px)));
    split.style.setProperty("--detail-width", `${width}px`);
    localStorage.setItem(WIDTH_KEY, String(width));
  };
  handle.addEventListener("pointerdown", (down) => {
    const split = handle.parentElement;
    if (!split) return;
    down.preventDefault();
    handle.setPointerCapture(down.pointerId);
    const right = split.getBoundingClientRect().right;
    const move = (e: PointerEvent): void => setWidth(right - e.clientX);
    const up = (): void => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  });
  handle.addEventListener("dblclick", () => {
    localStorage.removeItem(WIDTH_KEY);
    handle.parentElement?.style.removeProperty("--detail-width");
  });
  handle.tabIndex = 0;
  handle.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    setWidth(detail.getBoundingClientRect().width + (e.key === "ArrowLeft" ? 24 : -24));
  });
  return { layoutSwitch, layoutButtons, handle, savedWidth };
}

/** Put the details beside or below the list and mark the chosen layout. */
export function placeDetail(page: LibraryPage): void {
  const { layoutButtons, handle } = page.layout;
  const chosen = localStorage.getItem(PLACE_KEY);
  const right = chosen ? chosen === "right" : (page.view?.listing.files.length ?? 0) > FEW_FILES;
  for (const button of layoutButtons) {
    const on = button.dataset.place === (chosen ?? "auto");
    button.classList.toggle("active", on);
    button.setAttribute("aria-pressed", String(on));
  }
  // Under "auto", the layout it picked is marked too, more quietly.
  layoutButtons[1].classList.toggle("implied", !chosen && right);
  layoutButtons[2].classList.toggle("implied", !chosen && !right);
  handle.parentElement?.classList.toggle("below", !right);
}
