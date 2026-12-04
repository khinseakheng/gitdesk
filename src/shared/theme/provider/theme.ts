import palettes from "../palettes/palettes.json";
import type { PreferenceSnapshot } from "../../../features/preferences/schemas/model";
export type PaletteId = keyof typeof palettes;
export { palettes };
export interface SystemAppearance {
  dark: boolean;
  contrast: boolean;
  reducedMotion: boolean;
}
export function resolveTheme(
  data: PreferenceSnapshot,
  system: SystemAppearance,
) {
  const mode = data.settings["appearance.mode"].value;
  const paletteId = (
    mode === "system" && system.contrast
      ? "highContrast"
      : mode === "light" || (mode === "system" && !system.dark)
        ? data.settings["appearance.lightPalette"].value
        : data.settings["appearance.darkPalette"].value
  ) as PaletteId;
  return {
    paletteId,
    palette: palettes[paletteId],
    reducedMotion:
      data.settings["appearance.motion"].value === "reduce" ||
      system.reducedMotion,
    scale: Number(data.settings["appearance.scale"].value),
  };
}
