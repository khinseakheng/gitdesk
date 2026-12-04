import { useEffect, useRef, useState } from "react";
import { api, errorMessage, type RepoId } from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
type Review = Awaited<ReturnType<typeof api.prepareResolution>>;
export function ResolutionControl({
  repoId,
  handle,
  trusted,
  stages,
  changed,
  reportError,
}: {
  repoId: RepoId;
  handle: string;
  trusted: boolean;
  stages: [number, string, string][];
  changed: () => Promise<void>;
  reportError: (message: string) => void;
}) {
  const gitlink =
    stages.length > 0 && stages.every((value) => value[1] === "160000");
  const [gitlinkStage, setGitlinkStage] = useState("");
  const [review, setReview] = useState<Review | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [error, setError] = useState("");
  const pending = useRef(false);
  const mounted = useRef(true);
  const current = useRef<Review | null>(null);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (current.current)
        void api
          .cancelResolution(repoId, current.current.id)
          .catch(() => undefined);
    };
  }, [repoId]);
  async function prepare() {
    if (pending.current || !trusted || (gitlink && !gitlinkStage)) return;
    pending.current = true;
    setBusy(true);
    setError("");
    setConfirmed(false);
    if (current.current)
      void api
        .cancelResolution(repoId, current.current.id)
        .catch(() => undefined);
    try {
      const value = await api.prepareResolution(
        repoId,
        handle,
        gitlink ? Number(gitlinkStage) : null,
      );
      if (!mounted.current) {
        void api.cancelResolution(repoId, value.id).catch(() => undefined);
        return;
      }
      current.current = value;
      setReview(value);
    } catch (failure) {
      if (mounted.current) setError(errorMessage(failure));
    } finally {
      pending.current = false;
      if (mounted.current) setBusy(false);
    }
  }
  async function apply() {
    if (!review || !confirmed || pending.current || !trusted) return;
    pending.current = true;
    setBusy(true);
    setError("");
    try {
      await api.applyResolution(repoId, review.id, true);
      current.current = null;
      await changed();
    } catch (failure) {
      const message = errorMessage(failure);
      reportError(message);
      if (mounted.current) {
        setError(message);
        setConfirmed(false);
        setReview(null);
      }
      current.current = null;
      try {
        await changed();
      } catch (refreshError) {
        reportError(errorMessage(refreshError));
      }
    } finally {
      pending.current = false;
      if (mounted.current) setBusy(false);
    }
  }
  return (
    <section>
      <p className="subtle">
        {t(
          "Review the saved file or its deletion before staging. Exact bytes are staged without EOL conversion. This does not finish the Git operation.",
        )}
      </p>
      {gitlink && (
        <label>
          {t("Submodule pointer to stage")}
          <select
            disabled={busy}
            value={gitlinkStage}
            onChange={(event) => {
              setGitlinkStage(event.currentTarget.value);
              setConfirmed(false);
              setReview(null);
              if (current.current)
                void api
                  .cancelResolution(repoId, current.current.id)
                  .catch(() => undefined);
              current.current = null;
            }}
          >
            <option value="">{t("Select an available conflict side")}</option>
            {stages.map((value) => (
              <option key={value[0]} value={value[0]}>
                {t(
                  value[0] === 1
                    ? "Base (stage 1)"
                    : value[0] === 2
                      ? "Ours (stage 2)"
                      : "Theirs (stage 3)",
                )}{" "}
                · {value[2]}
              </option>
            ))}
          </select>
        </label>
      )}
      <button
        type="button"
        disabled={busy || !trusted || (gitlink && !gitlinkStage)}
        onClick={() => void prepare()}
      >
        {busy ? t("Reviewing resolution…") : t("Review saved resolution")}
      </button>
      {!trusted && (
        <p className="subtle">
          {t("Review repository trust to enable staging.")}
        </p>
      )}
      {error && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      {review && (
        <>
          <strong>{review.path}</strong>
          {review.kind !== "delete" && (
            <code className="tag-create-source">
              {review.oid} · {review.mode}
            </code>
          )}
          {review.kind === "gitlink" ? (
            <p>
              {t(
                "Stage this reviewed submodule pointer. Its working directory is unchanged.",
              )}
            </p>
          ) : review.kind === "delete" ? (
            <p>
              {t(
                "This saved deletion removes only the selected path from the index.",
              )}
            </p>
          ) : review.kind === "binary" ? (
            <p>
              {t(
                "Binary resolution: verify the saved file externally before confirming. Content is not displayed.",
              )}
            </p>
          ) : (
            <>
              {review.kind === "symlink" && (
                <p>{t("Saved symlink target; the link is not followed.")}</p>
              )}
              <pre
                tabIndex={0}
                style={{
                  maxHeight: "18rem",
                  overflow: "auto",
                  whiteSpace: "pre-wrap",
                  overflowWrap: "anywhere",
                }}
              >
                {review.text || t("Empty file")}
              </pre>
            </>
          )}
          {review.kind !== "delete" && review.kind !== "gitlink" && (
            <small>
              {review.bytes} {t("bytes")}
            </small>
          )}
          <label className="branch-switch-choice">
            <input
              type="checkbox"
              checked={confirmed}
              disabled={busy}
              onChange={(event) => setConfirmed(event.currentTarget.checked)}
            />
            {t(
              "I reviewed this resolution. Stage only this file’s content, type or deletion.",
            )}
          </label>
          <button
            type="button"
            className="primary"
            disabled={busy || !confirmed || !trusted}
            onClick={() => void apply()}
          >
            {busy ? t("Staging resolution…") : t("Mark resolved")}
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => {
              if (current.current)
                void api
                  .cancelResolution(repoId, current.current.id)
                  .catch(() => undefined);
              current.current = null;
              setReview(null);
              setConfirmed(false);
            }}
          >
            {t("Cancel")}
          </button>
        </>
      )}
    </section>
  );
}
