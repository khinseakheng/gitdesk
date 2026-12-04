import { t, translateLabel } from "../../../shared/locale/messages";
import { Backup } from "../components/Backup";
import { RuntimeSettings } from "../components/RuntimeSettings";
import { createPortal } from "react-dom";
import { useEffect, useRef, useState } from "react";
import {
  Search,
  X,
  RefreshCw,
  Check,
  ShieldCheck,
  Settings2,
  Maximize2,
} from "lucide-react";
import { isDesktop } from "../../../shared/ipc";
import { preferences, usePreferences } from "../hooks/store";
import {
  definitions,
  type PreferenceScope,
  type SettingKey,
  type SettingDefinition,
} from "../schemas/model";
import { categories, searchCategories } from "../registry/categories";
import { palettes, type PaletteId } from "../../../shared/theme/provider/theme";
export function Preferences({
  close,
  resetLayout,
}: {
  close: () => void;
  resetLayout: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const state = usePreferences();
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState("Appearance");
  const [scope, setScope] = useState<PreferenceScope>({
    kind: "profile",
    id: "default",
  });
  const [draft, setDraft] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<"close" | "reset" | null>(null);
  const [navWidth, setNavWidth] = useState(235);
  const [expanded, setExpanded] = useState(false);
  const categoryRef = useRef<HTMLHeadingElement>(null);
  const current = categories.find((c) => c.name === category)!;
  const available = searchCategories(query);
  const words = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
  const settings = definitions.filter(
    (d) =>
      d.category === category &&
      d.control !== "runtime" &&
      (!query ||
        words.every((word) =>
          `${d.label} ${d.description} ${d.aliases.join(" ")} ${current.aliases.join(" ")}`
            .toLowerCase()
            .includes(word),
        )),
  );
  const effectiveBranch = String(
    state.data.settings["git.defaultInitBranch"].value,
  );
  const dirty = draft !== null && draft !== effectiveBranch;
  const requestClose = () => {
    if (state.busy) return;
    if (dirty) setConfirm("close");
    else close();
  };
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const element = dialog.current!;
    element.showModal();
    return () => {
      element.close();
      previous?.focus();
    };
  }, []);
  const change = (key: SettingKey, value: string | number | null) => {
    void preferences.change([{ key, value }], scope).catch(() => undefined);
  };
  const navigate = (name: string) => {
    if (dirty) {
      setConfirm("close");
      return;
    }
    setCategory(name);
    setDraft(null);
    categoryRef.current?.focus();
  };
  function field(d: SettingDefinition) {
    const entry = state.data.settings[d.key];
    const disabled = !state.ready || state.busy;
    return (
      <section className="preference-field" key={d.key}>
        <div className="preference-label">
          <label htmlFor={`setting-${d.key}`}>{translateLabel(d.label)}</label>
          <span className="scope-chip">
            {entry.source === "default"
              ? t("Default")
              : `${entry.source}: ${entry.scopeId}`}
          </span>
        </div>
        <p id={`help-${d.key}`}>{translateLabel(d.description)}</p>
        {d.type === "branch" ? (
          <div className="branch-setting">
            <input
              id={`setting-${d.key}`}
              aria-describedby={`help-${d.key}`}
              value={draft ?? String(entry.value)}
              disabled={disabled}
              onChange={(e) => setDraft(e.target.value)}
            />
            <button
              className="primary-button"
              disabled={disabled || !dirty}
              onClick={() => {
                void preferences
                  .change([{ key: d.key, value: draft }], scope)
                  .then(() => setDraft(null))
                  .catch(() => undefined);
              }}
            >
              {t("Apply")}
            </button>
            <button
              disabled={!dirty || state.busy}
              onClick={() => setDraft(null)}
            >
              {t("Discard draft")}
            </button>
          </div>
        ) : d.type === "integer" ? (
          <select
            id={`setting-${d.key}`}
            aria-describedby={`help-${d.key}`}
            disabled={disabled}
            value={entry.value}
            onChange={(e) => change(d.key, Number(e.target.value))}
          >
            {[
              ...new Set(
                d.key === "appearance.scale"
                  ? [80, 90, 100, 110, 125, 150, Number(entry.value)]
                  : Array.from(
                      { length: (d.max ?? 0) - (d.min ?? 0) + 1 },
                      (_, i) => i + (d.min ?? 0),
                    ),
              ),
            ]
              .sort((a, b) => a - b)
              .map((value) => (
                <option key={value} value={value}>
                  {value}
                  {d.unit ?? t("%")}
                </option>
              ))}
          </select>
        ) : d.choices?.length === 1 ? (
          <output id={`setting-${d.key}`} className="single-setting-value">
            {Object.hasOwn(palettes, String(entry.value))
              ? palettes[entry.value as PaletteId].name
              : String(entry.value)}
            {t(" ")}
            {t("\u00B7 only available option")}
          </output>
        ) : (
          <select
            id={`setting-${d.key}`}
            aria-describedby={`help-${d.key}`}
            disabled={disabled}
            value={entry.value}
            onChange={(e) => change(d.key, e.target.value)}
          >
            {d.choices?.map((value) => (
              <option key={value} value={value}>
                {Object.hasOwn(palettes, value)
                  ? palettes[value as PaletteId].name
                  : value[0].toUpperCase() + value.slice(1)}
              </option>
            ))}
          </select>
        )}
        <button
          className="reset-setting"
          disabled={disabled || entry.source === "default"}
          onClick={() => change(d.key, null)}
          aria-label={`Reset ${d.label}`}
        >
          {t("Reset ")}
          {scope.kind}
          {t(" override")}
        </button>
      </section>
    );
  }
  return createPortal(
    <dialog
      className={`preferences-dialog ${expanded ? "expanded" : ""}`}
      ref={dialog}
      onCancel={(e) => {
        e.preventDefault();
        requestClose();
      }}
      aria-labelledby="preferences-title"
    >
      <header className="preferences-header">
        <span className="preferences-icon">
          <Settings2 size={20} />
        </span>
        <div>
          <h2 id="preferences-title">{t("Preferences")}</h2>
          <p>{t("Your workspace, your way.")}</p>
        </div>
        <button
          className="icon-button"
          aria-label={t("Toggle expanded preferences")}
          onClick={() => setExpanded(!expanded)}
        >
          <Maximize2 size={17} />
        </button>
        <button
          className="icon-button"
          disabled={state.busy}
          aria-label={t("Close preferences")}
          onClick={requestClose}
        >
          <X size={18} />
        </button>
      </header>
      <div
        className="preferences-body"
        style={{ gridTemplateColumns: `${navWidth}px 5px minmax(0,1fr)` }}
      >
        <aside className="preferences-nav">
          <label className="search">
            <Search size={14} />
            <input
              autoFocus
              aria-label={t("Search preferences")}
              placeholder={t("Search settings\u2026")}
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                const results = searchCategories(e.target.value);
                if (
                  results.length &&
                  !results.some((c) => c.name === category) &&
                  !dirty
                )
                  setCategory(results[0].name);
              }}
            />
          </label>
          <nav aria-label={t("Preference categories")}>
            {available.map((c) => (
              <button
                key={c.name}
                aria-current={category === c.name ? "page" : undefined}
                onClick={() => navigate(c.name)}
              >
                {translateLabel(c.name)}
                {definitions.some((d) => d.category === c.name) && (
                  <span className="tiny-dot" />
                )}
              </button>
            ))}
            {!available.length && (
              <p className="no-settings">
                {t(
                  "No categories match. Try \u201Ctheme\u201D or \u201Cfetch\u201D.",
                )}
              </p>
            )}
          </nav>
          <div className="preferences-local">
            <ShieldCheck size={15} />
            {t(" On this device")}
          </div>
        </aside>
        <div
          className="resize"
          role="separator"
          tabIndex={0}
          aria-label={t("Resize preferences navigation")}
          aria-orientation="vertical"
          aria-valuenow={navWidth}
          aria-valuemin={220}
          aria-valuemax={260}
          onKeyDown={(e) => {
            if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
              e.preventDefault();
              setNavWidth(
                Math.max(
                  220,
                  Math.min(260, navWidth + (e.key === "ArrowRight" ? 10 : -10)),
                ),
              );
            }
          }}
        />
        <main className="preferences-content">
          <div className="preferences-section-heading">
            <div>
              <span className="eyebrow">{t("PERSONAL PREFERENCES")}</span>
              <h3 tabIndex={-1} ref={categoryRef}>
                {translateLabel(current.name)}
              </h3>
              <p>{translateLabel(current.description)}</p>
            </div>
            <label className="scope-select">
              {t("Write scope")}
              <select
                aria-label={t("Preference write scope")}
                disabled={state.busy || dirty}
                value={scope.kind}
                onChange={(e) =>
                  setScope(
                    e.target.value === "application"
                      ? { kind: "application", id: "application" }
                      : { kind: "profile", id: "default" },
                  )
                }
              >
                <option value="profile">{t("Default profile")}</option>
                <option value="application">{t("Application")}</option>
              </select>
            </label>
          </div>
          {!isDesktop && (
            <div className="preference-notice">
              {t(
                "Browser preview saves nonsecret preferences in this browser. Desktop preferences are saved on your device. Git operations require the desktop app.",
              )}
            </div>
          )}
          {state.error && (
            <div className="preference-error" role="alert">
              <span>{state.error}</span>
              <button onClick={() => void preferences.load()}>
                <RefreshCw size={13} />
                {t("Reload preferences")}
              </button>
            </div>
          )}
          {!state.ready && !state.error && (
            <p role="status">{t("Loading preferences\u2026")}</p>
          )}
          {category === "Appearance" && (
            <div
              className="palette-preview"
              aria-label={t("Original palette previews")}
            >
              {Object.entries(palettes).map(([id, palette]) => (
                <button
                  key={id}
                  disabled={!state.ready || state.busy}
                  aria-label={`Use ${palette.name} palette`}
                  aria-pressed={
                    state.data.settings[
                      palette.scheme === "light"
                        ? "appearance.lightPalette"
                        : "appearance.darkPalette"
                    ].value === id &&
                    state.data.settings["appearance.mode"].value ===
                      palette.scheme
                  }
                  onClick={() => {
                    void preferences
                      .change(
                        [
                          {
                            key:
                              palette.scheme === "light"
                                ? "appearance.lightPalette"
                                : "appearance.darkPalette",
                            value: id,
                          },
                          { key: "appearance.mode", value: palette.scheme },
                        ],
                        scope,
                      )
                      .catch(() => undefined);
                  }}
                >
                  <span
                    className="palette-swatches"
                    style={{ background: palette.bg }}
                  >
                    <span style={{ background: palette.accent }} />
                    <span style={{ background: palette.secondary }} />
                    <span style={{ background: palette.warning }} />
                  </span>
                  <strong>{translateLabel(palette.name)}</strong>
                  <small>{translateLabel(palette.description)}</small>
                </button>
              ))}
            </div>
          )}
          {settings.map(field)}
          {category === "Backup" && <Backup scope={scope} />}
          {(category === "General" || category === "Network") && (
            <RuntimeSettings />
          )}
          {category === "Appearance" && (
            <section className="preference-field">
              <div className="preference-label">
                <strong>{t("Workspace panels")}</strong>
              </div>
              <p>
                {t(
                  "Restore the sidebar and inspector to their default widths on this device.",
                )}
              </p>
              <button className="quiet-button" onClick={resetLayout}>
                {t("Reset panel sizes")}
              </button>
            </section>
          )}
          <div className="dependency-note">
            <strong>
              {settings.length
                ? t("Related features")
                : t("Feature availability")}
            </strong>
            <p>{translateLabel(current.dependency)}</p>
          </div>
          {settings.length > 0 && (
            <button
              className="quiet-button"
              disabled={!state.ready || state.busy}
              onClick={() => setConfirm("reset")}
            >
              <RefreshCw size={13} />
              {t("Reset ")}
              {category.toLowerCase()}
              {t(" settings for ")}
              {scope.kind}
            </button>
          )}
          <p className="effective-help">
            {t(
              "Profile overrides take precedence over application values. Reset a profile override to inherit the application value. Defaults apply when neither scope has an override.",
            )}
          </p>
        </main>
      </div>
      {confirm && (
        <div
          className="preferences-confirm"
          role="alertdialog"
          aria-label={
            confirm === "close"
              ? t("Unsaved preference changes")
              : t("Reset preference category")
          }
        >
          <p>
            {confirm === "close"
              ? t(
                  "Discard the unsaved branch name? Applied preferences remain saved.",
                )
              : `Reset ${category.toLowerCase()} overrides in ${scope.kind} scope? Repository files will not change.`}
          </p>
          <button onClick={() => setConfirm(null)}>{t("Keep editing")}</button>
          <button
            className="primary-button"
            onClick={() => {
              if (confirm === "close") {
                setDraft(null);
                close();
              } else {
                void preferences
                  .change(
                    settings.map((d) => ({ key: d.key, value: null })),
                    scope,
                  )
                  .then(() => {
                    setDraft(null);
                    setConfirm(null);
                  })
                  .catch(() => setConfirm(null));
              }
            }}
          >
            {confirm === "close"
              ? t("Discard and close")
              : t("Reset overrides")}
          </button>
        </div>
      )}
      <footer className="preferences-footer">
        <span role="status">
          {state.busy ? (
            "Saving…"
          ) : state.ready ? (
            <>
              <Check size={13} />
              {t("Applied changes saved on this device")}
            </>
          ) : (
            "Preferences unavailable"
          )}
        </span>
        <span>
          {t("ESC to close \u00B7 ")}
          {isDesktop ? t("On-device storage") : t("Browser preview")}
        </span>
      </footer>
    </dialog>,
    document.body,
  );
}
