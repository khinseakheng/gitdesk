import type { Reference } from "../../shared/ipc";

export interface GraphRefLabel {
  reference: Reference;
  pairedRemotes: Reference[];
}

/** Pair local and remote-tracking refs only when they identify the same branch tip. */
export function graphRefLabels(refs: Reference[]): GraphRefLabel[] {
  const remotesByBranch = new Map<string, Reference[]>();
  for (const ref of refs) {
    if (ref.kind !== "remote" || !ref.oid) continue;
    const slash = ref.displayName.indexOf("/");
    if (slash < 1 || slash === ref.displayName.length - 1) continue;
    const branch = ref.displayName.slice(slash + 1);
    const remotes = remotesByBranch.get(branch) ?? [];
    remotes.push(ref);
    remotesByBranch.set(branch, remotes);
  }

  const paired = new Set<string>();
  const labels: GraphRefLabel[] = [];
  for (const ref of refs) {
    if (ref.kind === "remote" && paired.has(ref.id)) continue;
    if (ref.kind === "local") {
      const matches = (remotesByBranch.get(ref.displayName) ?? []).filter(
        (remote) => remote.oid === ref.oid,
      );
      if (matches.length) {
        matches.forEach((remote) => paired.add(remote.id));
        labels.push({ reference: ref, pairedRemotes: matches });
        continue;
      }
    }
    labels.push({ reference: ref, pairedRemotes: [] });
  }
  return labels;
}
