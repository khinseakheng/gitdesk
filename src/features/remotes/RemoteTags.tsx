import { useEffect, useState } from "react";
import {
  api,
  errorMessage,
  type RepoInfo,
  type RemoteInventory,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
import { formatNumber } from "../../shared/locale/format";

type ServerTags = Awaited<ReturnType<typeof api.remoteTags>>;
type Review = Awaited<ReturnType<typeof api.remoteTagInventoryPreview>>;
export function RemoteTagsPanel({
  repo,
  applying,
  reportError,
  changed,
  completed,
}: {
  repo: RepoInfo;
  applying: (value: boolean) => void;
  reportError: (message: string) => void;
  changed: () => Promise<void>;
  completed: () => void;
}) {
  const [remotes, setRemotes] = useState<RemoteInventory | null>(null);
  const [reload, setReload] = useState(0);
  const [remote, setRemote] = useState("");
  const [helpers, setHelpers] = useState(false);
  const [request, setRequest] = useState<{
    revision: string;
    remote: string;
    helpers: boolean;
  } | null>(null);
  const [tags, setTags] = useState<ServerTags | null>(null);
  const [loading, setLoading] = useState(false);
  const [filter, setFilter] = useState("");
  const [limit, setLimit] = useState(100);
  const [selected, setSelected] = useState("");
  const [review, setReview] = useState<Review | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [uncertain, setUncertain] = useState(false);
  useEffect(() => {
    let active = true;
    setRemotes(null);
    setRemote("");
    setRequest(null);
    setError("");
    void api
      .remotes(repo.id)
      .then((value) => {
        if (active) setRemotes(value);
      })
      .catch((failure) => {
        if (active) setError(errorMessage(failure));
      });
    return () => {
      active = false;
    };
  }, [repo.id, reload]);
  useEffect(() => {
    setTags(null);
    setSelected("");
    setReview(null);
    setConfirmed(false);
    setLimit(100);
    setLoading(!!request);
    if (!request) return;
    setError("");
    setUncertain(false);
    let active = true;
    let id: string | null = null;
    const cancel = (inventoryId: string) =>
      void api
        .cancelRemoteTags(repo.id, inventoryId)
        .catch((failure) => reportError(errorMessage(failure)));
    void api
      .remoteTags(repo.id, request.revision, request.remote, request.helpers)
      .then((value) => {
        id = value.inventoryId;
        if (active) {
          setTags(value);
          setLoading(false);
        } else cancel(id);
      })
      .catch((failure) => {
        if (active) {
          setError(errorMessage(failure));
          setLoading(false);
        }
      });
    return () => {
      active = false;
      if (id) cancel(id);
    };
  }, [repo.id, request, reportError]);
  useEffect(() => {
    setReview(null);
    setConfirmed(false);
    if (!tags || !selected) return;
    setError("");
    let active = true;
    let id: string | null = null;
    const cancel = (reviewId: string) =>
      void api
        .cancelRemoteTagDelete(repo.id, reviewId)
        .catch((failure) => reportError(errorMessage(failure)));
    void api
      .remoteTagInventoryPreview(repo.id, tags.inventoryId, selected)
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
  }, [repo.id, tags, selected, reportError]);
  function clearSelection() {
    setReview(null);
    setConfirmed(false);
    setSelected("");
  }
  function clearInventory() {
    clearSelection();
    setTags(null);
    setRequest(null);
  }
  async function remove() {
    if (!review || !confirmed || busy) return;
    setBusy(true);
    applying(true);
    setError("");
    try {
      await api.applyRemoteTagDelete(repo.id, review.reviewId, true);
      clearSelection();
      setTags(null);
      try {
        await changed();
      } catch (failure) {
        reportError(errorMessage(failure));
      }
      completed();
      setRequest((current) => (current ? { ...current } : null));
    } catch (failure) {
      setUncertain(true);
      clearSelection();
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
      applying(false);
    }
  }
  const available = remotes?.entries.filter((value) => value.editable) ?? [];
  const query = filter.trim().toLocaleLowerCase();
  const matches =
    tags?.entries.filter(
      (tag) =>
        !query ||
        tag.name.toLocaleLowerCase().includes(query) ||
        tag.oid.toLowerCase().includes(query),
    ) ?? [];
  return (
    <div className="remote-tags-panel">
      <strong>{repo.name}</strong>
      <p className="subtle">
        {t(
          "Inspect server tags without fetching objects or creating local tags.",
        )}
      </p>
      <div className="remote-tags-controls">
        <label>
          {t("Remote")}
          <select
            disabled={busy || !remotes}
            value={remote}
            onChange={(event) => {
              clearInventory();
              setError("");
              setRemote(event.currentTarget.value);
            }}
          >
            <option value="">{t("Choose a remote")}</option>
            {available.map((value) => (
              <option key={value.handle} value={value.handle}>
                {value.name}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          disabled={busy}
          onClick={() => {
            clearInventory();
            setReload((value) => value + 1);
          }}
        >
          {t("Refresh remotes")}
        </button>
      </div>
      {!remotes && !error && <p role="status">{t("Loading remotes…")}</p>}
      {remotes && !available.length && (
        <p role="status">
          {t("Add a supported remote before inspecting server tags.")}
        </p>
      )}
      <label className="branch-switch-choice">
        <input
          type="checkbox"
          disabled={busy}
          checked={helpers}
          onChange={(event) => {
            clearInventory();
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
        disabled={!remotes || !remote || busy || loading}
        onClick={() => {
          if (!remotes) return;
          clearInventory();
          setUncertain(false);
          setRequest({ revision: remotes.revision, remote, helpers });
        }}
      >
        {tags ? t("Reload server tags") : t("Load server tags")}
      </button>
      {loading && <p role="status">{t("Loading server tags…")}</p>}
      {error && (
        <p role="alert" className="form-error">
          {error}{" "}
          {uncertain &&
            t(
              "Reload server tags before retrying. A failed deletion may already have reached the server.",
            )}
        </p>
      )}
      {tags && (
        <>
          <div className="remote-tag-object">
            <strong>{tags.remote}</strong>
            <code className="sync-url">{tags.url}</code>
          </div>
          <label>
            {t("Filter server tags")}
            <input
              type="search"
              disabled={busy}
              value={filter}
              placeholder={t("Name or object ID…")}
              onChange={(event) => {
                clearSelection();
                setLimit(100);
                setFilter(event.currentTarget.value);
              }}
            />
          </label>
          <p className="subtle" role="status">
            {formatNumber(matches.length)} / {formatNumber(tags.entries.length)}{" "}
            {t("Server tags")}
          </p>
          {!tags.entries.length ? (
            <p role="status">{t("No tags on this remote.")}</p>
          ) : !matches.length ? (
            <p role="status">{t("No matching server tags.")}</p>
          ) : (
            <ul className="remote-tags-list" aria-label={t("Server tags")}>
              {matches.slice(0, limit).map((tag) => (
                <li key={tag.handle}>
                  <button
                    type="button"
                    disabled={busy}
                    aria-pressed={selected === tag.handle}
                    aria-label={`${t("Review deletion")}: ${tag.name}`}
                    onClick={() => {
                      if (selected === tag.handle) return;
                      clearSelection();
                      setSelected(tag.handle);
                    }}
                  >
                    <span className="remote-tag-name">{tag.name}</span>
                    <code>{tag.oid.slice(0, 12)}</code>
                    <small>
                      {!tag.localOid
                        ? t("Remote only")
                        : tag.localOid === tag.oid
                          ? t("Matches local tag")
                          : t("Differs from local tag")}
                    </small>
                  </button>
                </li>
              ))}
            </ul>
          )}
          {matches.length > limit && (
            <button
              type="button"
              disabled={busy}
              onClick={() => setLimit((value) => value + 100)}
            >
              {t("Show more tags")}
            </button>
          )}
        </>
      )}
      {selected && !review && !error && (
        <p role="status">{t("Checking remote tag…")}</p>
      )}
      {review && (
        <section
          className="remote-tag-delete-review"
          aria-label={t("Review remote tag deletion")}
        >
          <strong>{review.destination}</strong>
          <span className="subtle">{t("Server tag object to delete")}</span>
          <code className="sync-url">{review.oid}</code>
          {review.localOid && review.localOid !== review.oid && (
            <p className="remote-tag-warning" role="status">
              {t(
                "The server tag differs from your local tag. Only the displayed server object will be deleted.",
              )}
            </p>
          )}
          <p className="subtle">
            {review.localOid
              ? t("Local tag kept")
              : t("This tag is not present locally.")}
          </p>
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
        </section>
      )}
      {busy && <p role="status">{t("Deleting remote tag…")}</p>}
    </div>
  );
}
