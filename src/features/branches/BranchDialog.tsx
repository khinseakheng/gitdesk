import { X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  api,
  errorMessage,
  type Reference,
  type RepoInfo,
  type RepoSnapshot,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
export type BranchTarget =
  | { kind: "create-from-tag" | "detach-tag"; reference: Reference }
  | { kind: "create"; oid: string }
  | { kind: "detach"; oid: string }
  | {
      kind: "switch" | "rename" | "delete" | "upstream";
      reference: Reference;
    };
export function BranchDialog({
  repo,
  snapshot,
  target,
  close,
  changed,
}: {
  repo: RepoInfo;
  snapshot: RepoSnapshot | null;
  target: BranchTarget;
  close: () => void;
  changed: (switched: boolean) => Promise<void>;
}) {
  const [name, setName] = useState(
    target.kind === "rename" ? target.reference.displayName : "",
  );
  const [switchAfter, setSwitchAfter] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const remoteBranches = (snapshot?.references ?? []).filter(
    (reference) =>
      reference.kind === "remote" &&
      reference.oid &&
      reference.objectType === "commit" &&
      !reference.symbolicTarget,
  );
  const [remoteHandle, setRemoteHandle] = useState(() =>
    target.kind === "upstream"
      ? (remoteBranches.find(
          (reference) => reference.displayName === target.reference.upstream,
        )?.handle ?? "")
      : "",
  );
  const tagHandle =
    target.kind === "create-from-tag" || target.kind === "detach-tag"
      ? target.reference.handle
      : null;
  const [tagPreview, setTagPreview] = useState<Awaited<
    ReturnType<typeof api.tagTargetPreview>
  > | null>(null);
  const detaching = target.kind === "detach" || target.kind === "detach-tag";
  const deleting = target.kind === "delete";
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const dialog = useRef<HTMLDialogElement>(null);
  const creating =
    target.kind === "create" || target.kind === "create-from-tag";
  const sourceOid =
    "oid" in target ? target.oid : (tagPreview?.commitOid ?? "");
  const renaming = target.kind === "rename";
  const upstream = target.kind === "upstream";
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const element = dialog.current!;
    element.showModal();
    return () => {
      element.close();
      if (previous?.isConnected) previous.focus();
    };
  }, []);
  useEffect(() => {
    if (!tagHandle) return;
    let active = true;
    setTagPreview(null);
    setError("");
    void api
      .tagTargetPreview(repo.id, tagHandle)
      .then((value) => {
        if (active) setTagPreview(value);
      })
      .catch((failure) => {
        if (active) setError(errorMessage(failure));
      });
    return () => {
      active = false;
    };
  }, [repo.id, tagHandle]);
  async function submit() {
    if (
      busy ||
      !snapshot ||
      !repo.trusted ||
      (!!tagHandle && !tagPreview) ||
      ((deleting || detaching) && !confirmed)
    )
      return;
    setBusy(true);
    setError("");
    try {
      if (target.kind === "detach-tag") {
        if (!tagPreview) return;
        await api.checkoutTag(
          repo.id,
          target.reference.handle,
          tagPreview.commitOid,
          confirmed,
        );
      } else if (target.kind === "create-from-tag") {
        if (!tagPreview) return;
        await api.createBranchFromTag(
          repo.id,
          target.reference.handle,
          tagPreview.commitOid,
          name,
          switchAfter,
        );
      } else if (target.kind === "detach")
        await api.checkoutCommit(
          repo.id,
          snapshot.version,
          target.oid,
          confirmed,
        );
      else if (target.kind === "create")
        await api.createBranch(
          repo.id,
          snapshot.version,
          name,
          target.oid,
          switchAfter,
        );
      else if (target.kind === "delete")
        await api.deleteBranch(repo.id, target.reference.handle, confirmed);
      else if (target.kind === "upstream") {
        if (!remoteHandle) return;
        await api.setBranchUpstream(
          repo.id,
          target.reference.handle,
          remoteHandle,
        );
      } else if (target.kind === "rename")
        await api.renameBranch(repo.id, target.reference.handle, name);
      else await api.switchBranch(repo.id, target.reference.handle);
      await changed(
        detaching || target.kind === "switch" || (creating && switchAfter),
      );
      close();
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  }
  async function removeUpstream() {
    if (
      busy ||
      target.kind !== "upstream" ||
      !target.reference.upstream ||
      !snapshot ||
      !repo.trusted
    )
      return;
    setBusy(true);
    setError("");
    try {
      await api.unsetBranchUpstream(repo.id, target.reference.handle);
      await changed(false);
      close();
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  }
  return createPortal(
    <dialog
      className="branch-dialog"
      ref={dialog}
      aria-labelledby="branch-dialog-title"
      aria-busy={busy}
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) close();
      }}
    >
      <div className="dialog-title">
        <h2 id="branch-dialog-title">
          {detaching
            ? t(tagHandle ? "Checkout this tag" : "Checkout this commit")
            : deleting
              ? t("Delete branch")
              : renaming
                ? t("Rename branch")
                : creating
                  ? t("Create branch")
                  : upstream
                    ? t("Manage upstream")
                    : t("Switch branch")}
        </h2>
        <button
          type="button"
          aria-label={t("Close dialog")}
          disabled={busy}
          onClick={close}
        >
          <X size={18} />
        </button>
      </div>
      <form
        className="branch-dialog-content"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <p className="subtle">
          {repo.name} · {snapshot?.branch ?? t("Repository")}
        </p>
        {renaming && (
          <label>
            {t("New branch name")}
            <input
              value={name}
              onChange={(event) => setName(event.currentTarget.value)}
              maxLength={255}
              required
              disabled={busy}
              autoFocus
            />
          </label>
        )}
        {tagHandle && (
          <div className="tag-branch-source">
            {tagPreview ? (
              <>
                <span className="subtle">{t("Source tag")}</span>
                <strong>{tagPreview.name}</strong>
                {tagPreview.tagOid !== tagPreview.commitOid && (
                  <details>
                    <summary>{t("Tag object")}</summary>
                    <code>{tagPreview.tagOid}</code>
                  </details>
                )}
              </>
            ) : (
              !error && <p role="status">{t("Resolving tag target…")}</p>
            )}
          </div>
        )}
        {detaching ? (
          <>
            <p className="branch-starting-commit">
              <code>{sourceOid}</code>
            </p>
            <p>
              {t(
                "Detached HEAD lets you inspect this commit without selecting a branch. Create a branch here before making new commits you want to keep.",
              )}
            </p>
            <label className="branch-switch-choice">
              <input
                type="checkbox"
                required
                checked={confirmed}
                disabled={busy}
                onChange={(event) => setConfirmed(event.currentTarget.checked)}
              />
              {t("Checkout in detached HEAD mode")}
            </label>
          </>
        ) : creating ? (
          <>
            <label>
              {t("Branch name")}
              <input
                placeholder={t("Example: feature/new-feature")}
                aria-describedby="branch-name-hint"
                value={name}
                onChange={(event) => setName(event.currentTarget.value)}
                maxLength={255}
                required
                disabled={busy}
                autoFocus
              />
              <small id="branch-name-hint" className="subtle">
                {t("Use a short, descriptive name without spaces.")}
              </small>
            </label>
            <p className="branch-starting-commit">
              <span>{t("Starting commit:")}</span>{" "}
              <code title={sourceOid}>{sourceOid}</code>
            </p>
            <label className="branch-switch-choice">
              <input
                type="checkbox"
                checked={switchAfter}
                disabled={busy}
                onChange={(event) =>
                  setSwitchAfter(event.currentTarget.checked)
                }
              />
              {t("Switch to the new branch")}
            </label>
          </>
        ) : "reference" in target ? (
          <>
            <p>
              {t("Target branch:")}{" "}
              <strong>{target.reference.displayName}</strong>
            </p>
            <p>
              <code>{target.reference.oid}</code>
            </p>
          </>
        ) : null}
        {upstream && (
          <>
            <label>
              {t("Remote tracking branch")}
              <select
                value={remoteHandle}
                onChange={(event) => setRemoteHandle(event.currentTarget.value)}
                disabled={busy}
                required
              >
                <option value="">{t("Choose a remote branch")}</option>
                {remoteBranches.map((reference) => (
                  <option key={reference.id} value={reference.handle}>
                    {reference.displayName}
                  </option>
                ))}
              </select>
              <small className="subtle">
                {t(
                  "This only changes local tracking configuration. It does not fetch or push.",
                )}
              </small>
            </label>
            {!remoteBranches.length && (
              <p role="status">
                {t("Fetch remote branches before setting an upstream.")}
              </p>
            )}
          </>
        )}
        {(detaching ||
          target.kind === "switch" ||
          (creating && switchAfter)) && (
          <p className="subtle">
            {t(
              "Git preserves compatible local changes and refuses file overwrites.",
            )}
          </p>
        )}
        {(detaching || target.kind === "switch" || (creating && switchAfter)) &&
          snapshot?.filtersDisabled && (
            <p role="status">
              {t(
                "This repository uses content filters. Switch branches using system Git.",
              )}
            </p>
          )}
        {deleting && (
          <>
            <p>
              {t(
                "Delete this local branch and its reflog. Remote branches, working files and saved branch configuration remain unchanged. Only branches merged into current HEAD can be deleted.",
              )}
            </p>
            <label className="branch-switch-choice">
              <input
                type="checkbox"
                checked={confirmed}
                disabled={busy}
                required
                onChange={(event) => setConfirmed(event.currentTarget.checked)}
              />
              {t("I confirm deletion of this local branch.")}
            </label>
          </>
        )}
        {!repo.trusted && (
          <p role="status">
            {t("Review repository trust before managing branches.")}
          </p>
        )}
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <div className="dialog-actions">
          {upstream &&
            target.kind === "upstream" &&
            target.reference.upstream && (
              <button
                type="button"
                disabled={busy || !repo.trusted}
                onClick={() => void removeUpstream()}
              >
                {t("Remove upstream")}
              </button>
            )}
          <button type="button" disabled={busy} onClick={close}>
            {t("Cancel")}
          </button>
          <button
            type="submit"
            className={deleting ? "branch-delete-action" : "primary"}
            disabled={
              busy ||
              !repo.trusted ||
              !snapshot ||
              (!!tagHandle && !tagPreview) ||
              ((deleting || detaching) && !confirmed) ||
              ((creating || renaming) && !name.trim()) ||
              (upstream && (!remoteHandle || !remoteBranches.length))
            }
          >
            {busy
              ? t("Updating branch…")
              : detaching
                ? t(tagHandle ? "Checkout this tag" : "Checkout this commit")
                : deleting
                  ? t("Delete branch")
                  : renaming
                    ? t("Rename branch")
                    : creating
                      ? switchAfter
                        ? t("Create and switch")
                        : t("Create branch")
                      : upstream
                        ? t("Set upstream")
                        : t("Switch branch")}
          </button>
        </div>
      </form>
    </dialog>,
    document.body,
  );
}
