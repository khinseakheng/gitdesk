import {
  defaults,
  definitions,
  normalize,
  validate,
  type SettingsAdapter,
  type PreferenceSnapshot,
  type PreferenceScope,
  type Change,
} from "./model";
export const previewKey = "gitdesk.preferences.preview.v1";
interface StorageLike {
  getItem: (key: string) => string | null;
  setItem: (key: string, value: string) => void;
  removeItem: (key: string) => void;
}
interface Saved {
  schemaVersion: number;
  revision: number;
  application: Record<string, unknown>;
  profiles: Record<string, Record<string, unknown>>;
}
export function previewAdapter(storage: StorageLike): SettingsAdapter {
  function read(): Saved {
    const raw = storage.getItem(previewKey);
    if (raw) {
      const data = JSON.parse(raw) as Saved;
      if (
        data.schemaVersion !== 1 ||
        !Number.isSafeInteger(data.revision) ||
        data.revision < 0 ||
        !data.application ||
        !data.profiles ||
        typeof data.application !== "object" ||
        typeof data.profiles !== "object"
      )
        throw new Error(
          "Saved preview preferences are invalid. Restore a valid backup.",
        );
      return data;
    }
    const profile: Record<string, unknown> = {};
    try {
      const legacy = JSON.parse(storage.getItem("gitdesk.theme") ?? "null");
      if (["dark", "light", "system"].includes(legacy))
        profile["appearance.mode"] = legacy;
    } catch {
      /* Ignore invalid legacy values; never execute them. */
    }
    return {
      schemaVersion: 1,
      revision: 0,
      application: {},
      profiles: { default: profile },
    };
  }
  function resolve(data: Saved): PreferenceSnapshot {
    const result = defaults();
    result.revision = data.revision;
    for (const [source, id, entries] of [
      ["application", "application", data.application],
      ["profile", "default", data.profiles.default ?? {}],
    ] as const) {
      for (const [key, value] of Object.entries(entries)) {
        const definition = definitions.find((d) => d.key === key);
        if (definition) {
          validate(definition.key, value, source);
          result.settings[definition.key] = { value, source, scopeId: id };
        }
      }
    }
    return normalize(result);
  }
  const load = async () => resolve(read());
  const batch = async (
    scope: PreferenceScope,
    revision: number,
    changes: Change[],
  ) => {
    const data = read();
    resolve(data);
    if (data.revision !== revision)
      throw new Error(
        "Preferences changed in another browser window. Reload and try again.",
      );
    if (
      (scope.kind === "profile" && scope.id !== "default") ||
      (scope.kind === "application" && scope.id !== "application")
    )
      throw new Error("Unsupported preview scope.");
    const values =
      scope.kind === "application"
        ? data.application
        : (data.profiles.default ??= {});
    for (const change of changes) {
      if (change.value !== null) validate(change.key, change.value, scope.kind);
      else
        validate(
          change.key,
          defaults().settings[change.key]?.value,
          scope.kind,
        );
    }
    for (const change of changes) {
      if (change.value === null) delete values[change.key];
      else values[change.key] = change.value;
    }
    data.revision++;
    const result = resolve(data);
    storage.setItem(previewKey, JSON.stringify(data));
    storage.removeItem("gitdesk.theme");
    return result;
  };
  return { load, batch };
}
