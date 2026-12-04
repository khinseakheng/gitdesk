import { useEffect, useState } from "react";
import { api, errorMessage, type RepoInfo } from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

export function TagCreatePanel({
  repo,
  version,
  oid,
  applying,
  reportError,
  changed,
  completed,
  close,
}: {
  repo: RepoInfo;
  version: number;
  oid: string;
  applying: (busy: boolean) => void;
  reportError: (message: string) => void;
  changed: () => Promise<void>;
  completed: () => void;
  close: () => void;
}) {
  const [kind, setKind] = useState<"lightweight" | "annotated">("lightweight");
  const [message, setMessage] = useState("");
  const [identity, setIdentity] = useState<string | null>(null);
  const [identityError, setIdentityError] = useState("");
  const [identityRevision, setIdentityRevision] = useState(0);
  useEffect(() => {
    setIdentity(null);
    setIdentityError("");
    if (kind !== "annotated" || !repo.trusted) return;
    let active = true;
    void api
      .tagIdentity(repo.id)
      .then((value) => {
        if (active) setIdentity(value);
      })
      .catch((failure) => {
        if (active) setIdentityError(errorMessage(failure));
      });
    return () => {
      active = false;
    };
  }, [repo.id, repo.trusted, kind, identityRevision]);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function create() {
    if (
      busy ||
      !name ||
      !repo.trusted ||
      (kind === "annotated" && (!identity || !message.trim()))
    )
      return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      if (kind === "annotated" && identity)
        await api.createAnnotatedTag(
          repo.id,
          version,
          name,
          oid,
          message,
          identity,
        );
      else await api.createLightweightTag(repo.id, version, name, oid);
      try {
        await changed();
      } catch (failure) {
        reportError(errorMessage(failure));
      }
      completed();
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
      applying(false);
    }
  }
  return (
    <div className="push-review-panel pull-preview-panel">
      <strong>
        {repo.name} ·{" "}
        {t(kind === "annotated" ? "Annotated tag" : "Lightweight tag")}
      </strong>
      <p>
        {t(
          "Creates a local label at this commit. Publishing is a separate action.",
        )}
      </p>
      <div>
        <span>{t("Starting commit")}</span>
        <code className="tag-create-source">{oid}</code>
      </div>
      {!repo.trusted && (
        <p role="status">{t("Trust this repository before creating tags.")}</p>
      )}
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
      <form
        className="publication-destination"
        onSubmit={(event) => {
          event.preventDefault();
          void create();
        }}
      >
        <label>
          {t("Tag type")}
          <select
            disabled={busy}
            value={kind}
            onChange={(event) => {
              setIdentity(null);
              setError("");
              setKind(event.currentTarget.value as "lightweight" | "annotated");
            }}
          >
            <option value="lightweight">{t("Lightweight tag")}</option>
            <option value="annotated">{t("Annotated tag")}</option>
          </select>
        </label>
        <label>
          {t("Tag name")}
          <input
            autoFocus
            required
            maxLength={1024}
            disabled={busy}
            value={name}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => setName(event.currentTarget.value)}
          />
        </label>
        {kind === "annotated" && (
          <>
            <p className="subtle">
              {t(
                "Annotated tags include a message and Git identity. Signing is not enabled in this workflow.",
              )}
            </p>
            <label>
              {t("Annotation")}
              <textarea
                required
                maxLength={16000}
                disabled={busy}
                value={message}
                rows={5}
                onChange={(event) => setMessage(event.currentTarget.value)}
              />
            </label>
            <div>
              <span>{t("Tagger")}</span>
              {identity ? (
                <code className="tag-create-source">{identity}</code>
              ) : (
                !identityError && (
                  <p role="status">{t("Reading Git identity…")}</p>
                )
              )}
              {identityError && (
                <p role="alert" className="form-error">
                  {identityError}
                </p>
              )}
              <button
                type="button"
                disabled={busy}
                onClick={() => {
                  setIdentity(null);
                  setIdentityRevision((value) => value + 1);
                }}
              >
                {t("Refresh identity")}
              </button>
            </div>
          </>
        )}
        <div className="tag-create-actions">
          <button type="button" disabled={busy} onClick={close}>
            {t("Cancel")}
          </button>
          <button
            type="submit"
            className="primary"
            disabled={
              busy ||
              !name ||
              !repo.trusted ||
              (kind === "annotated" && (!identity || !message.trim()))
            }
          >
            {busy ? t("Creating tag…") : t("Create tag")}
          </button>
        </div>
      </form>
    </div>
  );
}
