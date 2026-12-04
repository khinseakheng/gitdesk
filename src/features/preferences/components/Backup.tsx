import { t } from "../../../shared/locale/messages";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Download, Upload } from "lucide-react";
import { preferences, usePreferences } from "../hooks/store";
import { exportPreferences, importPreferences } from "../schemas/backup";
import {
  definitions,
  type Change,
  type PreferenceScope,
} from "../schemas/model";
import { isDesktop, errorMessage } from "../../../shared/ipc";
export function Backup({ scope }: { scope: PreferenceScope }) {
  const state = usePreferences();
  const [plan, setPlan] = useState<{
    text: string;
    changes: Change[];
    revision: number;
    scope: PreferenceScope;
  } | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  async function download() {
    setError("");
    try {
      const text = isDesktop
        ? await invoke<string>("settings_export", {
            profileId: "default",
            scope,
          })
        : JSON.stringify(exportPreferences(state.data, scope), null, 2);
      const url = URL.createObjectURL(
        new Blob([text], { type: "application/json" }),
      );
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download = "gitdesk-preferences.json";
      anchor.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      setError(errorMessage(e));
    }
  }
  async function preview(file: File) {
    setError("");
    setNotice("");
    try {
      if (file.size > 256 * 1024)
        throw new Error("Settings backup exceeds 256 KiB.");
      const text = await file.text();
      const changes = importPreferences(text, scope);
      if (isDesktop)
        await invoke("settings_import_preview", {
          profileId: "default",
          scope,
          text,
        });
      setPlan({
        text,
        changes,
        revision: state.data.revision,
        scope: { ...scope },
      });
    } catch (e) {
      setError(errorMessage(e));
      setPlan(null);
    }
  }
  async function apply() {
    if (!plan) return;
    setBusy(true);
    try {
      if (isDesktop) {
        await invoke("settings_import", {
          profileId: "default",
          scope: plan.scope,
          expectedRevision: plan.revision,
          text: plan.text,
        });
        await preferences.load();
      } else {
        if (state.data.revision !== plan.revision)
          throw new Error(
            "Preferences changed after preview. Preview the backup again.",
          );
        await preferences.change(plan.changes, plan.scope);
      }
      setPlan(null);
      setNotice(
        "Backup applied. Repository files and credentials were not changed.",
      );
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="backup-settings">
      <h4>{t("Portable preferences")}</h4>
      <p className="dialog-description">
        {t(
          "Export effective nonsecret values supported by the selected scope. Imports create explicit overrides after preview. Credentials, private keys, local paths, connection details, repository content and terminal history are excluded.",
        )}
      </p>
      <div className="activity-actions">
        <button disabled={!state.ready || busy} onClick={() => void download()}>
          <Download size={14} />
          {t("Export preferences")}
        </button>
        <label className="backup-upload">
          <Upload size={14} />
          {t("Preview a backup")}
          <input
            type="file"
            accept="application/json,.json"
            aria-label={t("Choose preferences backup")}
            disabled={!state.ready || busy}
            onChange={(event) => {
              const file = event.target.files?.[0];
              if (file) void preview(file);
              event.target.value = "";
            }}
          />
        </label>
      </div>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
      {notice && (
        <p className="preference-notice" role="status">
          {notice}
        </p>
      )}
      {plan && (
        <div className="backup-plan">
          <h4>
            {t("Import preview \u00B7 ")}
            {plan.scope.kind}
          </h4>
          <p>
            {t("Current effective values \u2192 imported explicit overrides")}
          </p>
          {plan.changes.map((change) => (
            <div className="backup-change" key={change.key}>
              <strong>{definitionsLabel(change.key)}</strong>
              <span>
                {String(state.data.settings[change.key].value)}
                {t(" \u2192")}
                {t(" ")}
                {String(change.value)}
              </span>
            </div>
          ))}
          {state.data.revision !== plan.revision && (
            <p className="form-error">
              {t(
                "Saved preferences changed. Preview the file again before applying.",
              )}
            </p>
          )}
          <div className="dialog-actions">
            <button disabled={busy} onClick={() => setPlan(null)}>
              {t("Cancel import")}
            </button>
            <button
              className="primary-button"
              disabled={busy || state.data.revision !== plan.revision}
              onClick={() => void apply()}
            >
              {t("Apply imported preferences")}
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
function definitionsLabel(key: string) {
  return (
    definitions.find((definition) => definition.key === key)?.label ?? "Setting"
  );
}
