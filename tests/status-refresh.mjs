import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";
const { outputText } = ts.transpileModule(
  await readFile("src/features/status/snapshotRefresh.ts", "utf8"),
  {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  },
);
const { acceptSnapshot, refreshSnapshotAfterMutation } = await import(
  `data:text/javascript,${encodeURIComponent(outputText)}`
);
function deferred() {
  let resolve;
  const promise = new Promise((done) => {
    resolve = done;
  });
  return { promise, resolve };
}
const snapshot = (repoId, version) => ({
  repoId,
  version,
  files: [{ pathId: "66696c65", handle: `${version}:0` }],
});
let active = "a";
let current = snapshot("a", 1);
const update = (accept) => {
  current = accept(current);
};
// A background request began before staging. The post-mutation read must still run.
const old = deferred();
const background = old.promise.then((incoming) =>
  update((value) => acceptSnapshot(value, incoming, active)),
);
let reads = 0;
await refreshSnapshotAfterMutation(
  async () => {
    reads++;
    return snapshot("a", 3);
  },
  () => active,
  update,
);
assert.equal(reads, 1);
assert.equal(current.files[0].handle, "3:0");
old.resolve(snapshot("a", 2));
await background;
assert.equal(
  current.files[0].handle,
  "3:0",
  "late polling cannot restore stale file handles",
);
const first = deferred();
const second = deferred();
const firstRefresh = refreshSnapshotAfterMutation(
  () => first.promise,
  () => active,
  update,
);
const secondRefresh = refreshSnapshotAfterMutation(
  () => second.promise,
  () => active,
  update,
);
second.resolve(snapshot("a", 6));
await secondRefresh;
first.resolve(snapshot("a", 5));
await firstRefresh;
assert.equal(current.version, 6);
const switched = deferred();
const switchingRefresh = refreshSnapshotAfterMutation(
  () => switched.promise,
  () => active,
  update,
);
active = "b";
current = snapshot("b", 1);
switched.resolve(snapshot("a", 99));
await switchingRefresh;
assert.equal(current.repoId, "b");
assert.equal(current.version, 1);
let queued;
active = "a";
await refreshSnapshotAfterMutation(
  async () => snapshot("a", 100),
  () => active,
  (accept) => {
    queued = accept;
  },
);
active = "b";
update(queued);
assert.equal(
  current.repoId,
  "b",
  "deferred state updaters recheck the active repository",
);
const preserved = current;
await assert.rejects(
  refreshSnapshotAfterMutation(
    async () => {
      throw new Error("unavailable");
    },
    () => active,
    update,
  ),
  /unavailable/,
);
assert.equal(current, preserved);
console.log(
  "PASS: post-mutation reads bypass pending polls, preserve fresh handles, order concurrent replies, isolate repository changes and propagate read failures.",
);

const stable = snapshot("stable", 50);
assert.equal(
  acceptSnapshot(stable, snapshot("stable", 50), "stable"),
  stable,
  "unchanged versions retain object identity and mounted view state",
);
assert.notEqual(
  acceptSnapshot(stable, snapshot("stable", 51), "stable"),
  stable,
  "new generations still reach the view",
);

const backgroundModule = ts.transpileModule(
  await readFile("src/features/status/backgroundRefresh.ts", "utf8"),
  {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  },
).outputText;
const { startBackgroundRefresh } = await import(
  `data:text/javascript,${encodeURIComponent(backgroundModule)}`
);
const focusEvents = new EventTarget();
const visibilityEvents = new EventTarget();
visibilityEvents.hidden = false;
let ticks = 0;
let callback;
let cancelled = false;
const stopBackground = startBackgroundRefresh(
  () => ticks++,
  focusEvents,
  visibilityEvents,
  (handler, delay) => {
    assert.equal(delay, 30000);
    callback = handler;
    return 42;
  },
  (timer) => {
    assert.equal(timer, 42);
    cancelled = true;
  },
);
assert.equal(ticks, 0, "subscribing does not duplicate the initial read");
focusEvents.dispatchEvent(new Event("focus"));
assert.equal(ticks, 1);
visibilityEvents.hidden = true;
callback();
focusEvents.dispatchEvent(new Event("focus"));
assert.equal(ticks, 1, "hidden repositories do not poll");
visibilityEvents.hidden = false;
visibilityEvents.dispatchEvent(new Event("visibilitychange"));
callback();
assert.equal(ticks, 3);
stopBackground();
assert.ok(cancelled);
focusEvents.dispatchEvent(new Event("focus"));
visibilityEvents.dispatchEvent(new Event("visibilitychange"));
assert.equal(ticks, 3, "repository switch removes old listeners");
console.log(
  "PASS: quiet focus/visibility recovery, visible-only safety timer and subscription cleanup.",
);
