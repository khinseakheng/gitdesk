import { useEffect, useState } from "react";
import {
  api,
  errorMessage,
  type RepoInfo,
  type PullPreview,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
export function PullPreviewPanel({
  repo,
  changed,
  applying,
  reportError,
  completed,
  expectedSourceId,
}: {
  repo: RepoInfo;
  changed: () => Promise<void>;
  applying: (busy: boolean) => void;
  reportError: (message: string) => void;
  completed: () => void;
  expectedSourceId: string;
}) {
  const [revision, setRevision] = useState(0);
  const [preview, setPreview] = useState<PullPreview | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    let reviewId: string | null = null;
    const cancel = (id: string) =>
      void api
        .cancelPull(repo.id, id)
        .catch((failure) => reportError(errorMessage(failure)));
    void api
      .pullPreview(repo.id)
      .then((value) => {
        reviewId = value.reviewId;
        if (active && value.sourceId !== expectedSourceId) {
          if (reviewId) cancel(reviewId);
          setError(
            t(
              "Branch or remote changed during fetch. Pull stopped; start again to review the new context.",
            ),
          );
        } else if (active) setPreview(value);
        else if (reviewId) cancel(reviewId);
      })
      .catch((failure) => {
        if (active) setError(errorMessage(failure));
      });
    return () => {
      active = false;
      if (reviewId) cancel(reviewId);
    };
  }, [repo.id, revision, reportError, expectedSourceId]);
  async function apply() {
    if (!preview?.reviewId || !confirmed || busy) return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      await api.applyPull(repo.id, preview.reviewId, confirmed);
      setPreview(null);
      setNotice(t("Fast-forward completed."));
      try {
        await changed();
      } catch (failure) {
        reportError(errorMessage(failure));
      }
      completed();
    } catch (failure) {
      setPreview(null);
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
      applying(false);
    }
  }
  return (
    <div className="pull-preview-panel pull-review-panel">
      <strong>{repo.name}</strong>
      <button
        type="button"
        disabled={busy}
        onClick={() => {
          setPreview(null);
          setConfirmed(false);
          setError("");
          setNotice("");
          setRevision((value) => value + 1);
        }}
      >
        {t("Refresh preview")}
      </button>
      <p className="subtle">
        {t(
          "Update from the last fetched upstream. Fetch first to check the server.",
        )}
      </p>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
      {notice && <p role="status">{notice}</p>}
      {!preview && !error && !notice && (
        <p role="status">{t("Reading upstream history…")}</p>
      )}
      {preview && (
        <>
          <p>
            <strong>{preview.branch}</strong> → {preview.upstream}
          </p>
          <p role="status">
            {preview.ahead && preview.behind
              ? t(
                  "History has diverged. Fast-forward-only pull is unavailable.",
                )
              : preview.behind
                ? t("A fast-forward is possible from the available history.")
                : preview.ahead
                  ? t("Your branch is ahead. There is nothing to fast-forward.")
                  : t("Already up to date with the fetched upstream.")}
          </p>
          <p>
            ↑ {preview.ahead} · ↓ {preview.behind}
          </p>
          <details>
            <summary>{t("Commit details")}</summary>
            <div className="pull-preview-oids">
              <code>{preview.head}</code>
              <span>→</span>
              <code>{preview.target}</code>
            </div>
          </details>
          {preview.dirty && (
            <p>
              {t(
                "Local changes are present. Review them before updating this branch.",
              )}
            </p>
          )}
          {preview.filtersDisabled && (
            <p>
              {t(
                "Configured content filters prevent an in-app working-tree update.",
              )}
            </p>
          )}

          {preview.reviewId && (
            <>
              <label className="branch-switch-choice">
                <input
                  type="checkbox"
                  checked={confirmed}
                  disabled={busy}
                  onChange={(event) =>
                    setConfirmed(event.currentTarget.checked)
                  }
                />
                {t(
                  "Update this branch and working files to the reviewed upstream commit.",
                )}
              </label>
              <button
                type="button"
                className="primary"
                disabled={!confirmed || busy}
                onClick={() => void apply()}
              >
                {busy ? t("Updating branch…") : t("Apply fast-forward")}
              </button>
            </>
          )}
        </>
      )}
    </div>
  );
}
