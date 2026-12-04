import type { RepoSnapshot } from "../../shared/ipc";

export function groupFiles(files: RepoSnapshot["files"]) {
  return {
    staged: files.filter(
      (file) => !file.conflicted && file.index !== "." && file.index !== "?",
    ),
    unstaged: files.filter(
      (file) => !file.conflicted && file.index !== "?" && file.worktree !== ".",
    ),
    untracked: files.filter((file) => !file.conflicted && file.index === "?"),
    conflicts: files.filter((file) => file.conflicted),
  };
}
