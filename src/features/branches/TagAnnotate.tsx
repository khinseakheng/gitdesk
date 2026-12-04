import { useEffect, useState } from "react";
import {
  api,
  errorMessage,
  type Reference,
  type RepoInfo,
  type TagDetails,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
import { formatNumber } from "../../shared/locale/format";

export function TagAnnotatePanel({
  repo,
  reference,
  applying,
  reportError,
  changed,
  completed,
  close,
}: {
  repo: RepoInfo;
  reference: Reference;
  applying: (busy: boolean) => void;
  reportError: (message: string) => void;
  changed: () => Promise<void>;
  completed: () => void;
  close: () => void;
}) {
  const [source, setSource] = useState<TagDetails | null>(null);
  const [sourceError, setSourceError] = useState("");
  const [sourceRevision, setSourceRevision] = useState(0);
  const [identity, setIdentity] = useState<string | null>(null);
  const [identityError, setIdentityError] = useState("");
  const [identityRevision, setIdentityRevision] = useState(0);
  const [message, setMessage] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    setSource(null);
    setSourceError("");
    setConfirmed(false);
    if (!repo.trusted) return;
    let active = true;
    void api
      .tagDetails(repo.id, reference.handle)
      .then((value) => {
        if (!active) return;
        if (
          value.annotation ||
          value.objectType !== "commit" ||
          value.targetType !== "commit" ||
          value.oid !== value.targetOid
        ) {
          setSourceError(
            t("Only lightweight local commit tags can be annotated."),
          );
        } else setSource(value);
      })
      .catch((failure) => {
        if (active) setSourceError(errorMessage(failure));
      });
    return () => {
      active = false;
    };
  }, [repo.id, repo.trusted, reference.handle, sourceRevision]);
  useEffect(() => {
    setIdentity(null);
    setIdentityError("");
    setConfirmed(false);
    if (!repo.trusted) return;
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
  }, [repo.id, repo.trusted, identityRevision]);
  const bytes = new TextEncoder().encode(message).length;
  const ready =
    !!source &&
    !!identity &&
    !!message.trim() &&
    bytes <= 16000 &&
    repo.trusted;
  async function annotate() {
    if (!ready || !identity || !confirmed || busy) return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      await api.annotateLightweightTag(
        repo.id,
        reference.handle,
        message,
        identity,
        true,
      );
      try {
        await changed();
      } catch (failure) {
        reportError(errorMessage(failure));
      }
      completed();
    } catch (failure) {
      setConfirmed(false);
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
      applying(false);
    }
  }
  return (
    <div className="tag-annotate-panel">
      <strong>
        {repo.name} · {reference.displayName}
      </strong>
      <p className="subtle">
        {t(
          "Add an unsigned annotation to this local lightweight tag. Its object ID changes; the commit stays the same. Remote tags are unchanged.",
        )}
      </p>
      <div className="tag-create-source-row">
        <span>{t("Commit")}</span>
        {source ? (
          <code className="tag-create-source">{source.targetOid}</code>
        ) : !sourceError && repo.trusted ? (
          <p role="status">{t("Loading tag details…")}</p>
        ) : null}
        <button
          type="button"
          disabled={busy || !repo.trusted}
          onClick={() => {
            setSource(null);
            setConfirmed(false);
            setSourceRevision((value) => value + 1);
          }}
        >
          {t("Refresh source")}
        </button>
      </div>
      {sourceError && (
        <p role="alert" className="form-error">
          {sourceError}
        </p>
      )}
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void annotate();
        }}
      >
        <label>
          {t("Annotation")}
          <textarea
            autoFocus
            required
            rows={5}
            maxLength={16000}
            disabled={busy}
            value={message}
            aria-describedby="tag-annotation-byte-limit"
            onChange={(event) => {
              setConfirmed(false);
              setMessage(event.currentTarget.value);
            }}
          />
        </label>
        <small
          id="tag-annotation-byte-limit"
          className={bytes > 16000 ? "form-error" : "subtle"}
        >
          {formatNumber(bytes)} / {formatNumber(16000)} {t("UTF-8 bytes")}
        </small>
        <div>
          <span>{t("Tagger")}</span>
          {identity ? (
            <code className="tag-create-source">{identity}</code>
          ) : (
            !identityError &&
            repo.trusted && <p role="status">{t("Reading Git identity…")}</p>
          )}
          <button
            type="button"
            disabled={busy || !repo.trusted}
            onClick={() => {
              setIdentity(null);
              setConfirmed(false);
              setIdentityRevision((value) => value + 1);
            }}
          >
            {t("Refresh identity")}
          </button>
        </div>
        {identityError && (
          <p role="alert" className="form-error">
            {identityError}
          </p>
        )}
        <label className="branch-switch-choice">
          <input
            type="checkbox"
            required
            disabled={busy || !ready}
            checked={confirmed}
            onChange={(event) => setConfirmed(event.currentTarget.checked)}
          />
          {t(
            "Convert only this local lightweight tag to an unsigned annotated tag.",
          )}
        </label>
        {!repo.trusted && (
          <p role="status">
            {t("Review repository trust before managing branches.")}
          </p>
        )}
        {error && (
          <p role="alert" className="form-error">
            {error}
          </p>
        )}
        <div className="tag-create-actions">
          <button type="button" disabled={busy} onClick={close}>
            {t("Cancel")}
          </button>
          <button
            type="submit"
            className="primary"
            disabled={busy || !ready || !confirmed}
          >
            {busy ? t("Annotating tag…") : t("Annotate tag")}
          </button>
        </div>
      </form>
    </div>
  );
}
