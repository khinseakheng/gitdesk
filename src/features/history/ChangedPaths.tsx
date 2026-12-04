import { useEffect, useState } from "react";
import {
  api,
  errorMessage,
  type ChangedPath,
  type CommitHistory,
  type RepoId,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

export function ChangedPaths({
  repoId,
  commit,
  pinned,
  selectedFile,
  openFile,
  clearFile,
}: {
  repoId: RepoId;
  commit: CommitHistory["commits"][number];
  pinned: string | null;
  selectedFile: number | null;
  openFile: (
    file: { index: number; base: string | null; path: string },
    source: HTMLButtonElement,
  ) => void;
  clearFile: () => void;
}) {
  const [choice, setChoice] = useState("0");
  const [result, setResult] = useState<{
    base: string | null;
    files?: ChangedPath[];
    error?: string;
  } | null>(null);
  const base =
    choice === "pinned" ? pinned : (commit.parents[Number(choice)] ?? null);
  const [visibleCount, setVisibleCount] = useState(100);
  useEffect(() => {
    let active = true;
    api.changedPaths(repoId, commit.oid, base).then(
      (files) => {
        if (active) setResult({ base, files });
      },
      (error) => {
        if (active) setResult({ base, error: errorMessage(error) });
      },
    );
    return () => {
      active = false;
    };
  }, [repoId, commit.oid, base]);
  const current = result?.base === base ? result : null;
  return (
    <section className="history-changed-paths" aria-label={t("Changed files")}>
      {commit.parents.length > 1 || pinned ? (
        <label className="commit-compare">
          <span>{t("Compare with")}</span>
          <select
            value={choice}
            onChange={(event) => {
              setChoice(event.currentTarget.value);
              setVisibleCount(100);
              clearFile();
            }}
          >
            {commit.parents.length ? (
              commit.parents.map((parent, index) => (
                <option key={index} value={String(index)}>
                  {t("Parent")} {index + 1} · {parent.slice(0, 10)}
                </option>
              ))
            ) : (
              <option value="0">{t("Empty tree")}</option>
            )}
            {pinned && (
              <option value="pinned">
                {t("Pinned base")} · {pinned.slice(0, 10)}
              </option>
            )}
          </select>
        </label>
      ) : (
        <div className="commit-compare">
          <span>{t("Compare with")}</span>
          <p>
            {base ? (
              <>
                {t("Parent")} 1 <code title={base}>{base.slice(0, 10)}</code>
              </>
            ) : (
              t("Empty tree")
            )}
          </p>
        </div>
      )}
      {choice === "pinned" && base && (
        <p className="commit-compare-direction subtle">
          {t("Base")} <code>{base.slice(0, 10)}</code>
          {" → "}
          {t("Target")} <code>{commit.oid.slice(0, 10)}</code>
        </p>
      )}
      {current?.error ? (
        <p role="alert">{current.error}</p>
      ) : current?.files ? (
        <>
          <h3 className="commit-file-heading">
            {t("Changed files")} <span>{current.files.length}</span>
          </h3>
          {current.files.length ? (
            <ul className="history-path-list">
              {current.files.slice(0, visibleCount).map((file, index) => {
                const separator = file.displayPath.lastIndexOf("/");
                const name = file.displayPath.slice(separator + 1);
                const directory = file.displayPath.slice(
                  0,
                  Math.max(0, separator),
                );
                return (
                  <li key={index}>
                    <button
                      type="button"
                      className="history-open-file"
                      title={file.displayPath}
                      aria-pressed={selectedFile === index}
                      onClick={(event) =>
                        openFile(
                          { index, base, path: file.displayPath },
                          event.currentTarget,
                        )
                      }
                    >
                      <code
                        className="commit-file-status"
                        data-status={file.status}
                      >
                        {file.status}
                      </code>
                      <span className="commit-file-path">
                        <span className="commit-file-name">{name}</span>
                        {directory && (
                          <span className="commit-file-directory">
                            {directory}
                          </span>
                        )}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          ) : (
            <p>{t("No changed files.")}</p>
          )}
          {current.files.length > visibleCount && (
            <button
              type="button"
              onClick={() => setVisibleCount((count) => count + 100)}
            >
              {t("Show more files")}
            </button>
          )}
        </>
      ) : (
        <p role="status">{t("Loading changed files…")}</p>
      )}
    </section>
  );
}
