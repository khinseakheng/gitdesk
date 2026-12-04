import type { CommitHistory } from "../../shared/ipc";

export function historyLanes(commits: CommitHistory["commits"]) {
  const active: (string | null)[] = [];
  return commits.map(({ oid, parents }) => {
    const previous = [...active];
    const allocate = (target: string) => {
      const existing = active.indexOf(target);
      if (existing >= 0) return existing;
      const free = active.indexOf(null);
      const lane = free >= 0 ? free : active.length;
      active[lane] = target;
      return lane;
    };
    const lane = allocate(oid);
    active[lane] = null;
    const edges = parents.map((parent, index) => {
      if (index === 0 && !active.includes(parent)) {
        active[lane] = parent;
        return lane;
      }
      return allocate(parent);
    });
    const fromAbove = previous[lane] === oid;
    const through = previous.flatMap((target, index) =>
      target !== null && target !== oid ? [index] : [],
    );
    while (active.length && active.at(-1) === null) active.pop();
    return { lane, edges, fromAbove, through };
  });
}

const laneSpacing = 12;
const visibleLanes = 9;
// Space for the largest avatar (11px radius plus stroke) at both viewport edges.
const avatarGutter = 8;

export const laneX = (lane: number) =>
  avatarGutter + laneSpacing * (lane + 0.5);

export function laneViewport(count: number, requestedOffset: number) {
  const maxOffset = Math.max(0, count - visibleLanes);
  const offset = Math.max(0, Math.min(maxOffset, requestedOffset));
  const end = Math.min(count, offset + visibleLanes);
  return {
    offset,
    end,
    maxOffset,
    x: offset * laneSpacing,
    width: Math.max(
      50,
      Math.min(count, visibleLanes) * laneSpacing + avatarGutter * 2,
    ),
  };
}

export function historyRowWindow(
  count: number,
  rowHeight: number,
  scrollTop: number,
  viewportHeight: number,
  wipHeight: number,
) {
  const overscan = 8;
  const start = Math.min(
    count,
    Math.max(0, Math.floor((scrollTop - wipHeight) / rowHeight) - overscan),
  );
  const end = Math.min(
    count,
    Math.max(
      start,
      Math.ceil((scrollTop + viewportHeight - wipHeight) / rowHeight) +
        overscan,
    ),
  );
  return { start, end };
}
