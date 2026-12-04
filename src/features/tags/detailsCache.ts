import type { RepoId, TagDetails } from "../../shared/ipc";

/** Bounded session memory; generations and repository identities never share reads. */
export class TagDetailsCache {
  private inFlight = 0;
  private entries = new Map<
    string,
    { promise: Promise<TagDetails>; expires: number }
  >();
  constructor(
    private readonly load: (
      repo: RepoId,
      handle: string,
    ) => Promise<TagDetails>,
    private readonly now: () => number = Date.now,
    private readonly capacity = 64,
  ) {}
  get(repo: RepoId, handle: string, force = false): Promise<TagDetails> {
    const key = JSON.stringify([repo, handle]);
    const existing = this.entries.get(key);
    if (!force && existing && existing.expires > this.now())
      return existing.promise;
    if (this.inFlight >= 4)
      return Promise.reject(
        new Error("Tag details are busy. Try again shortly."),
      );
    this.entries.delete(key);
    ++this.inFlight;
    const promise: Promise<TagDetails> = Promise.resolve()
      .then(() => this.load(repo, handle))
      .then((value) => {
        if (value.repoId !== repo || value.referenceHandle !== handle)
          throw new Error("Tag response belongs to a different selection.");
        if (this.entries.get(key)?.promise === promise)
          this.entries.set(key, { promise, expires: this.now() + 30_000 });
        return value;
      })
      .catch((error) => {
        if (this.entries.get(key)?.promise === promise)
          this.entries.delete(key);
        throw error;
      })
      .finally(() => {
        --this.inFlight;
      });
    this.entries.set(key, { promise, expires: this.now() + 30_000 });
    while (this.entries.size > this.capacity)
      this.entries.delete(this.entries.keys().next().value!);
    return promise;
  }
}
