import { expect, test } from "@playwright/test";

const columns = Object.fromEntries(
  ["firmware", "camset", "backup", "apps", "luts", "memory", "logs", "keys", "documents", "other"].map((tab) => [tab, []]),
);

function camset(id, name, memoryTitles) {
  return {
    id, name, path: `camset/${name}`, kind: "camset", tab: "camset", size: 198958, modified: null,
    meta: { model: "ILCE-7CR", firmware: "2.00", videoSystem: "PAL", saved: "20261205_234552" },
    sha256: id, integrity: "unchanged", format: "ok", known: null, unrecognised: null, added: null, verified: null,
    note: null, tags: [], protected: false, category: null, suggestedCategory: null, changelog: null, newest: false,
    twins: [], origin: "camera", memoryTitles, memoryTitlesFrom: null,
  };
}

const place = (key, group, number, more = {}) => ({
  key, group, number, title: null, unused: false, suggestion: null, suggestedFrom: null, ...more,
});

test("titles are edited per place, suggestions wait for a click, and the parts list shows them", async ({ page }) => {
  const saved = [];
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const files = [camset("a", "new.DAT", { 1: "Birds" }), camset("b", "old.DAT", { 1: "Eagles", 4: "Interview" })];
  await page.exposeFunction("testInvoke", (command, args) => {
    switch (command) {
      case "available_locales":
        return ["en-US"];
      case "locale_catalog":
        return "";
      case "host_platform":
        return "linux";
      case "camera_presence":
        return "none";
      case "library_list":
        return { listing: { schema: 2, root: "/library", files, truncated: false, indexReset: false }, columns };
      case "library_folder":
        return { path: "/library", chosen: false };
      case "library_fingerprint":
        return "same";
      case "about_info":
        return { version: "test" };
      case "camset_titles":
        return {
          readable: true,
          takenFrom: "old.DAT",
          places: [
            place("1", "still", 1, { title: "Birds" }),
            place("2", "still", 2, { unused: true }),
            place("4", "movie", 1, { suggestion: "Interview", suggestedFrom: "old.DAT" }),
            place("M1", "card", 1),
          ],
        };
      case "camset_set_titles":
        saved.push(args);
        return files[0];
      case "camset_contents":
        return { model: "ILCE-7CR", firmware: "2.00", saved: "", memorySets: 4, named: 0, entries: [] };
      default:
        return null;
    }
  });
  await page.addInitScript(() => {
    localStorage.setItem("pmca.library.protect-asked:/library", "1");
    let next = 0;
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
      transformCallback: () => ++next,
      invoke: (command, args) => (command === "plugin:event|listen" ? Promise.resolve(++next) : window.testInvoke(command, args)),
    };
  });
  await page.goto("/");
  await page.locator('.nav-item[data-area="library"]').click();

  await page.getByText("new.DAT").first().click();
  const field = (key) => page.locator(`.camset-title input[data-place="${key}"]`);
  await expect(field("1")).toHaveValue("Birds");
  await expect(field("4")).toHaveValue("");
  const save = page.locator('button[data-i18n="btn-camset-titles-save"]');
  await expect(save).toBeDisabled();

  await page.locator(".camset-title button").click();
  await expect(field("4")).toHaveValue("Interview");
  await field("M1").fill(" Studio ");
  await save.click();
  await expect.poll(() => saved).toEqual([{ id: "a", titles: { 1: "Birds", 2: "", 4: "Interview", M1: "Studio" } }]);

  await page.locator('button[data-i18n="btn-camset-contents"]').click();
  const parts = page.locator("select", { has: page.locator('option[value="4"]') }).last();
  await expect(parts.locator('option[value="1"]')).toContainText("Birds");
  await page.locator("select", { has: page.locator('option[value="b"]') }).last().selectOption("b");
  await expect(parts.locator('option[value="1"]')).toContainText("Birds ↔ Eagles");

  // The search finds a file by a title.
  await page.locator('input[type="search"]').fill("eagles");
  const list = page.locator("table tbody").first();
  await expect(list).toContainText("old.DAT");
  await expect(list).not.toContainText("new.DAT");
  expect(errors).toEqual([]);
});
