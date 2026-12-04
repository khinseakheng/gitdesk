import { useEffect, useState } from "react";
import {
  api,
  errorMessage,
  type RepoInfo,
  type RemoteInventory,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

export function TagPushPanel({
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
    ReturnType<typeof api.tagPushPreview>
  > | null>(null);
  const [helpers, setHelpers] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [revision, setRevision] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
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
  }, [repo.id]);
  useEffect(() => {
    setReview(null);
    setConfirmed(false);
    if (!inventory || !remote) return;
    setError("");
    let active = true;
    let id: string | null = null;
    const cancel = (reviewId: string) =>
      void api
        .cancelTagPush(repo.id, reviewId)
        .catch((failure) => reportError(errorMessage(failure)));
    void api
      .tagPushPreview(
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
  }, [
    repo.id,
    referenceHandle,
    inventory,
    remote,
    helpers,
    revision,
    reportError,
  ]);
  async function publish() {
    if (!review || review.alreadyPublished || !confirmed || busy) return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      await api.applyTagPush(repo.id, review.reviewId, true);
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
          "Choose a remote for this tag. Existing tags will never be replaced.",
        )}
      </p>
      {!inventory && !error && <p role="status">{t("Loading remotes…")}</p>}
      {inventory && !remotes.length && (
        <p role="status">
          {t("Add a supported remote before publishing tags.")}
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
        disabled={busy || !remote}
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
            "Inspect the server tag before retrying. A failed request may already have published it.",
          )}
        </p>
      )}
      {remote && !review && !error && (
        <p role="status">{busy ? t("Pushing…") : t("Checking remote tag…")}</p>
      )}
      {review && (
        <>
          <p>
            <strong>{review.remote}</strong> · {review.destination}
          </p>
          <code className="sync-url">{review.url}</code>
          <p className="subtle">
            {review.objectType === "tag"
              ? t("Annotated tag")
              : t("Lightweight tag")}
          </p>
          <details>
            <summary>{t("Tag object")}</summary>
            <code className="sync-url">{review.oid}</code>
          </details>
          {review.alreadyPublished ? (
            <p role="status">
              {t("This exact tag is already published on this remote.")}
            </p>
          ) : (
            <>
              <label className="branch-switch-choice">
                <input
                  type="checkbox"
                  disabled={busy}
                  checked={confirmed}
                  onChange={(event) =>
                    setConfirmed(event.currentTarget.checked)
                  }
                />
                {t("Publish only this tag to the selected remote.")}
              </label>
              <button
                type="button"
                className="primary"
                disabled={!confirmed || busy}
                onClick={() => void publish()}
              >
                {busy ? t("Pushing…") : t("Push tag")}
              </button>
            </>
          )}
        </>
      )}
    </div>
  );
}
