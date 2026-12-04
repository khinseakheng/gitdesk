import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";
const { outputText } = ts.transpileModule(
  await readFile("src/features/activity/timing.ts", "utf8"),
  {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  },
);
const { activityTiming } = await import(
  `data:text/javascript,${encodeURIComponent(outputText)}`
);
for (const state of ["completed", "failed", "cancelled"]) {
  assert.deepEqual(activityTiming(100, 103, state, 999999), {
    kind: "recorded",
    seconds: 3,
  });
  assert.deepEqual(activityTiming(100, 100, state, 999999), {
    kind: "recorded",
    seconds: 0,
  });
  assert.equal(activityTiming(100, null, state, 999999), null);
  assert.equal(activityTiming(100, 99, state, 999999), null);
}
assert.deepEqual(activityTiming(100, null, "running", 102900), {
  kind: "elapsed",
  seconds: 2,
});
assert.equal(activityTiming(100, null, "running", 99000), null);
assert.equal(activityTiming(100, 101, "running", 102000), null);
for (const state of ["needs_review", "reviewed", "unknown"])
  assert.equal(activityTiming(100, 10000, state, 10000000), null);
for (const start of [-1, NaN, Infinity, 0.5, Number.MAX_SAFE_INTEGER + 1])
  assert.equal(activityTiming(start, 100, "completed", 100000), null);
assert.equal(activityTiming(100, Infinity, "completed", 100000), null);
console.log(
  "Activity timing precision, clock changes and recovery-state checks passed.",
);
