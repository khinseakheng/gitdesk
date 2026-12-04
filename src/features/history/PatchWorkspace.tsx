import { ArrowLeft, ChevronUp, ChevronDown } from "lucide-react";
import { createPortal } from "react-dom";
import {
  Fragment,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { api, errorMessage, type RepoId } from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
import { patchContentChanged } from "./viewState";
import {
  patchLines,
  selectablePatchLines,
  splitPatch,
  type PatchLine,
} from "./patch";

function Line({
  line,
  side,
  selectable = false,
  selected = false,
  disabled = false,
  toggle,
}: {
  line: PatchLine | undefined;
  side?: "old" | "new";
  selectable?: boolean;
  selected?: boolean;
  disabled?: boolean;
  toggle?: (line: PatchLine) => void;
}) {
  return (
    <div
      className="patch-line"
      data-kind={line?.kind}
      data-line-selected={selected || undefined}
      data-patch-hunk={
        line?.kind === "meta" && line.text.startsWith("@@ ") ? "" : undefined
      }
    >
      {selectable && (
        <span className="patch-line-selection">
          {line?.changeIndex !== undefined && line.hunkIndex !== undefined && (
            <input
              type="checkbox"
              checked={selected}
              disabled={disabled}
              aria-label={`${t("Select changed line")} ${line.kind === "add" ? "+" : "−"}${line.newLine ?? line.oldLine}`}
              title={
                disabled
                  ? t("Clear the selection before choosing another change.")
                  : undefined
              }
              onChange={() => toggle?.(line)}
            />
          )}
        </span>
      )}
      {side !== "new" && <span className="patch-number">{line?.oldLine}</span>}
      {side !== "old" && <span className="patch-number">{line?.newLine}</span>}
      <code>
        {line
          ? line.kind === "add"
            ? "+"
            : line.kind === "remove"
              ? "−"
              : " "
          : " "}
      </code>
      <code>{line?.text || " "}</code>
    </div>
  );
}

interface HunkReviewData {
  rename_from?: string | null;
  id: string;
  patch: string;
  staged: boolean;
  sourceKey: string;
  lineCount: number | null;
}

interface LineSelection {
  context: string;
  hunkIndex: number;
  lines: Set<number>;
}

function HunkReview({
  review,
  path,
  busy,
  stale,
  cancel,
  apply,
}: {
  review: HunkReviewData;
  path: string;
  busy: boolean;
  stale: boolean;
  cancel: () => void;
  apply: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const element = dialog.current!;
    element.showModal();
    return () => {
      element.close();
      if (previous?.isConnected) previous.focus({ preventScroll: true });
    };
  }, []);
  return createPortal(
    <dialog
      ref={dialog}
      className="hunk-review"
      aria-labelledby="hunk-review-title"
      aria-busy={busy}
      onKeyDown={(event) => {
        if (event.key === "Escape") event.stopPropagation();
      }}
      onCancel={(event) => {
        event.preventDefault();
        event.stopPropagation();
        if (!busy) cancel();
      }}
    >
      <div className="dialog-title">
        <h2 id="hunk-review-title">
          {review.lineCount === null
            ? t("Review hunk")
            : t("Review selected lines")}
        </h2>
      </div>
      <div className="hunk-review-content">
        <p className="hunk-review-path">{path}</p>
        <p>
          {review.lineCount !== null
            ? review.staged
              ? t(
                  "Unstaging reverses this selected-line patch in the index. Working files remain unchanged.",
                )
              : t(
                  "Stage only the selected lines in the index. Working files remain unchanged.",
                )
            : review.staged
              ? t(
                  "Unstaging reverses this patch in the index. Working files remain unchanged.",
                )
              : t(
                  "Stage only this hunk in the index. Working files remain unchanged.",
                )}
        </p>
        {review.rename_from && (
          <p role="note">
            {t(
              "This also unstages the rename in the index. Working files stay at their current paths.",
            )}{" "}
            <code>
              {path} → {review.rename_from}
            </code>
          </p>
        )}
        <pre className="hunk-review-patch" tabIndex={0}>
          {review.patch}
        </pre>
        {stale && (
          <p role="alert">
            {t("File status changed. Select a change and review it again.")}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" disabled={busy} onClick={cancel}>
            {t("Cancel")}
          </button>
          <button
            type="button"
            className="primary"
            disabled={busy || stale}
            onClick={apply}
          >
            {review.lineCount === null
              ? busy
                ? t("Applying hunk…")
                : t("Apply hunk")
              : busy
                ? t("Applying selected lines…")
                : t("Apply selected lines")}
          </button>
        </div>
      </div>
    </dialog>,
    document.body,
  );
}

type PatchSource =
  | { kind: "commit"; target: string; base: string | null; fileIndex: number }
  | {
      kind: "working";
      handle: string | null;
      pathId: string;
      unavailable: "clean" | "conflict" | null;
      staged: boolean;
      untracked: boolean;
    };

export function PatchWorkspace({
  repoId,
  source,
  path,
  close,
  changed,
  canChangeIndex = false,
}: {
  repoId: RepoId;
  source: PatchSource;
  path: string;
  close: () => void;
  changed?: () => Promise<void>;
  canChangeIndex?: boolean;
}) {
  const target = source.kind === "commit" ? source.target : null;
  const base = source.kind === "commit" ? source.base : null;
  const fileIndex = source.kind === "commit" ? source.fileIndex : 0;
  const handle = source.kind === "working" ? source.handle : "";
  const pathId = source.kind === "working" ? source.pathId : "";
  const staged = source.kind === "working" && source.staged;
  const unavailable = source.kind === "working" ? source.unavailable : null;
  const content = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const [filesOpen, setFilesOpen] = useState(false);
  const [currentHunk, setCurrentHunk] = useState(-1);
  const [mode, setMode] = useState<"unified" | "split">("unified");
  const [wrap, setWrap] = useState(false);
  const [ignoreWhitespace, setIgnoreWhitespace] = useState(false);
  const [patchRefresh, setPatchRefresh] = useState(0);
  const [patchRevision, setPatchRevision] = useState(0);
  const [lineSelection, setLineSelection] = useState<LineSelection | null>(
    null,
  );
  const [hunkReview, setHunkReview] = useState<HunkReviewData | null>(null);
  const [hunkBusy, setHunkBusy] = useState<"prepare" | "apply" | null>(null);
  const [hunkFeedback, setHunkFeedback] = useState<{
    error: boolean;
    message: string;
  } | null>(null);
  const pendingHunk = useRef<{ repoId: RepoId; id: string } | null>(null);
  const lastPatch = useRef<string | null>(null);
  const mounted = useRef(true);
  const lineContext = JSON.stringify([
    repoId,
    pathId,
    staged,
    ignoreWhitespace,
    patchRefresh,
    patchRevision,
  ]);
  const activeLineSelection =
    lineSelection?.context === lineContext ? lineSelection : null;
  const selectedLineIds = activeLineSelection
    ? [...activeLineSelection.lines].sort((a, b) => a - b)
    : [];
  const sourceKey = JSON.stringify([
    lineContext,
    currentHunk,
    activeLineSelection?.hunkIndex ?? null,
    selectedLineIds,
  ]);
  useEffect(() => {
    setLineSelection(null);
  }, [repoId, pathId, staged, ignoreWhitespace, patchRefresh]);
  const liveSourceKey = useRef(sourceKey);
  liveSourceKey.current = sourceKey;
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      const pending = pendingHunk.current;
      if (pending)
        void api.cancelHunk(pending.repoId, pending.id).catch(() => {});
    };
  }, []);
  const requestKey = JSON.stringify([
    repoId,
    target,
    base,
    fileIndex,
    handle,
    staged,
    ignoreWhitespace,
    patchRefresh,
  ]);
  const [result, setResult] = useState<
    | { patch: string; requestKey: string }
    | { error: string; requestKey: string }
    | null
  >(null);
  const patchIsCurrent = result?.requestKey === requestKey;
  const displayKey = JSON.stringify([
    repoId,
    target,
    base,
    fileIndex,
    pathId,
    staged,
    ignoreWhitespace,
    patchRefresh,
  ]);
  const lastDisplayKey = useRef(displayKey);
  const backgroundRefresh = !!result && lastDisplayKey.current === displayKey;
  useEffect(() => {
    back.current?.focus({ preventScroll: true });
  }, []);
  useEffect(() => {
    let active = true;
    const request = target
      ? api.commitFileDiff(repoId, target, base, fileIndex, ignoreWhitespace)
      : handle
        ? api.workingFileDiff(repoId, handle, staged, ignoreWhitespace)
        : Promise.resolve("");
    request.then(
      (patch) => {
        if (active) {
          const contentChanged = patchContentChanged(lastPatch.current, patch);
          lastPatch.current = patch;
          lastDisplayKey.current = displayKey;
          setResult({ patch, requestKey });
          if (contentChanged) {
            setCurrentHunk(-1);
            setLineSelection(null);
            setPatchRevision((value) => value + 1);
          }
        }
      },
      (error) => {
        if (active) {
          lastPatch.current = null;
          setResult({ error: errorMessage(error), requestKey });
          setLineSelection(null);
          setPatchRevision((value) => value + 1);
        }
      },
    );
    return () => {
      active = false;
    };
  }, [
    repoId,
    target,
    base,
    fileIndex,
    handle,
    staged,
    ignoreWhitespace,
    patchRefresh,
    requestKey,
    displayKey,
  ]);
  const patch = result && "patch" in result ? result.patch : "";
  const lines = useMemo(
    () =>
      patch
        ? selectablePatchLines(patchLines(patch)).filter(
            ({ kind, text }) =>
              kind !== "meta" ||
              !/^(diff --git |index |--- |\+\+\+ )/.test(text),
          )
        : [],
    [patch],
  );
  const hunkCount = lines.filter(
    ({ kind, text }) => kind === "meta" && text.startsWith("@@ "),
  ).length;
  async function prepareHunk(selectedLines?: number[]) {
    if (
      hunkBusy ||
      !handle ||
      source.kind !== "working" ||
      !canChangeIndex ||
      !patchIsCurrent ||
      ignoreWhitespace ||
      currentHunk < 0 ||
      currentHunk >= hunkCount ||
      (selectedLines !== undefined &&
        (!selectedLines.length ||
          activeLineSelection?.hunkIndex !== currentHunk))
    )
      return;
    setHunkBusy("prepare");
    setHunkFeedback(null);
    const reviewedSource = sourceKey;
    try {
      const next =
        selectedLines === undefined
          ? await api.prepareHunk(repoId, handle, staged, currentHunk)
          : await api.prepareLines(
              repoId,
              handle,
              staged,
              currentHunk,
              selectedLines,
            );
      if (!mounted.current || liveSourceKey.current !== reviewedSource) {
        void api.cancelHunk(repoId, next.id).catch(() => {});
        if (mounted.current)
          setHunkFeedback({
            error: true,
            message: t(
              "File status changed. Select a change and review it again.",
            ),
          });
        return;
      }
      pendingHunk.current = { repoId, id: next.id };
      setHunkReview({
        ...next,
        staged,
        sourceKey: reviewedSource,
        lineCount: selectedLines?.length ?? null,
      });
    } catch (failure) {
      if (mounted.current)
        setHunkFeedback({ error: true, message: errorMessage(failure) });
    } finally {
      if (mounted.current) setHunkBusy(null);
    }
  }
  function cancelHunk() {
    if (hunkBusy || !hunkReview) return;
    const pending = pendingHunk.current;
    pendingHunk.current = null;
    setHunkReview(null);
    if (pending)
      void api.cancelHunk(pending.repoId, pending.id).catch((failure) => {
        if (mounted.current)
          setHunkFeedback({ error: true, message: errorMessage(failure) });
      });
  }
  async function applyHunk() {
    if (
      hunkBusy ||
      !hunkReview ||
      hunkReview.sourceKey !== sourceKey ||
      ignoreWhitespace ||
      !patchIsCurrent ||
      !canChangeIndex
    )
      return;
    const reviewed = hunkReview;
    setHunkBusy("apply");
    setHunkFeedback(null);
    try {
      await api.applyHunk(repoId, reviewed.id);
      if (mounted.current)
        setHunkFeedback({
          error: false,
          message:
            reviewed.lineCount !== null
              ? reviewed.staged
                ? t("Selected lines unstaged.")
                : t("Selected lines staged.")
              : reviewed.staged
                ? t("Hunk unstaged.")
                : t("Hunk staged."),
        });
    } catch (failure) {
      if (mounted.current)
        setHunkFeedback({ error: true, message: errorMessage(failure) });
    } finally {
      pendingHunk.current = null;
      if (mounted.current) {
        setHunkReview(null);
        setLineSelection(null);
        try {
          await changed?.();
        } catch (failure) {
          if (mounted.current)
            setHunkFeedback({ error: true, message: errorMessage(failure) });
        }
        if (mounted.current) {
          setPatchRefresh((value) => value + 1);
          setHunkBusy(null);
          content.current?.focus({ preventScroll: true });
        }
      }
    }
  }
  const canSelectLines =
    source.kind === "working" &&
    Boolean(handle) &&
    canChangeIndex &&
    !ignoreWhitespace;
  function toggleLine(line: PatchLine) {
    if (
      !canSelectLines ||
      !patchIsCurrent ||
      hunkBusy ||
      line.hunkIndex === undefined ||
      line.changeIndex === undefined
    )
      return;
    if (
      activeLineSelection &&
      activeLineSelection.lines.size &&
      activeLineSelection.hunkIndex !== line.hunkIndex
    )
      return;
    const selection = new Set(activeLineSelection?.lines ?? []);
    if (selection.has(line.changeIndex)) selection.delete(line.changeIndex);
    else selection.add(line.changeIndex);
    setLineSelection(
      selection.size
        ? { context: lineContext, hunkIndex: line.hunkIndex, lines: selection }
        : null,
    );
    setCurrentHunk(line.hunkIndex);
  }
  function renderLine(line: PatchLine | undefined, side?: "old" | "new") {
    const selected =
      line?.hunkIndex === activeLineSelection?.hunkIndex &&
      line?.changeIndex !== undefined &&
      activeLineSelection?.lines.has(line.changeIndex);
    const anotherHunk = Boolean(
      activeLineSelection?.lines.size &&
      line?.hunkIndex !== activeLineSelection.hunkIndex,
    );
    return (
      <Line
        line={line}
        side={side}
        selectable={canSelectLines}
        selected={Boolean(selected)}
        disabled={Boolean(hunkBusy) || !patchIsCurrent || anotherHunk}
        toggle={toggleLine}
      />
    );
  }
  function moveHunk(direction: -1 | 1) {
    const next =
      currentHunk < 0
        ? direction === 1
          ? 0
          : hunkCount - 1
        : currentHunk + direction;
    const hunk =
      content.current?.querySelectorAll<HTMLElement>("[data-patch-hunk]")[next];
    if (!hunk) return;
    hunk.scrollIntoView({ block: "start", inline: "nearest" });
    setCurrentHunk(next);
    if (activeLineSelection?.hunkIndex !== next) setLineSelection(null);
  }
  function changeMode(next: "unified" | "split") {
    setMode(next);
    setCurrentHunk(-1);
    setLineSelection(null);
    if (content.current) content.current.scrollTop = 0;
  }
  const split = useMemo(
    () => (mode === "split" ? splitPatch(lines) : []),
    [mode, lines],
  );
  const sideWidth = useMemo(() => {
    let longest = 0;
    for (const row of split) {
      for (const line of [row.left, row.right]) {
        if (line)
          longest = Math.max(
            longest,
            line.text.replaceAll("\t", "    ").length,
          );
      }
    }
    return Math.min(512, longest + 12);
  }, [split]);
  return (
    <section
      className="patch-workspace"
      data-files-open={filesOpen}
      aria-label={t("File diff")}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.stopPropagation();
          close();
        }
      }}
    >
      <div className="patch-workspace-heading">
        <button ref={back} type="button" onClick={close}>
          <ArrowLeft size={16} /> {t("Back to graph")}
        </button>
        <h2 title={path}>{path}</h2>
      </div>
      <div className="patch-toolbar">
        <button
          type="button"
          className="patch-files-toggle"
          aria-pressed={filesOpen}
          onClick={() => setFilesOpen((open) => !open)}
        >
          {t("Changed files")}
        </button>

        {target ? (
          <span>
            {t("Base")} <code>{base?.slice(0, 10) ?? t("Empty tree")}</code>
            {" → "}
            {t("Target")} <code>{target.slice(0, 10)}</code>
          </span>
        ) : (
          <span>
            {source.kind === "working" && source.untracked ? (
              <>
                {t("Empty tree")} → {t("Working directory")}
              </>
            ) : staged ? (
              t("HEAD → Index")
            ) : (
              t("Index → Working directory")
            )}
          </span>
        )}
        <div
          className="patch-layout-switch"
          role="group"
          aria-label={t("Diff layout")}
        >
          <button
            type="button"
            aria-pressed={mode === "unified"}
            onClick={() => changeMode("unified")}
          >
            {t("Unified")}
          </button>
          <button
            type="button"
            aria-pressed={mode === "split"}
            onClick={() => changeMode("split")}
          >
            {t("Split")}
          </button>
        </div>
        {hunkCount > 0 && (
          <div
            className="patch-navigation"
            role="group"
            aria-label={t("Changes")}
          >
            <button
              type="button"
              aria-label={t("Previous change")}
              disabled={currentHunk === 0}
              onClick={() => moveHunk(-1)}
            >
              <ChevronUp size={15} />
            </button>
            <span role="status">
              {currentHunk < 0 ? "–" : currentHunk + 1} / {hunkCount}
            </span>
            <button
              type="button"
              aria-label={t("Next change")}
              disabled={currentHunk === hunkCount - 1}
              onClick={() => moveHunk(1)}
            >
              <ChevronDown size={15} />
            </button>
          </div>
        )}
        <label
          title={t(
            "Ignore changes to spacing within a line. Line breaks remain significant.",
          )}
        >
          <input
            type="checkbox"
            checked={ignoreWhitespace}
            onChange={(event) => {
              setResult(null);
              setCurrentHunk(-1);
              if (content.current) content.current.scrollTop = 0;
              setIgnoreWhitespace(event.currentTarget.checked);
            }}
          />{" "}
          {t("Ignore whitespace")}
        </label>
        <label>
          <input
            type="checkbox"
            checked={wrap}
            onChange={(event) => setWrap(event.currentTarget.checked)}
          />{" "}
          {t("Wrap lines")}
        </label>
      </div>
      {source.kind === "working" && handle && hunkCount > 0 && (
        <div
          className="patch-hunk-action"
          data-has-selection={selectedLineIds.length > 0}
        >
          <button
            type="button"
            disabled={
              hunkBusy !== null ||
              !canChangeIndex ||
              !patchIsCurrent ||
              ignoreWhitespace ||
              currentHunk < 0 ||
              currentHunk >= hunkCount
            }
            title={
              !canChangeIndex
                ? t("Hunk staging is unavailable for this file.")
                : ignoreWhitespace
                  ? t("Show whitespace changes to stage a hunk.")
                  : currentHunk < 0
                    ? t("Select a change first.")
                    : undefined
            }
            onClick={() => void prepareHunk()}
          >
            {hunkBusy === "prepare"
              ? t("Preparing hunk review…")
              : staged
                ? t("Unstage hunk")
                : t("Stage hunk")}
          </button>
          <button
            className="patch-selected-action"
            hidden={!selectedLineIds.length}
            type="button"
            disabled={
              hunkBusy !== null ||
              !canChangeIndex ||
              !patchIsCurrent ||
              ignoreWhitespace ||
              !selectedLineIds.length
            }
            onClick={() => void prepareHunk(selectedLineIds)}
          >
            {staged ? t("Unstage selected lines") : t("Stage selected lines")}
            {selectedLineIds.length ? ` (${selectedLineIds.length})` : ""}
          </button>
          {selectedLineIds.length > 0 && (
            <button
              type="button"
              disabled={hunkBusy !== null}
              onClick={() => setLineSelection(null)}
            >
              {t("Clear line selection")}
            </button>
          )}
          {canSelectLines && !selectedLineIds.length && (
            <span className="subtle">
              {t("Select changed lines within one change.")}
            </span>
          )}
          {ignoreWhitespace && (
            <span className="subtle">
              {t("Show whitespace changes to stage a hunk.")}
            </span>
          )}
        </div>
      )}
      {hunkFeedback && (
        <p
          className="patch-hunk-feedback"
          role={hunkFeedback.error ? "alert" : "status"}
        >
          {hunkFeedback.message}
        </p>
      )}
      <div
        ref={content}
        className="patch-content"
        style={{ "--patch-side-width": `${sideWidth}ch` } as CSSProperties}
        data-wrap={wrap}
        tabIndex={0}
        role="region"
        aria-label={t("File changes")}
        aria-busy={!patchIsCurrent}
        data-patch-loading={!patchIsCurrent && !backgroundRefresh}
      >
        {result &&
          "patch" in result &&
          !patchIsCurrent &&
          !backgroundRefresh && (
            <div className="patch-refresh-notice" role="status">
              <span>{t("Loading file diff…")}</span>
            </div>
          )}
        {unavailable === "conflict" ? (
          <p role="status">
            {t(
              "Conflict preview is not supported. Review this file using system Git.",
            )}
          </p>
        ) : !result || (!patchIsCurrent && "error" in result) ? (
          <p role="status">{t("Loading file diff…")}</p>
        ) : "error" in result ? (
          <p role="alert">{result.error}</p>
        ) : !lines.length ? (
          <p>
            {ignoreWhitespace
              ? t("No text changes with whitespace ignored.")
              : t("No text changes to show.")}
          </p>
        ) : mode === "unified" ? (
          lines.map((line, index) => (
            <Fragment key={index}>{renderLine(line)}</Fragment>
          ))
        ) : (
          <>
            <div className="patch-sides patch-sides-heading">
              <span>{t("Before")}</span>
              <span>{t("After")}</span>
            </div>
            {split.map((row, index) =>
              row.meta ? (
                <Fragment key={index}>{renderLine(row.meta)}</Fragment>
              ) : (
                <div className="patch-sides" key={index}>
                  {renderLine(row.left, "old")}
                  {renderLine(row.right, "new")}
                </div>
              ),
            )}
          </>
        )}
      </div>
      {hunkReview && (
        <HunkReview
          review={hunkReview}
          path={path}
          busy={hunkBusy === "apply"}
          stale={
            hunkReview.sourceKey !== sourceKey ||
            !patchIsCurrent ||
            ignoreWhitespace ||
            !canChangeIndex
          }
          cancel={cancelHunk}
          apply={() => void applyHunk()}
        />
      )}
    </section>
  );
}
