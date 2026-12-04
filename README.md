# GitDesk

An independent, local-first visual Git desktop client. This repository starts the foundation described in [the implementation contract](GitKraken-Codex-Implementation-v2.md); the complete roadmap remains in [the parity ledger](docs/PARITY.md). **M0 is not complete.**

Implemented source includes an original React desktop shell, typed repository IPC, a Tauri host, SQLite registry/schema, and a tested native Git core. Browser preview has no repository access. Clone currently downloads objects without checkout; staging, graph history and remote mutation controls are not implemented.

## Development

Requires Node 20.19+ (or a supported newer Node), npm, Rust/Cargo and native Git 2.31+. For the desktop app, also install [Tauri 2 platform prerequisites](https://v2.tauri.app/start/prerequisites/). On Linux that includes WebKitGTK 4.1 development packages.

```sh
npm ci
npm run dev
```

Run `npm run desktop` to launch native mode. Before the first native build, resolve and review the missing desktop lockfile with `cargo generate-lockfile --manifest-path src-tauri/Cargo.toml`. This requires network access; desktop dependencies have not been compiled in the current environment. The standalone core lockfile is available.

```sh
npm run check
npm run check:core
npm run test:storage
npm run test:operations
npm run test:session
npm run test:preferences
npm run check:registry
GITDESK_CHROMIUM=/path/to/chromium npm run test:ui
npm run check:desktop
```

The desktop scripts find Cargo on PATH, then fall back to `$CARGO_HOME/bin` or the default `~/.cargo/bin`; no shell configuration change is required for a standard rustup install. Other Cargo commands still require Cargo on PATH. Storage tests require Python 3's SQLite module. The browser suite uses an installed Chromium binary via CDP pipes and needs no extra npm browser package. Native acceptance tests remain necessary even if browser tests pass.

The frontend package lock uses exact registry tarballs with integrity hashes. No external service, account or repository upload is required. Credentials are not stored by GitDesk. See [progress and environment blockers](docs/PROGRESS.md) for the exact validation state.

Preferences open from the gear, Ctrl/Cmd+, or Ctrl/Cmd+P → Open Preferences. The new view includes six original palettes, system appearance, reduced motion, scale and a default init branch. Browser preview saves nonsecret preferences locally; the authored native service uses scoped SQLite settings with atomic revision checks. Its desktop integration is still uncompiled in this environment. See [the v2 review](docs/V2-REVIEW.md) and [preferences architecture](docs/ADR/0004-v2-preferences.md) for scope and limits. All 93 contract tasks remain tracked.

When editing the canonical setting or palette JSON, run `python3 scripts/generate-preferences.py`, then the registry and preference checks. Generated files are checked in so startup and the core build do not require a runtime generator.

UI tests automatically find Chromium/Chrome on PATH or a Linux Playwright Chromium cache. Set `GITDESK_CHROMIUM` to select a specific executable. Browser startup still requires a host environment that permits Chromium socket operations.
