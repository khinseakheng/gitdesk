import { access, readFile, writeFile } from "node:fs/promises";
import process from "node:process";
const mode = process.env.GITDESK_PACKAGE_MODE ?? "development";
if (!["development", "release"].includes(mode))
  throw new Error("Packaging mode must be development or release.");
await access("src-tauri/Cargo.lock").catch(() => {
  throw new Error(
    "Desktop Cargo.lock is missing. Resolve, review and retain the native dependency lockfile before packaging.",
  );
});
if (mode === "release") {
  if (process.platform === "darwin") {
    for (const name of [
      "APPLE_CERTIFICATE",
      "APPLE_CERTIFICATE_PASSWORD",
      "APPLE_SIGNING_IDENTITY",
      "APPLE_ID",
      "APPLE_PASSWORD",
      "APPLE_TEAM_ID",
    ])
      if (!process.env[name])
        throw new Error(
          `Release signing/notarization requires ${name} in the release environment.`,
        );
  } else if (process.platform === "win32") {
    for (const name of ["GITDESK_SIGNING_THUMBPRINT", "GITDESK_TIMESTAMP_URL"])
      if (!process.env[name])
        throw new Error(
          `Release signing requires ${name} and an installed signing identity.`,
        );
    if (!/^[0-9a-fA-F]{40,64}$/.test(process.env.GITDESK_SIGNING_THUMBPRINT))
      throw new Error("Invalid signing certificate thumbprint.");
    const timestamp = new URL(process.env.GITDESK_TIMESTAMP_URL);
    if (
      timestamp.protocol !== "https:" ||
      timestamp.username ||
      timestamp.password
    )
      throw new Error(
        "Timestamp service must use HTTPS without URL credentials.",
      );
    await writeFile(
      "src-tauri/tauri.release.conf.json",
      JSON.stringify(
        {
          bundle: {
            windows: {
              certificateThumbprint: process.env.GITDESK_SIGNING_THUMBPRINT,
              digestAlgorithm: "sha256",
              timestampUrl: timestamp.href,
            },
          },
        },
        null,
        2,
      ),
    );
  }
  const inventory = JSON.parse(
    await readFile("docs/artifacts/dependency-licenses.json", "utf8"),
  );
  if (!inventory.nativeLockfileIncluded || !inventory.nativeInventoryComplete)
    throw new Error(
      "Native SBOM and dependency license evidence must be complete before a release. Lockfile coverage alone is not a release attestation.",
    );
}
console.log(
  mode === "release"
    ? "Release prerequisites present; platform verification is still required."
    : "Development packaging prerequisites present. Artifacts are not a signed production release.",
);
