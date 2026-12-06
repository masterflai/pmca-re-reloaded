/**
 * Areas and their pages: the rail lists the areas, the open area shows its
 * pages as tabs. The list of pages lives once, in `#area-pages` in index.html.
 */

import type { Risk } from "./bindings/Risk";
import { make } from "./dom";
import { tr } from "./i18n";
import { cameraNoteFile } from "./nav";
import { advancedMode } from "./preferences";
import { riskDot } from "./risk";
import { filters } from "./views/library/state";

/** One page: the area it belongs to, its view, its tab label and the highest risk on it. */
export interface Page {
  area: string;
  view: string;
  labelKey: string;
  risk: Risk | null;
}

const LAST_TAB_KEY = "pmca.area.tabs";

let pages: Page[] = [];
let render: (view: string) => void = () => undefined;
/** The page last open in each area, so returning to an area lands there. */
const lastTab = readLastTabs();

function readLastTabs(): Map<string, string> {
  try {
    return new Map(Object.entries(JSON.parse(localStorage.getItem(LAST_TAB_KEY) ?? "{}")));
  } catch {
    return new Map();
  }
}

function saveLastTabs(): void {
  try {
    localStorage.setItem(LAST_TAB_KEY, JSON.stringify(Object.fromEntries(lastTab)));
  } catch {
    /* only a convenience */
  }
}

function readPages(): Page[] {
  const template = document.querySelector<HTMLTemplateElement>("#area-pages");
  return [...(template?.content.querySelectorAll<HTMLElement>("[data-view]") ?? [])].map((entry) => ({
    area: entry.dataset.area ?? "",
    view: entry.dataset.view ?? "",
    labelKey: entry.dataset.label ?? "",
    risk: (entry.dataset.risk as Risk | undefined) ?? null,
  }));
}

function areaItem(area: string): HTMLElement | null {
  return document.querySelector<HTMLElement>(`.nav-item[data-area="${area}"]`);
}

/** The areas in rail order, each with its label key and pages. */
export function areaList(): { area: string; labelKey: string; pages: Page[] }[] {
  return [...document.querySelectorAll<HTMLElement>(".nav-rail .nav-item[data-area]")]
    .filter((item) => !item.hidden)
    .map((item) => {
      const area = item.dataset.area ?? "";
      return {
        area,
        labelKey: item.querySelector<HTMLElement>(".nav-label")?.dataset.i18n ?? "",
        pages: pages.filter((page) => page.area === area),
      };
    });
}

/** Open an area on the page last shown in it, or its first page. */
export function showArea(area: string): void {
  const remembered = lastTab.get(area);
  const page =
    pages.find((p) => p.area === area && p.view === remembered) ?? pages.find((p) => p.area === area);
  if (page) showView(page.view);
}

/** Open a page: mark its area, title the content, lay out the tabs and render it. */
export function showView(view: string): void {
  const page = pages.find((p) => p.view === view) ?? pages[0];
  for (const item of document.querySelectorAll<HTMLElement>(".nav-item[data-area]")) {
    item.classList.toggle("active", item.dataset.area === page.area);
  }
  const title = document.querySelector<HTMLElement>("#area-title");
  const titleKey = areaItem(page.area)?.querySelector<HTMLElement>(".nav-label")?.dataset.i18n;
  if (title && titleKey) {
    title.dataset.i18n = titleKey;
    title.textContent = tr(titleKey);
  }
  renderTabs(page);
  lastTab.set(page.area, page.view);
  saveLastTabs();
  render(page.view);
}

function renderTabs(current: Page): void {
  const bar = document.querySelector<HTMLElement>("#area-tabs");
  if (!bar) return;
  const siblings = pages.filter((p) => p.area === current.area);
  bar.hidden = siblings.length < 2;
  bar.replaceChildren(
    ...siblings.map((page) => {
      const dot = riskDot(page.risk);
      const tab = make(
        "button",
        { className: page === current ? "tab active" : "tab" },
        make(
          "span",
          { className: "tab-head" },
          make("span", { className: "tab-label", i18n: page.labelKey }),
          ...(dot ? [dot] : []),
        ),
      );
      tab.setAttribute("role", "tab");
      tab.setAttribute("aria-selected", String(page === current));
      tab.addEventListener("click", () => showView(page.view));
      return tab;
    }),
  );
}

/** The workshop's lock is a hint that advanced mode is off; nothing is locked by it. */
function refreshWorkshopLock(): void {
  const item = areaItem("workshop");
  const lock = item?.querySelector<SVGElement>(".nav-lock");
  if (!item || !lock) return;
  const locked = !advancedMode();
  lock.toggleAttribute("hidden", !locked);
  if (locked) item.dataset.i18nTitle = "area-workshop-locked";
  else delete item.dataset.i18nTitle;
  item.title = locked ? tr("area-workshop-locked") : "";
}

/** Read the pages, wire the rail and the camera card, and open the first page. */
export function setupAreas(renderView: (view: string) => void): void {
  render = renderView;
  pages = readPages();
  for (const item of document.querySelectorAll<HTMLElement>(".nav-item[data-area]")) {
    item.addEventListener("click", () => showArea(item.dataset.area ?? ""));
  }
  document.querySelector("#camera-status")?.addEventListener("click", (event) => {
    // The note of an automatic settings read leads to that file; the rest of the card to the camera.
    const saved = cameraNoteFile();
    if (saved && (event.target as HTMLElement).closest("#camera-status-hint")) {
      filters.presetFiles = [saved];
      filters.presetSearch = "";
      showView("files");
      return;
    }
    showView("info");
  });
  document.addEventListener("pmca-advanced", refreshWorkshopLock);
  refreshWorkshopLock();
  showView("welcome");
}
