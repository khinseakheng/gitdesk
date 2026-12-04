import type { RepoId, RepoSnapshot } from "../../shared/ipc";

export function acceptSnapshot(
  current: RepoSnapshot | null,
  incoming: RepoSnapshot,
  activeRepoId: RepoId | null,
): RepoSnapshot | null {
  if (incoming.repoId !== activeRepoId) return current;
  if (
    current?.repoId === incoming.repoId &&
    current.version >= incoming.version
  )
    return current;
  return incoming;
}

/** Always reads after the mutation, even while background status is in flight. */
export async function refreshSnapshotAfterMutation(
  read: () => Promise<RepoSnapshot>,
  activeRepoId: () => RepoId | null,
  update: (
    accept: (current: RepoSnapshot | null) => RepoSnapshot | null,
  ) => void,
): Promise<void> {
  const incoming = await read();
  update((current) => acceptSnapshot(current, incoming, activeRepoId()));
}
