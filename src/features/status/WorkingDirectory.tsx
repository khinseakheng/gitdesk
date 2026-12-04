import { ConflictReopen } from "./ConflictReopen";
import { ConflictStages } from "./ConflictStages";
import { GitBranch } from "lucide-react";
import type { RepoInfo, RepoSnapshot } from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
import { CommitComposer } from "../commits/CommitComposer";
import { FileGroups } from "./FileGroups";
import { groupFiles } from "./groups";

export function WorkingDirectory({
  repo,
  snapshot,
  active,
  changed,
  openDiff,
  reportError,
}: {
  reportError: (message: string) => void;
  repo: RepoInfo;
  snapshot: RepoSnapshot | null;
  active: { handle: string | null; staged: boolean } | null;
  changed: () => Promise<void>;
  openDiff: (
    file: RepoSnapshot["files"][number],
    staged: boolean,
    source: HTMLButtonElement,
  ) => void;
}) {
  const groups = groupFiles(snapshot?.files ?? []);
  return (
    <div className="working-directory-panel">
      <div className="working-branch-summary">
        <GitBranch size={17} aria-hidden="true" />
        <strong title={snapshot?.branch ?? repo.name}>
          {snapshot?.branch ?? repo.name}
        </strong>
        <span>{snapshot?.files.length ?? "–"}</span>
      </div>
      {snapshot ? (
        <>
          {snapshot.bare ? (
            <p className="subtle">{t("Bare repository")}</p>
          ) : (
            <FileGroups
              files={snapshot.files}
              repoId={repo.id}
              trusted={repo.trusted}
              filtersDisabled={snapshot.filtersDisabled}
              changed={changed}
              active={active}
              openDiff={openDiff}
            />
          )}
          {!snapshot.bare &&
            snapshot.operations.length > 0 &&
            snapshot.operations.every((op) =>
              [
                "merge",
                "cherry_pick",
                "revert",
                "rebase",
                "am",
                "sequencer",
              ].includes(op),
            ) && (
              <ConflictReopen
                key={`${repo.id}:${snapshot.version}`}
                repoId={repo.id}
                trusted={repo.trusted}
                changed={changed}
                reportError={reportError}
              />
            )}
          {!snapshot.bare && (
            <ConflictStages
              snapshot={snapshot}
              trusted={repo.trusted}
              changed={changed}
              reportError={reportError}
            />
          )}
          {!snapshot.bare && (
            <CommitComposer
              repoId={repo.id}
              version={snapshot.version}
              head={snapshot.head}
              trusted={repo.trusted}
              stagedCount={groups.staged.length}
              conflicted={groups.conflicts.length > 0}
              changed={changed}
            />
          )}
        </>
      ) : (
        <p className="subtle">
          {repo.missing ? t("Path unavailable") : t("Status not loaded")}
        </p>
      )}
    </div>
  );
}
