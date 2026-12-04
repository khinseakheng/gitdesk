import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";
const { outputText } = ts.transpileModule(
  await readFile("src/features/tags/detailsCache.ts", "utf8"),
  {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  },
);
const { TagDetailsCache } = await import(
  `data:text/javascript,${encodeURIComponent(outputText)}`
);
const deferred = () => {
  let resolve, reject;
  const promise = new Promise((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
};
const value = (repoId, referenceHandle, oid = "a".repeat(40)) => ({
  repoId,
  referenceHandle,
  oid,
});
let clock = 0,
  calls = 0;
const first = deferred();
const cache = new TagDetailsCache(
  async (repo, handle) => {
    ++calls;
    return calls === 1 ? first.promise : value(repo, handle);
  },
  () => clock,
  2,
);
const pending = cache.get("repo-a", "ref:1:0");
assert.strictEqual(pending, cache.get("repo-a", "ref:1:0"));
await Promise.resolve();
assert.equal(calls, 1);
clock = 10_000;
first.resolve(value("repo-a", "ref:1:0"));
await pending;
clock = 39_999;
await cache.get("repo-a", "ref:1:0");
assert.equal(calls, 1);
clock = 40_000;
await cache.get("repo-a", "ref:1:0");
assert.equal(calls, 2);
await cache.get("repo-b", "ref:1:0");
assert.equal(calls, 3);
await cache.get("repo-a", "ref:2:0");
assert.equal(calls, 4);
await cache.get("repo-a", "ref:1:0");
assert.equal(calls, 5); // evicted by the two-entry bound
const old = deferred();
let reads = 0;
const refreshing = new TagDetailsCache((repo, handle) =>
  ++reads === 1 ? old.promise : Promise.resolve(value(repo, handle, "new")),
);
const earlier = refreshing.get("repo", "ref:1:0");
await Promise.resolve();
assert.equal((await refreshing.get("repo", "ref:1:0", true)).oid, "new");
old.reject(new Error("obsolete read failed"));
await assert.rejects(earlier);
assert.equal((await refreshing.get("repo", "ref:1:0")).oid, "new");
assert.equal(reads, 2);
let wrong = true,
  attempts = 0;
const isolated = new TagDetailsCache(async (repo, handle) => {
  ++attempts;
  return value(wrong ? "other-repo" : repo, handle);
});
await assert.rejects(isolated.get("repo", "ref:1:0"), /different selection/);
wrong = false;
assert.equal((await isolated.get("repo", "ref:1:0")).repoId, "repo");
assert.equal(attempts, 2);
const wrongGeneration = new TagDetailsCache(async (repo) =>
  value(repo, "ref:99:0"),
);
await assert.rejects(
  wrongGeneration.get("repo", "ref:1:0"),
  /different selection/,
);
const gate = deferred();
let admitted = 0;
const bounded = new TagDetailsCache(async (repo, handle) => {
  ++admitted;
  await gate.promise;
  return value(repo, handle);
});
const active = [0, 1, 2, 3].map((index) =>
  bounded.get("repo", `ref:1:${index}`),
);
await assert.rejects(bounded.get("repo", "ref:1:4"), /busy/);
assert.equal(admitted, 4);
gate.resolve();
await Promise.all(active);
await bounded.get("repo", "ref:1:4");
assert.equal(admitted, 5);
console.log(
  "Tag details cache: deduplication, completion TTL, capacity, generation/repository isolation, refresh races, retry and four-read admission limit passed.",
);
