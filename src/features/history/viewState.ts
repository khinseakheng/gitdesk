import type { RepoSnapshot } from "../../shared/ipc";

/** Working-tree/index generations do not change the commit DAG. */
export function historyRevision(
  snapshot: Pick<RepoSnapshot, "head" | "references">,
): string {
  return JSON.stringify([
    snapshot.head,
    snapshot.references
      .map((ref) => [ref.id, ref.oid, ref.targetOid])
      .sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b))),
  ]);
}

/** A refreshed opaque file handle alone does not make a text patch stale. */
export function patchContentChanged(
  previous: string | null,
  next: string,
): boolean {
  return previous !== next;
}

/** Resolve the same raw path against fresh opaque handles after index changes. */
export function workingFileState(
  selection: { repoId: string; pathId: string; staged: boolean },
  snapshot: RepoSnapshot,
): {
  handle: string | null;
  staged: boolean;
  untracked: boolean;
  unavailable: "clean" | "conflict" | null;
} {
  const file = snapshot.files.find((file) => file.pathId === selection.pathId);
  if (snapshot.repoId !== selection.repoId || !file)
    return {
      handle: null,
      staged: selection.staged,
      untracked: false,
      unavailable: "clean",
    };
  if (file.conflicted)
    return {
      handle: null,
      staged: selection.staged,
      untracked: false,
      unavailable: "conflict",
    };
  const staged = ![".", "?"].includes(file.index);
  const unstaged = file.index === "?" || file.worktree !== ".";
  return {
    handle: file.handle,
    staged: selection.staged ? staged : !unstaged && staged,
    untracked: file.index === "?",
    unavailable: null,
  };
}
