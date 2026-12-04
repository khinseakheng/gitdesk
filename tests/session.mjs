import assert from "node:assert/strict";
import { readFile, writeFile, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import ts from "typescript";
const directory = await mkdtemp(join(tmpdir(), "gitdesk-session-tests-"));
try {
  const source = await readFile("src/shared/session.ts", "utf8");
  const compiled = ts.transpileModule(source, {
    compilerOptions: {
      module: ts.ModuleKind.ESNext,
      target: ts.ScriptTarget.ES2022,
    },
  }).outputText;
  const path = join(directory, "session.mjs");
  await writeFile(path, compiled);
  const { activeRepository, acceptSession, emptySession, SessionActions } =
    await import(pathToFileURL(path).href);
  const open = { id: "1", opened: true, missing: false };
  const closed = { id: "2", opened: false, missing: false };
  const saved = { version: 2, activeRepoId: "1", repositories: [open, closed] };
  assert.equal(activeRepository(saved), open);
  assert.equal(
    activeRepository({ ...saved, activeRepoId: "2" }),
    null,
    "closed record cannot become the active tab",
  );
  assert.equal(
    activeRepository({ ...saved, activeRepoId: "missing-id" }),
    null,
  );
  const missing = { ...open, missing: true };
  assert.equal(
    activeRepository({ ...saved, repositories: [missing] }),
    missing,
    "retain missing open tab for recovery UI",
  );
  assert.equal(activeRepository(emptySession), null);
  assert.equal(
    acceptSession(saved, { ...emptySession, version: 1 }),
    saved,
    "stale restore cannot erase tabs",
  );
  assert.equal(
    acceptSession(saved, { ...saved }),
    saved,
    "same generation is ignored",
  );
  const home = { ...saved, version: 3, activeRepoId: null };
  assert.equal(acceptSession(saved, home), home);
  const actions = new SessionActions();
  const observed = [];
  let release;
  const waiting = new Promise((resolve) => {
    release = resolve;
  });
  const first = actions.run(async () => {
    observed.push("reopen-start");
    await waiting;
    observed.push("reopen-selected");
  });
  const second = actions.run(async () => {
    observed.push("home-selected");
  });
  await Promise.resolve();
  assert.deepEqual(observed, ["reopen-start"]);
  release();
  await Promise.all([first, second]);
  assert.deepEqual(
    observed,
    ["reopen-start", "reopen-selected", "home-selected"],
    "later Home choice remains last after slow reopen",
  );
  await assert.rejects(
    actions.run(async () => {
      throw new Error("unavailable path");
    }),
    /unavailable/,
  );
  assert.equal(
    await actions.run(async () => "still usable"),
    "still usable",
    "failed reopen cannot poison the selection queue",
  );
  console.log(
    "PASS: active/home/closed/missing restoration, stale session replies, ordered selections and recovery after a rejected action.",
  );
} finally {
  await rm(directory, { recursive: true, force: true });
}
