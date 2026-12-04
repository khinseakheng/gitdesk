# GitDesk implementation instructions

Read `GitKraken-Codex-Implementation-v2.md` before changing this project. It supersedes v1 as the implementation contract. Preserve the original document for history. Phase J preferences must have real consumers, validation and persistence; do not implement decorative controls. Keep the complete backlog in `docs/PARITY.md` and `docs/TASKS.md`; do not narrow it to implemented features.

- Implement one dependency-ordered vertical slice at a time. Update `docs/PROGRESS.md` with exact checks, limitations and next task. Only mark verified with acceptance evidence, including actual UI screenshots.
- Native Git CLI owns Git mutations. Use argument vectors, NUL-safe parsers, typed IPC and opaque repository/path handles. Never expose a generic command runner to the frontend.
- No mandatory account, analytics, external AI, or repository uploads. Treat repositories as untrusted. Do not execute hooks, filters or tools without an explicit trust decision.
- Never commit, push, reset or delete user work without authorization. Tests create temporary repositories and must not mutate this checkout's Git state.
- Review each task's official references before starting. Record missing visual/manual verification honestly.
- Run `npm run check`, `npm run test:ui`, and `npm run check:core` after a slice. Run `npm run check:desktop` where native prerequisites are installed. Never hide failed checks.
- Rust binaries may require adding `$HOME/.cargo/bin` to PATH. Dependency/network or native-library failures are blockers, not passing checks.
- Original identity and assets only. No copied proprietary screenshots in the application.
