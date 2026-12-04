import { splitCommitTemplate } from "./message";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  api,
  errorMessage,
  type CommitReview,
  type CommitTemplate,
  type CoAuthor,
  type RepoId,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

function Review({
  review,
  busy,
  cancel,
  confirm,
}: {
  review: CommitReview;
  busy: boolean;
  cancel: () => void;
  confirm: (amendConfirmed: boolean) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [acknowledged, setAcknowledged] = useState(false);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const element = dialog.current!;
    element.showModal();
    return () => {
      element.close();
      previous?.focus();
    };
  }, []);
  return createPortal(
    <dialog
      className="commit-review"
      ref={dialog}
      aria-labelledby="commit-review-title"
      aria-busy={busy}
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) cancel();
      }}
    >
      <div className="dialog-title">
        <h2 id="commit-review-title">
          {review.amend ? t("Review amend") : t("Review commit")}
        </h2>
      </div>
      <div className="commit-review-content">
        <dl>
          <dt>{t("Branch")}</dt>
          <dd>{review.branch}</dd>
          <dt>{t("Author")}</dt>
          <dd>{review.author}</dd>
          <dt>{t("Committer")}</dt>
          <dd>{review.committer}</dd>
          <dt>{review.amend ? t("Commit to replace") : t("Parent")}</dt>
          <dd>
            <code>{review.parent ?? t("Initial commit")}</code>
          </dd>
          <dt>{t("Staged tree")}</dt>
          <dd>
            <code>{review.tree}</code>
          </dd>
        </dl>
        {review.amend && (
          <>
            <p className="form-error">
              {t(
                "Amending replaces the latest commit and changes its SHA. If it was shared, coordinate with collaborators before updating the remote. No push is performed.",
              )}
            </p>
            <p className="subtle">
              {t("The original commit is retained locally for recovery.")}
            </p>
            <p>
              {t("Replacement parents:")}{" "}
              {review.parents.length
                ? review.parents.map((oid) => oid.slice(0, 12)).join(", ")
                : t("Initial commit")}
            </p>
            <p>
              {t("Original author date:")} {review.authorDate}
            </p>
          </>
        )}
        <pre className="commit-review-message">{review.message}</pre>
        <h3>
          {t("Staged files")} ({review.files.length})
        </h3>
        <ul className="commit-review-files">
          {review.files.map((path, index) => (
            <li key={index}>{path}</li>
          ))}
        </ul>
        <p className="subtle">
          {t(
            "Creates an unsigned local commit from this staged tree. Hooks are disabled. Unstaged files remain unchanged.",
          )}
        </p>
        {review.amend && (
          <label className="amend-confirmation">
            <input
              type="checkbox"
              checked={acknowledged}
              disabled={busy}
              onChange={(event) => setAcknowledged(event.currentTarget.checked)}
            />
            {t("I confirm replacement of this commit.")}
          </label>
        )}
        <div className="dialog-actions">
          <button type="button" disabled={busy} onClick={cancel}>
            {t("Back to message")}
          </button>
          <button
            type="button"
            className="primary"
            disabled={busy || (review.amend && !acknowledged)}
            onClick={() => confirm(review.amend && acknowledged)}
          >
            {busy
              ? t("Creating commit…")
              : review.amend
                ? t("Replace latest commit")
                : t("Create commit")}
          </button>
        </div>
      </div>
    </dialog>,
    document.body,
  );
}

export function CommitComposer({
  repoId,
  version,
  head,
  trusted,
  stagedCount,
  conflicted,
  changed,
}: {
  repoId: RepoId;
  version: number;
  head: string | null;
  trusted: boolean;
  stagedCount: number;
  conflicted: boolean;
  changed: () => Promise<void>;
}) {
  const [summary, setSummary] = useState("");
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [amendHead, setAmendHead] = useState<string | null>(null);
  const previousDraft = useRef<{
    summary: string;
    body: string;
    coauthors: CoAuthor[];
  } | null>(null);
  const [coauthors, setCoauthors] = useState<CoAuthor[]>([]);
  const [template, setTemplate] = useState<CommitTemplate | null>(null);
  const [templateLoading, setTemplateLoading] = useState(false);
  const [templateNotice, setTemplateNotice] = useState("");
  const [replaceTemplate, setReplaceTemplate] = useState(false);
  const [review, setReview] = useState<CommitReview | null>(null);
  const [error, setError] = useState("");
  const [created, setCreated] = useState("");
  const pending = useRef<string | null>(null);
  const mounted = useRef(true);
  const summaryInput = useRef<HTMLInputElement>(null);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (pending.current)
        void api.cancelCommitReview(repoId, pending.current).catch(() => {});
    };
  }, [repoId]);
  async function startAmend() {
    if (!head || busy) return;
    setBusy(true);
    setError("");
    setCreated("");
    try {
      const source = await api.amendSource(repoId, head);
      if (!mounted.current) return;
      const fields = splitCommitTemplate(source.message);
      previousDraft.current = { summary, body, coauthors };
      setSummary(fields.summary);
      setBody(fields.body);
      setCoauthors([]);
      setAmendHead(source.oid);
      summaryInput.current?.focus();
    } catch (failure) {
      if (mounted.current) setError(errorMessage(failure));
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  function cancelAmend() {
    if (busy) return;
    const draft = previousDraft.current;
    if (draft) {
      setSummary(draft.summary);
      setBody(draft.body);
      setCoauthors(draft.coauthors);
    }
    previousDraft.current = null;
    setAmendHead(null);
    setError("");
  }
  async function loadTemplate() {
    if (templateLoading || busy) return;
    setTemplateLoading(true);
    setTemplate(null);
    setError("");
    setTemplateNotice("");
    setReplaceTemplate(false);
    try {
      const next = await api.commitTemplate(repoId);
      if (!mounted.current) return;
      setTemplate(next);
      if (!next)
        setTemplateNotice(t("No commit.template is configured in Git."));
      else if (!next.text)
        setTemplateNotice(
          t(
            "The template contains no message text after comments are removed.",
          ),
        );
    } catch (failure) {
      if (mounted.current) setError(errorMessage(failure));
    } finally {
      if (mounted.current) setTemplateLoading(false);
    }
  }
  function applyTemplate() {
    if (!template) return;
    if ((summary || body) && !replaceTemplate) {
      setReplaceTemplate(true);
      return;
    }
    try {
      const next = splitCommitTemplate(template.text);
      setSummary(next.summary);
      setBody(next.body);
      setReplaceTemplate(false);
      setTemplate(null);
      setTemplateNotice(
        t("Template applied. Review and edit the message before committing."),
      );
      summaryInput.current?.focus();
    } catch (failure) {
      setError(errorMessage(failure));
    }
  }
  async function prepare() {
    if (busy) return;
    setBusy(true);
    setError("");
    setCreated("");
    try {
      const next = await api.prepareCommit(
        repoId,
        version,
        summary,
        body,
        coauthors,
        amendHead,
      );
      if (amendHead && !next.amend) {
        void api.cancelCommitReview(repoId, next.id).catch(() => {});
        throw new Error(
          "Restart GitDesk to load native amend support before trying again.",
        );
      }
      if (!mounted.current) {
        void api.cancelCommitReview(repoId, next.id).catch(() => {});
        return;
      }
      pending.current = next.id;
      setReview(next);
    } catch (failure) {
      if (mounted.current) setError(errorMessage(failure));
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  function cancel() {
    if (busy || !review) return;
    void api
      .cancelCommitReview(repoId, review.id)
      .catch((failure) => setError(errorMessage(failure)));
    pending.current = null;
    setReview(null);
  }
  async function commit(amendConfirmed: boolean) {
    if (busy || !review) return;
    setBusy(true);
    setError("");
    try {
      const oid = await api.createCommit(repoId, review.id, amendConfirmed);
      if (mounted.current) {
        setCreated(oid);
        setSummary("");
        setBody("");
        setCoauthors([]);
        setAmendHead(null);
        previousDraft.current = null;
      }
    } catch (failure) {
      if (mounted.current) setError(errorMessage(failure));
    } finally {
      pending.current = null;
      if (mounted.current) {
        setReview(null);
        try {
          await changed();
        } catch (failure) {
          if (mounted.current)
            setError(`${t("Status refresh failed:")} ${errorMessage(failure)}`);
        } finally {
          if (mounted.current) {
            setBusy(false);
            requestAnimationFrame(() => summaryInput.current?.focus());
          }
        }
      }
    }
  }
  return (
    <section
      className="commit-composer"
      aria-label={t("Commit message")}
      aria-busy={busy}
    >
      <h3>{amendHead ? t("Amend latest commit") : t("Commit message")}</h3>
      {amendHead && (
        <p className="subtle">
          {t("Replacing commit:")} <code>{amendHead.slice(0, 12)}</code>{" "}
          <button type="button" disabled={busy} onClick={cancelAmend}>
            {t("Cancel amend")}
          </button>
        </p>
      )}
      {amendHead && head !== amendHead && (
        <p role="alert">
          {t("The latest commit changed. Cancel amend and load it again.")}
        </p>
      )}
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void prepare();
        }}
      >
        <label>
          {t("Commit summary")}
          <input
            ref={summaryInput}
            placeholder={t("Summary of your changes")}
            value={summary}
            disabled={busy}
            maxLength={200}
            onChange={(event) => setSummary(event.currentTarget.value)}
            required
          />
        </label>
        <label>
          {t("Description (optional)")}
          <textarea
            placeholder={t("Add context for this commit (optional)")}
            value={body}
            disabled={busy}
            maxLength={16000}
            rows={2}
            onChange={(event) => setBody(event.currentTarget.value)}
          />
        </label>
        <details className="commit-message-options">
          <summary>
            {t("Message options")}
            {coauthors.length ? ` (${coauthors.length})` : ""}
          </summary>
          {!amendHead && (
            <button
              type="button"
              disabled={busy || templateLoading || !trusted || !head}
              onClick={() => void startAmend()}
            >
              {t("Load latest commit to amend")}
            </button>
          )}
          <div className="commit-template-actions">
            <button
              type="button"
              disabled={busy || templateLoading || !trusted}
              onClick={() => void loadTemplate()}
            >
              {templateLoading
                ? t("Loading template…")
                : t("Load Git template")}
            </button>
          </div>
          {templateNotice && (
            <p className="subtle" role="status">
              {templateNotice}
            </p>
          )}
          {template?.text && (
            <div className="commit-template-preview">
              <p className="subtle">
                {t("Template scope:")} {template.scope}
              </p>
              <pre>{template.text}</pre>
              {replaceTemplate && (
                <p>
                  {t(
                    "Replace the current summary and description? Co-author fields will be kept.",
                  )}
                </p>
              )}
              <button type="button" disabled={busy} onClick={applyTemplate}>
                {replaceTemplate ? t("Replace draft") : t("Use template")}
              </button>
              {replaceTemplate && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => setReplaceTemplate(false)}
                >
                  {t("Cancel")}
                </button>
              )}
            </div>
          )}
          {coauthors.map((author, index) => (
            <fieldset className="commit-coauthor" key={index} disabled={busy}>
              <legend>
                {t("Co-author")} {index + 1}
              </legend>
              <label>
                {t("Name")}
                <input
                  value={author.name}
                  maxLength={200}
                  onChange={(event) => {
                    const name = event.currentTarget.value;
                    setCoauthors((current) =>
                      current.map((value, i) =>
                        i === index ? { ...value, name } : value,
                      ),
                    );
                  }}
                />
              </label>
              <label>
                {t("Email")}
                <input
                  value={author.email}
                  inputMode="email"
                  maxLength={254}
                  onChange={(event) => {
                    const email = event.currentTarget.value;
                    setCoauthors((current) =>
                      current.map((value, i) =>
                        i === index ? { ...value, email } : value,
                      ),
                    );
                  }}
                />
              </label>
              <button
                type="button"
                onClick={() =>
                  setCoauthors((current) =>
                    current.filter((_, i) => i !== index),
                  )
                }
              >
                {t("Remove co-author")} {index + 1}
              </button>
            </fieldset>
          ))}
          <button
            type="button"
            disabled={busy || coauthors.length >= 20}
            onClick={() =>
              setCoauthors((current) => [...current, { name: "", email: "" }])
            }
          >
            {t("Add co-author")}
          </button>
          {coauthors.length > 0 && (
            <p className="subtle">
              {t("Co-authors are added as trailers in the commit review.")}
            </p>
          )}
        </details>
        <p className="subtle commit-staging-hint" role="status">
          {stagedCount ? (
            <>
              {stagedCount} {t("staged files")}.{" "}
              {t("Only staged changes are included.")}
            </>
          ) : amendHead ? (
            t("Review your amended commit before applying it.")
          ) : (
            t(
              "Stage changes to enable commit review. You can draft a message now.",
            )
          )}
        </p>
        {!trusted && (
          <p className="subtle">
            {t("Review repository trust to enable committing.")}
          </p>
        )}
        {conflicted && (
          <p role="alert">{t("Resolve conflicts before committing.")}</p>
        )}
        {error && (
          <p role="alert" className="form-error">
            {error}
          </p>
        )}
        {created && (
          <p role="status">
            {t("Commit created:")} <code>{created.slice(0, 12)}</code>
          </p>
        )}
        <button
          type="submit"
          className="primary"
          disabled={
            busy ||
            !trusted ||
            conflicted ||
            (!amendHead && !stagedCount) ||
            (amendHead !== null && amendHead !== head) ||
            !summary.trim()
          }
        >
          {busy && !review
            ? t("Preparing commit review…")
            : amendHead
              ? t("Review amend")
              : t("Review commit")}
        </button>
      </form>
      {review && (
        <Review
          review={review}
          busy={busy}
          cancel={cancel}
          confirm={(confirmed) => void commit(confirmed)}
        />
      )}
    </section>
  );
}
