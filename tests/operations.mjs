import assert from "node:assert/strict";
import { readFile, writeFile, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import ts from "typescript";
const directory = await mkdtemp(join(tmpdir(), "gitdesk-operation-tests-"));
try {
  const source = await readFile("src/shared/operations.ts", "utf8");
  const compiled = ts.transpileModule(source, {
    compilerOptions: {
      module: ts.ModuleKind.ESNext,
      target: ts.ScriptTarget.ES2022,
    },
  }).outputText;
  const path = join(directory, "operations.mjs");
  await writeFile(path, compiled);
  const { acceptOperation } = await import(pathToFileURL(path).href);
  const current = {
    id: "clone-1",
    version: 5,
    state: "running",
    message: "Receiving objects: 50%",
    progress: {
      phase: "Receiving objects",
      percent: 50,
      completed: 1,
      total: 2,
    },
    repo: null,
    repoId: null,
    worktreeId: null,
  };
  assert.equal(
    acceptOperation(current, { ...current, version: 4, progress: null }),
    current,
    "older poll cannot regress a streamed update",
  );
  assert.equal(
    acceptOperation(current, { ...current }),
    current,
    "duplicate event is ignored",
  );
  assert.equal(
    acceptOperation(current, { ...current, id: "clone-old", version: 100 }),
    current,
    "previous clone events are ignored",
  );
  const completed = { ...current, version: 6, state: "completed" };
  assert.equal(
    acceptOperation(current, completed),
    completed,
    "new terminal state is accepted",
  );
  assert.equal(
    acceptOperation(completed, { ...current, version: 7 }),
    completed,
    "terminal state cannot restart",
  );
  assert.equal(
    acceptOperation(null, current),
    null,
    "unsolicited events cannot choose an operation",
  );
  const authentication = {
    ...current,
    id: "fetch-1",
    version: 10,
    state: "failed",
    authentication: { host: "example.invalid" },
  };
  const fetching = { ...current, id: "fetch-1", version: 9 };
  assert.equal(
    acceptOperation(fetching, authentication),
    authentication,
    "authentication challenge reaches the selected fetch",
  );
  assert.equal(
    acceptOperation(authentication, { ...authentication, version: 11 }),
    authentication,
    "late failure cannot reopen a closed challenge",
  );
  const retry = { ...current, id: "fetch-retry", version: 12 };
  assert.equal(
    acceptOperation(retry, authentication),
    retry,
    "previous fetch challenge cannot replace its retry",
  );
  console.log("PASS: 9 operation ordering and authentication challenge cases.");
} finally {
  await rm(directory, { recursive: true, force: true });
}
