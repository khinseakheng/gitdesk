import { useEffect, useState } from "react";
import {
  api,
  errorMessage,
  type RepoInfo,
  type PullPreview,
  type RemoteInventory,
  type PublicationDestination,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
export function PushPreviewPanel({
  repo,
  applying,
  reportError,
  changed,
  completed,
  publicationBranch,
  referenceHandle = null,
}: {
  repo: RepoInfo;
  applying: (busy: boolean) => void;
  reportError: (message: string) => void;
  changed: () => Promise<void>;
  completed: () => void;
  referenceHandle?: string | null;
  publicationBranch?: { branch: string; sourceId: string };
}) {
  const [value, setValue] = useState<PullPreview | null>(null);
  const [error, setError] = useState("");
  const [publishing, setPublishing] = useState(false);
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    if (publicationBranch !== undefined || referenceHandle) return;
    setValue(null);
    setError("");
    let active = true;
    void api
      .pushPreview(repo.id)
      .then((next) => {
        if (active) setValue(next);
      })
      .catch((failure) => {
        if (active) setError(errorMessage(failure));
      });
    return () => {
      active = false;
    };
  }, [repo.id, revision, publicationBranch, referenceHandle]);
  if (referenceHandle)
    return (
      <div className="push-review-panel">
        <PublishReview
          key={referenceHandle}
          repo={repo}
          referenceHandle={referenceHandle}
          applying={applying}
          reportError={reportError}
          changed={changed}
          completed={completed}
        />
      </div>
    );
  if (publicationBranch !== undefined)
    return (
      <NewPublication
        repo={repo}
        key={`${repo.id}:${publicationBranch.sourceId}`}
        initialBranch={publicationBranch.branch}
        sourceId={publicationBranch.sourceId}
        applying={applying}
        reportError={reportError}
        changed={changed}
        completed={completed}
      />
    );
  return (
    <div className="pull-preview-panel sync-panel push-review-panel">
      <strong>{repo.name}</strong>
      <button
        type="button"
        disabled={publishing}
        onClick={() => setRevision((current) => current + 1)}
      >
        {t("Refresh preview")}
      </button>
      <p className="subtle">
        {t("Compare with the last fetch, then confirm the branch to publish.")}
      </p>
      {error && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      {!value && !error && (
        <p role="status">{t("Reading upstream history…")}</p>
      )}
      {value && (
        <>
          <p>
            <strong>{value.branch}</strong> → {value.upstream}
          </p>
          <p>
            {t("Local commits available to push:")} {value.ahead}
          </p>
          <p>
            {t("Upstream commits missing locally:")} {value.behind}
          </p>
          <p role="status">
            {value.behind
              ? t(
                  "Fetch and reconcile upstream changes before pushing. Force push is not offered.",
                )
              : value.ahead
                ? t(
                    "Outgoing commits are available. Fetch again before a push to check for server changes.",
                  )
                : t("No outgoing commits compared with the fetched upstream.")}
          </p>
        </>
      )}
      {value && value.ahead > 0 && value.behind === 0 && (
        <PublishReview
          key={revision}
          repo={repo}
          applying={(busy) => {
            setPublishing(busy);
            applying(busy);
          }}
          reportError={reportError}
          changed={changed}
          completed={completed}
        />
      )}
    </div>
  );
}

function PublishReview({
  repo,
  applying,
  reportError,
  changed,
  completed,
  publication = null,
  referenceHandle = null,
}: {
  repo: RepoInfo;
  applying: (busy: boolean) => void;
  reportError: (message: string) => void;
  changed: () => Promise<void>;
  completed: () => void;
  publication?: PublicationDestination | null;
  referenceHandle?: string | null;
}) {
  const [review, setReview] = useState<Awaited<
    ReturnType<typeof api.reviewPush>
  > | null>(null);
  const [allowSystemHelpers, setAllowSystemHelpers] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [done, setDone] = useState(false);
  useEffect(() => {
    setReview(null);
    setConfirmed(false);
    setError("");
    let active = true;
    let id: string | null = null;
    const cancel = (reviewId: string) =>
      void api
        .cancelPush(repo.id, reviewId)
        .catch((failure) => reportError(errorMessage(failure)));
    void api
      .reviewPush(repo.id, allowSystemHelpers, publication, referenceHandle)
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
  }, [repo.id, reportError, allowSystemHelpers, publication, referenceHandle]);
  async function publish() {
    if (!review || !confirmed || busy) return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      await api.applyPush(repo.id, review.reviewId, true);
      setReview(null);
      setDone(true);
      try {
        await changed();
      } catch (failure) {
        reportError(errorMessage(failure));
      }
      completed();
    } catch (failure) {
      setReview(null);
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
      applying(false);
    }
  }
  return (
    <section className="sync-review">
      <h3>{t("Review push")}</h3>
      <p className="subtle">
        {t(
          "Only this branch will be published. Review the destination before confirming.",
        )}
      </p>
      <label className="branch-switch-choice">
        <input
          type="checkbox"
          disabled={busy || done}
          checked={allowSystemHelpers}
          onChange={(event) => {
            setReview(null);
            setConfirmed(false);
            setAllowSystemHelpers(event.currentTarget.checked);
          }}
        />
        {t("Use system Git credential helpers for remote requests")}
      </label>
      <p className="subtle">
        {t(
          "Allows global/system credential helpers for HTTPS. Repository helpers stay blocked. Changing this choice requires confirmation again.",
        )}
      </p>
      {error && (
        <p role="alert" className="form-error">
          {error}{" "}
          {t("Fetch and inspect the server before retrying a failed push.")}
        </p>
      )}
      {done && (
        <p role="status">{t("Push completed. Tracking reference updated.")}</p>
      )}
      {review && (
        <>
          <p>
            <strong>{review.localBranch}</strong> → {review.remote} ·{" "}
            {review.destination}
          </p>
          {review.createsBranch && (
            <p>
              {t(
                "Create a new remote branch. An existing server branch will be refused.",
              )}
            </p>
          )}
          {review.setsUpstream && (
            <p className="subtle">
              {t(
                "This destination will become the local branch upstream after publication.",
              )}
            </p>
          )}
          <code className="sync-url">{review.url}</code>
          <details>
            <summary>{t("Commit details")}</summary>
            <div className="pull-preview-oids">
              {review.createsBranch ? (
                <span>{t("New remote branch")}</span>
              ) : (
                <code>{review.expectedRemote}</code>
              )}
              <span>→</span>
              <code>{review.source}</code>
            </div>
          </details>
          <label className="branch-switch-choice">
            <input
              type="checkbox"
              checked={confirmed}
              disabled={busy}
              onChange={(event) => setConfirmed(event.currentTarget.checked)}
            />
            {t("Publish the reviewed commit to this server branch.")}
          </label>
          <button
            type="button"
            className="primary"
            disabled={!confirmed || busy}
            onClick={() => void publish()}
          >
            {busy ? t("Pushing…") : t("Push branch")}
          </button>
        </>
      )}
    </section>
  );
}

function NewPublication({
  repo,
  initialBranch,
  sourceId,
  applying,
  reportError,
  changed,
  completed,
}: {
  repo: RepoInfo;
  initialBranch: string;
  sourceId: string;
  applying: (value: boolean) => void;
  reportError: (message: string) => void;
  changed: () => Promise<void>;
  completed: () => void;
}) {
  const [inventory, setInventory] = useState<RemoteInventory | null>(null);
  const [handle, setHandle] = useState("");
  const [branch, setBranch] = useState(initialBranch);
  const [setUpstream, setSetUpstream] = useState(true);
  const [destination, setDestination] = useState<PublicationDestination | null>(
    null,
  );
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
  const remotes = inventory?.entries.filter((remote) => remote.editable) ?? [];
  return (
    <div className="push-review-panel pull-preview-panel">
      <strong>
        {repo.name} · {initialBranch}
      </strong>
      <p>{t("This branch has no upstream. Choose where to publish it.")}</p>
      {error && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      {!inventory && !error && <p role="status">{t("Loading remotes…")}</p>}
      {inventory && !remotes.length && (
        <p role="status">
          {t(
            "Add a supported remote, then reopen Push to publish this branch.",
          )}
        </p>
      )}
      {remotes.length > 0 && (
        <form
          className="publication-destination"
          onSubmit={(event) => {
            event.preventDefault();
            if (!inventory || !handle || !branch || busy) return;
            setDestination({
              sourceId,
              revision: inventory.revision,
              handle,
              branch,
              setUpstream,
            });
          }}
        >
          <label>
            {t("Remote")}
            <select
              value={handle}
              disabled={busy}
              onChange={(event) => {
                setHandle(event.currentTarget.value);
                setDestination(null);
              }}
            >
              <option value="">{t("Choose a remote")}</option>
              {remotes.map((remote) => (
                <option key={remote.handle} value={remote.handle}>
                  {remote.name}
                </option>
              ))}
            </select>
          </label>
          {handle && (
            <code className="sync-url">
              {remotes.find((remote) => remote.handle === handle)?.url}
            </code>
          )}
          <label>
            {t("Remote branch name")}
            <input
              value={branch}
              disabled={busy}
              spellCheck={false}
              onChange={(event) => {
                setBranch(event.currentTarget.value);
                setDestination(null);
              }}
            />
          </label>
          <label className="branch-switch-choice">
            <input
              type="checkbox"
              checked={setUpstream}
              disabled={busy}
              onChange={(event) => {
                setSetUpstream(event.currentTarget.checked);
                setDestination(null);
              }}
            />
            {t("Set as upstream after publishing")}
          </label>
          <button type="submit" disabled={!handle || !branch || busy}>
            {t("Review publication")}
          </button>
        </form>
      )}
      {destination && (
        <PublishReview
          repo={repo}
          publication={destination}
          applying={(value) => {
            setBusy(value);
            applying(value);
          }}
          reportError={reportError}
          changed={changed}
          completed={completed}
        />
      )}
    </div>
  );
}
