/** A fetch authentication retry may replace its operation ID, never its Pull source. */
export class PullSequence<Repository> {
  private context: number | null = null;
  select(context: number) {
    if (context !== this.context) {
      this.context = context;
      this.pending = null;
    }
  }
  private pending: {
    operationId: string;
    sourceId: string;
    repo: Repository;
  } | null = null;
  begin(operationId: string, sourceId: string, repo: Repository) {
    this.pending = { operationId, sourceId, repo };
  }
  forOperation(operationId: string) {
    return this.pending?.operationId === operationId ? this.pending : null;
  }
  retry(previous: string, next: string) {
    if (this.pending?.operationId === previous) this.pending.operationId = next;
  }
  clear(operationId: string) {
    if (this.pending?.operationId === operationId) this.pending = null;
  }
}
