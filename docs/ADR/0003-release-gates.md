# ADR 0003: Distribution and verification gates

Date: 2026-12-01. Status: design only, I01 unverified.

Start automated source checks across Linux/macOS/Windows early. Core tests use temporary repositories only. Frontend build checks are separate from native build checks so missing native dependencies do not appear as frontend success. A real application acceptance run must exercise the Tauri binary, not a mocked browser IPC adapter.

The browser suite loads actual bundled assets as a local HTML preview and speaks Chrome DevTools Protocol through pipes; it requires an installed Chromium executable. `GITDESK_CHROMIUM` selects that executable. No local HTTP port is needed. This environment denies required Chromium socket operations, so screenshots and browser results are pending. Browser mode has no Git access and must never fabricate repository contents.

Desktop Cargo.lock must be resolved and reviewed in a network-enabled environment. Release gates additionally require a dependency license inventory and SBOM, platform-native tests, native artifact smoke tests, platform signing and notarization where applicable, and accessibility checks. CI source is authored but not evidence that its jobs passed.

Installer bundling is configured for review artifacts; actual packaging is blocked until the native lockfile and prerequisites are available. The manually triggered packaging workflow uploads artifacts for review and never publishes a release. No updater is installed. Future updates require signed manifests/artifacts, explicit rollout policy, preservation of user repositories and SQLite migration backups. A rollback must never downgrade a database without a compatible schema or tested backup restoration. Release credentials remain in release-environment secret storage, not this repository.


The current inventory covers the npm lockfile only and includes installed notice text. A frontend-only inventory is not a native SBOM. `scripts/release-gate.mjs` refuses packaging without desktop Cargo.lock and refuses release mode without the native inventory and signing inputs. These are prerequisite checks, not signature-verification evidence.

Updater design follows [Tauri's signed updater model](https://v2.tauri.app/plugin/updater/): pin the public verification key in the application, keep signing keys in release secret storage, verify artifacts before installation, and use an HTTPS update endpoint. Platform installer signing is a separate requirement. Do not add a working-looking update-channel setting before a service consumes it. No key has been generated and no endpoint has been configured.

Before an update, wait for active operations to finish, persist the workspace, close SQLite and create a versioned consistent backup of application data. Do not back up, modify, or delete user Git repositories as part of an application update. Stage an independently verified installer and keep the last compatible installer until the new version passes a restart/open/clone/settings smoke test. A failed update should leave the current installation usable; the UI must explain failure without implying Git operations rolled back.

For rollback, the current host rejects newer SQLite schemas. Reinstalling an older binary must not run against an incompatible database. Restore only a tested application-data backup compatible with that binary, with user confirmation and a separate copy of the newer data preserved. Reconcile interrupted operations by inspecting existing destinations, never by removing index locks or resetting refs automatically. This rollback plan has not been exercised on a signed artifact and remains an I01 acceptance gap.


Latest environment evidence: desktop Cargo.lock is now present and native Linux dependency resolution succeeds with `--locked --offline`. Native checking stops at missing GLib pkg-config data, before host typechecking. The native lockfile SBOM covers all 422 entries and its graph; cached package manifests/notices leave 138 explicit evidence gaps. Development packaging prerequisites pass, while release mode rejects incomplete native license evidence. Frontend API 2.12.5 must be aligned with resolved Tauri 2.13.0; the attempted npm update failed with DNS EAI_AGAIN. The concurrent desktop-launcher changes already present in the workspace are preserved.

Cargo manifest license expressions and license-file handling follow the [Cargo manifest reference](https://doc.rust-lang.org/cargo/reference/manifest.html#the-license-and-license-file-fields). The inventory retains original declarations and normalizes historical slash-separated alternatives to SPDX OR in the SBOM. An absent source/license is recorded as missing, never replaced with an invented attestation.
