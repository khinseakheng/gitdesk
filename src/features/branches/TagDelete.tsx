import { useState } from "react";
import {
  api,
  errorMessage,
  type Reference,
  type RepoInfo,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

export function TagDeletePanel({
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
  applying: (value: boolean) => void;
  reportError: (message: string) => void;
  changed: () => Promise<void>;
  completed: () => void;
  close: () => void;
}) {
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function remove() {
    if (busy || !confirmed || !repo.trusted) return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      await api.deleteLocalTag(repo.id, reference.handle, true);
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
    <div className="push-review-panel pull-preview-panel">
      <strong>
        {repo.name} · {reference.displayName}
      </strong>
      <p>
        {t(
          "Deletes this local tag only. Remote tags, commits and working files are preserved.",
        )}
      </p>
      <div>
        <span>{t("Tag object")}</span>
        <code className="tag-create-source">{reference.oid}</code>
      </div>
      {reference.targetOid && (
        <div>
          <span>{t("Tagged object")}</span>
          <code className="tag-create-source">{reference.targetOid}</code>
        </div>
      )}
      {!repo.trusted && (
        <p role="status">
          {t("Trust this repository before deleting local tags.")}
        </p>
      )}
      {error && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      <label className="branch-switch-choice">
        <input
          type="checkbox"
          disabled={busy}
          checked={confirmed}
          onChange={(event) => setConfirmed(event.currentTarget.checked)}
        />
        {t("Delete this local tag only.")}
      </label>
      <div className="tag-create-actions">
        <button type="button" disabled={busy} onClick={close}>
          {t("Cancel")}
        </button>
        <button
          type="button"
          className="remote-delete-button"
          disabled={busy || !confirmed || !repo.trusted}
          onClick={() => void remove()}
        >
          {busy ? t("Deleting local tag…") : t("Delete local tag")}
        </button>
      </div>
    </div>
  );
}
