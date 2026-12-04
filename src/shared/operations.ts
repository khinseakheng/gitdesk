import type { Operation } from "./ipc";
/** A delayed poll or event cannot regress progress or reopen a completed operation. */
export function acceptOperation(
  current: Operation | null,
  incoming: Operation,
): Operation | null {
  if (
    !current ||
    incoming.id !== current.id ||
    incoming.version <= current.version ||
    current.state !== "running"
  )
    return current;
  return incoming;
}
