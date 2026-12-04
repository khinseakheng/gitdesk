/** Journal times are wall-clock seconds, not monotonic performance measurements. */
export function activityTiming(
  start: number,
  finish: number | null,
  state: string,
  nowMs: number,
): { kind: "recorded" | "elapsed"; seconds: number } | null {
  if (!Number.isSafeInteger(start) || start < 0) return null;
  if (["completed", "failed", "cancelled"].includes(state)) {
    if (finish === null || !Number.isSafeInteger(finish) || finish < start)
      return null;
    return { kind: "recorded", seconds: finish - start };
  }
  if (state === "running" && finish === null && Number.isFinite(nowMs)) {
    const now = Math.floor(nowMs / 1000);
    if (!Number.isSafeInteger(now) || now < start) return null;
    return { kind: "elapsed", seconds: now - start };
  }
  // Recovery finish timestamps may record app restart/acknowledgement, not Git completion.
  return null;
}
