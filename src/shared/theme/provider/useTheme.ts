import { useEffect } from "react";
import { usePreferences } from "../../../features/preferences/hooks/store";
import { resolveTheme } from "./theme";
export function useTheme() {
  const { data, ready } = usePreferences();
  useEffect(() => {
    if (!ready) return;
    const dark = matchMedia("(prefers-color-scheme: dark)"),
      contrast = matchMedia("(prefers-contrast: more)"),
      forced = matchMedia("(forced-colors: active)"),
      motion = matchMedia("(prefers-reduced-motion: reduce)");
    const apply = () => {
      const result = resolveTheme(data, {
        dark: dark.matches,
        contrast: contrast.matches || forced.matches,
        reducedMotion: motion.matches,
      });
      const root = document.documentElement;
      root.dataset.theme = result.palette.scheme;
      root.dataset.palette = result.paletteId;
      root.dataset.reducedMotion = String(result.reducedMotion);
      for (const [key, value] of Object.entries(result.palette))
        if (/^#[0-9a-f]{6,8}$/i.test(value))
          root.style.setProperty(`--${key}`, value);
      root.style.setProperty(
        "--font-scale",
        String(Number(data.settings["appearance.fontSize"].value) / 13),
      );
      root.dataset.density = String(data.settings["appearance.density"].value);
      root.dataset.sidebar = String(data.settings["appearance.sidebar"].value);
      root.dataset.toolbar = String(data.settings["appearance.toolbar"].value);
      root.dataset.noticePosition = String(
        data.settings["appearance.noticePosition"].value,
      );
      root.style.colorScheme = result.palette.scheme;
      root.style.backgroundColor = result.palette.bg;
      root.style.color = result.palette.text;
      root.style.setProperty("--ui-scale", String(result.scale / 100));
      try {
        localStorage.setItem(
          "gitdesk.theme-cache.v1",
          JSON.stringify({
            mode: data.settings["appearance.mode"].value,
            light: data.settings["appearance.lightPalette"].value,
            dark: data.settings["appearance.darkPalette"].value,
            scale: result.scale,
            motion: data.settings["appearance.motion"].value,
            fontSize: data.settings["appearance.fontSize"].value,
            density: data.settings["appearance.density"].value,
            sidebar: data.settings["appearance.sidebar"].value,
            toolbar: data.settings["appearance.toolbar"].value,
            notice: data.settings["appearance.noticePosition"].value,
          }),
        );
      } catch {
        /* Persistence errors in the main settings service remain visible. */
      }
    };
    apply();
    const queries = [dark, contrast, forced, motion];
    queries.forEach((query) => query.addEventListener("change", apply));
    return () =>
      queries.forEach((query) => query.removeEventListener("change", apply));
  }, [data, ready]);
}
