import {
  definitions,
  validate,
  type Change,
  type PreferenceScope,
  type PreferenceSnapshot,
} from "./model";
export interface Archive {
  schemaVersion: 1;
  scopeType: "profile" | "application";
  settings: Record<string, string | number>;
}
export function exportPreferences(
  snapshot: PreferenceSnapshot,
  scope: PreferenceScope,
): Archive {
  return {
    schemaVersion: 1,
    scopeType: scope.kind,
    settings: Object.fromEntries(
      definitions
        .filter(
          (d) => d.sensitivity === "public" && d.scopes.includes(scope.kind),
        )
        .map((d) => [d.key, snapshot.settings[d.key].value]),
    ),
  };
}
export function importPreferences(
  text: string,
  scope: PreferenceScope,
): Change[] {
  if (new TextEncoder().encode(text).length > 256 * 1024)
    throw new Error("Settings backup exceeds 256 KiB.");
  let archive: Archive;
  try {
    archive = JSON.parse(text) as Archive;
  } catch {
    throw new Error("Malformed settings backup. Nothing was applied.");
  }
  if (
    !archive ||
    typeof archive !== "object" ||
    Array.isArray(archive) ||
    Object.keys(archive).some(
      (key) => !["schemaVersion", "scopeType", "settings"].includes(key),
    ) ||
    archive.schemaVersion !== 1 ||
    archive.scopeType !== scope.kind ||
    !archive.settings ||
    typeof archive.settings !== "object" ||
    Array.isArray(archive.settings)
  )
    throw new Error(
      "Unsupported backup schema or scope. Select the same write scope as the backup.",
    );
  const entries = Object.entries(archive.settings);
  if (!entries.length || entries.length > 32)
    throw new Error("Backup must contain between 1 and 32 settings.");
  return entries.map(([key, value]) => {
    const definition = definitions.find((d) => d.key === key);
    if (!definition || definition.sensitivity !== "public")
      throw new Error(
        "Backup contains unknown, sensitive or unsupported settings. Nothing was applied.",
      );
    validate(key, value, scope.kind);
    return { key: definition.key, value };
  });
}
