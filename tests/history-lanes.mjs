import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";

const source = await readFile("src/features/history/lanes.ts", "utf8");
const { outputText } = ts.transpileModule(source, {
  compilerOptions: {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
  },
});
const { historyLanes, historyRowWindow, laneViewport, laneX } = await import(
  `data:text/javascript,${encodeURIComponent(outputText)}`
);

const commits = [
  { oid: "merge", parents: ["root-a", "branch", "side"] },
  { oid: "root-a", parents: [] },
  { oid: "branch", parents: ["root-b"] },
  { oid: "side", parents: ["root-b"] },
  { oid: "root-b", parents: [] },
  { oid: "disconnected", parents: [] },
];
const rows = historyLanes(commits);
assert.deepEqual(rows[0].edges, [0, 1, 2]);
assert.deepEqual(rows[1].through, [1, 2]);
// The first parent keeps its lane after lane zero becomes free.
assert.equal(rows[2].lane, 1);
assert.deepEqual(rows[2].edges, [1]);
assert.deepEqual(rows[3].edges, [1]);
assert.equal(rows[4].lane, 1);
assert.equal(rows[4].fromAbove, true);
assert.deepEqual(rows[5], {
  lane: 0,
  edges: [],
  through: [],
  fromAbove: false,
});
assert.deepEqual(historyLanes(commits), rows);
console.log(
  "PASS: octopus fan-out, continuous first-parent lane, shared parent and disconnected root.",
);

const wide = laneViewport(87, 0);
assert.equal(wide.width, 124);
assert.equal(wide.end, 9);
// Full HEAD avatar including half its 1.5px stroke fits every lane window.
for (const count of [1, 2, 9, 10, 87]) {
  for (const offset of [0, 1, 78, 100]) {
    const viewport = laneViewport(count, offset);
    const radiusWithStroke = 11.75;
    assert.ok(laneX(viewport.offset) - radiusWithStroke >= viewport.x);
    assert.ok(
      laneX(viewport.end - 1) + radiusWithStroke <= viewport.x + viewport.width,
    );
  }
}
const tail = laneViewport(87, 100);
assert.equal(tail.offset, 78);
assert.equal(tail.end, 87);
assert.equal(tail.width, wide.width);
assert.ok(laneX(86) > tail.x && laneX(86) < tail.x + tail.width);
assert.equal(laneViewport(2, 78).offset, 0);
console.log(
  "PASS: wide history stays bounded and its last lane remains reachable.",
);

const partial = historyLanes(commits.slice(0, 3));
assert.deepEqual(partial, rows.slice(0, 3));
assert.ok(rows[3].fromAbove, "a connection survives the page boundary");

for (const height of [28, 34]) {
  const count = 100_000;
  const wipHeight = height;
  const visibleHeight = 700;
  const first = historyRowWindow(count, height, 0, visibleHeight, wipHeight);
  assert.equal(first.start, 0);
  assert.ok(first.end < 40);
  const jump = 53_210;
  const middle = historyRowWindow(
    count,
    height,
    jump * height + wipHeight,
    visibleHeight,
    wipHeight,
  );
  assert.equal(middle.start, jump - 8);
  assert.ok(middle.end > jump);
  assert.ok(middle.end - middle.start < 45);
  const last = historyRowWindow(
    count,
    height,
    count * height + wipHeight - visibleHeight,
    visibleHeight,
    wipHeight,
  );
  assert.equal(last.end, count);
  assert.ok(last.start < count - 1);
  assert.deepEqual(
    historyRowWindow(0, height, height, visibleHeight, wipHeight),
    { start: 0, end: 0 },
  );
}
console.log(
  "PASS: bounded row windows for 100,000 entries at both row densities.",
);

const refLabelSource = await readFile(
  "src/features/history/graphRefLabels.ts",
  "utf8",
);
const refLabelModule = ts.transpileModule(refLabelSource, {
  compilerOptions: {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
  },
});
const { graphRefLabels } = await import(
  `data:text/javascript,${encodeURIComponent(refLabelModule.outputText)}`
);
const graphRef = (id, kind, displayName, oid, current = false) => ({
  id,
  kind,
  displayName,
  oid,
  current,
});
const compactRefs = graphRefLabels([
  graphRef("local", "local", "fix/type-error", "same", true),
  graphRef("origin", "remote", "origin/fix/type-error", "same"),
  graphRef("fork", "remote", "fork/fix/type-error", "other"),
  graphRef("other-local", "local", "main", "local-only"),
]);
assert.equal(compactRefs.length, 3);
assert.equal(compactRefs[0].reference.id, "local");
assert.deepEqual(
  compactRefs[0].pairedRemotes.map(({ id }) => id),
  ["origin"],
);
assert.equal(compactRefs[1].reference.id, "fork");
assert.deepEqual(compactRefs[1].pairedRemotes, []);
assert.equal(compactRefs[2].reference.id, "other-local");
assert.equal(
  graphRefLabels([
    graphRef("local", "local", "main", "same"),
    graphRef("remote", "remote", "origin/main", "diverged"),
  ]).length,
  2,
);
console.log(
  "PASS: same-name local and remote refs share one label only when they point to the same commit.",
);

const avatarSource = await readFile(
  "src/features/history/graphAvatar.ts",
  "utf8",
);
const avatarModule = ts.transpileModule(avatarSource, {
  compilerOptions: {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
  },
});
const { graphAvatar } = await import(
  `data:text/javascript,${encodeURIComponent(avatarModule.outputText)}`
);
const emailAvatar = graphAvatar("Alex Lee <alex@example.test>");
assert.equal(emailAvatar.initials, "AL");
assert.ok(emailAvatar.hue >= 0 && emailAvatar.hue < 360);
assert.equal(graphAvatar("Alex Lee").initials, "AL");
assert.equal(graphAvatar("Seakhengkhin").initials, "SE");
assert.equal(graphAvatar("李 雷").initials, "李雷");
assert.equal(graphAvatar("  ").initials, "?");
assert.equal(graphAvatar("Alex Lee").hue, graphAvatar("Alex Lee").hue);
assert.notEqual(graphAvatar("Alex Lee").hue, graphAvatar("Jamie Kim").hue);
console.log(
  "PASS: commit author avatars use stable initials and deterministic colors, including Unicode names.",
);

const columnSource = await readFile("src/features/history/columns.ts", "utf8");
const columnModule = ts.transpileModule(columnSource, {
  compilerOptions: {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
  },
});
const {
  readColumnVisibility,
  readColumnWidths,
  defaultColumnWidths,
  readColumnOrder,
  defaultColumnOrder,
} = await import(
  `data:text/javascript,${encodeURIComponent(columnModule.outputText)}`
);
const defaults = { refs: "auto", author: "auto", date: "auto", sha: "auto" };
assert.deepEqual(readColumnVisibility(null), defaults);
assert.deepEqual(readColumnVisibility("{invalid"), defaults);
assert.deepEqual(
  readColumnVisibility('{"refs":"hide","sha":"show","date":2,"other":"hide"}'),
  { ...defaults, refs: "hide", sha: "show" },
);
console.log(
  "PASS: saved column visibility restores valid choices and ignores invalid options.",
);

assert.deepEqual(readColumnWidths("{invalid"), defaultColumnWidths);
assert.deepEqual(
  readColumnWidths(
    '{"refs":-4,"date":500,"sha":"wrong","author":98.6,"message":111}',
  ),
  { refs: 64, author: 99, date: 420, sha: 78, message: 128 },
);
console.log("PASS: saved column widths are validated and clamped.");

assert.deepEqual(readColumnOrder("{invalid"), [...defaultColumnOrder]);
assert.deepEqual(readColumnOrder('["sha","graph","sha","unknown"]'), [
  "sha",
  "graph",
  "refs",
  "message",
  "author",
  "date",
]);
console.log(
  "PASS: custom column order restores each known column exactly once.",
);

const searchSource = await readFile("src/features/history/search.ts", "utf8");
const searchModule = ts.transpileModule(searchSource, {
  compilerOptions: {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
  },
});
const { findLoadedCommits } = await import(
  `data:text/javascript,${encodeURIComponent(searchModule.outputText)}`
);
const searchCommits = [
  { oid: "abcdef12", author: "Pim", message: "Fix search\n\nHandle Unicode" },
  { oid: "12345678", author: "Sok", message: "Update docs" },
];
const searchRefs = new Map([["12345678", [{ displayName: "origin/main" }]]]);
for (const [query, expected] of [
  ["  ABC  ", ["abcdef12"]],
  ["unicode", ["abcdef12"]],
  ["sOk", ["12345678"]],
  ["origin/main", ["12345678"]],
  ["missing", []],
  ["  ", []],
]) {
  assert.deepEqual(
    findLoadedCommits(searchCommits, query, searchRefs).map(({ oid }) => oid),
    expected,
  );
}
assert.equal(searchCommits.length, 2);
console.log(
  "PASS: message, author, hash and ref search preserves the loaded graph.",
);

const visibilitySource = await readFile(
  "src/features/refs/visibility.ts",
  "utf8",
);
const visibilityModule = ts.transpileModule(visibilitySource, {
  compilerOptions: {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
  },
});
const { visibleGraphRefs, allRefs } = await import(
  `data:text/javascript,${encodeURIComponent(visibilityModule.outputText)}`
);
const graphRefs = [{ id: "main" }, { id: "release" }, { id: "tag" }];
const hidden = new Set(["main"]);
assert.deepEqual(visibleGraphRefs(graphRefs, allRefs), graphRefs);
assert.deepEqual(
  visibleGraphRefs(graphRefs, { hidden, solo: null }),
  graphRefs.slice(1),
);
assert.deepEqual(
  visibleGraphRefs(graphRefs, { hidden, solo: "main" }),
  graphRefs.slice(0, 1),
);
assert.deepEqual(
  visibleGraphRefs(graphRefs, { hidden, solo: "deleted" }),
  graphRefs.slice(1),
);
assert.equal(graphRefs.length, 3);
console.log(
  "PASS: hide, solo, reset and deleted solo ref keep the source refs intact.",
);

async function loadHistoryModel(path) {
  const source = await readFile(path, "utf8");
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  });
  return import(`data:text/javascript,${encodeURIComponent(outputText)}`);
}
const { closestLoadedRefs } = await loadHistoryModel(
  "src/features/history/closest.ts",
);
const hintRefs = new Map([
  ["merge", [{ displayName: "main" }]],
  ["branch", [{ displayName: "origin/topic" }]],
  ["disconnected", [{ displayName: "unrelated" }]],
]);
assert.deepEqual(closestLoadedRefs(commits, "root-b", hintRefs), {
  names: ["origin/topic"],
  distance: 1,
});
assert.deepEqual(closestLoadedRefs(commits, "root-a", hintRefs), {
  names: ["main"],
  distance: 1,
});
assert.equal(closestLoadedRefs(commits, "missing", hintRefs), null);

const { groupFiles } = await loadHistoryModel("src/features/status/groups.ts");
const mixed = { index: "M", worktree: "M", conflicted: false };
const untracked = { index: "?", worktree: "?", conflicted: false };
const conflict = { index: "U", worktree: "U", conflicted: true };
assert.deepEqual(groupFiles([mixed, untracked, conflict]), {
  staged: [mixed],
  unstaged: [mixed],
  untracked: [untracked],
  conflicts: [conflict],
});
console.log(
  "PASS: closest refs respect ancestry and working files preserve mixed status.",
);

const { patchLines, splitPatch, selectablePatchLines } = await loadHistoryModel(
  "src/features/history/patch.ts",
);
const patch = patchLines(
  "--- a/example\n+++ b/example\n@@ -4,2 +4,3 @@\n-old\r\n+new\r\n+added\n context\n",
);
assert.equal(patch[0].kind, "meta");
assert.deepEqual(patch[3], { kind: "remove", oldLine: 4, text: "old\r" });
assert.deepEqual(patch[5], { kind: "add", newLine: 5, text: "added" });
assert.deepEqual(patch[6], {
  kind: "context",
  oldLine: 5,
  newLine: 6,
  text: "context",
});
const selectable = selectablePatchLines(patch);
assert.deepEqual(
  selectable
    .filter((line) => line.changeIndex !== undefined)
    .map((line) => [line.hunkIndex, line.changeIndex, line.kind]),
  [
    [0, 0, "remove"],
    [0, 1, "add"],
    [0, 2, "add"],
  ],
);
assert.equal(selectable[0].changeIndex, undefined);
assert.equal(selectable[6].changeIndex, undefined);
const nextHunk = selectablePatchLines(
  patchLines(
    "--- a/example\n+++ b/example\n@@ -1,2 +1,2 @@\n---literal\n+++literal\n same\n@@ -10 +10 @@\n-later\n+changed\n",
  ),
);
assert.deepEqual(
  nextHunk
    .filter((line) => line.changeIndex !== undefined)
    .map((line) => [line.hunkIndex, line.changeIndex]),
  [
    [0, 0],
    [0, 1],
    [1, 0],
    [1, 1],
  ],
);
const selectableSplit = splitPatch(selectable);
assert.equal(selectableSplit[3].left.changeIndex, 0);
assert.equal(selectableSplit[3].right.changeIndex, 1);
assert.equal(selectableSplit[4].right.changeIndex, 2);
assert.equal(selectableSplit[3].left, selectable[3]);
const paired = splitPatch(patch);
assert.equal(paired[3].left, patch[3]);
assert.equal(paired[3].right, patch[4]);
assert.equal(paired[4].left, undefined);
assert.equal(paired[4].right, patch[5]);
console.log(
  "PASS: patch line numbering, CRLF, header classification and split alignment.",
);

const { historyRevision, workingFileState, patchContentChanged } =
  await loadHistoryModel("src/features/history/viewState.ts");
assert.equal(patchContentChanged("same patch", "same patch"), false);
assert.equal(patchContentChanged("old patch", "new patch"), true);
assert.equal(patchContentChanged(null, "initial patch"), true);
const baseSnapshot = {
  repoId: "repo",
  head: "head-a",
  version: 1,
  references: [
    { id: "main", oid: "head-a", targetOid: null },
    { id: "other", oid: "head-b", targetOid: null },
  ],
  files: [
    {
      pathId: "66696c65",
      handle: "1:0",
      displayPath: "file",
      index: ".",
      worktree: "M",
      conflicted: false,
    },
  ],
};
const stagedSnapshot = {
  ...baseSnapshot,
  version: 2,
  files: [
    { ...baseSnapshot.files[0], handle: "2:0", index: "M", worktree: "." },
  ],
};
assert.equal(historyRevision(baseSnapshot), historyRevision(stagedSnapshot));
assert.equal(
  historyRevision(baseSnapshot),
  historyRevision({
    ...baseSnapshot,
    references: [...baseSnapshot.references].reverse(),
  }),
);
assert.notEqual(
  historyRevision(baseSnapshot),
  historyRevision({ ...baseSnapshot, head: "new-head" }),
);
assert.notEqual(
  historyRevision(baseSnapshot),
  historyRevision({
    ...baseSnapshot,
    references: [{ ...baseSnapshot.references[0], oid: "new-ref" }],
  }),
);
const selectedFile = { repoId: "repo", pathId: "66696c65", staged: false };
assert.deepEqual(workingFileState(selectedFile, stagedSnapshot), {
  handle: "2:0",
  staged: true,
  untracked: false,
  unavailable: null,
});
assert.deepEqual(
  workingFileState({ ...selectedFile, staged: true }, baseSnapshot),
  { handle: "1:0", staged: false, untracked: false, unavailable: null },
);
const mixedSnapshot = {
  ...stagedSnapshot,
  files: [{ ...stagedSnapshot.files[0], worktree: "M" }],
};
assert.equal(workingFileState(selectedFile, mixedSnapshot).staged, false);
assert.equal(
  workingFileState({ ...selectedFile, staged: true }, mixedSnapshot).staged,
  true,
);
assert.equal(
  workingFileState(selectedFile, { ...baseSnapshot, files: [] }).unavailable,
  "clean",
);
assert.equal(
  workingFileState(selectedFile, {
    ...baseSnapshot,
    files: [{ ...baseSnapshot.files[0], conflicted: true }],
  }).unavailable,
  "conflict",
);
assert.equal(
  workingFileState(selectedFile, {
    ...baseSnapshot,
    files: [{ ...baseSnapshot.files[0], index: "?", worktree: "?" }],
  }).untracked,
  true,
);
// Lossy display names must not identify native paths or silently select a neighbor.
const rawPaths = {
  ...baseSnapshot,
  files: [
    { ...baseSnapshot.files[0], pathId: "ff", displayPath: "�", handle: "3:0" },
    { ...baseSnapshot.files[0], pathId: "fe", displayPath: "�", handle: "3:1" },
  ],
};
assert.equal(
  workingFileState({ ...selectedFile, pathId: "fe" }, rawPaths).handle,
  "3:1",
);
console.log(
  "PASS: index-only refresh preserves history revision; open diffs follow fresh handles across stage/unstage, mixed edits, clean/conflict states and distinct raw paths.",
);
