import { useTagHover } from "../tags/useTagHover";
import type { RefVisibility } from "./visibility";
import { useState, useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import {
  ChevronDown,
  ChevronRight,
  GitBranch,
  Tag,
  Archive,
  Search,
  RefreshCw,
  MoreHorizontal,
  Plus,
  Settings2,
  Check,
} from "lucide-react";
import {
  api,
  errorMessage,
  type BranchTracking,
  type RepoSnapshot,
  type RefKind,
  type Reference,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
import { formatNumber } from "../../shared/locale/format";
import { usePreferences } from "../preferences/hooks/store";
import { referenceTree, type RefNode } from "./tree";

export function RefSidebar({
  snapshot,
  loading,
  missing,
  retry,
  switchBranch,
  renameBranch,
  deleteBranch,
  manageUpstream,
  pushBranch,
  deleteRemoteBranch,
  pushTag,
  deleteRemoteTag,
  createTagAtHead,
  browseRemoteTags,
  deleteLocalTag,
  inspectTag,
  annotateTag,
  moveTag,
  createBranchFromTag,
  checkoutTag,
  manageRemotes,
  addRemote,
  jumpToCommit,
  visibility,
  toggleHidden,
  toggleSolo,
}: {
  snapshot: RepoSnapshot | null;
  loading: boolean;
  missing: boolean;
  retry: () => void;
  switchBranch: (reference: Reference) => void;
  deleteBranch?: (reference: Reference) => void;
  renameBranch?: (reference: Reference) => void;
  manageRemotes: () => void;
  addRemote: () => void;
  manageUpstream?: (reference: Reference) => void;
  pushBranch?: (reference: Reference) => void;
  deleteRemoteBranch?: (reference: Reference) => void;
  pushTag?: (reference: Reference) => void;
  deleteRemoteTag?: (reference: Reference) => void;
  createTagAtHead?: () => void;
  browseRemoteTags?: () => void;
  deleteLocalTag?: (reference: Reference) => void;
  inspectTag?: (reference: Reference) => void;
  annotateTag?: (reference: Reference) => void;
  moveTag?: (reference: Reference) => void;
  createBranchFromTag?: (reference: Reference) => void;
  checkoutTag?: (reference: Reference) => void;
  visibility: RefVisibility;
  toggleHidden: (id: string) => void;
  toggleSolo: (id: string) => void;
  jumpToCommit: (oid: string) => void;
}) {
  const tagHover = useTagHover(
    snapshot?.repoId ?? null,
    snapshot?.version ?? 0,
  );
  const [tracking, setTracking] = useState<{
    key: string;
    data: BranchTracking;
  } | null>(null);
  const [trackingError, setTrackingError] = useState<{
    key: string;
    message: string;
  } | null>(null);
  const trackingKey = JSON.stringify([
    snapshot?.repoId,
    snapshot?.references.map((r) => [r.id, r.oid, r.upstream]),
  ]);
  const trackingRepo = snapshot?.repoId;
  const trackingVersion = snapshot?.version;
  const hasUpstream =
    snapshot?.references.some((r) => r.kind === "local" && r.upstream) ?? false;
  useEffect(() => {
    if (!trackingRepo || trackingVersion === undefined || !hasUpstream) return;
    if (tracking?.key === trackingKey) return;
    let active = true;
    void api
      .branchTracking(trackingRepo, trackingVersion)
      .then((data) => {
        if (
          active &&
          data.repoId === trackingRepo &&
          data.version === trackingVersion
        ) {
          setTracking({ key: trackingKey, data });
          setTrackingError(null);
        }
      })
      .catch((failure) => {
        if (active) {
          setTracking(null);
          setTrackingError({
            key: trackingKey,
            message: errorMessage(failure),
          });
        }
      });
    return () => {
      active = false;
    };
  }, [trackingRepo, trackingVersion, trackingKey, hasUpstream, tracking?.key]);
  const trackingRows = new Map(
    (tracking?.key === trackingKey ? tracking.data.entries : []).map((row) => [
      row.id,
      row,
    ]),
  );
  const [context, setContext] = useState<{
    reference: Reference;
    x: number;
    y: number;
    source: HTMLElement;
  } | null>(null);
  const menu = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!context) return;
    const element = menu.current;
    if (element) {
      const rect = element.getBoundingClientRect();
      element.style.top = `${Math.max(8, Math.min(context.y, window.innerHeight - rect.height - 8))}px`;
      element.style.left = `${Math.max(8, Math.min(context.x, window.innerWidth - rect.width - 8))}px`;
      element
        .querySelector<HTMLButtonElement>("button:not(:disabled)")
        ?.focus();
    }
    const outside = (event: PointerEvent) => {
      if (!menu.current?.contains(event.target as Node)) setContext(null);
    };
    const dismiss = () => setContext(null);
    document.addEventListener("pointerdown", outside);
    window.addEventListener("resize", dismiss);
    return () => {
      document.removeEventListener("pointerdown", outside);
      window.removeEventListener("resize", dismiss);
      if (context.source.isConnected)
        context.source.focus({ preventScroll: true });
    };
  }, [context]);
  const [query, setQuery] = useState("");
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const { data } = usePreferences();
  const count = (value: number) =>
    formatNumber(value, String(data.settings["appearance.dateLocale"].value));
  const toggle = (key: string) =>
    setCollapsed((current) => {
      const result = new Set(current);
      if (result.has(key)) result.delete(key);
      else result.add(key);
      return result;
    });
  const collapseKey = (key: string) =>
    query.trim() ? `search:${query.trim().toLocaleLowerCase()}:${key}` : key;
  function nodes(items: RefNode[], kind: RefKind) {
    return (
      <ul className="ref-nodes">
        {items.map((node) => {
          const key = `${kind}:${node.id}`;
          const stateKey = collapseKey(key);
          const reference = node.reference;
          if (!reference) {
            // Filtering reveals matching descendants without discarding saved collapse choices.
            const expanded = !collapsed.has(stateKey);
            return (
              <li key={key}>
                <button
                  type="button"
                  className="ref-folder"
                  aria-expanded={expanded}
                  onClick={() => toggle(stateKey)}
                >
                  {expanded ? (
                    <ChevronDown size={12} />
                  ) : (
                    <ChevronRight size={12} />
                  )}
                  <span className="ref-name">{node.label}</span>
                  <small>{count(node.count)}</small>
                </button>
                {expanded && nodes(node.children, kind)}
              </li>
            );
          }
          const commitTarget =
            reference.targetOid ??
            (reference.objectType === "commit" ? reference.oid : null);
          const branchTracking = trackingRows.get(reference.id);
          const trackingLabel = branchTracking?.gone
            ? t("Upstream reference is missing locally. Fetch to refresh it.")
            : branchTracking
              ? `${t("Ahead")}: ${count(branchTracking.ahead ?? 0)} · ${t("Behind")}: ${count(branchTracking.behind ?? 0)}. ${t("Compared with the last fetched upstream.")}`
              : "";
          const Glyph =
            kind === "tag" ? Tag : kind === "stash" ? Archive : GitBranch;
          return (
            <li
              key={key}
              className={`ref-leaf ${reference.current ? "current-ref" : ""}`}
            >
              <div className="ref-row">
                <button
                  type="button"
                  className="ref-branch-row"
                  aria-describedby={tagHover.describedBy(reference)}
                  onMouseEnter={(event) =>
                    tagHover.show(reference, event.currentTarget)
                  }
                  onMouseLeave={tagHover.leave}
                  onFocus={(event) =>
                    tagHover.show(reference, event.currentTarget)
                  }
                  onBlur={tagHover.hide}
                  onKeyDown={(event) => {
                    if (event.key === "Escape") tagHover.hide();
                  }}
                  title={
                    reference.kind === "tag"
                      ? undefined
                      : [
                          reference.name,
                          reference.upstream
                            ? `Tracks ${reference.upstream}`
                            : "",
                          reference.oid ?? "",
                          trackingLabel,
                        ]
                          .filter(Boolean)
                          .join("\n")
                  }
                  onClick={() => commitTarget && jumpToCommit(commitTarget)}
                  onDoubleClick={() => {
                    if (
                      kind === "local" &&
                      reference.oid &&
                      !reference.current &&
                      !reference.checkedOut &&
                      !snapshot?.bare
                    )
                      switchBranch(reference);
                  }}
                  onContextMenu={(event) => {
                    if (!reference.oid) return;
                    event.preventDefault();
                    tagHover.hide();
                    const source = event.currentTarget;
                    const rect = source.getBoundingClientRect();
                    setContext({
                      reference,
                      x: Math.max(
                        8,
                        Math.min(
                          event.clientX || rect.left,
                          window.innerWidth - 220,
                        ),
                      ),
                      y: Math.max(
                        8,
                        Math.min(
                          event.clientY || rect.bottom,
                          window.innerHeight - 400,
                        ),
                      ),
                      source,
                    });
                  }}
                >
                  {reference.current ? (
                    <Check size={12} />
                  ) : (
                    <Glyph size={12} />
                  )}
                  <span className="ref-name">{node.label}</span>
                  {reference.upstream &&
                    kind === "local" &&
                    (branchTracking?.gone ? (
                      <span
                        className="ref-tracking ref-tracking-warning"
                        role="img"
                        aria-label={trackingLabel}
                        title={trackingLabel}
                      >
                        !
                      </span>
                    ) : branchTracking &&
                      ((branchTracking.ahead ?? 0) > 0 ||
                        (branchTracking.behind ?? 0) > 0) ? (
                      <span
                        className="ref-tracking"
                        role="img"
                        aria-label={trackingLabel}
                        title={trackingLabel}
                      >
                        {(branchTracking.ahead ?? 0) > 0 && (
                          <span>↑{count(branchTracking.ahead!)}</span>
                        )}
                        {(branchTracking.behind ?? 0) > 0 && (
                          <span>↓{count(branchTracking.behind!)}</span>
                        )}
                      </span>
                    ) : trackingError?.key === trackingKey ? (
                      <span
                        className="ref-tracking"
                        role="img"
                        aria-label={t("Tracking counts unavailable")}
                        title={trackingError.message}
                      >
                        ?
                      </span>
                    ) : null)}
                  {reference.current ? (
                    <small className="ref-badge">{t("HEAD")}</small>
                  ) : reference.checkedOut ? (
                    <small className="ref-badge">{t("In worktree")}</small>
                  ) : null}
                </button>
                <button
                  type="button"
                  className="ref-row-menu"
                  aria-label={`${t("Branch actions")}: ${reference.displayName}`}
                  aria-haspopup="menu"
                  onClick={(event) => {
                    const source = event.currentTarget;
                    const rect = source.getBoundingClientRect();
                    setContext({
                      reference,
                      source,
                      x: Math.max(
                        8,
                        Math.min(rect.right, window.innerWidth - 260),
                      ),
                      y: Math.max(
                        8,
                        Math.min(rect.top, window.innerHeight - 400),
                      ),
                    });
                  }}
                >
                  <MoreHorizontal size={14} />
                </button>
              </div>
            </li>
          );
        })}
      </ul>
    );
  }
  const categories: [RefKind, string][] = [
    ["local", t("Local branches")],
    ["remote", t("Remotes")],
    ["tag", t("Tags")],
    ["stash", t("Stashes")],
  ];
  return (
    <section className="ref-sidebar" aria-label={t("Repository references")}>
      <div className="ref-heading">
        <strong>{t("References")}</strong>
        <button
          type="button"
          className="icon-button"
          aria-label={t("Refresh references")}
          disabled={missing || loading}
          onClick={retry}
        >
          <RefreshCw size={13} className={loading ? "spin" : ""} />
        </button>
      </div>
      {missing ? (
        <p className="sidebar-empty">{t("Path unavailable")}</p>
      ) : !snapshot ? (
        <p className="sidebar-empty" role="status">
          {loading ? t("Loading references…") : t("References unavailable.")}
        </p>
      ) : snapshot.refsError ? (
        <p className="ref-error" role="alert">
          {snapshot.refsError.message}
        </p>
      ) : (
        <>
          <label className="search ref-search">
            <Search size={13} />
            <input
              aria-label={t("Filter references")}
              placeholder={t("Name or object ID…")}
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
          </label>
          {categories.map(([kind, label]) => {
            const references = snapshot.references.filter(
              (reference) => reference.kind === kind,
            );
            const tree = referenceTree(references, query);
            const matches = tree.reduce((total, node) => total + node.count, 0);
            const expanded = !collapsed.has(collapseKey(kind));
            return (
              <div className="ref-category" key={kind}>
                <div className="ref-category-heading">
                  <button
                    type="button"
                    className="ref-category-toggle"
                    aria-expanded={expanded}
                    onClick={() => toggle(collapseKey(kind))}
                  >
                    {expanded ? (
                      <ChevronDown size={12} />
                    ) : (
                      <ChevronRight size={12} />
                    )}
                    <span>{label}</span>
                    <small>
                      {query.trim()
                        ? `${count(matches)}/${count(references.length)}`
                        : count(references.length)}
                    </small>
                  </button>
                  {kind === "tag" && (createTagAtHead || browseRemoteTags) && (
                    <div className="ref-category-actions">
                      {browseRemoteTags && (
                        <button
                          type="button"
                          aria-label={t("Browse remote tags")}
                          title={t("Browse remote tags")}
                          disabled={loading || missing || snapshot.bare}
                          onClick={browseRemoteTags}
                        >
                          <Search size={14} />
                        </button>
                      )}
                      {createTagAtHead && (
                        <button
                          type="button"
                          aria-label={t("Create tag at HEAD")}
                          title={t("Create tag at HEAD")}
                          disabled={
                            loading ||
                            missing ||
                            snapshot.bare ||
                            !snapshot.head
                          }
                          onClick={createTagAtHead}
                        >
                          <Plus size={15} />
                        </button>
                      )}
                    </div>
                  )}
                  {kind === "remote" && (
                    <div className="ref-remote-actions">
                      <button
                        type="button"
                        aria-label={t("Manage remotes")}
                        title={t("Manage remotes")}
                        onClick={manageRemotes}
                      >
                        <Settings2 size={13} />
                      </button>
                      <button
                        type="button"
                        aria-label={t("Add remote")}
                        title={t("Add remote")}
                        onClick={addRemote}
                      >
                        <Plus size={15} />
                      </button>
                    </div>
                  )}
                </div>
                {expanded &&
                  (tree.length ? (
                    nodes(tree, kind)
                  ) : (
                    <p className="sidebar-empty">
                      {query.trim() ? t("No matching references.") : t("None")}
                    </p>
                  ))}
              </div>
            );
          })}
        </>
      )}
      {context &&
        createPortal(
          <div
            ref={menu}
            className="ref-context-menu"
            role="menu"
            aria-label={context.reference.displayName}
            style={{ left: context.x, top: context.y }}
            onKeyDown={(event) => {
              if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
                event.preventDefault();
                const items = Array.from(
                  event.currentTarget.querySelectorAll<HTMLButtonElement>(
                    "button:not(:disabled)",
                  ),
                );
                const index = items.indexOf(
                  document.activeElement as HTMLButtonElement,
                );
                items[
                  event.key === "Home"
                    ? 0
                    : event.key === "End"
                      ? items.length - 1
                      : (index +
                          (event.key === "ArrowDown" ? 1 : -1) +
                          items.length) %
                        items.length
                ]?.focus();
              }
              if (["Escape", "Tab"].includes(event.key)) {
                if (event.key === "Escape") event.preventDefault();
                setContext(null);
              }
            }}
          >
            <div className="ref-menu-heading" title={context.reference.name}>
              {context.reference.displayName}
            </div>
            {context.reference.kind === "local" && (
              <>
                <button
                  role="menuitem"
                  type="button"
                  disabled={
                    snapshot?.bare ||
                    context.reference.current ||
                    context.reference.checkedOut
                  }
                  onClick={() => {
                    const reference = context.reference;
                    setContext(null);
                    switchBranch(reference);
                  }}
                >
                  {t("Switch branch")}
                </button>
                {pushBranch && (
                  <button
                    type="button"
                    role="menuitem"
                    disabled={snapshot?.bare || !context.reference.upstream}
                    onClick={() => {
                      const reference = context.reference;
                      setContext(null);
                      pushBranch(reference);
                    }}
                  >
                    {t("Push branch")}
                  </button>
                )}
                {renameBranch && (
                  <button
                    role="menuitem"
                    type="button"
                    disabled={
                      snapshot?.bare ||
                      (context.reference.checkedOut &&
                        !context.reference.current)
                    }
                    onClick={() => {
                      const reference = context.reference;
                      setContext(null);
                      renameBranch?.(reference);
                    }}
                  >
                    {t("Rename branch")}
                  </button>
                )}
                {manageUpstream && (
                  <button
                    role="menuitem"
                    type="button"
                    disabled={snapshot?.bare}
                    onClick={() => {
                      const reference = context.reference;
                      setContext(null);
                      manageUpstream(reference);
                    }}
                  >
                    {t(
                      context.reference.upstream
                        ? "Change upstream"
                        : "Set upstream",
                    )}
                  </button>
                )}
                {deleteBranch && (
                  <button
                    role="menuitem"
                    type="button"
                    disabled={
                      snapshot?.bare ||
                      context.reference.current ||
                      context.reference.checkedOut
                    }
                    onClick={() => {
                      const reference = context.reference;
                      setContext(null);
                      deleteBranch(reference);
                    }}
                  >
                    {t("Delete branch")}
                  </button>
                )}
              </>
            )}
            {context.reference.kind === "tag" &&
              context.reference.objectType === "commit" &&
              annotateTag && (
                <button
                  type="button"
                  role="menuitem"
                  disabled={
                    snapshot?.bare || !!context.reference.symbolicTarget
                  }
                  onClick={() => {
                    const reference = context.reference;
                    setContext(null);
                    annotateTag(reference);
                  }}
                >
                  {t("Annotate tag")}
                </button>
              )}
            {context.reference.kind === "tag" &&
              context.reference.objectType === "commit" &&
              moveTag && (
                <button
                  type="button"
                  role="menuitem"
                  disabled={
                    snapshot?.bare || !!context.reference.symbolicTarget
                  }
                  onClick={() => {
                    const reference = context.reference;
                    setContext(null);
                    moveTag(reference);
                  }}
                >
                  {t("Move local tag")}
                </button>
              )}
            {context.reference.kind === "tag" && inspectTag && (
              <button
                type="button"
                role="menuitem"
                disabled={!!context.reference.symbolicTarget}
                onClick={() => {
                  const reference = context.reference;
                  setContext(null);
                  inspectTag(reference);
                }}
              >
                {t("Tag details")}
              </button>
            )}
            {context.reference.kind === "tag" && createBranchFromTag && (
              <button
                type="button"
                role="menuitem"
                disabled={snapshot?.bare || !!context.reference.symbolicTarget}
                onClick={() => {
                  const reference = context.reference;
                  setContext(null);
                  createBranchFromTag(reference);
                }}
              >
                {t("Create branch here")}
              </button>
            )}
            {context.reference.kind === "tag" && checkoutTag && (
              <button
                type="button"
                role="menuitem"
                disabled={snapshot?.bare || !!context.reference.symbolicTarget}
                onClick={() => {
                  const reference = context.reference;
                  setContext(null);
                  checkoutTag(reference);
                }}
              >
                {t("Checkout this tag")}
              </button>
            )}
            {context.reference.kind === "tag" && pushTag && (
              <button
                type="button"
                role="menuitem"
                disabled={snapshot?.bare || !!context.reference.symbolicTarget}
                onClick={() => {
                  const reference = context.reference;
                  setContext(null);
                  pushTag(reference);
                }}
              >
                {t("Push tag")}
              </button>
            )}
            {context.reference.kind === "tag" && deleteRemoteTag && (
              <button
                type="button"
                role="menuitem"
                disabled={snapshot?.bare || !!context.reference.symbolicTarget}
                onClick={() => {
                  const reference = context.reference;
                  setContext(null);
                  deleteRemoteTag(reference);
                }}
              >
                {t("Delete remote tag")}
              </button>
            )}
            {context.reference.kind === "tag" && deleteLocalTag && (
              <button
                type="button"
                role="menuitem"
                disabled={
                  snapshot?.bare ||
                  !!context.reference.symbolicTarget ||
                  context.reference.current
                }
                onClick={() => {
                  const reference = context.reference;
                  setContext(null);
                  deleteLocalTag(reference);
                }}
              >
                {t("Delete local tag")}
              </button>
            )}
            {context.reference.kind === "remote" && deleteRemoteBranch && (
              <button
                type="button"
                role="menuitem"
                disabled={snapshot?.bare || !!context.reference.symbolicTarget}
                onClick={() => {
                  const reference = context.reference;
                  setContext(null);
                  deleteRemoteBranch(reference);
                }}
              >
                {t("Delete remote branch")}
              </button>
            )}
            <div role="separator" className="ref-menu-divider" />
            {(context.reference.targetOid || context.reference.oid) && (
              <button
                role="menuitem"
                type="button"
                onClick={() => {
                  jumpToCommit(
                    context.reference.targetOid ?? context.reference.oid!,
                  );
                  setContext(null);
                }}
              >
                {t("Jump to commit")}
              </button>
            )}
            <button
              role="menuitem"
              type="button"
              onClick={() => {
                toggleHidden(context.reference.id);
                setContext(null);
              }}
            >
              {visibility.hidden.has(context.reference.id)
                ? t("Show graph label")
                : t("Hide graph label")}
            </button>
            <button
              role="menuitem"
              type="button"
              onClick={() => {
                toggleSolo(context.reference.id);
                setContext(null);
              }}
            >
              {visibility.solo === context.reference.id
                ? t("Clear solo")
                : t("Solo graph label")}
            </button>
          </div>,
          document.body,
        )}
      {tagHover.tooltip}
    </section>
  );
}
