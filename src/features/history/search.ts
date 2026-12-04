import type { CommitHistory } from "../../shared/ipc";

export function findLoadedCommits(
  commits: CommitHistory["commits"],
  query: string,
  refs: ReadonlyMap<string, readonly { displayName: string }[]>,
) {
  const search = query.trim().toLowerCase();
  if (!search) return [];
  return commits.filter(({ oid, author, message }) =>
    [
      oid,
      author,
      message,
      ...(refs.get(oid) ?? []).map((ref) => ref.displayName),
    ].some((field) => field.toLowerCase().includes(search)),
  );
}
