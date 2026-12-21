import { expect, test } from "@playwright/test";

const source = "example/apps";
const outcome = { device: null, apk: null, raw: null };
const packages = ["test.first", "test.second", "test.third"];

function openTab(page, label) {
  return page.getByRole("tab").filter({ has: page.locator(`[data-i18n="${label}"]`) }).click();
}

async function openApps(page, handleCommand) {
  const unexpected = [];
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.exposeFunction("testInvoke", async (command, args) => {
    switch (command) {
      case "available_locales":
        return ["en-US"];
      case "locale_catalog":
        return "";
      case "host_platform":
        return "linux";
      case "camera_presence":
        return "connected";
      case "get_camera_info":
        return { modelName: "Test camera" };
      case "device_support":
        return { support: "yes", text: "" };
      case "device_lists":
        return { compat: [], more: [] };
      case "library_list":
        return { files: [] };
      case "about_info":
        return { version: "test" };
      case "catalog_labels":
        return {};
      case "analysis_write_tests":
        return false;
      case "keys_status":
        return { complete: true, requiredComplete: true, classes: [] };
      case "plugin:window|set_theme":
      case "set_locale":
      case "check_for_update":
      case "camset_read_camera":
      case "service_close":
      case "updater_close":
      case "tweaks_close":
      case "compare_close":
      case "memory_close":
        return null;
      default: {
        const answer = handleCommand?.(command, args);
        if (answer !== undefined) return answer;
        unexpected.push(command);
        throw new Error(`Unexpected Tauri command: ${command}`);
      }
    }
  });
  await page.addInitScript(() => {
    const callbacks = new Map();
    const listeners = new Map();
    let nextId = 0;
    window.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { windowLabel: "main", label: "main" },
      },
      transformCallback(callback) {
        const id = ++nextId;
        callbacks.set(id, callback);
        return id;
      },
      async invoke(command, args) {
        if (command === "plugin:event|listen") {
          listeners.set(args.event, args.handler);
          return args.handler;
        }
        return window.testInvoke(command, args);
      },
    };
    window.testHasDropListener = () => listeners.has("tauri://drag-drop");
    window.testDrop = (path) => {
      const event = "tauri://drag-drop";
      callbacks.get(listeners.get(event))?.({ event, payload: { paths: [path], position: { x: 0, y: 0 } } });
    };
  });
  await page.goto("/");
  await page.locator('.nav-item[data-area="apps"]').click();
  await expect(page.locator('#view h2[data-i18n="store-heading"]')).toBeVisible();
  return () => {
    expect(unexpected, "unmocked Tauri commands").toEqual([]);
    expect(errors, "uncaught page errors").toEqual([]);
  };
}

test("only the APK file tab claims drops, including after navigating back", async ({ page }) => {
  const checkMocks = await openApps(page);
  expect(await page.evaluate(() => window.testHasDropListener())).toBe(false);
  await openTab(page, "page-install-file");
  await expect.poll(() => page.evaluate(() => window.testHasDropListener())).toBe(true);

  const picker = page.locator(".file-picker-path");
  const drop = (path) => page.evaluate((file) => window.testDrop(file), path);
  await drop("first.APK");
  await expect(picker).toHaveText("first.APK");
  await drop("ignore.txt");
  await expect(picker).toHaveText("first.APK");
  // Keep the old DOM node to detect drops reaching a detached picker.
  const outgoingPicker = await picker.elementHandle();

  await openTab(page, "store-heading");
  await expect(picker).toHaveCount(0);
  await drop("ignored-in-store.apk");
  expect(await outgoingPicker.textContent()).toBe("first.APK");

  await openTab(page, "page-install-file");
  await drop("reopened.apk");
  await expect(picker).toHaveText("reopened.apk");
  checkMocks();
});

test("stopping the series finishes the current app and retry runs only failed or unstarted apps", async ({ page }) => {
  const downloads = [];
  const installs = [];
  const cleanup = [];
  const firstInstall = Promise.withResolvers();
  const checkMocks = await openApps(page, (command, args) => {
    switch (command) {
      case "sources_list":
        return { sources: [{ id: source }], suggestions: [] };
      case "list_community_apps":
        return {
          failed: [],
          entries: packages.map((id) => ({
            source, package: id, name: id, installable: true,
            author: null, description: null, homepage: null, repository: null,
          })),
        };
      case "source_repo":
        return null;
      case "community_app_version":
        return "1.0";
      case "download_community_app":
        downloads.push(args.package);
        if (args.package === packages[1] && downloads.filter((id) => id === packages[1]).length === 1) {
          return Promise.reject(new Error("Simulated download failure"));
        }
        return { version: "1.0" };
      case "install_app":
        expect(args).toEqual({ apk: null, series: true });
        return outcome;
      case "install_downloaded_app":
        installs.push(args.package);
        return args.package === packages[0] ? firstInstall.promise : outcome;
      case "discard_downloads":
      case "finish_install_series":
        cleanup.push(command);
        return null;
    }
  });

  await page.locator('#view button[data-i18n="btn-load-apps"]').click();
  const row = (id) => page.getByRole("row").filter({ hasText: id });
  for (const id of packages) await row(id).getByRole("checkbox").check();
  const confirm = () => page.locator("dialog[open].risk-dialog button.primary").click();
  await page.locator('#view button').filter({ has: page.locator('[data-i18n="btn-install-selected"]') }).click();
  await confirm();
  await expect.poll(() => installs.slice()).toEqual([packages[0]]);

  await page.locator('#view button[data-i18n="btn-store-stop"]').click();
  await expect(page.locator('#view button[data-i18n="btn-store-stopping"]')).toBeDisabled();
  firstInstall.resolve(outcome);

  const retry = page.locator('#view button[data-i18n="btn-store-retry"]');
  await expect(retry).toBeVisible();
  await expect(row(packages[0]).locator(".row-status")).toHaveAttribute("data-i18n", "store-state-installed");
  await expect(row(packages[2]).locator(".row-status")).toHaveAttribute("data-i18n", "store-state-not-run");
  expect(installs).toEqual([packages[0]]);
  expect(cleanup).toEqual(["discard_downloads", "finish_install_series"]);

  await retry.click();
  await confirm();
  for (const id of packages.slice(1)) {
    await expect(row(id).locator(".row-status")).toHaveAttribute("data-i18n", "store-state-installed");
  }
  await expect(retry).toBeHidden();
  expect(downloads).toEqual([...packages, ...packages.slice(1)]);
  expect(installs).toEqual(packages);
  expect(cleanup).toEqual(["discard_downloads", "finish_install_series", "discard_downloads", "finish_install_series"]);
  checkMocks();
});
