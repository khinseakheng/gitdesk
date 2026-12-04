# Screenshot evidence

No implementation acceptance screenshots have been captured. A Chrome for Testing binary was discovered on 2026-12-03 in the local Playwright cache. The test launcher now discovers system browsers or cached Playwright Chromium automatically (explicit `GITDESK_CHROMIUM` still wins). Current UI runs find the browser but fail before assertions with `setsockopt: Operation not permitted` / `ECONNRESET`. Earlier `spawn chromium ENOENT` runs used only PATH lookup. The sandbox denies socket operations required by Chromium (including headless, no-sandbox and pipe-based CDP), and denies localhost listener creation. Do not replace this gap with illustrations or reference-product screenshots.

After `npm run build`, run `GITDESK_CHROMIUM=/path/to/chromium npm run test:ui` in a supported environment. The suite is intended to capture actual compiled frontend welcome screens at 1440x900 dark/light and 1024x700 light, plus the native-required open dialog. The suite itself has not run past browser startup here.

Those browser images are UI evidence only. A01/A03/A05/A06/B01 additionally need screenshots and workflow verification from the actual Tauri application with temporary repositories. Native workflow evidence is still pending.

Remote tag deletion (2026-12-03, D09): sidebar and graph context actions, server/local mismatch warning, confirmation, busy/error states and minimum-size keyboard layout still require actual native screenshots. The current build again failed npm run test:ui at Chromium startup with read ECONNRESET / setsockopt: Operation not permitted, before any UI assertions. Native mutation fixtures are behavioral evidence only.

Remote-only tag browsing (2026-12-03, D09): actual screenshots remain pending for Tags → Browse remote tags, empty/loading/filter/mismatch/review states and small-window/scaled layout. The final build failed npm run test:ui before assertions with Chromium read ECONNRESET / setsockopt: Operation not permitted. Real Git fixtures verify behavior but do not replace native UI acceptance.

Local tag branch/checkout (2026-12-03, D01/D09): native screenshots are still required for References/graph tag context actions, resolved-source branch dialog, optional switch, detached confirmation and refusal/busy states at normal/minimum/scaled sizes. The final build again failed npm run test:ui at Chromium startup (read ECONNRESET / setsockopt: Operation not permitted), before assertions. Real Git preservation/race/SHA-256 fixtures do not replace visual/native interaction acceptance.

Local tag details/hover (2026-12-03, D09): actual screenshots and native interaction acceptance remain pending for References/graph hover/focus, plain-text annotation/tagger/signature state, object-copy/jump, captured-source notice and narrow/scaled layout. npm run test:ui again failed at Chromium startup (read ECONNRESET / setsockopt: Operation not permitted), before assertions. Core and cache fixtures are not graphical acceptance evidence.

Existing lightweight-tag annotation (2026-12-04, D09): actual native screenshots/interaction remain pending for sidebar/graph Annotate tag, source/identity review, UTF-8 byte limits, confirmation reset, busy/error/success states and narrow/scaled layout. npm run test:ui failed at Chromium startup (read ECONNRESET / setsockopt: Operation not permitted), before assertions. Git transaction/SQLite fixtures are not graphical acceptance evidence.

Explicit ref-transaction audit (2026-12-04, C05/D02/D03/D09): this safety-only slice adds no screen. Actual native screenshots/interaction remain pending for commit/amend, lightweight tag mutations, prune and server-success/local-reconciliation refusal presentation. All 212 core tests pass, including 15 audit fixtures; these are not visual acceptance. npm run test:ui on the final build failed before assertions at Chromium startup (read ECONNRESET / crashpad setsockopt: Operation not permitted).

Annotated-tag creation safety (2026-12-04): no new screen. Native creation/refusal/retry screenshots and manual acceptance remain pending. Current compiled UI test failed at Chromium startup with ECONNRESET / setsockopt: Operation not permitted, before assertions. Native Git regressions are not graphical evidence.

Branch deletion safety (2026-12-04): native screenshot/interaction acceptance pending for updated retained-configuration confirmation, refusal/retry and sidebar/graph refresh. Automated Git fixtures do not replace screenshots.

Branch rename reconciliation (2026-12-04): actual native rename/refusal/needs-review screenshots and interactions remain pending. Current UI run failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Core race fixtures establish detection and preservation, not graphical acceptance or atomic rename exclusion.

Create-and-switch reconciliation (2026-12-04): no new screen; actual native success/refusal/inspection and dirty-file preservation screenshots remain pending. Current UI run failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Git fixtures are not graphical acceptance evidence.

Switch/detached reconciliation (2026-12-04): actual native checkout/refusal/inspection screenshots and dirty-file preservation acceptance pending. Current UI run failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). The 226 core tests are behavioral evidence only.

Lightweight-tag movement prerequisite (2026-12-04): native core only, no UI/IPC yet and no screenshots possible for this feature. Current UI smoke attempt failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Native workflow acceptance remains pending.

Tag movement IPC/recovery (2026-12-04): no UI action/dialog exposed yet; native screenshots and end-to-end interaction remain pending. Current UI smoke attempt failed at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Database/core evidence is not visual acceptance.

Lightweight-tag movement dialog/context actions (2026-12-04): actual native sidebar/graph review, consent/busy/refusal/retry, focus and narrow/scaled screenshots remain pending. Current compiled UI smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). 228 core tests and frontend checks do not establish visual acceptance.

Movement regression expansion (2026-12-04): native lock/invalid/annotation/SHA-256 fixtures pass; no visual acceptance added. Current UI attempt failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Existing movement dialog/manual screenshot requirements remain pending.

Movement target metadata (2026-12-04): native screenshots/interaction pending for subject/author preview, loading/error/consent and rapid-edit stale-response behavior. Current UI attempt failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Core metadata tests do not replace graphical acceptance.

Movement byte-name/interruption evidence (2026-12-04): native fixture coverage only, no screen changes or graphical acceptance. UI smoke again failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Movement review/native recovery screenshots remain pending.

Movement lost-acknowledgement recovery (2026-12-04): protocol fixture passes; native uncertainty message/Activity needs-review screenshots and interaction remain pending. Current UI run failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). No graphical acceptance claimed.

Readable Activity/recovery labels (2026-12-04): actual native screenshots/manual verification remain pending for labels, diagnostic disclosure and tag-movement inspection guidance. Current compiled UI smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). No graphical acceptance claimed.

Activity repository scope (2026-12-04): native screenshots/manual verification pending for active/all-repo selection, empty/loading/error states, overlapping reads and path/review isolation. Final compiled UI smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). No graphical acceptance claimed.

Activity duration display (2026-12-04): native screenshots/manual timing checks pending for recorded/running/unavailable states, locale and minimum/scaled layouts. Compiled UI smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Pure timing/storage assertions are behavioral evidence only.

Activity action lifecycle (2026-12-04): pending native screenshot/manual evidence for duplicate-action admission, pending export, stale destination responses, close/scope suppression and recovery acknowledgement. Final compiled UI smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Checks do not establish visual or interaction acceptance.

Active Git operation banner (2026-12-04, E01): native screenshots and real merge/rebase/cherry-pick/revert reopen/clear workflows remain pending, including malformed markers and linked worktrees. UI smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Marker fixtures are behavioral evidence only.

Operation-state refinement (2026-12-04, E01): actual native screenshots and manual verification pending for rebase/am subtype labels, suppressed redundant sequencer labels and malformed state. Five real conflict/reopen/abort fixture workflows passed; they do not replace graphical acceptance. UI smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted).

Selected conflict-stage metadata (2026-12-04, E01): actual native screenshots/manual selection, rebase labels, absent-stage, narrow/scaled and stale-response acceptance remain pending. Final UI smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Native stage-ID comparisons are behavioral evidence only.

Bounded conflict-stage content (2026-12-04): native screenshots/manual acceptance pending for lazy text/empty/binary/large/submodule previews, selection/hide races and keyboard/narrow/scaled scrolling. Compiled UI smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Native content fixtures do not establish graphical acceptance.

Conflict missing-side/mode coverage (2026-12-04): native index fixtures passed for absent sides, literal symlink content, submodule fallback and same-status stage changes. No UI change or native screenshot acceptance added; compiled smoke failed before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). Existing conflict inspection manual requirements remain pending.

Reviewed conflict resolution (2026-12-04, E03): actual native screenshots/interaction pending for saved-text/binary/link/deletion review, gitlink side choice, explicit consent, busy/error/stale/lock cases, rename path resolution and Activity uncertainty. Six native fixtures and 247 core tests pass; compiled UI smoke still fails before assertions at Chromium startup (ECONNRESET / setsockopt: Operation not permitted). No visual or non-Unix write acceptance claimed.

Apple Silicon smoke (2026-12-04): the compiled web app ran in Chrome and refreshed the welcome, native-access guard and preferences screenshot matrix in this directory. Those browser views do not exercise native conflict reopening.
