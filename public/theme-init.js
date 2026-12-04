// Generated from canonical palette and setting registries. Runs before first paint.
(() => {
  const palettes = {
    light: {
      name: "Light",
      scheme: "light",
      description: "Clear daylight",
      bg: "#f5f7fa",
      panel: "#ffffff",
      surface: "#eaf0f6",
      line: "#aab8c8",
      muted: "#506176",
      text: "#172538",
      accent: "#176d4e",
      soft: "#e0f2e9",
      danger: "#ab2525",
      secondary: "#6940a5",
      warning: "#805000",
      overlay: "#03070dbb",
      selection: "#cbe9db",
    },
    dark: {
      name: "Dark",
      scheme: "dark",
      description: "A quiet workspace",
      bg: "#10151d",
      panel: "#141b25",
      surface: "#1a2330",
      line: "#344352",
      muted: "#9baabc",
      text: "#dce4ee",
      accent: "#83d8b1",
      soft: "#182b28",
      danger: "#ffaaaa",
      secondary: "#c5acf3",
      warning: "#ebbd88",
      overlay: "#03070dbb",
      selection: "#284a3d",
    },
    midnight: {
      name: "Midnight",
      scheme: "dark",
      description: "Deep blue after hours",
      bg: "#080e1b",
      panel: "#10192b",
      surface: "#18243a",
      line: "#3b4c67",
      muted: "#a3b3ce",
      text: "#e2eaff",
      accent: "#a2baff",
      soft: "#1d2b4e",
      danger: "#ffb3bd",
      secondary: "#c7b5fa",
      warning: "#efc698",
      overlay: "#03070dcc",
      selection: "#263b65",
    },
    fjord: {
      name: "Fjord",
      scheme: "dark",
      description: "An original northern-inspired palette",
      bg: "#202b36",
      panel: "#263340",
      surface: "#2d3d4c",
      line: "#62788c",
      muted: "#b3c5d5",
      text: "#edf4fa",
      accent: "#9adad6",
      soft: "#254346",
      danger: "#ffb0b5",
      secondary: "#c6b8ec",
      warning: "#f1c998",
      overlay: "#081018cc",
      selection: "#365c61",
    },
    violet: {
      name: "Violet",
      scheme: "dark",
      description: "An original purple night palette",
      bg: "#201b2b",
      panel: "#282334",
      surface: "#342c44",
      line: "#706183",
      muted: "#c3b5d4",
      text: "#f5efff",
      accent: "#cbb0ff",
      soft: "#3c2e53",
      danger: "#ffacbf",
      secondary: "#a5dee2",
      warning: "#f3d29e",
      overlay: "#100819cc",
      selection: "#514066",
    },
    highContrast: {
      name: "High Contrast",
      scheme: "dark",
      description: "Strong edges and clear text",
      bg: "#000000",
      panel: "#000000",
      surface: "#151515",
      line: "#a0a0a0",
      muted: "#dedede",
      text: "#ffffff",
      accent: "#ffef5a",
      soft: "#282611",
      danger: "#ffabab",
      secondary: "#aee6ff",
      warning: "#ffdc91",
      overlay: "#000000e6",
      selection: "#424018",
    },
  };
  const fallback = {
    "appearance.mode": "dark",
    "appearance.lightPalette": "light",
    "appearance.darkPalette": "dark",
    "appearance.scale": 100,
    "appearance.motion": "system",
    "git.defaultInitBranch": "main",
    "git.executable": "",
    "network.mode": "online",
    "network.proxy": "",
    "network.bypass": "",
    "network.caFile": "",
    "appearance.fontSize": 15,
    "appearance.density": "comfortable",
    "appearance.avatar": "icons",
    "appearance.dateLocale": "system",
    "appearance.dateFormat": "absolute",
    "appearance.sidebar": "show",
    "appearance.toolbar": "show",
    "appearance.noticePosition": "top",
  };
  let value = {
    mode: fallback["appearance.mode"],
    light: fallback["appearance.lightPalette"],
    dark: fallback["appearance.darkPalette"],
    scale: fallback["appearance.scale"],
    motion: fallback["appearance.motion"],
    fontSize: fallback["appearance.fontSize"],
    density: fallback["appearance.density"],
    sidebar: fallback["appearance.sidebar"],
    toolbar: fallback["appearance.toolbar"],
    notice: fallback["appearance.noticePosition"],
  };
  try {
    const cache = JSON.parse(
      localStorage.getItem("gitdesk.theme-cache.v1") || "null",
    );
    if (cache) value = { ...value, ...cache };
    const legacy = JSON.parse(localStorage.getItem("gitdesk.theme") || "null");
    if (["light", "dark", "system"].includes(legacy)) value.mode = legacy;
    if (!("__TAURI_INTERNALS__" in window)) {
      const saved = JSON.parse(
        localStorage.getItem("gitdesk.preferences.preview.v1") || "null",
      );
      if (saved && saved.schemaVersion === 1) {
        const values = { ...saved.application, ...saved.profiles?.default };
        for (const [field, key] of Object.entries({
          mode: "appearance.mode",
          light: "appearance.lightPalette",
          dark: "appearance.darkPalette",
          scale: "appearance.scale",
          motion: "appearance.motion",
          fontSize: "appearance.fontSize",
          density: "appearance.density",
          sidebar: "appearance.sidebar",
          toolbar: "appearance.toolbar",
          notice: "appearance.noticePosition",
        }))
          if (key in values) value[field] = values[key];
      }
    }
  } catch {
    /* Keep the last valid startup cache; the settings service reports storage errors. */
  }
  if (!["light", "dark", "system"].includes(value.mode))
    value.mode = fallback["appearance.mode"];
  if (!palettes[value.light] || palettes[value.light].scheme !== "light")
    value.light = fallback["appearance.lightPalette"];
  if (!palettes[value.dark] || palettes[value.dark].scheme !== "dark")
    value.dark = fallback["appearance.darkPalette"];
  if (!Number.isInteger(value.scale) || value.scale < 80 || value.scale > 150)
    value.scale = fallback["appearance.scale"];
  if (
    !Number.isInteger(value.fontSize) ||
    value.fontSize < 11 ||
    value.fontSize > 20
  )
    value.fontSize = fallback["appearance.fontSize"];
  for (const [field, choices] of Object.entries({
    density: ["compact", "comfortable"],
    sidebar: ["show", "hide"],
    toolbar: ["show", "hide"],
    notice: ["top", "bottom-left", "bottom-right"],
  }))
    if (!choices.includes(value[field]))
      value[field] =
        fallback[
          {
            density: "appearance.density",
            sidebar: "appearance.sidebar",
            toolbar: "appearance.toolbar",
            notice: "appearance.noticePosition",
          }[field]
        ];
  const query = (media) =>
    typeof matchMedia === "function" && matchMedia(media).matches;
  const contrast =
    query("(prefers-contrast: more)") || query("(forced-colors: active)");
  const id =
    value.mode === "system" && contrast
      ? "highContrast"
      : value.mode === "light" ||
          (value.mode === "system" && !query("(prefers-color-scheme: dark)"))
        ? value.light
        : value.dark;
  const palette = palettes[id],
    root = document.documentElement;
  root.dataset.theme = palette.scheme;
  root.dataset.palette = id;
  root.dataset.reducedMotion = String(
    value.motion === "reduce" || query("(prefers-reduced-motion: reduce)"),
  );
  for (const [key, color] of Object.entries(palette))
    if (/^#[0-9a-f]{6,8}$/i.test(color))
      root.style.setProperty("--" + key, color);
  root.style.setProperty("--font-scale", String(value.fontSize / 13));
  root.dataset.density = value.density;
  root.dataset.sidebar = value.sidebar;
  root.dataset.toolbar = value.toolbar;
  root.dataset.noticePosition = value.notice;
  root.style.colorScheme = palette.scheme;
  root.style.setProperty("--ui-scale", String(value.scale / 100));
  root.style.backgroundColor = palette.bg;
  root.style.color = palette.text;
})();
