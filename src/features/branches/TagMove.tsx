import { useEffect, useState } from "react";
import {
  api,
  errorMessage,
  type Reference,
  type RepoInfo,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

export function TagMovePanel({
  repo,
  reference,
  applying,
  changed,
  completed,
  close,
  reportError,
}: {
  repo: RepoInfo;
  reference: Reference;
  applying: (busy: boolean) => void;
  changed: () => Promise<void>;
  completed: () => void;
  close: () => void;
  reportError: (message: string) => void;
}) {
  const [source, setSource] = useState("");
  const [preview, setPreview] = useState<[string, string, string] | null>(null);
  const [previewError, setPreviewError] = useState("");
  const [target, setTarget] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    let active = true;
    setSource("");
    setConfirmed(false);
    setError("");
    if (repo.trusted)
      void api
        .tagDetails(repo.id, reference.handle)
        .then((value) => {
          if (!active) return;
          if (
            value.annotation ||
            value.objectType !== "commit" ||
            value.oid !== value.targetOid
          ) {
            setError(t("Select a lightweight local commit tag."));
          } else setSource(value.oid);
        })
        .catch((failure) => {
          if (active) setError(errorMessage(failure));
        });
    return () => {
      active = false;
    };
  }, [repo.id, repo.trusted, reference.handle, revision]);
  const oid = target.trim().toLowerCase();
  useEffect(() => {
    let active = true;
    setPreview(null);
    setPreviewError("");
    setConfirmed(false);
    if (
      !repo.trusted ||
      !source ||
      !/^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(oid) ||
      oid === source
    )
      return;
    const timer = setTimeout(() => {
      void api
        .tagMoveTargetPreview(repo.id, reference.handle, oid)
        .then((value) => {
          if (active) setPreview(value);
        })
        .catch((failure) => {
          if (active) setPreviewError(errorMessage(failure));
        });
    }, 300);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [repo.id, repo.trusted, reference.handle, oid, source, revision]);
  const ready =
    repo.trusted &&
    preview?.[0] === oid &&
    !!source &&
    /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(oid) &&
    oid !== source;
  async function move() {
    if (!ready || !confirmed || busy) return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      await api.moveLightweightTag(repo.id, reference.handle, oid, true);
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
    <form
      className="tag-annotate-panel"
      onSubmit={(event) => {
        event.preventDefault();
        void move();
      }}
    >
      <strong>
        {repo.name} · {reference.displayName}
      </strong>
      <p className="subtle">
        {t(
          "Move only this local lightweight tag. Published remote tags and working files remain unchanged.",
        )}
      </p>
      <div className="tag-create-source-row">
        <span>{t("Current commit")}</span>
        <code className="tag-create-source">
          {source || t("Loading tag details…")}
        </code>
        <button
          type="button"
          disabled={busy || !repo.trusted}
          onClick={() => {
            setSource("");
            setConfirmed(false);
            setRevision((value) => value + 1);
          }}
        >
          {t("Refresh source")}
        </button>
      </div>
      <label>
        {t("New commit SHA")}
        <input
          autoFocus
          required
          value={target}
          maxLength={64}
          disabled={busy}
          spellCheck={false}
          onChange={(event) => {
            setPreview(null);
            setTarget(event.currentTarget.value);
            setConfirmed(false);
          }}
        />
      </label>
      <p className="subtle">
        {t(
          "Paste a full commit SHA. Git validates the target before moving the tag.",
        )}
      </p>
      <code className="tag-create-source">
        {source} → {oid || "…"}
      </code>
      {preview ? (
        <div aria-live="polite">
          <strong>{preview[2]}</strong>
          <p className="subtle">{preview[1]}</p>
        </div>
      ) : source &&
        /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(oid) &&
        oid !== source &&
        !previewError ? (
        <p role="status">{t("Checking target commit…")}</p>
      ) : null}
      {previewError && (
        <p role="alert" className="form-error">
          {previewError}
        </p>
      )}
      <label className="branch-switch-choice">
        <input
          type="checkbox"
          required
          checked={confirmed}
          disabled={busy || !ready}
          onChange={(event) => setConfirmed(event.currentTarget.checked)}
        />
        {t("Replace this local tag target with the commit shown above.")}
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
          {busy ? t("Moving tag…") : t("Move local tag")}
        </button>
      </div>
    </form>
  );
}
