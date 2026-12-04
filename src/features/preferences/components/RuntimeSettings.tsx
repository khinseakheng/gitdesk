import { t, translateLabel } from "../../../shared/locale/messages";
import { useEffect, useState } from "react";
import { preferences, usePreferences } from "../hooks/store";
import { definitions } from "../schemas/model";
import { api, errorMessage, isDesktop } from "../../../shared/ipc";
const keys = [
  "git.executable",
  "network.mode",
  "network.proxy",
  "network.bypass",
  "network.caFile",
] as const;
type Fields = Record<(typeof keys)[number], string>;
export function RuntimeSettings() {
  const state = usePreferences();
  const read = (): Fields =>
    Object.fromEntries(
      keys.map((key) => [key, String(state.data.settings[key].value)]),
    ) as Fields;
  const [fields, setFields] = useState<Fields>(read);
  const [baseRevision, setBaseRevision] = useState(state.data.revision);
  const [approved, setApproved] = useState(false);
  const [version, setVersion] = useState("");
  const [picking, setPicking] = useState(false);
  const [probeError, setProbeError] = useState("");
  const dirty = keys.some(
    (key) => fields[key] !== String(state.data.settings[key].value),
  );
  const executableChanged =
    fields["git.executable"] !==
    String(state.data.settings["git.executable"].value);
  const stale = dirty && baseRevision !== state.data.revision;
  useEffect(() => {
    if (!dirty) {
      setFields(read());
      setBaseRevision(state.data.revision);
    }
  }, [state.data, dirty]);
  useEffect(() => {
    if (isDesktop)
      void api
        .installation()
        .then((installation) => {
          setVersion(
            `${installation.version} · ${installation.executable} · SHA-256: ${installation.sha256 === null ? "probe unavailable" : installation.sha256 ? "supported" : "unavailable"}`,
          );
          setProbeError("");
        })
        .catch((e) => setProbeError(errorMessage(e)));
  }, [state.data.revision]);
  const disabled = !isDesktop || !state.ready || state.busy || picking;
  async function browseExecutable() {
    if (disabled) return;
    setPicking(true);
    try {
      const path = await api.pickGitExecutable();
      if (path !== null) {
        setFields((fields) => ({ ...fields, "git.executable": path }));
        setApproved(false);
      }
      setProbeError("");
    } catch (error) {
      setProbeError(errorMessage(error));
    } finally {
      setPicking(false);
    }
  }
  async function apply() {
    try {
      await preferences.change(
        keys.map((key) => ({ key, value: fields[key] })),
        { kind: "application", id: "application" },
      );
      setApproved(false);
      setBaseRevision(preferences.getSnapshot().data.revision);
    } catch {
      /* The preference service shows validation, probe and rollback errors. */
    }
  }
  return (
    <section className="runtime-settings">
      <h4>{t("Git & transport configuration")}</h4>
      <p>
        {t(
          "Application scope. Changes apply to new Git operations after validation. Finish or cancel active operations before applying.",
        )}
      </p>
      {version && <div className="runtime-version">{version}</div>}
      {probeError && (
        <p className="form-error" role="status">
          {probeError}
        </p>
      )}
      {!isDesktop && (
        <p className="preference-notice">
          {t(
            "Executable probing and network policy require the desktop app. Browser preview cannot apply these controls.",
          )}
        </p>
      )}
      {keys.map((key) => {
        const definition = definitions.find((d) => d.key === key)!;
        return (
          <div className="field" key={key}>
            <label htmlFor={`runtime-${key}`}>
              {translateLabel(definition.label)}
            </label>
            {key === "network.mode" ? (
              <select
                id={`runtime-${key}`}
                disabled={disabled}
                value={fields[key]}
                onChange={(e) =>
                  setFields({ ...fields, [key]: e.target.value })
                }
              >
                <option value="online">
                  {t("Online \u2014 explicit Git network actions allowed")}
                </option>
                <option value="offline">
                  {t("Offline \u2014 Git network actions blocked")}
                </option>
              </select>
            ) : (
              <div className="repository-path-row">
                <input
                  id={`runtime-${key}`}
                  disabled={disabled}
                  value={fields[key]}
                  placeholder={
                    key === "git.executable"
                      ? t("System Git on PATH")
                      : key === "network.proxy"
                        ? t("https://proxy.example:8080")
                        : key === "network.caFile"
                          ? t("/absolute/path/ca-bundle.pem")
                          : t("localhost, .internal.example")
                  }
                  onChange={(e) => {
                    setFields({ ...fields, [key]: e.target.value });
                    if (key === "git.executable") setApproved(false);
                  }}
                />
                {key === "git.executable" && (
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => void browseExecutable()}
                  >
                    {t("Browse…")}
                  </button>
                )}
              </div>
            )}
            <small>{translateLabel(definition.description)}</small>
          </div>
        );
      })}
      {executableChanged && (
        <label className="checkbox">
          <input
            type="checkbox"
            disabled={disabled}
            checked={approved}
            onChange={(e) => setApproved(e.target.checked)}
          />
          {t(
            "I trust this executable. Applying will run it with Git probe arguments.",
          )}
        </label>
      )}
      {stale && (
        <p className="form-error" role="alert">
          {t(
            "Saved preferences changed while this form was being edited. Reload these fields before applying.",
          )}
        </p>
      )}
      <div className="dialog-actions">
        <button
          disabled={disabled}
          onClick={() => {
            setFields(read());
            setBaseRevision(state.data.revision);
            setApproved(false);
          }}
        >
          {t("Reload saved fields")}
        </button>
        <button
          className="primary-button"
          disabled={
            disabled || !dirty || stale || (executableChanged && !approved)
          }
          onClick={() => void apply()}
        >
          {t("Apply Git & network settings")}
        </button>
      </div>
    </section>
  );
}
