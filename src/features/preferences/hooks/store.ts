import { useEffect, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isDesktop } from "../../../shared/ipc";
import {
  PreferenceStore,
  normalize,
  defaultScope,
  type SettingsAdapter,
  type PreferenceSnapshot,
} from "../schemas/model";
import { previewAdapter, previewKey } from "../schemas/preview";
function legacyMode(): string | null {
  try {
    const mode = JSON.parse(localStorage.getItem("gitdesk.theme") ?? "null");
    return ["dark", "light", "system"].includes(mode) ? mode : null;
  } catch {
    return null;
  }
}
function message(e: unknown): Error {
  return new Error(
    typeof e === "object" && e !== null && "message" in e
      ? String(e.message)
      : "Preference storage is unavailable. Check disk permissions and retry.",
  );
}
const native: SettingsAdapter = {
  load: async () => {
    try {
      let data = normalize(
        await invoke<PreferenceSnapshot>("settings_list", {
          profileId: "default",
        }),
      );
      const mode = legacyMode();
      if (mode && data.settings["appearance.mode"].source === "default")
        data = normalize(
          await invoke("settings_batch", {
            profileId: "default",
            scope: defaultScope,
            expectedRevision: data.revision,
            changes: [{ key: "appearance.mode", value: mode }],
          }),
        );
      try {
        localStorage.removeItem("gitdesk.theme");
      } catch {
        /* Native preferences remain usable without the startup cache. */
      }
      return data;
    } catch (e) {
      throw message(e);
    }
  },
  batch: async (scope, expectedRevision, changes) => {
    try {
      return await invoke("settings_batch", {
        profileId: "default",
        scope,
        expectedRevision,
        changes,
      });
    } catch (e) {
      throw message(e);
    }
  },
};
export const preferences = new PreferenceStore(
  isDesktop
    ? native
    : previewAdapter({
        getItem: (key) => localStorage.getItem(key),
        setItem: (key, value) => localStorage.setItem(key, value),
        removeItem: (key) => localStorage.removeItem(key),
      }),
);
export function usePreferences() {
  return useSyncExternalStore(preferences.subscribe, preferences.getSnapshot);
}
export function usePreferencesLifecycle() {
  useEffect(() => {
    void preferences.load();
    let live = true;
    let unlisten: (() => void) | undefined;
    if (isDesktop)
      void listen<{ profileId: string | null; revision: number }>(
        "settings_changed",
        ({ payload }) => {
          if (
            (payload.profileId === null || payload.profileId === "default") &&
            payload.revision > preferences.getSnapshot().data.revision
          )
            void preferences.load();
        },
      )
        .then((stop) => {
          if (live) unlisten = stop;
          else stop();
        })
        .catch(() =>
          preferences.reportError(
            "Live preference updates are unavailable. Reload preferences after changes in another window.",
          ),
        );
    const storage = (event: StorageEvent) => {
      if (event.key === previewKey && !isDesktop) void preferences.load();
    };
    window.addEventListener("storage", storage);
    return () => {
      live = false;
      unlisten?.();
      window.removeEventListener("storage", storage);
    };
  }, []);
}
