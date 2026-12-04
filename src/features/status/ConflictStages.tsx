import { ResolutionControl } from "./ResolutionControl";
import { useEffect, useState } from "react";
import { api, errorMessage, type RepoSnapshot } from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
export function ConflictStages({
  snapshot,
  trusted,
  changed,
  reportError,
}: {
  snapshot: RepoSnapshot;
  trusted: boolean;
  changed: () => Promise<void>;
  reportError: (message: string) => void;
}) {
  const [handle, setHandle] = useState("");
  const [stages, setStages] = useState<[number, string, string][] | null>(null);
  const [error, setError] = useState("");
  const files = snapshot.files.filter((file) => file.conflicted);
  const current = files.some((file) => file.handle === handle);
  useEffect(() => {
    let active = true;
    setStages(null);
    setError("");
    if (handle && current)
      void api
        .conflictStages(snapshot.repoId, handle)
        .then((value) => {
          if (active) setStages(value);
        })
        .catch((failure) => {
          if (active) setError(errorMessage(failure));
        });
    return () => {
      active = false;
    };
  }, [snapshot.repoId, snapshot.version, handle, current]);
  if (!files.length) return null;
  return (
    <details>
      <summary>{t("Inspect conflict stages")}</summary>
      <label>
        {t("Conflicted file")}
        <select
          value={current ? handle : ""}
          onChange={(event) => {
            setStages(null);
            setError("");
            setHandle(event.currentTarget.value);
          }}
        >
          <option value="">{t("Select a conflicted file")}</option>
          {files.map((file) => (
            <option key={file.handle} value={file.handle}>
              {file.displayPath}
            </option>
          ))}
        </select>
      </label>
      <p className="subtle">
        {t(
          "Index stages only. During rebase, ours is the rebased history and theirs is the commit being replayed. No files are changed.",
        )}
      </p>
      {current && !stages && !error && (
        <p role="status">{t("Loading conflict stages…")}</p>
      )}
      {error && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      {current && stages && (
        <ResolutionControl
          key={`${snapshot.repoId}:${snapshot.version}:${handle}`}
          repoId={snapshot.repoId}
          handle={handle}
          trusted={trusted}
          stages={stages}
          changed={changed}
          reportError={reportError}
        />
      )}
      {stages &&
        [1, 2, 3].map((stage) => {
          const value = stages.find((row) => row[0] === stage);
          return (
            <div key={stage}>
              <strong>
                {t(
                  stage === 1
                    ? "Base (stage 1)"
                    : stage === 2
                      ? "Ours (stage 2)"
                      : "Theirs (stage 3)",
                )}
              </strong>
              {value ? (
                <>
                  <code className="tag-create-source">{value[2]}</code>
                  <StageContent
                    key={`${snapshot.version}:${handle}:${value[0]}:${value[2]}`}
                    snapshot={snapshot}
                    handle={handle}
                    stage={value[0]}
                    oid={value[2]}
                  />
                  <small>
                    {t("File mode")} {value[1]}
                  </small>
                </>
              ) : (
                <p className="subtle">{t("Absent in this conflict")}</p>
              )}
            </div>
          );
        })}
    </details>
  );
}

function StageContent({
  snapshot,
  handle,
  stage,
  oid,
}: {
  snapshot: RepoSnapshot;
  handle: string;
  stage: number;
  oid: string;
}) {
  const [show, setShow] = useState(false);
  const [content, setContent] = useState<
    [string, number | null, string | null] | null
  >(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    setContent(null);
    setError("");
    if (show)
      void api
        .conflictStageContent(snapshot.repoId, handle, stage, oid)
        .then((value) => {
          if (active) setContent(value);
        })
        .catch((failure) => {
          if (active) setError(errorMessage(failure));
        });
    return () => {
      active = false;
    };
  }, [show, snapshot.repoId, handle, stage, oid]);
  return (
    <div>
      <button
        type="button"
        aria-expanded={show}
        onClick={() => setShow((value) => !value)}
      >
        {t(show ? "Hide stage content" : "View stage content")}
      </button>
      {show && (
        <>
          {!content && !error && (
            <p role="status">{t("Loading stage content…")}</p>
          )}
          {error && (
            <p role="alert" className="form-error">
              {error}
            </p>
          )}
          {content && (
            <>
              <p className="subtle">
                {content[1] !== null ? `${content[1]} ${t("bytes")}` : ""}
              </p>
              {content[0] === "text" ? (
                <pre
                  tabIndex={0}
                  style={{
                    maxHeight: "18rem",
                    overflow: "auto",
                    whiteSpace: "pre-wrap",
                    overflowWrap: "anywhere",
                  }}
                >
                  {content[2] === "" ? t("Empty file") : content[2]}
                </pre>
              ) : (
                <p className="subtle">
                  {t(
                    content[0] === "large"
                      ? "Stage content exceeds the 128 KiB preview limit."
                      : content[0] === "submodule"
                        ? "Submodule commit pointer; no file content preview."
                        : "Binary or non-UTF8 stage; text preview unavailable.",
                  )}
                </p>
              )}
            </>
          )}
        </>
      )}
    </div>
  );
}
