import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { build } from "vite";
const directory = await mkdtemp(join(tmpdir(), "gitdesk-ref-tree-"));
try {
  await build({
    configFile: false,
    logLevel: "silent",
    build: {
      lib: {
        entry: "src/features/refs/tree.ts",
        formats: ["es"],
        fileName: () => "tree.mjs",
      },
      outDir: directory,
      minify: false,
    },
  });
  const { referenceTree } = await import(
    pathToFileURL(join(directory, "tree.mjs")).href
  );
  const ref = (id, displayName, oid = "a".repeat(40)) => ({
    id,
    handle: `ref:1:${id}`,
    displayName,
    name: `refs/heads/${displayName}`,
    oid,
    kind: "local",
    objectType: "commit",
    targetOid: null,
    symbolicTarget: null,
    current: false,
    checkedOut: false,
    lossyName: false,
    upstream: null,
  });
  const refs = [
    ref("one", "feature/日本/first"),
    ref("two", "feature/second"),
    ref("three", "main"),
    ref("four", "__proto__/constructor"),
    ref("five", "<script>/literal"),
  ];
  const tree = referenceTree(refs, "");
  assert.equal(
    tree.reduce((total, node) => total + node.count, 0),
    5,
  );
  assert.equal(tree.find((node) => node.label === "feature").count, 2);
  assert.equal(
    tree.find((node) => node.label === "__proto__").children[0].reference.id,
    "four",
  );
  assert.equal(
    tree.find((node) => node.label === "<script>").children[0].label,
    "literal",
  );
  const filtered = referenceTree(refs, "  日本  ");
  assert.equal(filtered.length, 1);
  assert.equal(filtered[0].count, 1);
  assert.equal(filtered[0].children[0].children[0].reference.id, "one");
  assert.equal(referenceTree(refs, "REFS/HEADS/MAIN")[0].reference.id, "three");
  assert.equal(
    referenceTree(refs, "a".repeat(40)).reduce(
      (total, node) => total + node.count,
      0,
    ),
    5,
  );
  assert.deepEqual(referenceTree(refs, "absent-reference-123"), []);
  const duplicates = referenceTree(
    [ref("bytes-fe", "raw/�"), ref("bytes-ff", "raw/�")],
    "",
  );
  assert.equal(duplicates[0].count, 2);
  assert.notEqual(duplicates[0].children[0].id, duplicates[0].children[1].id);
  const stashes = referenceTree(
    [0, 10, 2].map((index) => ({
      ...ref(`stash-${index}`, `stash@{${index}}`),
      kind: "stash",
    })),
    "",
  );
  assert.deepEqual(
    stashes.map((node) => node.label),
    ["stash@{0}", "stash@{2}", "stash@{10}"],
  );
  const updated = referenceTree(
    refs.map((entry) => ({
      ...entry,
      handle: entry.handle.replace("ref:1:", "ref:2:"),
    })),
    "",
  );
  assert.equal(
    updated.find((node) => node.label === "main").id,
    tree.find((node) => node.label === "main").id,
    "row identity survives snapshot generation changes",
  );
  const deep = referenceTree(
    [ref("deep", Array(2000).fill("nested").join("/"))],
    "",
  );
  let node = deep[0],
    depth = 0;
  while (node.children.length) {
    node = node.children[0];
    depth++;
  }
  assert.equal(depth, 24);
  assert.ok(node.label.includes("/"));
  assert.equal(node.reference.id, "deep");
  console.log(
    "PASS: grouped ref counts, Unicode/name/OID filters, prototype/HTML literals, byte-distinct identities, stable rows and bounded nesting.",
  );
} finally {
  await rm(directory, { recursive: true, force: true });
}
