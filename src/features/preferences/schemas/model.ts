import type { SettingKey } from "./keys.generated";
export type { SettingKey } from "./keys.generated";
import source from "../registry/settings.json";
export type SettingValue = string | number;
export type PreferenceScope = { kind: "application" | "profile"; id: string };
export interface SettingDefinition {
  key: SettingKey;
  label: string;
  description: string;
  aliases: string[];
  category: string;
  type: string;
  default: SettingValue;
  choices?: string[];
  min?: number;
  max?: number;
  maxLength?: number;
  scopes: string[];
  sensitivity: string;
  applyMode: string;
  reference: string;
  control?: string;
  unit?: string;
}
export const definitions = source.settings as readonly SettingDefinition[];
export interface EffectiveSetting {
  value: SettingValue;
  source: "default" | "application" | "profile";
  scopeId: string | null;
}
export interface PreferenceSnapshot {
  schemaVersion: number;
  revision: number;
  profileId: string;
  settings: Record<SettingKey, EffectiveSetting>;
}
export interface Change {
  key: SettingKey;
  value: SettingValue | null;
}
export const defaultScope: PreferenceScope = { kind: "profile", id: "default" };
export function defaults(profileId = "default"): PreferenceSnapshot {
  return {
    schemaVersion: source.schemaVersion,
    revision: 0,
    profileId,
    settings: Object.fromEntries(
      definitions.map((d) => [
        d.key,
        { value: d.default, source: "default", scopeId: null },
      ]),
    ) as Record<SettingKey, EffectiveSetting>,
  };
}
export function validBranch(text: string): boolean {
  return (
    text.length > 0 &&
    text !== "@" &&
    !text.startsWith("-") &&
    !text.endsWith(".") &&
    !text.includes("..") &&
    !text.includes("@{") &&
    !/[\s\x00-\x1f\x7f~^:?*\[\\]/u.test(text) &&
    text
      .split("/")
      .every(
        (part) =>
          part.length > 0 && !part.startsWith(".") && !part.endsWith(".lock"),
      )
  );
}
export function validate(
  key: string,
  value: unknown,
  scope = "profile",
): asserts value is SettingValue {
  const d = definitions.find((setting) => setting.key === key);
  if (!d) throw new Error("Unknown setting key.");
  if (!["public", "local-path", "connection"].includes(d.sensitivity))
    throw new Error("Secrets must use the OS credential store.");
  if (!d.scopes.includes(scope)) throw new Error("Unsupported settings scope.");
  const valid =
    d.type === "enum"
      ? typeof value === "string" && d.choices?.includes(value)
      : d.type === "integer"
        ? typeof value === "number" &&
          Number.isSafeInteger(value) &&
          value >= (d.min ?? 0) &&
          value <= (d.max ?? 0)
        : ["executable", "ca-file", "proxy", "bypass"].includes(d.type)
          ? typeof value === "string" &&
            new TextEncoder().encode(value).length <= (d.maxLength ?? 0) &&
            !/[\x00-\x1f\x7f]/.test(value)
          : d.type === "branch" &&
            typeof value === "string" &&
            new TextEncoder().encode(value).length <= (d.maxLength ?? 0) &&
            validBranch(value);
  if (!valid) throw new Error(`Invalid value for ${d.label}.`);
}
export function normalize(
  raw: unknown,
  profileId = "default",
): PreferenceSnapshot {
  if (!raw || typeof raw !== "object")
    throw new Error(
      "Saved preferences are invalid. Reload or restore a valid settings backup.",
    );
  const input = raw as PreferenceSnapshot;
  if (
    input.schemaVersion !== source.schemaVersion ||
    !Number.isSafeInteger(input.revision) ||
    input.revision < 0 ||
    input.profileId !== profileId ||
    !input.settings ||
    typeof input.settings !== "object"
  )
    throw new Error("Saved preferences have an unsupported schema or profile.");
  const result = defaults(profileId);
  result.revision = input.revision;
  for (const d of definitions) {
    const entry = input.settings[d.key];
    if (!entry) continue;
    if (!["default", "application", "profile"].includes(entry.source))
      throw new Error("Invalid preference source.");
    validate(
      d.key,
      entry.value,
      entry.source === "default" ? d.scopes[0] : entry.source,
    );
    if (
      (entry.source === "profile" && entry.scopeId !== profileId) ||
      (entry.source === "application" && entry.scopeId !== "application") ||
      (entry.source === "default" && entry.scopeId !== null)
    )
      throw new Error("Preference scope does not match the selected profile.");
    result.settings[d.key] = {
      value: entry.value,
      source: entry.source,
      scopeId: entry.scopeId,
    };
  }
  return result;
}
export interface SettingsAdapter {
  load: () => Promise<PreferenceSnapshot>;
  batch: (
    scope: PreferenceScope,
    revision: number,
    changes: Change[],
  ) => Promise<PreferenceSnapshot>;
}
export interface StoreState {
  data: PreferenceSnapshot;
  ready: boolean;
  busy: boolean;
  error: string;
}
export class PreferenceStore {
  private state: StoreState = {
    data: defaults(),
    ready: false,
    busy: false,
    error: "",
  };
  private listeners = new Set<() => void>();
  private pending: Promise<void> = Promise.resolve();
  constructor(private readonly adapter: SettingsAdapter) {}
  reportError = (error: string) => this.publish({ error });
  getSnapshot = () => this.state;
  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  private publish(patch: Partial<StoreState>) {
    this.state = { ...this.state, ...patch };
    this.listeners.forEach((listener) => listener());
  }
  private enqueue(action: () => Promise<void>) {
    const result = this.pending.then(action);
    this.pending = result.catch(() => undefined);
    return result;
  }
  load = () =>
    this.enqueue(async () => {
      try {
        const data = normalize(await this.adapter.load());
        if (data.revision >= this.state.data.revision)
          this.publish({ data, ready: true, error: "" });
      } catch (e) {
        this.publish({
          error:
            e instanceof Error ? e.message : "Preferences could not be loaded.",
        });
      }
    });
  change = (changes: Change[], scope: PreferenceScope = defaultScope) =>
    this.enqueue(async () => {
      this.publish({ busy: true, error: "" });
      try {
        if (!this.state.ready)
          throw new Error("Load preferences before changing them.");
        if (
          !changes.length ||
          changes.length > 32 ||
          new Set(changes.map((c) => c.key)).size !== changes.length
        )
          throw new Error("Invalid preference batch.");
        if (
          (scope.kind === "profile" && scope.id !== "default") ||
          (scope.kind === "application" && scope.id !== "application")
        )
          throw new Error("Unsupported preference scope.");
        for (const change of changes) {
          const d = definitions.find((d) => d.key === change.key);
          validate(
            change.key,
            change.value === null ? d?.default : change.value,
            scope.kind,
          );
        }
        const data = normalize(
          await this.adapter.batch(scope, this.state.data.revision, changes),
        );
        if (data.revision <= this.state.data.revision)
          throw new Error(
            "Storage returned a stale preference revision. Reload and try again.",
          );
        this.publish({ data, error: "" });
      } catch (e) {
        this.publish({
          error:
            e instanceof Error
              ? e.message
              : "Preferences were not saved. The previous values remain active.",
        });
        throw e;
      } finally {
        this.publish({ busy: false });
      }
    });
}
