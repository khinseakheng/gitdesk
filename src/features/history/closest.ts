import type { CommitHistory } from "../../shared/ipc";

export function closestLoadedRefs(
  commits: CommitHistory["commits"],
  selected: string,
  refs: ReadonlyMap<string, readonly { displayName: string }[]>,
) {
  const children = new Map<string, string[]>();
  for (const commit of commits) {
    for (const parent of commit.parents) {
      const list = children.get(parent) ?? [];
      list.push(commit.oid);
      children.set(parent, list);
    }
  }
  const seen = new Set([selected]);
  let frontier = [selected];
  let distance = 0;
  while (frontier.length) {
    const names = new Set(
      frontier.flatMap((oid) =>
        (refs.get(oid) ?? []).map(({ displayName }) => displayName),
      ),
    );
    if (names.size) return { names: [...names].sort(), distance };
    frontier = frontier.flatMap((oid) =>
      (children.get(oid) ?? []).filter((child) => {
        if (seen.has(child)) return false;
        seen.add(child);
        return true;
      }),
    );
    distance++;
  }
  return null;
}
