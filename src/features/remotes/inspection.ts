/** Serializes toolbar checks within a selection and invalidates results on tab changes. */
export class SyncInspection {
  private context: number | null = null;
  private sequence = 0;
  private active: number | null = null;
  select(context: number) {
    if (this.context !== context) {
      this.context = context;
      this.active = null;
    }
  }
  begin(): number | null {
    if (this.active !== null) return null;
    this.active = ++this.sequence;
    return this.active;
  }
  current(token: number): boolean {
    return this.active === token;
  }
  finish(token: number): boolean {
    if (!this.current(token)) return false;
    this.active = null;
    return true;
  }
}
