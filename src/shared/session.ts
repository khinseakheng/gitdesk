import type { RepoInfo, RepoSession } from "./ipc";
export const emptySession: RepoSession = {
  repositories: [],
  activeRepoId: null,
  version: 0,
};
export function activeRepository(session: RepoSession): RepoInfo | null {
  return (
    session.repositories.find(
      (repo) => repo.id === session.activeRepoId && repo.opened,
    ) ?? null
  );
}
/** Delayed loads cannot overwrite a newer persisted selection or reopen closed tabs. */
export function acceptSession(
  current: RepoSession,
  incoming: RepoSession,
): RepoSession {
  return incoming.version > current.version ? incoming : current;
}
/** Serialize selection changes so an earlier slow reopen cannot override a later Home click. */
export class SessionActions {
  private pending: Promise<void> = Promise.resolve();
  run<T>(action: () => Promise<T>): Promise<T> {
    const result = this.pending.then(action);
    this.pending = result.then(
      () => undefined,
      () => undefined,
    );
    return result;
  }
}
