import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";
const { outputText } = ts.transpileModule(
  await readFile("src/features/remotes/inspection.ts", "utf8"),
  {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  },
);
const { SyncInspection } = await import(
  `data:text/javascript,${encodeURIComponent(outputText)}`
);
const gate = new SyncInspection();
gate.select(1);
const old = gate.begin();
assert.notEqual(old, null);
assert.equal(
  gate.begin(),
  null,
  "rapid repeated Pull/Push shares one inspection",
);
const response = new Promise((resolve) => {
  globalThis.finishOldCheck = resolve;
});
const displayed = [];
const pending = response.then(() => {
  if (gate.current(old)) displayed.push("old result");
  gate.finish(old);
});
gate.select(2);
const newer = gate.begin();
gate.select(3); // Switching away and back must still invalidate the first request.
const latest = gate.begin();
globalThis.finishOldCheck();
await pending;
delete globalThis.finishOldCheck;
assert.deepEqual(displayed, []);
assert.equal(gate.current(newer), false);
assert.equal(
  gate.current(latest),
  true,
  "old finally must not clear a new request",
);
assert.equal(gate.finish(latest), true);
assert.notEqual(gate.begin(), null, "next check is available after completion");
console.log("Synchronization inspection race checks passed");
