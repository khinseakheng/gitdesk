import { useEffect, useRef, useState } from "react";
import { api, errorMessage, type RepoId } from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
type Review = Awaited<ReturnType<typeof api.prepareConflictReopen>>;
type Props = {
  repoId: RepoId;
  trusted: boolean;
  changed: () => Promise<void>;
  reportError: (message: string) => void;
};
export function ConflictReopen(props: Props) {
  const [open, setOpen] = useState(false);
  return (
    <details onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>{t("Reopen a resolved conflict")}</summary>
      {open && <ReopenChoices {...props} />}
    </details>
  );
}
function ReopenChoices(props: Props) {
  const [choices, setChoices] = useState<
    Awaited<ReturnType<typeof api.conflictReopenList>>
  >([]);
  const [selected, setSelected] = useState("");
  const [revision, setRevision] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  useEffect(() => {
    let cancelled = false;
    void api
      .conflictReopenList(props.repoId)
      .then((value) => {
        if (!cancelled) {
          setChoices(value);
          setSelected(value[0]?.handle ?? "");
        }
      })
      .catch((failure) => {
        if (!cancelled) setError(errorMessage(failure));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [props.repoId, revision]);
  return (
    <section>
      <p className="subtle">
        {t(
          "Restore saved conflict stages for this operation. Your working files stay unchanged.",
        )}
      </p>
      {loading ? (
        <p role="status">{t("Loading…")}</p>
      ) : (
        <>
          {choices.length === 0 && !error && (
            <p className="subtle">
              {t("No resolved files with saved conflict stages.")}
            </p>
          )}
          {choices.length > 0 && (
            <label>
              {t("Resolved file")}
              <select
                value={selected}
                onChange={(event) => setSelected(event.currentTarget.value)}
              >
                {choices.map((choice) => (
                  <option key={choice.handle} value={choice.handle}>
                    {choice.path}
                  </option>
                ))}
              </select>
            </label>
          )}
          {error && (
            <p role="alert" className="form-error">
              {error}
            </p>
          )}
          <button
            type="button"
            onClick={() => {
              setLoading(true);
              setChoices([]);
              setSelected("");
              setError("");
              setRevision((value) => value + 1);
            }}
          >
            {t("Refresh")}
          </button>
        </>
      )}
      {selected && <ReopenAction key={selected} {...props} handle={selected} />}
    </section>
  );
}
function ReopenAction({
  repoId,
  trusted,
  handle,
  changed,
  reportError,
}: Props & { handle: string }) {
  const [review, setReview] = useState<Review | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const mounted = useRef(true);
  const pending = useRef(false);
  const current = useRef<Review | null>(null);
  function cancelReview() {
    if (current.current)
      void api
        .cancelConflictReopen(repoId, current.current.id)
        .catch(() => undefined);
    current.current = null;
  }
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (current.current)
        void api
          .cancelConflictReopen(repoId, current.current.id)
          .catch(() => undefined);
    };
  }, [repoId]);
  async function prepare() {
    if (pending.current || !trusted) return;
    pending.current = true;
    setBusy(true);
    setError("");
    setConfirmed(false);
    setReview(null);
    cancelReview();
    try {
      const value = await api.prepareConflictReopen(repoId, handle);
      if (!mounted.current) {
        void api.cancelConflictReopen(repoId, value.id).catch(() => undefined);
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
      await api.applyConflictReopen(repoId, review.id, true);
      current.current = null;
      await changed();
    } catch (failure) {
      reportError(errorMessage(failure));
      if (mounted.current) setError(errorMessage(failure));
      try {
        await changed();
      } catch (refreshError) {
        reportError(errorMessage(refreshError));
      }
    } finally {
      current.current = null;
      pending.current = false;
      if (mounted.current) {
        setBusy(false);
        setReview(null);
        setConfirmed(false);
      }
    }
  }
  return (
    <>
      <button
        type="button"
        disabled={busy || !trusted}
        onClick={() => void prepare()}
      >
        {busy ? t("Working…") : t("Review reopening")}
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
          <p>{t("Previous staged result")}</p>
          <code className="tag-create-source">
            {review.current
              ? `${review.current[0]} · ${review.current[1]}`
              : t("Deleted from index")}
          </code>
          {review.recoveryRef && (
            <>
              <p className="subtle">
                {t(
                  "The staged content will be retained at this local recovery reference. It may remain if reopening fails.",
                )}
              </p>
              <code className="tag-create-source">{review.recoveryRef}</code>
            </>
          )}
          <p>{t("Conflict stages to restore")}</p>
          {review.stages.map(([stage, mode, oid]) => (
            <p key={stage}>
              <strong>
                {t(
                  stage === 1
                    ? "Base (stage 1)"
                    : stage === 2
                      ? "Ours (stage 2)"
                      : "Theirs (stage 3)",
                )}
              </strong>
              <code className="tag-create-source">
                {mode} · {oid}
              </code>
            </p>
          ))}
          <label className="branch-switch-choice">
            <input
              type="checkbox"
              checked={confirmed}
              disabled={busy}
              onChange={(event) => setConfirmed(event.currentTarget.checked)}
            />
            {t(
              "Restore only these conflict stages. Keep my working files unchanged.",
            )}
          </label>
          <button
            type="button"
            className="primary"
            disabled={busy || !trusted || !confirmed}
            onClick={() => void apply()}
          >
            {busy ? t("Working…") : t("Reopen conflict")}
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => {
              cancelReview();
              setReview(null);
              setConfirmed(false);
            }}
          >
            {t("Cancel")}
          </button>
        </>
      )}
    </>
  );
}
