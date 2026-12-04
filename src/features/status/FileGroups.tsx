import { Plus, Minus, CheckCircle2 } from "lucide-react";
import { useState } from "react";
import {
  api,
  errorMessage,
  type RepoId,
  type RepoSnapshot,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

import { groupFiles } from "./groups";

export function FileGroups({
  files,
  openDiff,
  active,
  repoId,
  trusted,
  filtersDisabled,
  changed,
}: {
  repoId: RepoId;
  trusted: boolean;
  filtersDisabled: boolean;
  changed: () => Promise<void>;
  files: RepoSnapshot["files"];
  openDiff: (
    file: RepoSnapshot["files"][number],
    staged: boolean,
    source: HTMLButtonElement,
  ) => void;
  active: { handle: string | null; staged: boolean } | null;
}) {
  const [query, setQuery] = useState("");
  const [selection, setSelection] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<{
    error: boolean;
    message: string;
  } | null>(null);
  const groups = groupFiles(files);
  const stageable = [...groups.unstaged, ...groups.untracked];
  const selectedFiles = (staged: boolean) =>
    (staged ? groups.staged : stageable).filter((file) =>
      selection.has(`${staged}:${file.handle}`),
    );
  async function mutate(entries: RepoSnapshot["files"], stage: boolean) {
    if (busy || !entries.length) return;
    setBusy(true);
    setFeedback(null);
    try {
      await api.changeIndex(
        repoId,
        entries.map((file) => file.handle),
        stage,
      );
      setSelection(new Set());
      setFeedback({
        error: false,
        message: stage ? t("Files staged.") : t("Files unstaged."),
      });
    } catch (error) {
      setFeedback({ error: true, message: errorMessage(error) });
    } finally {
      try {
        await changed();
      } catch (failure) {
        setFeedback({
          error: true,
          message: `${t("Status refresh failed:")} ${errorMessage(failure)}`,
        });
      } finally {
        setBusy(false);
      }
    }
  }
  function toggle(key: string) {
    setSelection((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }
  const search = query.trim().toLowerCase();
  return (
    <div
      className="working-files"
      data-clean={files.length === 0}
      aria-busy={busy}
    >
      {!trusted && (
        <p className="subtle">
          {t("Review repository trust to enable staging.")}
        </p>
      )}
      {filtersDisabled && (
        <p className="subtle">
          {t(
            "Content filters are configured. Stage files using trusted system Git.",
          )}
        </p>
      )}
      {groups.conflicts.length > 0 && (
        <p className="subtle">{t("Bulk staging excludes conflicted files.")}</p>
      )}
      {feedback && (
        <p role={feedback.error ? "alert" : "status"}>{feedback.message}</p>
      )}
      {busy && <p role="status">{t("Updating index…")}</p>}
      {files.length > 0 && (
        <label className="working-file-filter">
          <input
            aria-label={t("Filter changed files")}
            placeholder={t("Filter changed files")}
            type="search"
            value={query}
            onChange={(event) => setQuery(event.currentTarget.value)}
          />
        </label>
      )}
      {files.length === 0 && (
        <div className="working-clean-state" role="status">
          <CheckCircle2 size={25} aria-hidden="true" />
          <strong>{t("Working directory clean")}</strong>
          <p>
            {t("Your tracked and untracked files have no pending changes.")}
          </p>
        </div>
      )}
      {(
        [
          [t("Staged"), groups.staged, "index", true],
          [t("Unstaged"), stageable, "worktree", false],
          [t("Conflicts"), groups.conflicts, "index", null],
        ] as const
      ).map(([label, entries, field, staged]) => {
        if (!files.length || (staged === null && !entries.length)) return null;
        const chosen = staged === null ? [] : selectedFiles(staged);
        const actionEntries = chosen.length ? chosen : entries;
        const matches = entries.filter((file) =>
          file.displayPath.toLowerCase().includes(search),
        );
        return (
          <section className="file-group" key={label}>
            <div className="file-group-heading">
              <h3>
                {label}{" "}
                <span>
                  {search
                    ? `${matches.length} / ${entries.length}`
                    : entries.length}
                </span>
              </h3>
              {staged !== null && entries.length > 0 && (
                <button
                  type="button"
                  disabled={
                    busy ||
                    !trusted ||
                    (!staged && filtersDisabled) ||
                    !actionEntries.length
                  }
                  onClick={() => void mutate(actionEntries, !staged)}
                >
                  {staged
                    ? chosen.length
                      ? t("Unstage selected")
                      : t("Unstage all")
                    : chosen.length
                      ? t("Stage selected")
                      : t("Stage all")}
                  {chosen.length ? ` (${chosen.length})` : ""}
                </button>
              )}
            </div>
            {matches.map((file) => (
              <div className="file-row" key={file.pathId}>
                {staged !== null && (
                  <input
                    type="checkbox"
                    aria-label={`${t("Select")} ${label}: ${file.displayPath}`}
                    checked={selection.has(`${staged}:${file.handle}`)}
                    disabled={busy}
                    onChange={() => toggle(`${staged}:${file.handle}`)}
                  />
                )}
                <span
                  className={file.conflicted ? "conflict-code" : "file-code"}
                  title={file.index === "?" ? t("Untracked") : undefined}
                >
                  {file.conflicted
                    ? `${file.index}${file.worktree}`
                    : file[field]}
                </span>
                {staged === null ? (
                  <span title={file.displayPath}>{file.displayPath}</span>
                ) : (
                  <button
                    type="button"
                    className="working-file-open"
                    title={file.displayPath}
                    aria-pressed={
                      active?.handle === file.handle && active.staged === staged
                    }
                    onClick={(event) =>
                      openDiff(file, staged, event.currentTarget)
                    }
                  >
                    <span className="working-file-name">
                      {file.displayPath.split(/[\\/]/).at(-1)}
                    </span>
                    {/[\\/]/.test(file.displayPath) && (
                      <span className="working-file-directory">
                        {file.displayPath.replace(/[\\/][^\\/]*$/, "")}
                      </span>
                    )}
                  </button>
                )}
                {staged !== null && (
                  <button
                    type="button"
                    className="file-index-action"
                    disabled={busy || !trusted || (!staged && filtersDisabled)}
                    aria-label={`${staged ? t("Unstage") : t("Stage")} ${file.displayPath}`}
                    onClick={() => void mutate([file], !staged)}
                  >
                    {staged ? (
                      <Minus size={14} aria-hidden="true" />
                    ) : (
                      <Plus size={14} aria-hidden="true" />
                    )}
                  </button>
                )}
              </div>
            ))}
            {!matches.length && (
              <p className="subtle">
                {search
                  ? t("No matching files.")
                  : t("No files in this group.")}
              </p>
            )}
          </section>
        );
      })}
    </div>
  );
}
