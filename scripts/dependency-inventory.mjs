import { readFile, writeFile, mkdir, readdir, stat } from "node:fs/promises";
import { createHash } from "node:crypto";
import { join } from "node:path";
const lock = JSON.parse(await readFile("package-lock.json", "utf8"));
const components = new Map();
const inventory = [];
const notices = [];
const missingNotices = [];
for (const [path, entry] of Object.entries(lock.packages).filter(
  ([path]) => path,
)) {
  const name = path.split("node_modules/").at(-1);
  const id = `pkg:npm/${name.replace("@", "%40")}@${entry.version}`;
  const record = {
    name,
    version: entry.version,
    license: entry.license ?? "NOASSERTION",
    development: Boolean(entry.dev),
    optional: Boolean(entry.optional),
  };
  inventory.push(record);
  if (!components.has(id)) {
    const component = {
      type: "library",
      "bom-ref": id,
      name,
      version: entry.version,
      purl: id,
      licenses: [{ expression: record.license }],
      properties: [
        {
          name: "gitdesk:development-dependency",
          value: String(record.development),
        },
        {
          name: "gitdesk:optional-platform-dependency",
          value: String(record.optional),
        },
      ],
    };
    if (entry.integrity?.startsWith("sha512-"))
      component.hashes = [
        {
          alg: "SHA-512",
          content: Buffer.from(entry.integrity.slice(7), "base64").toString(
            "hex",
          ),
        },
      ];
    components.set(id, component);
  }
  try {
    const files = await readdir(path);
    const licenseFiles = files
      .sort()
      .filter((name) => /^(licen[cs]e|copying|notice)([._-]|$)/i.test(name));
    if (!licenseFiles.length) {
      missingNotices.push(`${name}@${entry.version}`);
      continue;
    }
    const texts = [];
    for (const file of licenseFiles) {
      const location = join(path, file);
      if ((await stat(location)).size > 1024 * 1024)
        throw new Error("oversized notice");
      texts.push(`${file}\n${await readFile(location, "utf8")}`);
    }
    notices.push(
      `===== ${name}@${entry.version} (${record.license}) =====\n${texts.join("\n\n")}`,
    );
  } catch {
    missingNotices.push(`${name}@${entry.version}`);
  }
}
let nativeInput = "";
for await (const chunk of process.stdin) nativeInput += chunk;
const native = JSON.parse(nativeInput);
const rootRef = `pkg:npm/gitdesk@${lock.version}`;
const document = {
  bomFormat: "CycloneDX",
  specVersion: "1.6",
  version: 1,
  metadata: {
    component: {
      type: "application",
      "bom-ref": rootRef,
      name: "GitDesk",
      version: lock.version,
    },
    properties: [
      {
        name: "gitdesk:coverage",
        value:
          "npm lockfile only; see native-sbom.cdx.json for Cargo.lock coverage",
      },
      { name: "gitdesk:release-ready", value: "false" },
    ],
  },
  components: [...components.values()].sort((a, b) =>
    a.name.localeCompare(b.name),
  ),
  dependencies: [{ ref: rootRef, dependsOn: [...components.keys()].sort() }],
};
const output = {
  schemaVersion: 1,
  coverage: native.included
    ? "frontend npm and native Cargo lockfiles"
    : "frontend npm lockfile",
  nativeLockfileIncluded: native.included,
  nativeInventoryComplete: native.complete,
  nativeComponents: native.components.length,
  nativeMissingLicenseEvidence: native.missing,
  packages: inventory.sort((a, b) => a.name.localeCompare(b.name)),
  missingLicenseMetadata: inventory
    .filter((p) => p.license === "NOASSERTION")
    .map((p) => `${p.name}@${p.version}`),
  missingInstalledNoticeText: [...new Set(missingNotices)].sort(),
};
await mkdir("docs/artifacts", { recursive: true });
await writeFile(
  "docs/artifacts/frontend-sbom.cdx.json",
  JSON.stringify(document, null, 2) + "\n",
);
await writeFile(
  "docs/artifacts/dependency-licenses.json",
  JSON.stringify(output, null, 2) + "\n",
);
await writeFile(
  "docs/artifacts/native-sbom.cdx.json",
  JSON.stringify(
    {
      bomFormat: "CycloneDX",
      specVersion: "1.6",
      version: 1,
      metadata: {
        component: {
          type: "application",
          "bom-ref": "gitdesk-native",
          name: "GitDesk native",
          version: lock.version,
        },
        properties: [
          {
            name: "gitdesk:license-evidence-complete",
            value: String(native.complete),
          },
          {
            name: "gitdesk:lockfile-sha256",
            value: native.lockfileSha256 ?? "unavailable",
          },
        ],
      },
      components: native.components,
      dependencies: [
        {
          ref: "gitdesk-native",
          dependsOn: native.components
            .filter((component) => component.name === "gitdesk")
            .map((component) => component["bom-ref"]),
        },
        ...native.dependencies,
      ],
    },
    null,
    2,
  ) + "\n",
);
await writeFile(
  "docs/artifacts/THIRD_PARTY_NOTICES.txt",
  `GitDesk dependency notices\nSource lockfile SHA-256: ${createHash("sha256")
    .update(await readFile("package-lock.json"))
    .digest(
      "hex",
    )}\nNative inventory: ${native.included ? "Cargo.lock included" : "unavailable"}; license evidence ${native.complete ? "complete" : "incomplete; see dependency-licenses.json"}.\n\n${[...notices, ...native.notices].join("\n\n")}\n`,
);
console.log(
  `Generated ${components.size} unique frontend SBOM components; ${inventory.length} lock entries, ${output.missingLicenseMetadata.length} missing license metadata, ${output.missingInstalledNoticeText.length} optional/uninstalled notice files pending. ${native.components.length} native lockfile components inventoried; ${native.missing.length} native license-evidence gaps.`,
);
