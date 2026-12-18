/** Welcome page and the help pages: is my camera supported, where to find what, your data. */

import { areaList, showView } from "../areas";
import { card, make } from "../dom";
import { keyCard, keyStatus } from "../keys";
import { hostPlatform } from "../platform";

/** Set once the user has dismissed the key-import card, so it stays gone. */
const KEY_CARD_DISMISSED = "pmca.welcome.keys-dismissed";

// ---------------------------------------------------------------------------
// Views
// ---------------------------------------------------------------------------

/**
 * The page the window opens on: what the toolkit is for, and where things are.
 *
 * Deliberately makes no backend call. This is the first thing a new user sees,
 * and it has to render before a camera is plugged in; probing for one here
 * would greet them with a failure that means nothing is wrong.
 */
export function viewWelcome(host: HTMLElement): void {
  const intro = card(
    make("h2", { i18n: "welcome-intro-heading" }),
    make("p", { i18n: "welcome-intro-body" }),
  );
  const openInfo = make("button", { className: "primary", i18n: "nav-camera-open-info" });
  openInfo.addEventListener("click", () => showView("info"));
  host.append(
    intro,
    card(
      make("h2", { i18n: "welcome-start-heading" }),
      make("p", { i18n: "welcome-start-body" }),
      make("div", { className: "row" }, openInfo),
      make("p", { className: "hint", i18n: "usb-mode-advice" }),
      make("p", { className: "hint", i18n: welcomeDriverKey() }),
    ),
  );

  // The key material is the user's to supply; show the import card right after
  // the introduction only while a *non-optional* class is still missing (a
  // feature almost nobody uses, like decrypting a newest-generation firmware
  // file on its own, must not keep nagging everyone else), and only while the
  // user has not dismissed it. A local call, no camera involved.
  if (localStorage.getItem(KEY_CARD_DISMISSED) === "1") return;
  void keyStatus()
    .then((status) => {
      if (status.requiredComplete) return;
      const section = keyCard(
        (updated) => {
          if (updated.requiredComplete) section.remove();
        },
        () => {
          localStorage.setItem(KEY_CARD_DISMISSED, "1");
          section.remove();
        },
      );
      intro.after(section);
    })
    .catch(() => undefined);
}


/** What to expect of a given camera, before anyone searches the full list. */
export function viewFit(host: HTMLElement): void {
  const open = make("button", { i18n: "btn-open-compat" });
  open.addEventListener("click", () => showView("compat"));
  host.append(
    card(
      make("h2", { i18n: "welcome-compat-heading" }),
      make(
        "ul",
        {},
        ...["welcome-compat-info", "welcome-compat-apps", "welcome-compat-service"].map((key) =>
          make("li", { i18n: key }),
        ),
      ),
      make("div", { className: "row" }, open),
    ),
  );
}

/** Every area and page of the rail, each with what it is for. */
export function viewWhere(host: HTMLElement): void {
  host.append(
    card(
      make("h2", { i18n: "welcome-where-heading" }),
      welcomeMap(),
      make("p", { className: "hint", i18n: "welcome-where-hint" }),
    ),
  );
}

/** What leaves this computer, and when. */
export function viewPrivacy(host: HTMLElement): void {
  host.append(
    card(
      make("h2", { i18n: "welcome-privacy-heading" }),
      make("p", { i18n: "about-privacy-body-1" }),
      make("p", { i18n: "welcome-net-intro" }),
      make(
        "ul",
        {},
        ...["welcome-net-github", "welcome-net-downloads", "welcome-net-gps", "welcome-net-keys", "welcome-net-update"].map(
          (key) => make("li", { i18n: key }),
        ),
      ),
      make("p", { className: "hint", i18n: "welcome-privacy-where" }),
    ),
  );
}

/**
 * Which of the three driver paragraphs applies to the machine this runs on.
 *
 * The question the reader has is the same everywhere — "will something ask me
 * for rights, and why?" — but the true answer differs by platform, and only on
 * Windows does this program ask for anything itself. Naming all three would
 * make the reader decide which one is about them, which is the one thing the
 * first page should never require.
 *
 * Deliberately not `driverAdvice`: that one falls back to the service-mode
 * notes, which describe a shell this reader has not opened yet.
 */
function welcomeDriverKey(): string {
  if (hostPlatform === "windows") return "welcome-start-driver";
  return hostPlatform === "macos" ? "welcome-start-driver-macos" : "welcome-start-driver-linux";
}

/**
 * The rail restated, area by area, each page with what it is for.
 *
 * Read from the page list itself, so order and pages always match it. Each
 * page needs a `welcome-where-<view>` message; a test in pmca-i18n checks that.
 */
function welcomeMap(): HTMLElement {
  const map = make("div");
  for (const { labelKey, pages } of areaList()) {
    const list = make("dl", { className: "fields welcome-map" });
    for (const page of pages) {
      const name = make("button", { className: "link-button", i18n: page.labelKey });
      name.addEventListener("click", () => showView(page.view));
      list.append(make("dt", {}, name), make("dd", { i18n: `welcome-where-${page.view}` }));
    }
    map.append(make("h3", { className: "welcome-map-group", i18n: labelKey }), list);
  }
  return map;
}
