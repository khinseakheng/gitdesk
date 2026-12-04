import { useEffect, useState } from "react";
import {
  api,
  errorMessage,
  type RepoInfo,
  type RemoteInventory,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

export function RemoteTagDeletePanel({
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
  const [inventory, setInventory] = useState<RemoteInventory | null>(null);
  const [remote, setRemote] = useState("");
  const [review, setReview] = useState<Awaited<
    ReturnType<typeof api.remoteTagDeletePreview>
  > | null>(null);
  const [helpers, setHelpers] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [revision, setRevision] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    setInventory(null);
    setRemote("");
    setError("");
    let active = true;
    void api
      .remotes(repo.id)
      .then((value) => {
        if (active) setInventory(value);
      })
      .catch((failure) => {
        if (active) setError(errorMessage(failure));
      });
    return () => {
      active = false;
    };
  }, [repo.id, revision]);
  useEffect(() => {
    setReview(null);
    setConfirmed(false);
    if (!inventory || !remote) return;
    setError("");
    let active = true;
    let id: string | null = null;
    const cancel = (reviewId: string) =>
      void api
        .cancelRemoteTagDelete(repo.id, reviewId)
        .catch((failure) => reportError(errorMessage(failure)));
    void api
      .remoteTagDeletePreview(
        repo.id,
        referenceHandle,
        inventory.revision,
        remote,
        helpers,
      )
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
  }, [repo.id, referenceHandle, inventory, remote, helpers, reportError]);
  async function remove() {
    if (!review || !confirmed || busy) return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      await api.applyRemoteTagDelete(repo.id, review.reviewId, true);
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
  const remotes = inventory?.entries.filter((value) => value.editable) ?? [];
  return (
    <div className="push-review-panel pull-preview-panel">
      <strong>{repo.name}</strong>
      <p>
        {t(
          "Delete this tag from one remote. Your local tag and working files will be kept.",
        )}
      </p>
      {!inventory && !error && <p role="status">{t("Loading remotes…")}</p>}
      {inventory && !remotes.length && (
        <p role="status">
          {t("Add a supported remote before inspecting server tags.")}
        </p>
      )}
      {remotes.length > 0 && (
        <div className="publication-destination">
          <label>
            {t("Remote")}
            <select
              disabled={busy}
              value={remote}
              onChange={(event) => {
                setReview(null);
                setConfirmed(false);
                setError("");
                setRemote(event.currentTarget.value);
              }}
            >
              <option value="">{t("Choose a remote")}</option>
              {remotes.map((value) => (
                <option key={value.handle} value={value.handle}>
                  {value.name}
                </option>
              ))}
            </select>
          </label>
        </div>
      )}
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
          {t(
            "Inspect the server before retrying. A failed request may already have deleted the tag.",
          )}
        </p>
      )}
      {remote && !review && !error && (
        <p role="status">
          {busy ? t("Deleting remote tag…") : t("Checking remote tag…")}
        </p>
      )}
      {review && (
        <>
          <p>
            <strong>{review.remote}</strong> · {review.destination}
          </p>
          <code className="sync-url">{review.url}</code>
          {review.localOid && review.oid !== review.localOid && (
            <p className="remote-tag-warning" role="status">
              {t(
                "The server tag differs from your local tag. Only the displayed server object will be deleted.",
              )}
            </p>
          )}
          <div className="remote-tag-object">
            <span className="subtle">{t("Server tag object to delete")}</span>
            <code className="sync-url">{review.oid}</code>
          </div>
          <details>
            <summary>{t("Local tag kept")}</summary>
            <code className="sync-url">{review.localOid}</code>
          </details>
          <label className="branch-switch-choice">
            <input
              type="checkbox"
              disabled={busy}
              checked={confirmed}
              onChange={(event) => setConfirmed(event.currentTarget.checked)}
            />
            {t("Delete only this tag from the selected remote server.")}
          </label>
          <button
            type="button"
            className="remote-delete-button"
            disabled={!confirmed || busy}
            onClick={() => void remove()}
          >
            {busy ? t("Deleting remote tag…") : t("Delete remote tag")}
          </button>
        </>
      )}
    </div>
  );
}
