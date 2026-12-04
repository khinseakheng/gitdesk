# Review of the requested in-progress work

Updated 2026-12-01. The request targeted the 16 tasks already in progress: A02, A03, A05, A06, I01, I02, J02, J03, J06, J08, J09, J12, J24, J26, J27, J28. This pass advances their independently implementable foundation; it does not finish all acceptance criteria. J25 also now has actual backup/import behavior and is correctly marked in progress.

The complete 93-task ledger remains in PARITY.md and TASKS.md. Current totals: **18 in progress, 5 blocked, 70 not started, 0 verified**. A task is verified only with its full acceptance evidence, including actual native/UI workflows and screenshots. Passing authored subcomponents is not whole-task completion.

| Task | Current result | Required before verification |
|---|---|---|
| A02 | Selected executable, cancellation/progress, isolated SHA-256 capability probe and real SHA-256 fixture | Compile/run native IPC; complete reconciliation for future mutations and native UI acceptance |
| A03 | Safe repository inspection disables hooks/fsmonitor/filters; verified transports and offline policy | OS keychain/credentials, real SSH/HTTPS and unknown-host fixtures |
| A05 | Registry/session, active/Home/closed/missing restoration and real SQLite tests | Native restart/open/close/favorite workflow and screenshots |
| A06 | Shared FIFO queue, bounded generation cache, Linux native watcher, periodic fallback, journal | Native event integration; other-platform native watchers and future graph/ref cache/mutation consumers |
| I01 | Bundle config/icons, review-artifact workflow, frontend SBOM/notices and release gate; updater/rollback design | Review resolved native Cargo.lock and complete license evidence, cross-platform artifacts, signing/notarization and tested rollback |
| I02 | Safe diagnostics export, activity/recovery UI and SQLite crash recovery; English catalog | Native restart during operation, screen-reader/keyboard audit and actual screenshots |
| J02 | 19-key canonical registry, transactional scoped settings, full typed command family and backup import | Native multi-window events; profile CRUD and justified additional scopes/policy consumers |
| J03 | Six original palettes and startup/live tokens, AA principal text colors | Graph/diff/conflict/Monaco/xterm consumers do not exist yet; full surface/a11y screenshots |
| J06 | Real scale/text size/density/badges/date/notice/sidebar/toolbar consumers and panel reset | Launchpad/Agents/worktree consumers; native profile isolation and minimum-size/150% evidence |
| J08 | Default init branch is validated and consumed by actual Git init | Remote fetch/prune scheduler, fake-clock/remote integration; graph limits/lazy loading, pull/conflict/submodule consumers and safe cleanup |
| J09 | Shared selected executable, trust-gated apply, native file picker source, resolved path/version/capabilities | Compile picker; WSL execution separation, Windows config-origin controls and optional bundled Git |
| J12 | Verified noninteractive system SSH policy; no secret preferences | Real OS credential store/account clearing, selected key/generation/public key/connection testing with cancellation and isolation |
| J24 | Process-boundary offline, proxy/bypass/CA policy, mandatory TLS, redacted diagnostics | Live transport fixtures, keychain clearing, external-tool policy and signed updater/channel consumer |
| J26 | English catalog, curated fallback, locale formatting, text size/motion/labels | Optional Khmer is not offered; complete long-string/keyboard/screen-reader audit and future-screen coverage |
| J27 | Validated per-context SQLite layout; panels/native geometry, monitor clamping and legacy migration | Native geometry/permissions, full reset, profile/workspace switching and graph/terminal layouts; optional multi-window UI |
| J28 | 44 core tests, 29 SQLite tests, frontend state/backup/layout/locale tests; screenshot suite authored | Run browser/native acceptance and capture real screenshots; dependent workflows remain unfinished |

B01's folder Browse control and J09's executable Browse control are authored using narrow Tauri dialog commands. Cancel preserves the field. Selecting a repository folder does not open it automatically; selecting an executable does not run it automatically. Browser preview disables native browsing with an explanation; it has no local Git access.

## Latest continuation: B03 and native build

B03 now has actual read-only local/remote/tag/stash inventory and an interactive sidebar, with grouping, counts, filter, collapse and checked-out badges. Full raw ref bytes remain native; stable byte-derived row IDs prevent lossy-label collisions. Stash history is read from reflog OIDs. The cache now detects ref-only changes without HEAD/status changes. Core total is now **50 tests (20 unit + 30 integration)** and the ref-tree frontend suite passes. Full B03 interaction/screenshot acceptance remains pending.

## Concrete environment blockers

- Native prerequisites became available during the B03 continuation. The latest `CARGO_NET_OFFLINE=true npm run check:desktop` now **passes Rust formatting, host typechecking and Clippy**. `cargo build --manifest-path src-tauri/Cargo.toml --locked` also links a native debug binary. Earlier dependency/GLib failures below in historical progress are superseded. Running this binary with isolated temporary XDG data/config/cache directories fails GTK initialization: no usable graphical display is available. It does not verify interactive workflows.
- Resolved native Tauri 2.13.0 and frontend API 2.12.5 still need alignment. The earlier update attempt failed DNS EAI_AGAIN; offline cached npm metadata still reports 2.12.5. No version has been fabricated or CLI check bypassed.
- Chromium UI testing still exits 1 on denied setsockopt/CDP ECONNRESET. No screenshot has been generated or fabricated.
- Development packaging prerequisites pass; release mode rejects incomplete license evidence. SBOMs cover 190 npm and 422 Cargo lockfile components. Recorded gaps: 138 native license-evidence items and 69 optional/uninstalled npm notices. No workflow or signed artifact has been published. Signing details remain pending.

## Next dependency-ordered work

Run the now-compiled native host in a graphical desktop environment, align supported Tauri versions, then exercise native folder/executable selection, settings CAS, monitor events, interrupted clone and geometry restore against temporary fixtures. Run the authored browser matrix in a permitted Chromium environment and capture actual screenshots. Finish keychain/verified authentication and the remote-operation service before introducing auto-fetch; finish graph/editor/terminal consumers before registering controls for those features. These are remaining implementation tasks, not only testing blockers.
