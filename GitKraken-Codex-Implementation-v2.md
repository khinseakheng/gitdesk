# Visual Git Desktop — Codex implementation contract

Baseline: public GitKraken Desktop documentation, November 2026; prepared December 1, 2026. Goal: high functional parity, not a claim of measured 90% parity. Build independent software with original name, icons, colors and assets. Official screenshots are external visual references only. No proprietary source, branding, license bypass or reverse engineering required.

## 1. Agent operating instructions
- Read this entire file before editing. Inspect existing repository; preserve working code. Create `AGENTS.md`, `docs/PROGRESS.md`, `docs/PARITY.md`, `docs/ADR/` and an issue/task checklist from the IDs below. Mark each feature not started, in progress, verified, blocked or deferred, with test evidence and reference URL.
- Implement in dependency order, one task or vertical slice at a time. Each slice includes backend, frontend, error handling, tests, documentation and a screenshot of the actual implementation. Never mark placeholders, mock integrations or untested workflows complete.
- Before each task, open its reference page and inspect relevant screenshots, workflow and limitations. If network access is unavailable, use the requirements here and mark visual comparison pending. Do not download or redistribute proprietary screenshots as application assets.
- Run formatting, linting, typechecking, unit/integration tests and builds after every slice. Record commands, failures and remaining gaps. Never suppress errors to make CI pass. Do not commit, push, reset or delete user's real work without authorization. Use temporary repositories for destructive tests.
- Prefer complete local workflows before cloud features. No mandatory account, analytics or AI service. Never send repository contents externally without explicit consent. Do not install external agents silently.

## 2. Reference index
All links below are official public documentation; each page contains or links to UI/workflow examples. The home page also indexes topics not individually linked here. Read release notes before freezing parity baseline.

| ID | URL | Visual/workflow reference |
|---|---|---|
| R00 | https://help.gitkraken.com/gitkraken-desktop/gitkraken-desktop-home/ | Complete documentation navigation |
| R01 | https://help.gitkraken.com/gitkraken-desktop/interface/ | Main shell, graph, left and commit panels |
| R02 | https://help.gitkraken.com/gitkraken-desktop/open-clone-init/ | Repository dialogs and sparse checkout |
| R03 | https://help.gitkraken.com/gitkraken-desktop/guide/ | First complete Git workflow |
| R04 | https://help.gitkraken.com/gitkraken-desktop/staging/ | Staging and selected lines |
| R05 | https://help.gitkraken.com/gitkraken-desktop/commits/ | WIP, commit details and amend |
| R06 | https://help.gitkraken.com/gitkraken-desktop/diff/ | Diff, blame and history |
| R07 | https://help.gitkraken.com/gitkraken-desktop/branching-and-merging/ | Branch menus, merge and conflict editor |
| R08 | https://help.gitkraken.com/gitkraken-desktop/interactive-rebase/ | Reorder and rewrite commits |
| R09 | https://help.gitkraken.com/gitkraken-desktop/stashing/ | Stash nodes and operations |
| R10 | https://help.gitkraken.com/gitkraken-desktop/tags/ | Tag management |
| R11 | https://help.gitkraken.com/gitkraken-desktop/submodules/ | Submodule panel |
| R12 | https://help.gitkraken.com/gitkraken-desktop/git-lfs/ | LFS settings and actions |
| R13 | https://help.gitkraken.com/gitkraken-desktop/git-flow/ | Gitflow configuration |
| R14 | https://help.gitkraken.com/gitkraken-desktop/worktrees/ | Multiple worktrees and WIP rows |
| R15 | https://help.gitkraken.com/gitkraken-desktop/terminal/ | Embedded terminal |
| R16 | https://help.gitkraken.com/gitkraken-desktop/pull-requests/ | PR creation and warnings |
| R17 | https://help.gitkraken.com/gitkraken-desktop/integrations/ | Hosting and issue providers |
| R18 | https://help.gitkraken.com/gitkraken-desktop/github-gitkraken-desktop/ | GitHub PR detail view |
| R19 | https://help.gitkraken.com/gitkraken-desktop/gitkraken-launchpad/ | Cross-repository dashboard |
| R20 | https://help.gitkraken.com/gitkraken-desktop/agents/ | Coding agent sessions |
| R21 | https://help.gitkraken.com/gitkraken-desktop/agent-merge-conflicts/ | Agent conflict review |
| R22 | https://help.gitkraken.com/gitkraken-desktop/preferences/ | Settings |
| R23 | https://help.gitkraken.com/gitkraken-desktop/command-palette/ | Command palette |
| R24 | https://help.gitkraken.com/gitkraken-desktop/self-hosted/ | Enterprise deployment reference |
| R25 | https://help.gitkraken.com/gitkraken-desktop/current/ | Release notes |
| R26 | https://git-scm.com/docs | Authoritative Git behavior |
| R27 | https://gitkraken.com/git-client | Product overview |
| R28 | https://help.gitkraken.com/gitkraken-desktop/themes/ | Built-in/system themes; legacy custom themes currently disabled |
| R29 | https://help.gitkraken.com/gitkraken-desktop/profiles/ | Profile settings and identity |
| R30 | https://help.gitkraken.com/gitkraken-desktop/terminal/ | Terminal preferences screenshot |
| R31 | https://help.gitkraken.com/gitkraken-desktop/keyboard-shortcuts/ | Platform shortcut reference |

For unlinked topics follow R00 navigation: profiles, teams, themes, keyboard shortcuts, file editing, detached HEAD, cherry-pick, squash, commit search, undo/redo, activity logs, favorites, conflict prevention, forks, hooks, hide/solo, deep links, push/pull/fetch, WSL, workspaces, signing, CI, issue trackers, AI, agent review and cleanup, enterprise and troubleshooting.

## 3. Architecture
Default stack (decision, not reference-product implementation): Tauri 2, Rust, React/TS/Vite, Tailwind, Radix/shadcn, Zustand, TanStack Query, Monaco, Canvas or WebGL, xterm.js/portable-pty, SQLite, OS credential store. Validate package compatibility and pin lockfiles. Native Git CLI is authoritative for mutations and compatibility; git2-rs optional for proven read-only optimizations. Do not mix writers. Local-first, no required server.

```text
src/                    React
  app/                  shell, routing, commands, providers
  features/             repos, graph, refs, staging, diff, conflicts, history,
                        remote, worktrees, terminal, providers, launchpad, agents
  shared/               UI, typed IPC client, errors, query keys, shortcuts
src-tauri/src/
  commands/             Tauri typed boundary
  domain/               models, validation, operation plans
  git/                  runner, parsers, graph, refs, index, sequencer
  services/             watchers, queue, cache, journal, auth, terminal, agents
  providers/            github, gitlab, bitbucket, azure, issues
  storage/              SQLite migrations and settings
  security/             trust, credentials, redaction, policy
  platform/             filesystem, paths, WSL, shell, keychain
  lib.rs
fixtures/               deterministic repo generators
 tests/                  Rust integration and UI end-to-end
 docs/                   progress, parity, ADR, screenshots
```

IPC contract: typed RepoId, WorktreeId, Oid (not fixed 40 characters), OperationId, SnapshotVersion, RepoStatus, Ref, Commit, DiffFile, Hunk, OperationPlan, GitError. Commands: repo_open/clone/init/list/close; repo_snapshot; graph_page; refs_list; diff_get; index_stage/unstage/apply_patch; commit_create; operation_preview/start/cancel/status; terminal_open/write/resize/close; provider_request; agent_start/stop. Events operation_progress/completed, repo_changed, terminal_data, agent_state. Include repo and worktree IDs in events; ignore stale generations. Do not expose arbitrary command execution via generic frontend IPC; terminal is an explicit separate privileged user action.

Git runner: spawn executable with argument vector, no shell concatenation. Use `git -C` or explicit cwd, `--` where supported, validate refs, avoid option injection. Parse machine output (`status --porcelain=v2 -z`, `for-each-ref`, `cat-file --batch`, `diff --raw -z`, `worktree list --porcelain -z`). Support unusual paths, non-UTF8 paths through opaque handles, CRLF, binary files, symlinks, SHA-256 when supported, unborn HEAD, detached HEAD, bare/shallow repositories and linked worktrees. Use capabilities/version detection. Serialize mutations per shared repository and coordinate index-specific operations. Debounce filesystem notifications including gitdir and common-dir changes. Handle cancellation of subprocess trees; reconcile state after interruption. Never remove index.lock automatically.

Data: SQLite for recents, settings, profiles, workspaces, favorites, cached metadata, journal (pre/post refs, recovery data, status), migrations. Git remains source of truth. Tokens/passphrases in keychain only. Redact credentials, URLs with auth, file content from logs. Cache keyed by repo/worktree, object ID, snapshot generation and options. Use bounded memory and lazy fetches. Handle external changes without overwriting user edits.

## 4. UI specification
Desktop shell (original design): top app menu/tab strip 36–44px, toolbar 48px, resizable left sidebar default 240px, central graph flexible, right inspector default 340px, status bar 24px. Optional diff/terminal bottom or central split. Design at 1440x900 and minimum 1024x700; collapse sidebars rather than clipping. Keyboard accessible, tooltips, visible focus, light/dark/system themes, high contrast, scalable typography. Persist layout per workspace. No color-only status.

```text
+ Repo tabs / workspace / settings / search -----------------------------+
| Undo Redo | Fetch Pull Push | Branch | Stash Pop | Terminal             |
+----------------+--------------------------------+---------------------+
| Filter refs    | Graph | Message | Author | Date | WIP / Commit detail |
| Local branches |  o----* WIP                    | Staged / Unstaged   |
| Remotes        |  |  / o feature                | File list           |
| Worktrees      |  o /  |                        | Diff / message      |
| PRs / Issues   |  o----o main                   | Commit button       |
| Tags / Stashes |  |                             |                     |
+----------------+--------------------------------+---------------------+
| Status / operation / sync / zoom / diagnostics                        |
+-----------------------------------------------------------------------+
```

Every screen must define loading, empty, error, offline, disabled and success states; modal focus trap and ESC behavior; actionable errors and recovery. Menus are contextual to current repo/ref/file state. Drag/drop must have keyboard/menu equivalent. For destructive operations show target, effect and alternatives, and require explicit confirmation. Do not promise universal undo.

## 5. Task backlog and acceptance criteria
Priority P0 core; P1 advanced local; P2 collaboration; P3 agents/enterprise. Each item is a separate implementation task. For every task: reproduce documented workflow in independent UI, add positive/negative tests, compare final Git state using native CLI, capture screenshot and update parity ledger.

### Phase A — foundation

| Task | Requirements / UI | Acceptance | Ref |
|---|---|---|---|
| A01 P0 | Scaffold cross-platform app, typed IPC, CI, dev scripts, original app identity | Clean checkout builds; frontend and Rust checks pass | R00 |
| A02 P0 | Git discovery/version, runner, cancellation, progress, structured errors | Real Git commands run with spaces/unicode paths; errors classified; cancel reconciles state | R26 |
| A03 P0 | Trust repository prompt, credentials, SSH/HTTPS, agent/keychain, host key/cert validation | Reject untrusted hosts; no secrets in logs; no insecure TLS defaults | R17 |
| A04 P0 | Shell, tab bar, toolbar, sidebar, graph and inspector split, status, settings | Resizable layout persists; keyboard navigation works | R01 |
| A05 P0 | Repo registry, SQLite, migrations, recent/favorites, tabs | Reopen app restores existing repos, missing paths handled | R02 |
| A06 P0 | Watchers, repo/worktree locks, cache invalidation, activity log | External commit/status changes appear; simultaneous writes serialized | R26 |

### Phase B — repository and graph
| Task | Requirements / UI | Acceptance | Ref |
|---|---|---|---|
| B01 P0 | Welcome screen, open folder, clone URL, choose destination, init branch, optional README/gitignore | Open nested folder correctly; clone progress/cancel; init unborn repo; nonempty destination error | R02 |
| B02 P1 | Clone options depth, branch, recursive submodules; sparse checkout paths; bare/shallow support indicators | Sparse checkout updates correctly; shallow history boundaries visible | R02 |
| B03 P0 | Ref tree local/remotes/tags/stashes; grouped slash names, counts, checked-out badges, filter, collapse | Ref hierarchy updates after mutation and external Git changes | R01 |
| B04 P0 | Commit DAG: OID, ordered parents, author/date/message, refs, HEAD, merge edges | All parents correct including octopus merges and disconnected roots; deterministic lanes | R01 |
| B05 P0 | Graph virtualization, colored lanes, ref labels, WIP row, stash nodes, tooltip, scroll/zoom, columns | 100k commit benchmark passes target; no missing edges across page boundaries | R01 |
| B06 P1 | Graph find by message/hash/author, hide/solo refs, jump to ref, closest-ref hints, filters | Hidden refs do not corrupt topology; selected commits remain identifiable | R00 |
| B07 P0 | Commit inspector with parents, author/committer, timestamps, SHA copy, changed files, open parent | Merge parent selection produces correct diff; root diff works | R05 |
| B08 P1 | Commit comparison (two refs/commits), range selection, graph context menus, drag/drop branch operations | Preview correct direction; cancel leaves refs untouched | R07 |

### Phase C — files and commits
| Task | Requirements / UI | Acceptance | Ref |
|---|---|---|---|
| C01 P0 | WIP node with staged/unstaged/untracked/conflicted file groups, badges and counts, filters | Mixed staged/unstaged edits to same file displayed accurately | R04 |
| C02 P0 | Stage/unstage files or all; multi-select; rename/delete handling | CLI index matches selection; unborn HEAD works | R04 |
| C03 P0 | Unified and split diffs, syntax colors, line numbers, whitespace controls, word wrap, binary preview | Correct old/new content for additions, deletions, rename and CRLF | R06 |
| C04 P1 | Stage/unstage hunk and selected lines, patch preview, stale-patch detection | Partial edits stage only selected content; failed patch does not change unrelated files | R04 |
| C05 P0 | Commit summary/body, templates, coauthors, amend, commit validation, signing status | Commit tree/message/author match preview; hooks failures surfaced; amend explicit | R05 |
| C06 P1 | Discard tracked changes/file/hunk, delete untracked, ignore patterns, open in editor | Explicit confirmations; unrelated files untouched; ignore updates correct file | R00 |
| C07 P1 | File history, blame, inspect historical versions, compare revisions, edit text | Blame links to correct commit; external edits detected before save | R06 |
| C08 P1 | Image diff, binary metadata, symlink and submodule pointer diff, large file limits | No binary text corruption; oversized content handled without UI freeze | R06 |

### Phase D — branches, remote and history rewrite
| Task | Requirements / UI | Acceptance | Ref |
|---|---|---|---|
| D01 P0 | Create branch at commit, checkout, rename, delete, upstream tracking, detached HEAD | Branch/ref changes match Git; dirty checkout preserves data or reports refusal | R07 |
| D02 P0 | Add/edit/remove remote, fetch, prune, pull strategy, push, upstream, progress | Local bare remote integration tests verify refs and ahead/behind | R00 |
| D03 P1 | Push selected branch, delete remote branch, force-with-lease, tag push | Stale lease rejects; explicit target remote/ref shown; no default force | R00 |
| D04 P0 | Merge preview, normal/fast-forward/no-ff/squash modes, conflict status, abort | All modes tested; squash stages changes without implicit commit | R07 |
| D05 P1 | Rebase onto branch/commit, progress, continue/skip/abort, dirty tree checks | Conflict and success flows verified; abort restores original state where Git permits | R07 |
| D06 P1 | Interactive rebase editor: pick, reword, edit, squash, fixup, drop, reorder; preview todo | Validates actions; verifies resulting history; clear limits for merge histories | R08 |
| D07 P1 | Cherry-pick single/multiple, revert commits, reset soft/mixed/hard, merge parent selection | Correct sequence and parent handling; hard reset requires confirmation | R00 |
| D08 P1 | Undo/redo supported actions with pre/post state journal, recovery refs and reflog view | Ref moved externally blocks unsafe undo; unsupported destructive action clearly flagged | R00 |
| D09 P1 | Create lightweight/annotated/signed tags, filter, push/delete, detached checkout or branch from tag | Annotated metadata preserved; remote deletion explicit | R10 |
| D10 P1 | Stash all/selected files, include untracked option, inspect/apply/pop/drop/rename where safe | Apply preserves stash; pop conflict retains recovery; unrelated edits preserved | R09 |

### Phase E — conflict editor
| Task | Requirements / UI | Acceptance | Ref |
|---|---|---|---|
| E01 P0 | Detect merge/rebase/cherry-pick/revert conflicts and operation state after restart | Shows correct operation and conflicted paths from index stages | R07 |
| E02 P1 | Three-way editor: base, ours, theirs, editable result; per-hunk and whole-file choices, navigation | Resolves text conflicts correctly; labels explain rebase side semantics | R07 |
| E03 P1 | Add/add, modify/delete, rename and binary conflicts; mark resolved, reopen, external merge tool | Correct index result for every fixture; unresolved paths block continue | R07 |
| E04 P1 | Continue/abort/skip appropriate operation, unresolved count, diff review and diagnostics | State survives app restart; no accidental commit of unrelated changes | R07 |

### Phase F — advanced Git and desktop tools
| Task | Requirements / UI | Acceptance | Ref |
|---|---|---|---|
| F01 P1 | Worktrees list/create/switch/lock/unlock/remove/prune, independent WIP rows | Two worktrees edit independently; dirty removal refused unless confirmed | R14 |
| F02 P1 | Submodule add/init/update/sync/open, pointer status and recursive option | Parent pointer changes correctly; dirty submodule not overwritten | R11 |
| F03 P1 | LFS detection/install guidance, track/untrack patterns, fetch/pull/push, prune warning | Real LFS fixture or capability-gated test; pointer and object status correct | R12 |
| F04 P1 | Gitflow configure prefixes/base branches; start/finish feature/release/hotfix with options | Ref/tag changes match selected workflow; conflict recovery works | R13 |
| F05 P1 | Git config scopes, profiles, author identities, SSH settings, commit GPG/SSH signing, hooks | Repo/global distinction; signing failures shown; hooks respected | R00/R22 |
| F06 P1 | Terminal tabs per worktree, PTY, resize, shell selection, scrollback, copy/paste, autocomplete | Interactive commands and Ctrl+C work; process cleanup; no cross-worktree leakage | R15 |
| F07 P1 | Command palette, configurable shortcuts, menu actions, open IDE/file manager/terminal, deep links | Commands respect context and trust; keyboard-only workflows possible | R23/R00 |
| F08 P1 | Preferences: theme, zoom, graph columns, auto-fetch, diff/editor, notifications, proxies, profiles | Settings persist; auto-fetch respects offline and credential prompts | R22 |
| F09 P1 | Windows WSL2 repository adapter, Windows paths, platform shell behavior | WSL Git runs in correct distro; Windows/WSL paths never silently mixed | R00 |
| F10 P1 | Conflict prevention: preview overlap, compare upstream and branch changes, stale warning | Advisory only; never claim guaranteed absence of conflicts | R00 |

### Phase G — integrations and collaboration
| Task | Requirements / UI | Acceptance | Ref |
|---|---|---|---|
| G01 P2 | Provider abstraction with capabilities, pagination, OAuth/PAT, rate limits, cancellation and server URLs | No credentials in cache/log; separate cloud/self-managed accounts | R17 |
| G02 P2 | GitHub.com/Enterprise and GitLab.com/Self-Managed repo browse, clone, fork where supported, remote detection | Contract tests plus opt-in real provider smoke tests; on-prem host supported | R17/R18 |
| G03 P2 | Bitbucket Cloud/Data Center, Azure DevOps; generic Git remote fallback | Unsupported capabilities hidden or explained; no fictitious API behavior | R17 |
| G04 P2 | PR/MR list, create/draft, source/target, title/body, reviewers, labels, assignees; compare and conflict hints | Correct source/target including forks; auth/validation errors; no accidental publish | R16 |
| G05 P2 | PR detail: files, commits, comments/reviews, CI checks, approvals, merge/close/reopen where supported | Provider permissions and branch protections honored; merge preview and confirmation | R18 |
| G06 P2 | Issues from GitHub/GitLab/Jira/Data Center/Trello; search/filter, details, links, branch from issue | Paginated list; provider capability tests; offline cached indicator | R17/R00 |
| G07 P2 | Local workspaces, multi-repo view, favorites, open/fetch batch, workspace filtering | Per-repo result and cancellation; failed repo does not block others | R00 |
| G08 P2 | Launchpad: grouped PRs needing review, blocked, merge-ready, WIP and issues; personal/team filters | Data derived from provider state; stale/offline indicators; links to details | R19 |
| G09 P2 | Optional team/workspace sync and activity/conflict signals, user permissions | Opt-in service only; tenant isolation; no code uploads by default | R00 |

### Phase H — AI and coding agents
| Task | Requirements / UI | Acceptance | Ref |
|---|---|---|---|
| H01 P3 | Detect installed Codex CLI, Claude Code, Copilot CLI, Cursor CLI, Gemini CLI, OpenCode using explicit adapters | Show availability/version; no automatic installation or credential capture | R20 |
| H02 P3 | Agent view, create session from branch in dedicated worktree, launch PTY, prompt, setup command approval | Each session isolated; setup preview; cancellation stops child process tree | R20 |
| H03 P3 | Session states starting/running/waiting/exited/failed, terminal output, changed file counts and graph linkage | State matches observable process events; unknown state not fabricated | R20 |
| H04 P3 | Review agent diffs, commit cleanup, cherry-pick/merge/rebase, undo supported actions, worktree cleanup | User reviews before integration; dirty worktree protected | R20/R21/R00 |
| H05 P3 | Optional AI commit/stash messages, PR descriptions, change explanations and conflict suggestions | Explicit provider and context preview; no secrets; proposed output editable; never auto-apply | R00/R21 |
| H06 P3 | Agent comparison and integration branch conflict workflow; verify builds/tests before PR | No automatic merge of unreviewed output; preserve agent branches | R21 |

### Phase I — distribution and enterprise
| Task | Requirements / UI | Acceptance | Ref |
|---|---|---|---|
| I01 P0 | Installers, portable dev build, signed releases and updater design, dependency licenses, SBOM | CI platform build matrix; signed artifacts in release environment; rollback plan | R00 |
| I02 P1 | Diagnostics, redacted activity export, crash recovery, accessibility, localization architecture | No secrets exported; keyboard/screen reader audit; restart mid-operation tested | R00 |
| I03 P3 | Optional self-hosted workspace/team service, enterprise SSO, admin policy, offline deployment | Documented threat model, audit, tenant isolation, offline Git remains usable | R24 |
| I04 P3 | Proxy, custom CA, enterprise policy for integrations/AI/agents, deployment docs | Valid custom CA works; invalid cert refused; policies enforced backend-side | R24/R17 |

### Phase J — preferences, themes and personalization

Implement J01–J04, J08–J09, J12, J24 and the relevant J28 tests alongside Phase A (before dependent features); implement other settings alongside their owning features, not as a final cosmetic pass. P0 settings must work before shipping M1. Settings for unavailable features must explain the dependency or remain hidden. Every task includes real persistence, IPC, UI, tests and documentation. Reference IDs R28–R31 below supplement R22. Custom themes and remappable shortcuts are independent enhancements, not assertions of current GitKraken parity.

**J01 P0 — Preferences shell (R22/R01).** Gear button top right, native menu and command palette entry; resizable settings view with searchable left navigation, category heading, labeled controls, descriptions, scope indicator, reset actions and error feedback. Categories: General, Profiles, SSH, Integrations, Appearance, Editor, Terminal, External Tools, Notifications, Shortcuts, Signing, Agents, Privacy, Network, Experimental, Organization, Repository, Backup, Accessibility. Search matches labels, aliases and descriptions; keyboard navigation, focus return, unsaved-change prompt for staged forms. Acceptance: navigate every available category, search `theme` and `fetch`, close/reopen without losing applied changes; no dead controls.

**J02 P0 — Typed settings service (R22/R29).** Rust registry with key, type, default, scope, allowed values/range, validation, sensitivity, apply mode, schema version, help/reference. Scopes: application, profile, workspace, repository, worktree where justified. Resolve policy constraints then explicit supported scope overrides then defaults; display effective value and source. SQLite transactional writes with revision checks; broadcast changes across windows; migrations preserve unknown keys without executing them. Store secrets in keychain, not settings JSON. IPC settings_list/get/set/reset/batch/export/import/subscribe with typed errors and revision. Distinguish app settings from actual Git config; read Git config origin and scope, never rewrite global config without explicit consent. Acceptance: restart, profile switch, concurrent edits, migration, invalid values and failed storage writes tested; no cross-profile leaks.

**J03 P0 — Built-in themes (R28).** Ship original Light, Dark, Midnight, Nord-inspired, Dracula-inspired and High Contrast palettes. CSS semantic tokens for surface, text, border, accent, focus, selection, hover, disabled, status, overlay; separate graph lane palette, diff add/remove/context and conflict colors, Monaco syntax and xterm ANSI 0–15. Theme selector with preview swatches and instant application; persist per profile. Canvas redraw, editor theme and terminal theme update without losing selection, scroll or terminal session. Acceptance: all surfaces, dialogs, menus, tooltips, graph and editors update; WCAG AA text contrast and non-color indicators; no flash of incorrect theme on launch.

**J04 P0 — System appearance (R28).** Mode light/dark/system, preferred light/dark palette, listen to OS appearance changes, support high-contrast preference and reduced motion. Explicit theme overrides system. Toggle from command palette. Acceptance: mocked and manual OS change applies live to all windows, persists mode and does not override explicit theme.

**J05 P1 — Custom theme studio (R28; extension).** JSON/JSONC versioned schema with id/name/scheme/base/tokens/graph/editor/terminal; allowlisted token values, color parser, bounded file size, no arbitrary CSS/JS/URLs, no network access. Import from file, duplicate built-in, edit colors and typography, preview graph/diff/forms/terminal, contrast warnings, save/rename/delete/export, reset token, optional local file watch with debounce. Built-ins immutable; missing tokens inherit base; invalid import retains last valid theme. Acceptance: import/export round trip, malformed/oversized input rejected, editing live and restart persistence, deletion of active theme falls back. Do not distribute proprietary theme assets.

**J06 P1 — Appearance (R22/R01).** UI scale 80–150%, font size, compact/comfortable density, avatar or initials, date locale/relative/absolute format, notification corner, visibility of Launchpad and Agents, worktree tab grouping, toolbar/sidebar visibility. Preserve accessibility at minimum window size. Acceptance: each control modifies actual view, no clipping at 150%, profile isolation.

**J07 P1 — Graph appearance (R22/R01).** Toggle author, timestamp, SHA, message, refs, tags and avatars; configurable column widths/order, row height, lane width, lane colors, ref label visibility, ghost links where implemented. Separate display settings from graph retrieval limits. Render colors with shape/label distinctions. Acceptance: graph topology unaffected, selection/scroll retained, large history performance gates still pass.

**J08 P0 — Git behavior (R22/R26).** Auto-fetch 0–60 minutes (0 off), auto-prune, proactive conflict checks, optional submodule refresh, default init branch, safe .orig cleanup, initial graph count >=500, lazy loading/show-all, remember tabs, pull strategy, confirmation controls for destructive actions, extended redacted logs. Defaults favor no unexpected mutation; cleanup only known generated files with confirmation as needed. Auto-fetch pauses during incompatible operations, backoff offline, no checkout changes. Acceptance: fake clock and local remote prove interval/prune behavior; init branch correct; graph limits real; no background merge/reset.

**J09 P0 — Git executable (R22/R26).** Detect installed Git and optional legally redistributed bundled Git, show paths/version/capabilities, browse executable, validate and probe with safe arguments, support WSL distro execution, per-platform warnings. Windows long paths and CRLF options show current Git config source; explicit scope and confirmation before changing. Acceptance: invalid binary rejected; selected executable used by all Git operations; path with spaces, missing Git, WSL/Windows separation and rollback tested.

**J10 P1 — Profiles (R29).** Add/edit/duplicate/switch/delete profiles; separate preferences, tabs, identities, integrations, SSH selections, recents where appropriate. Duplicate nonsecret preferences and optionally tabs; never duplicate tokens implicitly. Switching waits for or safely detaches active operation; isolate async responses by profile generation. Acceptance: work/personal settings and accounts stay distinct; deleting active profile requires fallback and confirmation; no repository files deleted.

**J11 P1 — Identity and avatar (R29/R26).** Configure author name/email, avatar initials or optional provider image; offline fallback, optional Gravatar with consent, original local image upload enhancement. Show effective author and committer, optional explicit sync to global Git config, repository override and conditional config support. Do not silently change identities on switch; use scoped per-operation identity when selected. Acceptance: commits in fixture have expected author; external Git configuration unchanged unless explicitly requested.

**J12 P0 — SSH/authentication (R22/R17/R26).** System SSH agent or selected key path, public key display, generate key with consent using supported tools, test connection with hostname verification, manage HTTPS credentials and clear stored credentials per account or all after confirmation. Never display private key or passphrase in logs; use OS credential store. Acceptance: invalid key, unknown host, revoked credential, profile isolation and cancellation; never disable host verification.

**J13 P1 — External tools (R22).** Detect editors, diff/merge tools and terminals; custom executable and structured argument template using allowlisted placeholders for path/line/base/local/remote/result. Preview invocation, validate paths, open repo/file/line, launch external diff/merge and reconcile result. macOS executable selection, Windows paths, Linux tools. No shell interpolation by default; shell commands require explicit approval. Acceptance: fixture paths with spaces and metacharacters passed literally; missing tool clear error; merge result only staged after review.

**J14 P1 — Editor and diff preferences (R22/R06).** Font family/size, tab width, indentation, line numbers, wrap, syntax highlighting, whitespace markers, EOL display, side-by-side/unified diff, ignore whitespace display, context lines, minimap optional. View settings must never change file content; EOL conversion separate explicit edit. Acceptance: Monaco changes live, patch staging stays correct despite display filtering, binary and large-file fallback works.

**J15 P1 — Terminal preferences (R30).** Font, size, line height, cursor shape/blink, ANSI palette, dim unfocused, scrollback limit, copy/paste shortcuts, autocomplete opt-in, shell selection (PowerShell/cmd/WSL/bash/zsh/custom), cwd policy. Existing session keeps shell until new session; theme/font apply live. Acceptance: PTY resize correct, terminal output retained, WSL cwd correct, pasted multiline commands warn if configured; no secret telemetry.

**J16 P1 — Notifications (R22).** In-app toast and OS notifications per event (operation success/failure, conflicts, fetch, PR, agent completion), position, duration, quiet mode, optional sound, marketing opt-in default off. Permission status and test notification; deduplicate events; sensitive repository data hidden from OS notifications by default. Acceptance: disabled categories silent, actionable errors still visible in operation log, OS denial handled.

**J17 P1 — Shortcut manager (R31/R23; remapping extension).** Searchable categorized command registry with platform defaults, capture new key chord, collision detection by context, reserved OS shortcuts, reset single/all, import/export nonsecret mappings. Use same command IDs for toolbar/menu/palette; avoid intercepting editor typing and terminal keys. Acceptance: Ctrl/Cmd+P works; conflicts shown before save; remapped commands persist and execute correct context action.

**J18 P1 — Repository preferences (R22/R02/R11/R12/R13).** Effective Git identity, commit templates, encoding, hooks and trust status, Gitflow branch names, LFS settings, submodule behavior, issue mapping, sparse checkout, team view, agent setup commands and worktree WIP node visibility. Show actual Git config and source; distinguish repo-wide common config from worktree-specific settings. Preview mutations, confirm and reconcile. Acceptance: two repos retain different settings; external config changes refresh; no automatic hook/setup execution from untrusted repo.

**J19 P1 — Signing (R22/R26).** GPG executable/key selection, sign commits/tags defaults, key validation, signature verification state; optional SSH signing based on Git capabilities. Support pinentry/agent without collecting private secrets; show unsigned/valid/untrusted/error distinctly. Acceptance: temporary signing fixture, missing key failure, unsigned commit only by explicit choice; no fabricated verification.

**J20 P2 — Integrations (R22/R17).** Provider cards for GitHub, GitLab including self-managed, Bitbucket, Azure DevOps, Jira and other implemented providers; connect/disconnect, server URL, scopes, account, test connection, token expiry, proxy/CA policy, per-profile isolation. Acceptance: real provider smoke tests opt-in; invalid credentials and rate limiting visible; disconnect removes local secrets and explains remote revocation.

**J21 P2 — AI and agent preferences (R22/R20).** Enable AI opt-in, provider/model, endpoint, context preview, redaction, budget/usage if available; configure detected agent executables, argument arrays, worktree setup, status hooks install/remove only after consent, tool permission policy. No fake credits or GitKraken service compatibility. Acceptance: AI off means no requests; credentials keychain; untrusted setup blocked; policy applies in backend.

**J22 P3 — Organization (R22/R24).** Only with implemented independent organization service: membership, roles, teams, invitation/revocation, policy and audit. Never imply access to GitKraken accounts or licenses. Acceptance: server authorization and tenant isolation tests; disabled offline state; no mock membership presented as real.

**J23 P2 — Experimental (R22/R25).** Versioned opt-in feature flags, description, risk, dependency, restart requirement, default off, reset and safe fallback; unavailable features not presented as working. Acceptance: disabling flag restores stable path without losing repo data; backend enforces flags. Cloud patch equivalent requires separate implementation and explicit upload consent.

**J24 P0 — Privacy/network/security (R22/R24/R26).** Telemetry off by default, crash report preview, diagnostic redaction, trusted repositories, external command approvals, credential clearing, proxy settings and bypass list, custom CA file, offline mode, update channel. HTTPS validation mandatory. Acceptance: no network calls from disabled telemetry/AI, proxy and CA fixture tests, no secrets exported, policy cannot be bypassed via IPC.

**J25 P1 — Backup/reset (extension).** Export versioned nonsecret settings per profile or selected categories; preview import diff and conflicts; validate schema, atomic apply, rollback on failure, reset category/profile/all with explicit confirmation. Exclude credentials, private keys, repo content, terminal history and sensitive local paths by default. Acceptance: round trip across clean install, migration, malicious input rejection; resetting settings never deletes Git repositories.

**J26 P1 — Language/accessibility (extension).** Translation resources, English default, Khmer optional with complete critical workflow strings, locale dates/numbers, fallback, keyboard focus, screen reader labels, high contrast, reduced motion, font scaling. Acceptance: no raw translation keys, no layout truncation for Khmer and long strings, critical actions keyboard accessible.

**J27 P1 — Workspace/window layout (R01/R29).** Persist window bounds/maximized state, panel sizes, graph columns, active tab, terminal split, workspace and profile; restore within visible monitor bounds; reset layout; optional multiple windows synchronized through revisioned store. Acceptance: restart, disconnected monitor, multi-window changes, invalid bounds and deleted repo handling.

**J28 P0 — Verification (all references).** Registry-driven tests ensure each setting has valid default, validation, UI binding, effective consumer and persistence; integration tests prove actual Git behavior; screenshot matrix for themes/settings at 1024x700 and 1440x900 plus scaling; test restart, profile switching, migrations, reset, import, offline, invalid data, multi-window and OS differences. Record screenshots under docs/screenshots/preferences and evidence per J task in PARITY.md. No checkbox-only implementations. Mark unimplemented provider-dependent controls blocked, not complete.

#### Settings UI and engineering contract
- Desktop settings layout: left navigation 220–260px, searchable header, scrollable content, grouped sections, descriptions, scope chips, toggle/select/input/path picker/color swatch controls; explicit Apply for Git config, credential and executable changes; immediate validated apply for appearance. Keyboard focus and accessible errors. Design original components using reference screenshots as behavioral guidance.
- Frontend directories: `src/features/preferences/{pages,components,registry,hooks,schemas}`, `src/shared/theme/{tokens,palettes,provider,adapters}`, `src/shared/commands/`. Rust: `storage/settings.rs`, `domain/settings.rs`, `commands/settings.rs`, `services/preferences.rs`. One canonical schema generates or validates TS types; avoid duplicate default definitions.
- Suggested tables: settings(scope_type,scope_id,key,value_json,revision,updated_at), profiles(id,name,identity_json), themes(id,profile_id,schema_version,definition_json), shortcut_overrides(profile_id,command_id,context,binding), layout_state(profile_id,workspace_id,window_id,state_json). Keychain references only. Use transactions, foreign keys and migration tests.
- Example theme structure (original format): `{ "schemaVersion": 1, "id": "my-theme", "name": "My Theme", "scheme": "dark", "base": "dark", "tokens": { "surface": "#171923", "text": "#F4F4F5", "accent": "#79A9FF" }, "graph": { "lanes": ["#79A9FF", "#EAB66D", "#73C9A2"] } }`. Validate before use; missing keys inherit base, never execute expressions. Add editor and terminal token schema with documented examples.
- Acceptance for all categories: changed values reflected immediately or explicitly marked restart/new session required; persistence verified; settings scoped correctly; failure leaves previous effective value; no secrets in exports; every control documented with default, scope and side effect.

## 6. Core algorithms and implementation detail
Graph: obtain topological order with Git; maintain active lanes containing expected parent IDs. Place a row in existing matching lane or allocate new lane; connect ordered parents, keep first-parent continuity, allocate additional lanes, coalesce duplicate parent targets, release finished lanes. Persist lane boundary state across pages. Cache stable lane assignments by graph snapshot. Render only visible rows plus overscan; draw lines and nodes on Canvas, overlay virtualized accessible DOM rows for selection, text and keyboard. Test merge, octopus, orphan, shallow, multiple roots, hidden refs, duplicated targets and incremental loading. Do not use timestamps as topology.

Diff: use raw metadata plus patch data; model file status, old/new path, mode, binary flag, hunks with old/new ranges and line kinds. Generate partial patches with correct context and counts; validate against current index/worktree generation and `git apply --check` where applicable before applying. Never silently stage full file if partial operation fails. Read object content by ID, not arbitrary path interpolation. Handle paths with NUL-safe metadata and quoted patch paths.

Merge/rebase: detect MERGE_HEAD, CHERRY_PICK_HEAD, REVERT_HEAD, rebase directories and unmerged index entries; query stage 1/2/3 blobs and display operation-aware labels. Write result only to selected file, stage explicit resolution, refresh snapshot. Use Git sequencer for interactive rebase with app-controlled temporary todo/editor helpers, validate todo and avoid shell injection. Do not emulate complex Git merge algorithms unnecessarily.

Undo: record operation type, original/new ref OIDs, repo/worktree scope, timestamp and recoverability. Recovery refs only where useful; protect user data; check current state matches postcondition before inverse. Staging/commit/history changes need separate inverse implementations. Remote writes, dropped untracked files and arbitrary terminal operations may be irreversible; mark unsupported rather than pretending.

Network: use provider-native APIs, OAuth PKCE/system browser when supported, least privilege scopes, backoff and pagination, token revocation. Network operations have explicit target and progress. SSH host verification and custom CA support without disabling verification. Auto-fetch must not alter checkout.

## 7. Testing and release gates
Generate deterministic temporary repos and bare remotes; never use developer's actual repos for tests. Fixtures: empty/unborn, linear, diverged, merge/octopus, disconnected roots, detached, shallow, sparse, worktrees, submodules, LFS, conflict types, binary, CRLF, unicode/space/leading-dash paths, large history, hook failures, remote reject, expired auth, external mutation, crash mid-rebase. Compare refs, status, trees and index against native Git after every integration case. Unit tests cover parsing, lane algorithm, patch selection, validation and state machines. UI tests cover complete clone→branch→stage→commit→push→merge, conflict resolution, rebase abort, worktree switch, provider error, keyboard navigation. Provider mock tests are necessary but not proof of live integration; run opt-in sandbox accounts.

Proposed measurable targets (not observed GitKraken benchmarks): on documented 4-core/16GB SSD baseline, first graph viewport within 2s after opening warmed 100k-commit fixture; scroll p95 frame time under 20ms, no UI stall >100ms during background operations; first status for 10k tracked files within 2s warm; graph memory bounded with pagination. Record cold/warm, OS, hardware and failures; revise targets through ADR if justified. Accessibility: keyboard-only all critical actions, WCAG AA contrast, meaningful screen-reader labels, high contrast and zoom. Security: dependency scan, CSP, least-privilege Tauri capabilities, no remote page privileged IPC, trust prompts for repo hooks/config/external tools, protect secrets, safe argument handling. Keep OS/platform limitations explicit.

## 8. Execution milestones and definition of done
M0 A01–A06 + minimal B01 + J01–J04/J08/J09/J12/J24 foundation: app starts and opens real repo. M1 B03–B07 + C01–C03/C05 + D01/D02/D04/E01: usable daily Git client. M2 remaining B–F: advanced local Git client. M3 G: collaboration. M4 H: optional agent and AI functionality. M5 I and regression hardening: distribution and enterprise. I01/I02 work starts early, not only at end. Implement remaining J tasks alongside dependent features and run J28 throughout all milestones. No phase complete until applicable acceptance tests pass.

Parity ledger columns: task ID, reference URL, reference behavior, implemented behavior, priority, status, automated test, manual verification, screenshot path, gaps. Calculate verified parity separately for core, advanced, providers, agents, preferences and enterprise; report numerator/denominator and excluded features. Do not claim 90% just because tasks exist. Full coverage requires inspecting R00 remaining subpages, release notes and actual UI where legally accessible; undocumented/experimental features remain unverified. Proprietary cloud services are independent equivalents, not compatibility promises.

First Codex prompt:
> Read GitKraken-Codex-Implementation-v2.md in full. Inspect the repository, generate AGENTS.md and docs/PROGRESS.md and docs/PARITY.md from all task IDs, record architecture decisions, then implement A01–A06, B01 and Phase J foundation tasks in dependency order. Track all J01–J28 tasks; implement each preference with its actual feature consumer. Use real Git fixtures and run checks after each task. Follow official UI references, use original design assets, and do not claim features are complete without evidence. Continue through milestones in subsequent tasks using the ledger, not a rewritten reduced scope. If a feature is blocked, document why and implement other independent tasks. Never use real user repositories for destructive tests.
