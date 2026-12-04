import assert from "node:assert/strict";
import { readFile, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { runInNewContext } from "node:vm";
import { build } from "vite";
const directory = await mkdtemp(join(tmpdir(), "gitdesk-preferences-tests-"));
try {
  await build({
    configFile: false,
    logLevel: "silent",
    build: {
      lib: {
        entry: {
          model: "src/features/preferences/schemas/model.ts",
          backup: "src/features/preferences/schemas/backup.ts",
          layout: "src/shared/layout/model.ts",
          locale: "src/shared/locale/format.ts",
          messages: "src/shared/locale/messages.ts",
          preview: "src/features/preferences/schemas/preview.ts",
          theme: "src/shared/theme/provider/theme.ts",
          categories: "src/features/preferences/registry/categories.ts",
          commands: "src/shared/commands/registry.ts",
        },
        formats: ["es"],
        fileName: (_format, name) => `${name}.mjs`,
      },
      outDir: directory,
      minify: false,
      emptyOutDir: true,
    },
  });
  const model = await import(pathToFileURL(join(directory, "model.mjs")).href);
  const { previewAdapter, previewKey } = await import(
    pathToFileURL(join(directory, "preview.mjs")).href
  );
  const { palettes, resolveTheme } = await import(
    pathToFileURL(join(directory, "theme.mjs")).href
  );
  const { searchCategories } = await import(
    pathToFileURL(join(directory, "categories.mjs")).href
  );
  const { findCommands } = await import(
    pathToFileURL(join(directory, "commands.mjs")).href
  );
  const backup = await import(
    pathToFileURL(join(directory, "backup.mjs")).href
  );
  const layout = await import(
    pathToFileURL(join(directory, "layout.mjs")).href
  );
  const locale = await import(
    pathToFileURL(join(directory, "locale.mjs")).href
  );
  const messages = await import(
    pathToFileURL(join(directory, "messages.mjs")).href
  );
  const { defaults, validate, normalize, PreferenceStore, definitions } = model;
  for (const d of definitions) {
    assert.ok(
      d.label &&
        d.description &&
        d.reference &&
        ["public", "local-path", "connection"].includes(d.sensitivity),
    );
    for (const scope of d.scopes)
      assert.doesNotThrow(() => validate(d.key, d.default, scope));
  }
  for (const [key, value, scope] of [
    ["not.registered", "x", "profile"],
    ["appearance.scale", 151, "profile"],
    ["appearance.scale", 80.5, "profile"],
    ["appearance.mode", "url(https://bad)", "profile"],
    ["appearance.mode", "dark", "repository"],
    ["git.defaultInitBranch", "--help", "profile"],
    ["git.defaultInitBranch", "a/../b", "profile"],
  ])
    assert.throws(() => validate(key, value, scope));
  const storage = new Map();
  const adapter = previewAdapter({
    getItem: (key) => storage.get(key) ?? null,
    setItem: (key, value) => storage.set(key, value),
    removeItem: (key) => storage.delete(key),
  });
  const store = new PreferenceStore(adapter);
  await store.load();
  assert.ok(store.getSnapshot().ready);
  await store.change([{ key: "appearance.mode", value: "light" }], {
    kind: "application",
    id: "application",
  });
  assert.equal(
    store.getSnapshot().data.settings["appearance.mode"].source,
    "application",
  );
  await store.change([{ key: "appearance.mode", value: "dark" }]);
  await store.change([{ key: "appearance.mode", value: "system" }], {
    kind: "application",
    id: "application",
  });
  assert.equal(
    store.getSnapshot().data.settings["appearance.mode"].value,
    "dark",
    "profile wins over application",
  );
  await store.change([{ key: "appearance.mode", value: null }]);
  assert.equal(
    store.getSnapshot().data.settings["appearance.mode"].value,
    "system",
    "reset inherits application",
  );
  const restored = new PreferenceStore(adapter);
  await restored.load();
  assert.equal(
    restored.getSnapshot().data.settings["appearance.mode"].value,
    "system",
  );
  const stable = store.getSnapshot().data;
  await assert.rejects(() =>
    store.change([{ key: "appearance.scale", value: 900 }]),
  );
  assert.equal(store.getSnapshot().data, stable);
  await assert.rejects(() =>
    store.change([
      { key: "appearance.scale", value: 90 },
      { key: "appearance.scale", value: 100 },
    ]),
  );
  await restored.change([{ key: "appearance.scale", value: 125 }]);
  await assert.rejects(
    () => store.change([{ key: "appearance.scale", value: 110 }]),
    /another browser window/,
  );
  assert.equal(
    store.getSnapshot().data,
    stable,
    "conflict retains previous effective values",
  );
  await store.load();
  assert.equal(
    store.getSnapshot().data.settings["appearance.scale"].value,
    125,
  );
  const before = store.getSnapshot().data.revision;
  await Promise.all([
    store.change([{ key: "appearance.scale", value: 100 }]),
    store.change([{ key: "appearance.mode", value: "light" }]),
  ]);
  assert.equal(
    store.getSnapshot().data.revision,
    before + 2,
    "writes use fresh revisions from serialized commits",
  );
  const diskFailure = new PreferenceStore({
    load: adapter.load,
    batch: async () => {
      throw new Error("Disk full");
    },
  });
  await diskFailure.load();
  const old = diskFailure.getSnapshot().data;
  await assert.rejects(
    () => diskFailure.change([{ key: "appearance.mode", value: "dark" }]),
    /Disk full/,
  );
  assert.equal(diskFailure.getSnapshot().data, old);
  const raw = JSON.parse(storage.get(previewKey));
  raw.profiles.default["future.unknown"] = {
    payload: "<script>never execute</script>",
  };
  storage.set(previewKey, JSON.stringify(raw));
  await store.load();
  await store.change([{ key: "appearance.mode", value: "dark" }]);
  assert.deepEqual(
    JSON.parse(storage.get(previewKey)).profiles.default["future.unknown"],
    raw.profiles.default["future.unknown"],
  );
  const foreign = defaults("work");
  assert.throws(() => normalize(foreign, "personal"), /profile/);
  const invalid = defaults();
  invalid.settings["appearance.mode"] = {
    value: "light",
    source: "profile",
    scopeId: "another",
  };
  assert.throws(() => normalize(invalid), /scope/);
  const data = defaults();
  data.settings["appearance.mode"].value = "system";
  data.settings["appearance.darkPalette"].value = "midnight";
  assert.equal(
    resolveTheme(data, { dark: true, contrast: false, reducedMotion: false })
      .paletteId,
    "midnight",
  );
  assert.equal(
    resolveTheme(data, { dark: false, contrast: false, reducedMotion: false })
      .paletteId,
    "light",
  );
  assert.equal(
    resolveTheme(data, { dark: false, contrast: true, reducedMotion: false })
      .paletteId,
    "highContrast",
  );
  data.settings["appearance.mode"].value = "dark";
  assert.equal(
    resolveTheme(data, { dark: false, contrast: true, reducedMotion: false })
      .paletteId,
    "midnight",
    "explicit mode wins over system",
  );
  assert.ok(
    resolveTheme(data, { dark: true, contrast: false, reducedMotion: true })
      .reducedMotion,
  );
  function luminance(hex) {
    return hex
      .slice(1)
      .match(/../g)
      .map((part) => parseInt(part, 16) / 255)
      .map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
      .reduce(
        (total, v, index) => total + v * [0.2126, 0.7152, 0.0722][index],
        0,
      );
  }
  function contrast(a, b) {
    const first = luminance(a),
      second = luminance(b);
    return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
  }
  for (const [id, palette] of Object.entries(palettes))
    for (const surface of ["bg", "panel", "surface"])
      for (const token of ["text", "muted", "accent", "danger"])
        assert.ok(
          contrast(palette[token], palette[surface]) >= 4.5,
          `${id} ${token}/${surface} contrast must pass AA`,
        );
  for (const definition of definitions)
    assert.ok(
      searchCategories(definition.label).some(
        (category) => category.name === definition.category,
      ),
      "Search must match every registered setting label.",
    );
  assert.ok(searchCategories("theme").some((c) => c.name === "Appearance"));
  assert.ok(searchCategories("fetch").some((c) => c.name === "General"));
  assert.equal(searchCategories("not-a-setting-938").length, 0);
  assert.ok(
    findCommands("preferences").some((c) => c.id === "preferences.open"),
  );
  assert.ok(findCommands("theme").some((c) => c.id === "appearance.cycle"));
  const bootstrap = await readFile("public/theme-init.js", "utf8");
  function boot(cache, system) {
    const dataset = {},
      colors = {};
    runInNewContext(bootstrap, {
      window: {},
      document: {
        documentElement: {
          dataset,
          style: {
            setProperty: (key, value) => {
              colors[key] = value;
            },
          },
        },
      },
      localStorage: {
        getItem: (key) =>
          key === "gitdesk.theme-cache.v1" ? JSON.stringify(cache) : null,
      },
      matchMedia: (query) => ({ matches: system.includes(query) }),
    });
    return { dataset, colors };
  }
  assert.equal(
    boot({ mode: "system", dark: "midnight", light: "light", scale: 100 }, [
      "(prefers-color-scheme: dark)",
    ]).dataset.palette,
    "midnight",
  );
  assert.equal(
    boot({ mode: "light", dark: "midnight", light: "light", scale: 100 }, [
      "(prefers-color-scheme: dark)",
    ]).dataset.palette,
    "light",
  );
  assert.equal(
    boot({ mode: "system", dark: "midnight", light: "light", scale: 100 }, [
      "(prefers-contrast: more)",
    ]).dataset.palette,
    "highContrast",
  );
  const malicious = boot(
    { mode: "dark", dark: "url(javascript:bad)", light: "light", scale: 999 },
    [],
  );
  assert.equal(malicious.dataset.palette, "dark");
  assert.equal(malicious.colors["--ui-scale"], "1");
  // Portable backups must never include local paths, proxy details or unknown keys.
  const application = { kind: "application", id: "application" };
  const archived = backup.exportPreferences(
    store.getSnapshot().data,
    application,
  );
  assert.ok(Object.keys(archived.settings).length > 0);
  for (const key of [
    "git.executable",
    "network.proxy",
    "network.bypass",
    "network.caFile",
  ])
    assert.ok(!Object.hasOwn(archived.settings, key));
  const imported = backup.importPreferences(
    JSON.stringify(archived),
    application,
  );
  assert.equal(imported.length, Object.keys(archived.settings).length);
  const validArchive = {
    schemaVersion: 1,
    scopeType: "application",
    settings: { "appearance.mode": "light" },
  };
  for (const invalidArchive of [
    { ...validArchive, schemaVersion: 2 },
    { ...validArchive, scopeType: "profile" },
    { ...validArchive, secret: "must-not-echo" },
    { ...validArchive, settings: {} },
    { ...validArchive, settings: [] },
    { ...validArchive, settings: { "git.executable": "/private/path" } },
    {
      ...validArchive,
      settings: { "network.proxy": "https://private.example" },
    },
    { ...validArchive, settings: { "appearance.scale": 999 } },
    {
      ...validArchive,
      settings: { __proto__: "x", "unknown.token": "secret" },
    },
  ])
    assert.throws(() =>
      backup.importPreferences(JSON.stringify(invalidArchive), application),
    );
  assert.throws(
    () => backup.importPreferences('{"secret":"must-not-echo"', application),
    /Malformed/,
  );
  assert.throws(
    () => backup.importPreferences(" ".repeat(256 * 1024 + 1), application),
    /256 KiB/,
  );
  const importStore = new PreferenceStore(
    previewAdapter({
      getItem: () => null,
      setItem: () => {},
      removeItem: () => {},
    }),
  );
  await importStore.load();
  await importStore.change(imported, application);
  for (const change of imported)
    assert.equal(
      importStore.getSnapshot().data.settings[change.key].value,
      change.value,
    );

  assert.doesNotThrow(() => layout.validateLayout(layout.defaultLayout));
  for (const invalidLayout of [
    null,
    [],
    { ...layout.defaultLayout, sidebarWidth: 1 },
    { ...layout.defaultLayout, inspectorWidth: Infinity },
    { ...layout.defaultLayout, extra: true },
    { ...layout.defaultLayout, maximized: "false" },
    {
      ...layout.defaultLayout,
      window: { x: 0, y: 0, width: NaN, height: 700 },
    },
    {
      ...layout.defaultLayout,
      window: { x: 0, y: 0, width: 1024, height: 700, extra: 1 },
    },
  ])
    assert.throws(() => layout.validateLayout(invalidLayout));
  const primary = { x: 0, y: 0, width: 1920, height: 1080, scaleFactor: 1 };
  const secondary = {
    x: -2560,
    y: 0,
    width: 2560,
    height: 1440,
    scaleFactor: 2,
  };
  const saved = { x: -2400, y: 100, width: 2100, height: 1400 };
  assert.deepEqual(layout.visibleBounds(saved, [primary, secondary]), {
    x: -2400,
    y: 40,
    width: 2100,
    height: 1400,
  });
  assert.deepEqual(layout.visibleBounds(saved, [primary]), {
    x: 0,
    y: 0,
    width: 1920,
    height: 1080,
  });
  assert.equal(layout.visibleBounds(saved, []), null);
  assert.equal(
    layout.visibleBounds(saved, [{ ...primary, scaleFactor: NaN }]),
    null,
  );
  assert.deepEqual(
    layout.visibleBounds({ x: 10000, y: 10000, width: 10, height: 10 }, [
      primary,
    ]),
    { x: 896, y: 380, width: 1024, height: 700 },
  );
  assert.equal(locale.formatNumber(1234567, "en-US"), "1,234,567");
  assert.equal(locale.formatNumber(1234, "bad_locale"), "1,234");
  assert.equal(
    locale.formatDate(1000, "en-US", "relative", 1060 * 1000),
    "1 minute ago",
  );
  assert.equal(locale.formatDate(NaN), "Date unavailable");
  assert.equal(locale.formatDate(1e99), "Date unavailable");
  assert.equal(locale.initials("   "), "?");
  assert.equal(locale.initials("git desk"), "GD");
  assert.equal(locale.initials("🚀Launch"), "🚀L");
  assert.equal(messages.t("Open a repository"), "Open a repository");
  assert.equal(messages.translateLabel("user/repository"), "user/repository");
  assert.deepEqual(messages.supportedLanguages, ["en"]);
  const catalog = JSON.parse(
    await readFile("src/shared/locale/locales/en.json", "utf8"),
  );
  assert.ok(Object.keys(catalog).length > 200);
  for (const value of Object.values(catalog))
    assert.equal(typeof value, "string");
  console.log(
    `PASS: ${definitions.length} canonical settings; validation, scoped inheritance/reset, restart, stale/failed/serialized writes, unknown-key preservation, profile checks, OS modes, AA palette contrast, search/commands, pre-paint bootstrap, safe backup roundtrip/rejection, disconnected/scaled monitor recovery, layout validation and locale formatting.`,
  );
} finally {
  await rm(directory, { recursive: true, force: true });
}
