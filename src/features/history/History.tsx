import { useTagHover } from "../tags/useTagHover";
import { GraphContextMenu, type GraphMenuTarget } from "./GraphContextMenu";
import { historyRevision } from "./viewState";
import { graphRefLabels } from "./graphRefLabels";
import { graphAvatar } from "./graphAvatar";
import { PatchWorkspace } from "./PatchWorkspace";
import { createPortal } from "react-dom";
import { ChangedPaths } from "./ChangedPaths";
import { closestLoadedRefs } from "./closest";
import { visibleGraphRefs, type RefVisibility } from "../refs/visibility";
import { findLoadedCommits } from "./search";
import {
  Check,
  Monitor,
  Cloud,
  Columns3,
  Search,
  ChevronUp,
  ChevronDown,
  Archive,
  GitMerge,
  Tag,
  X,
} from "lucide-react";
import {
  useEffect,
  useCallback,
  cloneElement,
  type ReactElement,
  useMemo,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import {
  api,
  errorMessage,
  type CommitHistory,
  type RepoSnapshot,
} from "../../shared/ipc";
import { formatDate, formatNumber } from "../../shared/locale/format";
import { t } from "../../shared/locale/messages";
import { usePreferences } from "../preferences/hooks/store";
import { historyLanes, historyRowWindow, laneViewport, laneX } from "./lanes";

import {
  optionalColumns,
  readColumnOrder,
  type HistoryColumn,
  resizableColumns,
  readColumnWidths,
  minimumColumnWidth,
  maximumColumnWidth,
  readColumnVisibility,
  type Column,
  type Visibility,
} from "./columns";

const columnKey = "gitdesk.history.columns";
const orderKey = "gitdesk.history.columnOrder";
const widthKey = "gitdesk.history.columnWidths";
const columnLabels = {
  refs: "References",
  author: "Author",
  date: "Date",
  sha: "SHA",
  message: "Message minimum width",
} as const;

const headerLabels = {
  ...columnLabels,
  message: "Commit message",
  graph: "Graph",
} as const;
const columnClasses = {
  refs: "history-col-refs",
  graph: "history-col-lanes",
  message: "",
  author: "history-col-author",
  date: "history-col-date",
  sha: "history-col-id",
};

const laneColors = ["accent", "secondary", "warning", "text", "danger"];
const laneColor = (lane: number) =>
  `var(--${laneColors[lane % laneColors.length]})`;
const refIcons = { local: Monitor, remote: Cloud, tag: Tag, stash: Archive };

export function History({
  snapshot,
  refJump,
  inspectorContainer,
  checkoutCommit,
  createBranchAt,
  createTagAt,
  deleteLocalTag,
  inspectTag,
  annotateTag,
  moveTag,
  createBranchFromTag,
  checkoutTag,
  switchBranch,
  renameBranch,
  deleteBranch,
  manageUpstream,
  pushBranch,
  deleteRemoteBranch,
  pushTag,
  deleteRemoteTag,
  workingDirectoryRequest,
  canChangeWorkingIndex,
  workingPatchChanged,
  onCommitSelectionChange,
  showWorkingDirectory,
  workingPatch,
  closeWorkingPatch,
  refVisibility,
  resetRefVisibility,
  clearRefJump,
}: {
  snapshot: RepoSnapshot;
  refVisibility: RefVisibility;
  resetRefVisibility: () => void;
  inspectorContainer: HTMLDivElement | null;
  checkoutCommit: (oid: string) => void;
  createBranchAt: (oid: string) => void;
  createTagAt: (oid: string) => void;
  deleteLocalTag: (reference: RepoSnapshot["references"][number]) => void;
  inspectTag: (reference: RepoSnapshot["references"][number]) => void;
  moveTag: (reference: RepoSnapshot["references"][number]) => void;
  annotateTag: (reference: RepoSnapshot["references"][number]) => void;
  createBranchFromTag: (reference: RepoSnapshot["references"][number]) => void;
  checkoutTag: (reference: RepoSnapshot["references"][number]) => void;
  switchBranch: (reference: RepoSnapshot["references"][number]) => void;
  deleteBranch: (reference: RepoSnapshot["references"][number]) => void;
  renameBranch: (reference: RepoSnapshot["references"][number]) => void;
  manageUpstream: (reference: RepoSnapshot["references"][number]) => void;
  pushBranch: (reference: RepoSnapshot["references"][number]) => void;
  deleteRemoteBranch: (reference: RepoSnapshot["references"][number]) => void;
  pushTag: (reference: RepoSnapshot["references"][number]) => void;
  deleteRemoteTag: (reference: RepoSnapshot["references"][number]) => void;
  workingDirectoryRequest: number;
  canChangeWorkingIndex: boolean;
  workingPatchChanged: () => Promise<void>;
  onCommitSelectionChange: (selected: boolean) => void;
  showWorkingDirectory: () => void;
  workingPatch: {
    handle: string | null;
    pathId: string;
    unavailable: "clean" | "conflict" | null;
    staged: boolean;
    untracked: boolean;
    path: string;
  } | null;
  closeWorkingPatch: () => void;
  refJump: { oid: string } | null;
  clearRefJump: () => void;
}) {
  const { repoId } = snapshot;
  const tagHover = useTagHover(repoId, snapshot.version);
  const [context, setContext] = useState<GraphMenuTarget | null>(null);
  const closeContext = useCallback(() => setContext(null), []);
  const contextRef = context?.referenceId
    ? snapshot.references.find((ref) => ref.id === context.referenceId)
    : null;

  const revision = useMemo(
    () =>
      historyRevision({ head: snapshot.head, references: snapshot.references }),
    [snapshot.head, snapshot.references],
  );
  const [columns, setColumns] = useState(() => {
    try {
      return readColumnVisibility(localStorage.getItem(columnKey));
    } catch {
      return readColumnVisibility(null);
    }
  });
  const [columnOrder, setColumnOrder] = useState(() => {
    try {
      return readColumnOrder(localStorage.getItem(orderKey));
    } catch {
      return readColumnOrder(null);
    }
  });
  function moveColumn(column: HistoryColumn, direction: -1 | 1) {
    setColumnOrder((current) => {
      const index = current.indexOf(column);
      const destination = index + direction;
      if (destination < 0 || destination >= current.length) return current;
      const next = [...current];
      [next[index], next[destination]] = [next[destination], next[index]];
      return next;
    });
  }
  function orderedCells(
    cells: Partial<
      Record<
        HistoryColumn,
        ReactElement<{ "data-history-column"?: HistoryColumn }>
      >
    >,
  ) {
    return columnOrder.map((column) =>
      cloneElement(cells[column] ?? <td />, {
        key: column,
        "data-history-column": column,
      }),
    );
  }
  function spacer(height: number) {
    return (
      <tr className="history-spacer" aria-hidden="true">
        {orderedCells({ graph: <td style={{ height }} /> })}
      </tr>
    );
  }
  const [columnWidths, setColumnWidths] = useState(() => {
    try {
      return readColumnWidths(localStorage.getItem(widthKey));
    } catch {
      return readColumnWidths(null);
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem(columnKey, JSON.stringify(columns));
      localStorage.setItem(widthKey, JSON.stringify(columnWidths));
      localStorage.setItem(orderKey, JSON.stringify(columnOrder));
    } catch {
      // Column choices remain available for the current view.
    }
  }, [columns, columnWidths, columnOrder]);
  function updateColumn(column: Column, mode: Visibility) {
    setColumns((current) => ({ ...current, [column]: mode }));
  }

  const [result, setResult] = useState<CommitHistory | null>(null);
  const [error, setError] = useState("");
  const [loadingPage, setLoadingPage] = useState(false);
  const epoch = useRef(0);
  const [attempt, setAttempt] = useState(0);
  const [laneOffset, setLaneOffset] = useState(0);
  const [query, setQuery] = useState("");
  const [openPatch, setOpenPatch] = useState<{
    target: string;
    pinned: string | null;
    base: string | null;
    index: number;
    path: string;
    source: HTMLButtonElement;
  } | null>(null);
  const [pinnedBase, setPinnedBase] = useState<string | null>(null);
  const [copyStatus, setCopyStatus] = useState<{
    oid: string;
    copied: boolean;
  } | null>(null);
  const [selectedOid, setSelectedOid] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const pendingFocus = useRef<string | null>(null);
  const [viewport, setViewport] = useState({ top: 0, height: 480 });
  const rows = useRef(new Map<string, HTMLButtonElement>());
  const { data } = usePreferences();
  const locale = String(data.settings["appearance.dateLocale"].value);
  const dateMode = String(data.settings["appearance.dateFormat"].value);

  useEffect(() => {
    const current = ++epoch.current;
    setResult(null);
    setLoadingPage(false);
    api.history(repoId).then(
      (next) => {
        if (epoch.current === current) {
          setResult(next);
          setError("");
        }
      },
      (failure) => {
        if (epoch.current === current) setError(errorMessage(failure));
      },
    );
    return () => {
      epoch.current++;
    };
  }, [repoId, revision, attempt]);

  async function loadOlder() {
    if (
      !result?.nextOid ||
      loadingPage ||
      result.commits.length >= result.viewLimit
    )
      return;
    const current = epoch.current;
    setLoadingPage(true);
    setError("");
    try {
      const next = await api.history(
        repoId,
        result.commits.length,
        result.nextOid,
      );
      if (epoch.current !== current) return;
      const loaded = new Set(result.commits.map(({ oid }) => oid));
      if (next.commits.some(({ oid }) => loaded.has(oid))) {
        setError(t("History changed while loading. Reload history."));
        return;
      }
      setResult({ ...next, commits: [...result.commits, ...next.commits] });
    } catch (failure) {
      if (epoch.current === current) setError(errorMessage(failure));
    } finally {
      if (epoch.current === current) setLoadingPage(false);
    }
  }

  const labels = useMemo(() => {
    const byOid = new Map<string, RepoSnapshot["references"]>();
    for (const ref of snapshot.references) {
      const oid = ref.targetOid ?? ref.oid;
      if (!oid) continue;
      const refs = byOid.get(oid) ?? [];
      refs.push(ref);
      byOid.set(oid, refs);
    }
    return byOid;
  }, [snapshot.references]);
  const visibleLabelIds = useMemo(
    () =>
      new Set(
        visibleGraphRefs(snapshot.references, refVisibility).map(
          ({ id }) => id,
        ),
      ),
    [snapshot.references, refVisibility],
  );
  const { lanes, laneCount } = useMemo(() => {
    const lanes = historyLanes(result?.commits ?? []);
    let maxLane = 0;
    for (const row of lanes) {
      for (const lane of [row.lane, ...row.edges, ...row.through]) {
        maxLane = Math.max(maxLane, lane);
      }
    }
    return { lanes, laneCount: maxLane + 1 };
  }, [result]);
  const { offset, end, maxOffset, x, width } = laneViewport(
    laneCount,
    laneOffset,
  );
  const commitIndexes = useMemo(
    () => new Map(result?.commits.map(({ oid }, index) => [oid, index])),
    [result],
  );
  const matches = useMemo(
    () => findLoadedCommits(result?.commits ?? [], query, labels),
    [result, query, labels],
  );
  const matchingIds = useMemo(
    () => new Set(matches.map(({ oid }) => oid)),
    [matches],
  );
  const currentMatch = matches.findIndex(({ oid }) => oid === selectedOid);
  function jumpMatch(direction: 1 | -1) {
    if (!matches.length) return;
    const index =
      currentMatch < 0
        ? direction === 1
          ? 0
          : matches.length - 1
        : (currentMatch + direction + matches.length) % matches.length;
    const oid = matches[index].oid;
    setSelectedOid(oid);
    focusRow(oid, false);
  }
  const selected = result?.commits.find(({ oid }) => oid === selectedOid);
  useLayoutEffect(() => {
    setSelectedOid(null);
    setOpenPatch(null);
  }, [workingDirectoryRequest]);
  const hasSelectedCommit = Boolean(selected);
  useLayoutEffect(() => {
    onCommitSelectionChange(hasSelectedCommit);
    return () => onCommitSelectionChange(false);
  }, [hasSelectedCommit, onCommitSelectionChange]);
  const patch =
    openPatch?.target === selected?.oid && openPatch?.pinned === pinnedBase
      ? openPatch
      : null;
  useEffect(() => {
    setOpenPatch((current) =>
      current && current.target !== selectedOid ? null : current,
    );
  }, [selectedOid]);
  function closePatch(restoreFocus = true) {
    setOpenPatch(null);
    if (restoreFocus && patch) {
      const source = patch.source;
      requestAnimationFrame(() => {
        if (source.isConnected) source.focus({ preventScroll: true });
      });
    }
  }

  useLayoutEffect(() => {
    if (inspectorContainer?.parentElement) {
      inspectorContainer.parentElement.scrollTop = 0;
    }
  }, [selected?.oid, inspectorContainer]);

  const closest = useMemo(() => {
    if (!selectedOid || !result || !commitIndexes.has(selectedOid)) return null;
    return closestLoadedRefs(result.commits, selectedOid, labels);
  }, [result, commitIndexes, selectedOid, labels]);
  async function copyCommit(oid: string) {
    try {
      await navigator.clipboard.writeText(oid);
      setCopyStatus({ oid, copied: true });
    } catch {
      setCopyStatus({ oid, copied: false });
    }
  }
  const rowHeight =
    data.settings["appearance.density"].value === "compact" ? 28 : 34;
  const hasWip = snapshot.files.length > 0;
  const wipHeight = hasWip ? rowHeight : 0;
  const headerHeight = 34;
  const rendered = result !== null;

  function measure(element: HTMLDivElement) {
    setViewport({ top: element.scrollTop, height: element.clientHeight });
  }

  useLayoutEffect(() => {
    const element = scroller.current;
    if (!rendered || !element) return;
    measure(element);
    const observer = new ResizeObserver(() => measure(element));
    observer.observe(element);
    return () => observer.disconnect();
  }, [rendered]);

  const rowWindow = historyRowWindow(
    result?.commits.length ?? 0,
    rowHeight,
    viewport.top,
    Math.max(0, viewport.height - headerHeight),
    wipHeight,
  );
  const selectedIndex = selected ? commitIndexes.get(selected.oid) : undefined;
  const tabIndex =
    selectedIndex !== undefined &&
    selectedIndex >= rowWindow.start &&
    selectedIndex < rowWindow.end
      ? selectedIndex
      : Math.min(
          rowWindow.end - 1,
          Math.max(
            rowWindow.start,
            Math.ceil((viewport.top - wipHeight) / rowHeight),
          ),
        );

  const focusRow = useCallback(
    (oid: string, focus = true) => {
      const index = commitIndexes.get(oid);
      const element = scroller.current;
      if (index === undefined || !element) return;
      const top = wipHeight + index * rowHeight;
      const bottom = top + rowHeight;
      const visibleHeight = element.clientHeight - headerHeight;
      if (!focus) element.scrollTop = top;
      else if (top < element.scrollTop) element.scrollTop = top;
      else if (bottom > element.scrollTop + visibleHeight)
        element.scrollTop = bottom - visibleHeight;
      if (focus) pendingFocus.current = oid;
      measure(element);
    },
    [commitIndexes, wipHeight, rowHeight, headerHeight],
  );

  useLayoutEffect(() => {
    if (!refJump || !commitIndexes.has(refJump.oid)) return;
    setSelectedOid(refJump.oid);
    focusRow(refJump.oid);
    clearRefJump();
  }, [refJump, commitIndexes, focusRow, clearRefJump]);

  useLayoutEffect(() => {
    const oid = pendingFocus.current;
    const row = oid ? rows.current.get(oid) : undefined;
    if (!row) return;
    pendingFocus.current = null;
    row.focus({ preventScroll: true });
  });

  return (
    <section className="commit-history" aria-label={t("Commit history")}>
      <div className="history-heading">
        <h2>
          <GitMerge size={16} aria-hidden="true" />
          {t("Commit history")}
        </h2>
        <div className="history-heading-controls">
          {(refVisibility.solo || refVisibility.hidden.size > 0) && (
            <button type="button" onClick={resetRefVisibility}>
              {t("Show all ref labels")}
            </button>
          )}
          <details className="history-columns">
            <summary>
              <Columns3 size={14} aria-hidden="true" /> {t("Columns")}
            </summary>
            <div className="history-column-options">
              {optionalColumns.map((column) => (
                <label key={column}>
                  {t(columnLabels[column])}
                  <select
                    value={columns[column]}
                    onChange={(event) =>
                      updateColumn(
                        column,
                        event.currentTarget.value as Visibility,
                      )
                    }
                  >
                    <option value="auto">{t("Auto")}</option>
                    <option value="show">{t("Show")}</option>
                    <option value="hide">{t("Hide")}</option>
                  </select>
                </label>
              ))}
              <fieldset className="history-width-options">
                <legend>{t("Column widths")}</legend>
                {resizableColumns.map((column) => (
                  <label key={column}>
                    <span>{t(columnLabels[column])}</span>
                    <input
                      type="range"
                      min={minimumColumnWidth(column)}
                      max={maximumColumnWidth}
                      value={columnWidths[column]}
                      aria-valuetext={`${columnWidths[column]} px`}
                      onChange={(event) => {
                        const width = event.currentTarget.valueAsNumber;
                        setColumnWidths((current) => ({
                          ...current,
                          [column]: width,
                        }));
                      }}
                    />
                    <span aria-hidden="true">{columnWidths[column]} px</span>
                  </label>
                ))}
              </fieldset>
              <fieldset className="history-order-options">
                <legend>{t("Column order")}</legend>
                {columnOrder.map((column, index) => (
                  <div key={column}>
                    <span>{t(headerLabels[column])}</span>
                    <button
                      type="button"
                      disabled={index === 0}
                      aria-label={`${t("Move left")} ${t(headerLabels[column])}`}
                      onClick={() => moveColumn(column, -1)}
                    >
                      ←
                    </button>
                    <button
                      type="button"
                      disabled={index === columnOrder.length - 1}
                      aria-label={`${t("Move right")} ${t(headerLabels[column])}`}
                      onClick={() => moveColumn(column, 1)}
                    >
                      →
                    </button>
                  </div>
                ))}
              </fieldset>
              <button
                type="button"
                onClick={() => {
                  setColumns(readColumnVisibility(null));
                  setColumnWidths(readColumnWidths(null));
                  setColumnOrder(readColumnOrder(null));
                }}
              >
                {t("Reset columns")}
              </button>
            </div>
          </details>
          {maxOffset > 0 && (
            <label className="history-lane-control">
              <span>
                {t("Graph lanes")} {offset + 1}–{end} / {laneCount}
              </span>
              <input
                type="range"
                min={0}
                max={maxOffset}
                value={offset}
                aria-label={t("Graph lanes")}
                aria-valuetext={`${offset + 1}–${end} / ${laneCount}`}
                onChange={(event) =>
                  setLaneOffset(event.currentTarget.valueAsNumber)
                }
              />
            </label>
          )}
          {result && (
            <span>
              {formatNumber(result.commits.length, locale)}
              {result.truncated && "+"} {t("commits")}
            </span>
          )}
        </div>
      </div>
      {result && (
        <form
          className="history-search"
          role="search"
          aria-label={t("Find loaded commits")}
          onSubmit={(event) => {
            event.preventDefault();
            jumpMatch(1);
          }}
        >
          <Search size={14} aria-hidden="true" />
          <input
            type="search"
            aria-label={t("Find loaded commits")}
            placeholder={t("Find message, author, SHA or ref")}
            value={query}
            onChange={(event) => setQuery(event.currentTarget.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && event.shiftKey) {
                event.preventDefault();
                jumpMatch(-1);
              }
            }}
          />
          {query.trim() && (
            <span role="status" className="history-search-count">
              {matches.length
                ? `${currentMatch < 0 ? "–" : formatNumber(currentMatch + 1, locale)} / ${formatNumber(matches.length, locale)}`
                : t("No loaded matches")}
            </span>
          )}
          <button
            type="button"
            aria-label={t("Previous match")}
            disabled={!matches.length}
            onClick={() => jumpMatch(-1)}
          >
            <ChevronUp size={16} />
          </button>
          <button
            type="submit"
            aria-label={t("Next match")}
            disabled={!matches.length}
          >
            <ChevronDown size={16} />
          </button>
        </form>
      )}
      {refJump && result && !commitIndexes.has(refJump.oid) && (
        <div className="history-status" role="status">
          {t("The ref target is outside the loaded history.")}{" "}
          {result.nextOid &&
            result.commits.length < result.viewLimit &&
            !error && (
              <button
                type="button"
                disabled={loadingPage}
                onClick={() => void loadOlder()}
              >
                {loadingPage
                  ? t("Loading older commits…")
                  : t("Load older commits")}
              </button>
            )}
          <button type="button" onClick={clearRefJump}>
            {t("Dismiss")}
          </button>
        </div>
      )}
      {error && (
        <p className="history-status" role="alert">
          {error}{" "}
          <button
            onClick={() => {
              setError("");
              setAttempt((value) => value + 1);
            }}
          >
            {result ? t("Reload history") : t("Retry")}
          </button>
        </p>
      )}
      {!error && !result && (
        <p className="history-status" role="status">
          {t("Loading history…")}
        </p>
      )}
      {result && (
        <>
          {selected &&
            inspectorContainer &&
            createPortal(
              <section
                className="history-inspector"
                aria-label={t("Selected commit")}
              >
                <div className="history-inspector-heading">
                  <strong>{t("Selected commit")}</strong>
                  <button
                    type="button"
                    className="icon-button"
                    aria-label={t("Close commit details")}
                    onClick={() => {
                      closePatch(false);
                      setSelectedOid(null);
                      showWorkingDirectory();
                      focusRow(selected.oid);
                    }}
                  >
                    <X size={16} />
                  </button>
                </div>
                <h2 className="commit-subject">
                  {selected.message.trim().split("\n")[0] ||
                    t("No commit message")}
                </h2>
                <p className="subtle">
                  {selected.author} ·{" "}
                  {formatDate(selected.authoredAt, locale, dateMode)}
                </p>
                <div className="commit-sha-row">
                  <code title={selected.oid}>{selected.oid}</code>
                  <button
                    type="button"
                    onClick={() => void copyCommit(selected.oid)}
                  >
                    {t("Copy SHA")}
                  </button>
                </div>
                {copyStatus?.oid === selected.oid && (
                  <p className="subtle" role="status">
                    {copyStatus.copied
                      ? t("SHA copied")
                      : t("Clipboard unavailable")}
                  </p>
                )}
                <ChangedPaths
                  key={`${selected.oid}:${pinnedBase ?? ""}`}
                  repoId={repoId}
                  commit={selected}
                  pinned={pinnedBase === selected.oid ? null : pinnedBase}
                  selectedFile={patch?.index ?? null}
                  openFile={(file, source) =>
                    setOpenPatch({
                      ...file,
                      source,
                      target: selected.oid,
                      pinned: pinnedBase,
                    })
                  }
                  clearFile={() => closePatch(false)}
                />
                <button
                  type="button"
                  disabled={snapshot.bare}
                  onClick={() => createBranchAt(selected.oid)}
                >
                  {t("Create branch here")}
                </button>
                <details className="commit-inspector-metadata">
                  <summary>{t("Commit metadata")}</summary>
                  {closest && (
                    <p>
                      {closest.distance === 0
                        ? t("References")
                        : t("Closest refs in loaded history")}
                      : {closest.names.join(" · ")}
                    </p>
                  )}
                  <p>
                    {t("Author")}: {selected.author} ·{" "}
                    {formatDate(selected.authoredAt, locale, dateMode)}
                  </p>
                  <p>
                    {t("Committer")}: {selected.committer} ·{" "}
                    {formatDate(selected.committedAt, locale, dateMode)}
                  </p>
                  <div className="history-parents">
                    <button
                      type="button"
                      onClick={() => {
                        closePatch(false);
                        setPinnedBase(selected.oid);
                      }}
                    >
                      {t("Pin as comparison base")}
                    </button>
                    {pinnedBase && (
                      <>
                        <code>
                          {t("Pinned base")} · {pinnedBase.slice(0, 10)}
                        </code>
                        <button
                          type="button"
                          onClick={() => {
                            closePatch(false);
                            setPinnedBase(null);
                          }}
                        >
                          {t("Clear comparison base")}
                        </button>
                      </>
                    )}
                  </div>
                  <p className="commit-message">
                    {selected.message
                      .trim()
                      .split("\n")
                      .slice(1)
                      .join("\n")
                      .trim()}
                  </p>
                  {selected.parents.length > 0 && (
                    <div className="history-parents">
                      <span>{t("Parents")}</span>
                      {selected.parents.map((parent, index) =>
                        commitIndexes.has(parent) ? (
                          <button
                            key={`${parent}-${index}`}
                            type="button"
                            title={parent}
                            onClick={() => {
                              setSelectedOid(parent);
                              focusRow(parent);
                            }}
                          >
                            <code>{parent.slice(0, 10)}</code>
                          </button>
                        ) : (
                          <code key={`${parent}-${index}`} title={parent}>
                            {parent.slice(0, 10)}
                          </code>
                        ),
                      )}
                    </div>
                  )}
                </details>
              </section>,
              inspectorContainer,
            )}
          <div
            ref={scroller}
            onScroll={(event) => measure(event.currentTarget)}
            className="history-scroll"
            style={
              {
                "--history-saved-refs": `${columnWidths.refs}px`,
                "--history-saved-author": `${columnWidths.author}px`,
                "--history-saved-date": `${columnWidths.date}px`,
                "--history-saved-sha": `${columnWidths.sha}px`,
                "--history-message-width": `${columnWidths.message}px`,
                "--history-lane-width": `${width}px`,
                "--history-row-height": `${rowHeight}px`,
              } as CSSProperties
            }
          >
            <table
              className="history-table"
              data-refs={columns.refs}
              data-author={columns.author}
              data-date={columns.date}
              data-sha={columns.sha}
              aria-rowcount={1 + Number(hasWip) + result.commits.length}
            >
              <colgroup>
                {columnOrder.map((column) => (
                  <col
                    key={column}
                    data-history-column={column}
                    className={columnClasses[column]}
                  />
                ))}
              </colgroup>
              <thead>
                <tr>
                  {columnOrder.map((column) => (
                    <th key={column} scope="col" data-history-column={column}>
                      {t(headerLabels[column])}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {hasWip && (
                  <tr
                    className="history-wip"
                    data-selected={!selected}
                    onClick={() => {
                      setSelectedOid(null);
                      setOpenPatch(null);
                      closeWorkingPatch();
                      showWorkingDirectory();
                    }}
                  >
                    {orderedCells({
                      refs: <td>{snapshot.branch}</td>,
                      graph: (
                        <td>
                          <span
                            className="history-wip-node"
                            aria-hidden="true"
                          />
                        </td>
                      ),
                      message: (
                        <td
                          title={`${formatNumber(snapshot.files.length, locale)}${t(" changed")}`}
                        >
                          <button
                            type="button"
                            className="history-subject"
                            aria-pressed={!selected}
                            onKeyDown={(event) => {
                              if (
                                event.key === "ArrowDown" &&
                                result.commits[0]
                              ) {
                                event.preventDefault();
                                focusRow(result.commits[0].oid);
                              }
                            }}
                          >
                            {t("Working directory")}{" "}
                            <span>
                              · {formatNumber(snapshot.files.length, locale)}
                              {t(" changed")}
                            </span>
                          </button>
                        </td>
                      ),
                    })}
                  </tr>
                )}
                {rowWindow.start > 0 && spacer(rowWindow.start * rowHeight)}
                {result.commits
                  .slice(rowWindow.start, rowWindow.end)
                  .map((commit, visibleIndex) => {
                    const index = rowWindow.start + visibleIndex;
                    const row = lanes[index];
                    const refs = (labels.get(commit.oid) ?? []).filter(
                      ({ id }) => visibleLabelIds.has(id),
                    );
                    const graphLabels = graphRefLabels(refs);
                    const avatar = graphAvatar(commit.author);
                    const head = snapshot.head === commit.oid;
                    const subject =
                      commit.message.trim().split("\n")[0] ||
                      t("No commit message");
                    const date = formatDate(
                      commit.authoredAt,
                      locale,
                      dateMode,
                    );
                    return (
                      <tr
                        key={commit.oid}
                        onContextMenu={(event) => {
                          event.preventDefault();
                          const source =
                            event.currentTarget.querySelector<HTMLElement>(
                              ".history-subject",
                            ) ?? event.currentTarget;
                          const rect = source.getBoundingClientRect();
                          setContext({
                            oid: commit.oid,
                            source,
                            x: event.clientX || rect.left,
                            y: event.clientY || rect.bottom,
                          });
                        }}
                        aria-rowindex={index + 2 + Number(hasWip)}
                        data-matched={matchingIds.has(commit.oid)}
                        data-selected={selected?.oid === commit.oid}
                      >
                        {orderedCells({
                          refs: (
                            <td>
                              <div
                                className="history-refs"
                                title={[
                                  ...(head ? ["HEAD"] : []),
                                  ...refs.map((ref) => ref.displayName),
                                ].join(", ")}
                              >
                                {head && !refs.some((ref) => ref.current) && (
                                  <span className="history-ref history-head">
                                    HEAD
                                  </span>
                                )}
                                {graphLabels
                                  .slice(0, 2)
                                  .map(({ reference: ref, pairedRemotes }) => {
                                    const Icon = refIcons[ref.kind];
                                    return (
                                      <span
                                        key={ref.id}
                                        className="history-ref"
                                        data-kind={
                                          pairedRemotes.length
                                            ? "local-remote"
                                            : ref.kind
                                        }
                                        data-current={ref.current || undefined}
                                        data-active={
                                          selected?.oid === commit.oid ||
                                          undefined
                                        }
                                        style={
                                          {
                                            "--ref-color": laneColor(row.lane),
                                          } as CSSProperties
                                        }
                                        title={
                                          ref.kind === "tag"
                                            ? undefined
                                            : `${pairedRemotes.length ? `${t("Local branches")}: ${ref.displayName}; ${t("Remotes")}: ${pairedRemotes.map((remote) => remote.displayName).join(", ")}` : `${ref.kind === "local" ? t("Local branches") : ref.kind === "remote" ? t("Remotes") : t("Stashes")}: ${ref.displayName}`}${ref.current ? " · HEAD" : ""}`
                                        }
                                        aria-describedby={tagHover.describedBy(
                                          ref,
                                        )}
                                        onMouseEnter={(event) =>
                                          tagHover.show(
                                            ref,
                                            event.currentTarget,
                                          )
                                        }
                                        onMouseLeave={tagHover.leave}
                                        onFocus={(event) =>
                                          tagHover.show(
                                            ref,
                                            event.currentTarget,
                                          )
                                        }
                                        onBlur={tagHover.hide}
                                        onKeyDown={(event) => {
                                          if (event.key === "Escape")
                                            tagHover.hide();
                                          if (
                                            ref.kind === "tag" &&
                                            (event.key === "Enter" ||
                                              event.key === " ")
                                          ) {
                                            event.preventDefault();
                                            event.stopPropagation();
                                            tagHover.hide();
                                            inspectTag(ref);
                                          }
                                        }}
                                        role={
                                          ref.kind === "tag"
                                            ? "button"
                                            : undefined
                                        }
                                        tabIndex={0}
                                        onContextMenu={(event) => {
                                          event.preventDefault();
                                          event.stopPropagation();
                                          tagHover.hide();
                                          const source = event.currentTarget;
                                          const rect =
                                            source.getBoundingClientRect();
                                          setContext({
                                            oid: commit.oid,
                                            referenceId: ref.id,
                                            source,
                                            x: event.clientX || rect.left,
                                            y: event.clientY || rect.bottom,
                                          });
                                        }}
                                      >
                                        {ref.current && (
                                          <Check size={12} aria-label="HEAD" />
                                        )}
                                        <span>{ref.displayName}</span>
                                        {pairedRemotes.length ? (
                                          <>
                                            <Monitor
                                              size={13}
                                              aria-hidden="true"
                                            />
                                            {pairedRemotes.map((remote) => (
                                              <Cloud
                                                key={remote.id}
                                                size={13}
                                                aria-hidden="true"
                                              />
                                            ))}
                                          </>
                                        ) : (
                                          <Icon size={13} aria-hidden="true" />
                                        )}
                                      </span>
                                    );
                                  })}
                                {graphLabels.length > 2 && (
                                  <span className="history-extra-refs">
                                    +{graphLabels.length - 2}
                                  </span>
                                )}
                              </div>
                            </td>
                          ),
                          graph: (
                            <td className="history-lane">
                              <svg
                                aria-hidden="true"
                                width={width}
                                height="100%"
                                viewBox={`${x} 0 ${width} 32`}
                                preserveAspectRatio="none"
                              >
                                {row.through
                                  .filter(
                                    (lane) => lane >= offset && lane < end,
                                  )
                                  .map((lane) => (
                                    <path
                                      key={lane}
                                      stroke={laneColor(lane)}
                                      d={`M ${laneX(lane)} 0 V 32`}
                                    />
                                  ))}
                                {row.fromAbove && (
                                  <path
                                    stroke={laneColor(row.lane)}
                                    d={`M ${laneX(row.lane)} 0 V 16`}
                                  />
                                )}
                                {row.edges.map((lane, edge) => (
                                  <path
                                    key={edge}
                                    stroke={laneColor(lane)}
                                    d={`M ${laneX(row.lane)} 16 C ${laneX(row.lane)} 26 ${laneX(lane)} 22 ${laneX(lane)} 32`}
                                  />
                                ))}
                                {row.lane >= offset && row.lane < end && (
                                  <g
                                    className="history-avatar"
                                    style={
                                      {
                                        "--avatar-hue": avatar.hue,
                                      } as CSSProperties
                                    }
                                  >
                                    <title>{`${commit.author} · ${commit.oid}`}</title>
                                    <circle
                                      cx={laneX(row.lane)}
                                      cy="16"
                                      r={head ? 11 : 10}
                                    />
                                    <text
                                      x={laneX(row.lane)}
                                      y="16"
                                      textAnchor="middle"
                                      dominantBaseline="central"
                                    >
                                      {avatar.initials}
                                    </text>
                                  </g>
                                )}
                              </svg>
                            </td>
                          ),
                          message: (
                            <td>
                              <button
                                type="button"
                                className="history-subject"
                                title={subject}
                                aria-pressed={selected?.oid === commit.oid}
                                tabIndex={tabIndex === index ? 0 : -1}
                                ref={(element) => {
                                  if (element)
                                    rows.current.set(commit.oid, element);
                                  else rows.current.delete(commit.oid);
                                }}
                                onClick={() =>
                                  setSelectedOid((oid) =>
                                    oid === commit.oid ? null : commit.oid,
                                  )
                                }
                                onKeyDown={(event) => {
                                  if (
                                    event.key !== "ArrowDown" &&
                                    event.key !== "ArrowUp"
                                  )
                                    return;
                                  if (
                                    event.key === "ArrowUp" &&
                                    index === 0 &&
                                    hasWip
                                  ) {
                                    event.preventDefault();
                                    event.currentTarget
                                      .closest("table")
                                      ?.querySelector<HTMLButtonElement>(
                                        ".history-wip button",
                                      )
                                      ?.focus();
                                    return;
                                  }
                                  const next =
                                    result.commits[
                                      index +
                                        (event.key === "ArrowDown" ? 1 : -1)
                                    ];
                                  if (next) {
                                    event.preventDefault();
                                    focusRow(next.oid);
                                  }
                                }}
                              >
                                {subject}
                              </button>
                            </td>
                          ),
                          author: (
                            <td className="history-meta" title={commit.author}>
                              {commit.author}
                            </td>
                          ),
                          date: (
                            <td className="history-meta" title={date}>
                              {date}
                            </td>
                          ),
                          sha: (
                            <td className="history-meta">
                              <code title={commit.oid}>
                                {commit.oid.slice(0, 8)}
                              </code>
                            </td>
                          ),
                        })}{" "}
                      </tr>
                    );
                  })}
                {rowWindow.end < result.commits.length &&
                  spacer((result.commits.length - rowWindow.end) * rowHeight)}
              </tbody>
            </table>
          </div>
          {result.commits.length === 0 && (
            <p className="history-status">{t("No commits yet.")}</p>
          )}
          {result.truncated && (
            <div className="history-status history-pagination">
              {result.commits.length >= result.viewLimit ? (
                <span>
                  {t("History view limit reached.")}{" "}
                  {formatNumber(result.viewLimit, locale)} {t("commits")}
                </span>
              ) : (
                <button
                  type="button"
                  disabled={loadingPage || !!error}
                  onClick={() => void loadOlder()}
                >
                  {loadingPage
                    ? t("Loading older commits…")
                    : t("Load older commits")}
                </button>
              )}
            </div>
          )}
        </>
      )}
      {patch && (
        <PatchWorkspace
          key={JSON.stringify([patch.target, patch.base, patch.index])}
          repoId={repoId}
          source={{
            kind: "commit",
            target: patch.target,
            base: patch.base,
            fileIndex: patch.index,
          }}
          path={patch.path}
          close={() => closePatch()}
        />
      )}
      {workingPatch && !patch && (
        <PatchWorkspace
          key={`working:${repoId}:${workingPatch.pathId}`}
          repoId={repoId}
          canChangeIndex={canChangeWorkingIndex}
          changed={workingPatchChanged}
          source={{
            kind: "working",
            handle: workingPatch.handle,
            pathId: workingPatch.pathId,
            unavailable: workingPatch.unavailable,
            staged: workingPatch.staged,
            untracked: workingPatch.untracked,
          }}
          path={workingPatch.path}
          close={closeWorkingPatch}
        />
      )}
      {context && (
        <GraphContextMenu
          target={context}
          close={closeContext}
          label={contextRef?.displayName ?? context.oid.slice(0, 10)}
          actions={
            contextRef?.kind === "local"
              ? [
                  {
                    label: t("Switch branch"),
                    disabled:
                      snapshot.bare ||
                      contextRef.current ||
                      contextRef.checkedOut,
                    run: () => switchBranch(contextRef),
                  },
                  {
                    label: t("Push branch"),
                    disabled: snapshot.bare || !contextRef.upstream,
                    run: () => pushBranch(contextRef),
                  },
                  {
                    label: t("Rename branch"),
                    disabled:
                      snapshot.bare ||
                      (contextRef.checkedOut && !contextRef.current),
                    run: () => renameBranch(contextRef),
                  },
                  {
                    label: t(
                      contextRef.upstream ? "Change upstream" : "Set upstream",
                    ),
                    disabled: snapshot.bare,
                    run: () => manageUpstream(contextRef),
                  },
                  {
                    label: t("Delete branch"),
                    disabled:
                      snapshot.bare ||
                      contextRef.current ||
                      contextRef.checkedOut,
                    run: () => deleteBranch(contextRef),
                  },
                ]
              : [
                  ...(contextRef?.kind === "tag"
                    ? [
                        ...(contextRef.objectType === "commit"
                          ? [
                              {
                                label: t("Move local tag"),
                                disabled:
                                  snapshot.bare || !!contextRef.symbolicTarget,
                                run: () => moveTag(contextRef),
                              },
                              {
                                label: t("Annotate tag"),
                                disabled:
                                  snapshot.bare || !!contextRef.symbolicTarget,
                                run: () => annotateTag(contextRef),
                              },
                            ]
                          : []),
                        {
                          label: t("Tag details"),
                          disabled: !!contextRef.symbolicTarget,
                          run: () => inspectTag(contextRef),
                        },
                        {
                          label: t("Push tag"),
                          disabled:
                            snapshot.bare || !!contextRef.symbolicTarget,
                          run: () => pushTag(contextRef),
                        },
                        {
                          label: t("Delete remote tag"),
                          disabled:
                            snapshot.bare || !!contextRef.symbolicTarget,
                          run: () => deleteRemoteTag(contextRef),
                        },
                        {
                          label: t("Delete local tag"),
                          disabled:
                            snapshot.bare ||
                            !!contextRef.symbolicTarget ||
                            contextRef.current,
                          run: () => deleteLocalTag(contextRef),
                        },
                      ]
                    : []),
                  ...(contextRef?.kind === "remote"
                    ? [
                        {
                          label: t("Delete remote branch"),
                          disabled:
                            snapshot.bare || !!contextRef.symbolicTarget,
                          run: () => deleteRemoteBranch(contextRef),
                        },
                      ]
                    : []),
                  {
                    label: t("Copy SHA"),
                    run: () => void copyCommit(context.oid),
                  },
                  {
                    label: t(
                      contextRef?.kind === "tag"
                        ? "Checkout this tag"
                        : "Checkout this commit",
                    ),
                    disabled: snapshot.bare || !!contextRef?.symbolicTarget,
                    run: () =>
                      contextRef?.kind === "tag"
                        ? checkoutTag(contextRef)
                        : checkoutCommit(context.oid),
                  },
                  {
                    label: t("Create tag here"),
                    disabled: snapshot.bare,
                    run: () => createTagAt(context.oid),
                  },
                  {
                    label: t("Create branch here"),
                    disabled: snapshot.bare || !!contextRef?.symbolicTarget,
                    run: () =>
                      contextRef?.kind === "tag"
                        ? createBranchFromTag(contextRef)
                        : createBranchAt(context.oid),
                  },
                ]
          }
        />
      )}
      {tagHover.tooltip}
    </section>
  );
}
