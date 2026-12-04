import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  X,
  Plus,
  Pencil,
  Trash2,
  Globe,
  ArrowDown,
  CheckCircle2,
  LoaderCircle,
} from "lucide-react";
import {
  api,
  errorMessage,
  type RepoInfo,
  type RemoteInfo,
  type RemoteInventory,
  type RemoteChange,
  type Operation,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

export function RemoteDialog({
  repo,
  close,
  changed,
  initialMode,
  started,
}: {
  initialMode: "add" | "manage" | "fetch";
  started: (operation: Operation) => void;
  repo: RepoInfo;
  close: () => void;
  changed: () => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [inventory, setInventory] = useState<RemoteInventory | null>(null);
  const [target, setTarget] = useState<RemoteInfo | "add" | null>(
    initialMode === "add" ? "add" : null,
  );
  const [removing, setRemoving] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [allowSystemHelpers, setAllowSystemHelpers] = useState(false);
  const [pruneConfirmed, setPruneConfirmed] = useState(false);
  const [pruneNotice, setPruneNotice] = useState("");
  const [prunePreview, setPrunePreview] = useState<{
    reviewId: string;
    remote: string;
    candidates: { id: string; name: string; oid: string }[];
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const element = dialog.current!;
    element.showModal();
    let active = true;
    api
      .remotes(repo.id)
      .then((value) => {
        if (active) setInventory(value);
      })
      .catch((failure) => {
        if (active) setError(errorMessage(failure));
      });
    return () => {
      active = false;
      element.close();
      previous?.focus({ preventScroll: true });
    };
  }, [repo.id]);
  async function dismissPrune() {
    if (!prunePreview) return;
    const reviewId = prunePreview.reviewId;
    setPrunePreview(null);
    setPruneConfirmed(false);
    await api.cancelPrune(repo.id, reviewId);
  }
  async function cancelAndClose() {
    if (busy) return;
    try {
      await dismissPrune();
      close();
    } catch (failure) {
      setError(errorMessage(failure));
    }
  }
  function choose(remote: RemoteInfo | "add", remove = false) {
    if (prunePreview)
      void api
        .cancelPrune(repo.id, prunePreview.reviewId)
        .catch((failure) => setError(errorMessage(failure)));
    setPrunePreview(null);
    setPruneConfirmed(false);
    setTarget(remote);
    setRemoving(remove);
    setConfirmed(false);
    setError("");
    setName(remote === "add" ? "" : remote.name);
    setUrl(remote === "add" ? "" : remote.url);
  }
  async function previewPrune(remote: RemoteInfo) {
    if (busy || !inventory || !repo.trusted) return;
    setBusy(true);
    setError("");
    setPrunePreview(null);
    setPruneConfirmed(false);
    setPruneNotice("");
    try {
      setPrunePreview(
        await api.previewPrune(
          repo.id,
          inventory.revision,
          remote.handle,
          allowSystemHelpers,
        ),
      );
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  }
  async function applyPrune() {
    if (busy || !prunePreview || !pruneConfirmed || !repo.trusted) return;
    setBusy(true);
    setError("");
    try {
      const count = await api.applyPrune(
        repo.id,
        prunePreview.reviewId,
        pruneConfirmed,
      );
      setPrunePreview(null);
      setPruneConfirmed(false);
      setPruneNotice(t("Tracking references removed:") + " " + count);
      await changed();
      setInventory(await api.remotes(repo.id));
    } catch (failure) {
      setPrunePreview(null);
      setPruneConfirmed(false);
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  }
  async function fetchRemote(remote: RemoteInfo) {
    if (busy || !inventory || !repo.trusted) return;
    setBusy(true);
    setError("");
    try {
      started(
        await api.fetchRemote(
          repo.id,
          inventory.revision,
          remote.handle,
          allowSystemHelpers,
        ),
      );
      close();
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  }
  async function save() {
    if (
      busy ||
      !inventory ||
      !target ||
      !repo.trusted ||
      (removing && !confirmed)
    )
      return;
    const change: RemoteChange =
      target === "add"
        ? { kind: "add", name, url }
        : removing
          ? { kind: "remove", handle: target.handle, confirmed }
          : { kind: "edit", handle: target.handle, url };
    setBusy(true);
    setError("");
    try {
      await api.changeRemote(repo.id, inventory.revision, change);
      await changed();
      if (initialMode === "add") close();
      else {
        setTarget(null);
        setInventory(await api.remotes(repo.id));
      }
    } catch (failure) {
      setError(errorMessage(failure));
      // A failed/stale request must be reviewed against a new inventory.
      if (initialMode !== "add") setTarget(null);
      try {
        setInventory(await api.remotes(repo.id));
      } catch {
        setInventory(null);
      }
    } finally {
      setBusy(false);
    }
  }
  return createPortal(
    <dialog
      ref={dialog}
      className="branch-dialog remote-dialog"
      aria-labelledby="remote-title"
      aria-busy={busy}
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) void cancelAndClose();
      }}
    >
      <div className="dialog-title">
        <h2 id="remote-title">
          {removing
            ? t("Remove remote")
            : target === "add"
              ? t("Add remote")
              : target
                ? t("Edit remote")
                : initialMode === "fetch"
                  ? t("Fetch")
                  : t("Manage remotes")}
        </h2>
        <button
          type="button"
          aria-label={t("Close dialog")}
          disabled={busy}
          onClick={() => void cancelAndClose()}
        >
          <X size={18} />
        </button>
      </div>
      <div className="branch-dialog-content">
        <p className="remote-repo-name">
          <Globe size={14} aria-hidden="true" />
          {repo.name}
        </p>
        {!target ? (
          <>
            {initialMode !== "fetch" && (
              <p className="subtle">
                {t(
                  "Configure remote URLs or fetch the latest remote branches.",
                )}
              </p>
            )}
            {!inventory && !error && (
              <p role="status">{t("Loading remotes…")}</p>
            )}
            {inventory?.entries.length === 0 && (
              <p>{t("No remotes configured.")}</p>
            )}
            {initialMode === "fetch" && (
              <p className="subtle">
                {t(
                  "Choose a remote to fetch its branches. Local files and branches stay in place.",
                )}
              </p>
            )}
            <ul className="remote-list">
              {inventory?.entries.map((remote) => (
                <li key={remote.handle}>
                  <div>
                    <strong className="remote-card-name">
                      <Globe size={17} aria-hidden="true" />
                      {remote.name}
                    </strong>
                    <code title={remote.url}>{remote.url}</code>
                    {!remote.editable && (
                      <small>
                        {t(
                          "Manage inherited, multiple-URL or unsupported configuration using system Git.",
                        )}
                      </small>
                    )}
                  </div>
                  <button
                    type="button"
                    disabled={busy || !repo.trusted || !remote.editable}
                    className="remote-fetch-action"
                    onClick={() => void fetchRemote(remote)}
                  >
                    <ArrowDown size={14} aria-hidden="true" />
                    {t("Fetch")}
                  </button>
                  <button
                    type="button"
                    disabled={busy || !repo.trusted || !remote.editable}
                    onClick={() => void previewPrune(remote)}
                  >
                    {t("Preview prune")}
                  </button>
                  <button
                    type="button"
                    aria-label={`${t("Edit remote")}: ${remote.name}`}
                    disabled={busy || !repo.trusted || !remote.editable}
                    onClick={() => choose(remote)}
                  >
                    <Pencil size={15} />
                  </button>
                  <button
                    type="button"
                    aria-label={`${t("Remove remote")}: ${remote.name}`}
                    disabled={busy || !repo.trusted || !remote.editable}
                    onClick={() => choose(remote, true)}
                  >
                    <Trash2 size={15} />
                  </button>
                </li>
              ))}
            </ul>
            <button
              type="button"
              className="remote-add"
              disabled={!inventory || busy || !repo.trusted}
              onClick={() => choose("add")}
            >
              <Plus size={15} />
              {t("Add remote")}
            </button>
            <label className="remote-auth-choice">
              <span className="branch-switch-choice">
                <input
                  type="checkbox"
                  checked={allowSystemHelpers}
                  disabled={busy || !repo.trusted}
                  onChange={(event) => {
                    setAllowSystemHelpers(event.currentTarget.checked);
                    void dismissPrune().catch((failure) =>
                      setError(errorMessage(failure)),
                    );
                    setPruneConfirmed(false);
                  }}
                />
                {t("Use system credential helpers")}
              </span>
              <small className="subtle">
                {t(
                  "Allow system/global Git helpers to run for remote requests. Repository helpers remain blocked.",
                )}
              </small>
            </label>
          </>
        ) : (
          <form
            id="remote-form"
            className="remote-form"
            onSubmit={(event) => {
              event.preventDefault();
              void save();
            }}
          >
            <label>
              {t("Remote name")}
              <input
                value={name}
                onChange={(event) => setName(event.currentTarget.value)}
                disabled={busy || target !== "add"}
                autoFocus={target === "add"}
                placeholder="origin"
                required
                maxLength={100}
                pattern="[A-Za-z0-9_][A-Za-z0-9_-]*"
              />
            </label>
            {!removing && (
              <label>
                {t("Repository URL")}
                <input
                  autoFocus={target !== "add"}
                  value={url}
                  onChange={(event) => setUrl(event.currentTarget.value)}
                  disabled={busy}
                  required
                  maxLength={4096}
                  placeholder="https://host/team/repository.git"
                  spellCheck={false}
                />
                <small className="subtle">
                  {t(
                    "Use HTTPS, SSH or a local path. Store passwords and tokens in your credential manager.",
                  )}
                </small>
              </label>
            )}
            {removing && (
              <>
                <p>
                  {t(
                    "Remove this remote, its local tracking references and upstream associations. The server repository and working files are preserved.",
                  )}
                </p>
                <code className="remote-remove-url">{url}</code>
                <label className="branch-switch-choice">
                  <input
                    type="checkbox"
                    checked={confirmed}
                    disabled={busy}
                    required
                    onChange={(event) =>
                      setConfirmed(event.currentTarget.checked)
                    }
                  />
                  {t("I confirm removal of this remote.")}
                </label>
              </>
            )}
          </form>
        )}
        {!repo.trusted && (
          <p role="status">
            {t("Review repository trust before managing remotes.")}
          </p>
        )}
        {busy && !target && (
          <p className="remote-request-status" role="status">
            <LoaderCircle size={15} className="spin" aria-hidden="true" />
            {t("Contacting remote…")}
          </p>
        )}
        {prunePreview && (
          <section
            className="remote-prune-preview"
            aria-label={t("Prune preview")}
            role="status"
          >
            <div className="remote-preview-heading">
              <strong>
                {t("Prune preview")} · {prunePreview.remote}
              </strong>
              <button
                type="button"
                aria-label={t("Dismiss prune preview")}
                disabled={busy}
                onClick={() =>
                  void dismissPrune().catch((failure) =>
                    setError(errorMessage(failure)),
                  )
                }
              >
                <X size={15} />
              </button>
            </div>
            {!prunePreview.candidates.length ? (
              <div className="remote-preview-success">
                <CheckCircle2 size={21} aria-hidden="true" />
                <div>
                  <strong>{t("No cleanup needed")}</strong>
                  <p className="subtle">
                    {t("No stale tracking branches found.")}
                  </p>
                </div>
              </div>
            ) : (
              <ul>
                {prunePreview.candidates.map((candidate) => (
                  <li key={candidate.id}>
                    <span>{candidate.name}</span>
                    <code>{candidate.oid}</code>
                  </li>
                ))}
              </ul>
            )}
            {prunePreview.candidates.length > 0 && (
              <>
                <p className="subtle">
                  {t(
                    "Only these local tracking references will be removed. Server branches, local branches and working files are preserved.",
                  )}
                </p>
                <label className="branch-switch-choice">
                  <input
                    type="checkbox"
                    checked={pruneConfirmed}
                    disabled={busy}
                    onChange={(event) =>
                      setPruneConfirmed(event.currentTarget.checked)
                    }
                  />
                  {t("I confirm removal of the listed tracking references.")}
                </label>
                <button
                  type="button"
                  className="branch-delete-action"
                  disabled={busy || !pruneConfirmed || !repo.trusted}
                  onClick={() => void applyPrune()}
                >
                  {busy ? t("Pruning…") : t("Remove listed references")}
                </button>
              </>
            )}
            <p className="subtle remote-preview-note">
              {prunePreview.candidates.length
                ? t("The remote is checked again before removal.")
                : t("Preview only. No branches have been removed.")}
            </p>
          </section>
        )}
        {pruneNotice && <p role="status">{pruneNotice}</p>}
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <div className="dialog-actions">
          <button
            type="button"
            disabled={busy}
            onClick={() =>
              target && initialMode !== "add"
                ? setTarget(null)
                : void cancelAndClose()
            }
          >
            {target ? t("Cancel") : t("Done")}
          </button>
          {target && (
            <button
              form="remote-form"
              type="submit"
              className={removing ? "branch-delete-action" : "primary"}
              disabled={
                busy || !repo.trusted || !inventory || (removing && !confirmed)
              }
            >
              {busy
                ? t("Updating remote…")
                : removing
                  ? t("Remove remote")
                  : target === "add"
                    ? t("Add remote")
                    : t("Save remote")}
            </button>
          )}
        </div>
      </div>
    </dialog>,
    document.body,
  );
}
