import { useEffect, useState } from "react";
import { api, errorMessage, type RepoInfo } from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

export function RemoteDeletePanel({
  repo,
  referenceHandle,
  applying,
  reportError,
  changed,
  completed,
}: {
  repo: RepoInfo;
  referenceHandle: string;
  applying: (value: boolean) => void;
  reportError: (message: string) => void;
  changed: () => Promise<void>;
  completed: () => void;
}) {
  const [review, setReview] = useState<Awaited<
    ReturnType<typeof api.remoteDeletePreview>
  > | null>(null);
  const [helpers, setHelpers] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [revision, setRevision] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    let id: string | null = null;
    setReview(null);
    setConfirmed(false);
    setError("");
    const cancel = (reviewId: string) =>
      void api
        .cancelRemoteDelete(repo.id, reviewId)
        .catch((failure) => reportError(errorMessage(failure)));
    void api
      .remoteDeletePreview(repo.id, referenceHandle, helpers)
      .then((value) => {
        id = value.reviewId;
        if (active) setReview(value);
        else cancel(id);
      })
      .catch((failure) => {
        if (active) setError(errorMessage(failure));
      });
    return () => {
      active = false;
      if (id) cancel(id);
    };
  }, [repo.id, referenceHandle, helpers, revision, reportError]);
  async function remove() {
    if (!review || !confirmed || busy) return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      await api.applyRemoteDelete(repo.id, review.reviewId, true);
      setReview(null);
      try {
        await changed();
      } catch (failure) {
        reportError(errorMessage(failure));
      }
      completed();
    } catch (failure) {
      setReview(null);
      setConfirmed(false);
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
      applying(false);
    }
  }
  return (
    <div className="push-review-panel pull-preview-panel">
      <strong>{repo.name}</strong>
      <p>
        {t(
          "Delete the selected branch from its remote server. Local branches and working files are preserved; their upstream may become unavailable.",
        )}
      </p>
      <label className="branch-switch-choice">
        <input
          type="checkbox"
          disabled={busy}
          checked={helpers}
          onChange={(event) => {
            setReview(null);
            setConfirmed(false);
            setHelpers(event.currentTarget.checked);
          }}
        />
        {t("Use system Git credential helpers for remote requests")}
      </label>
      <p className="subtle">
        {t(
          "Allows global/system credential helpers for HTTPS. Repository helpers stay blocked. Changing this choice requires confirmation again.",
        )}
      </p>
      <button
        type="button"
        disabled={busy}
        onClick={() => {
          setReview(null);
          setConfirmed(false);
          setRevision((value) => value + 1);
        }}
      >
        {t("Refresh preview")}
      </button>
      {error && (
        <p role="alert" className="form-error">
          {error}{" "}
          {t("Fetch and inspect the server before retrying a failed deletion.")}
        </p>
      )}
      {!review && !error && (
        <p role="status">
          {busy ? t("Deleting remote branch…") : t("Checking remote branch…")}
        </p>
      )}
      {review && (
        <>
          <p>
            <strong>{review.remote}</strong> · {review.destination}
          </p>
          <code className="sync-url">{review.url}</code>
          <details>
            <summary>{t("Commit details")}</summary>
            <code className="sync-url">{review.oid}</code>
          </details>
          <label className="branch-switch-choice">
            <input
              type="checkbox"
              disabled={busy}
              checked={confirmed}
              onChange={(event) => setConfirmed(event.currentTarget.checked)}
            />
            {t("Delete this branch from the remote server.")}
          </label>
          <button
            type="button"
            className="remote-delete-button"
            disabled={!confirmed || busy}
            onClick={() => void remove()}
          >
            {busy ? t("Deleting remote branch…") : t("Delete remote branch")}
          </button>
        </>
      )}
    </div>
  );
}
