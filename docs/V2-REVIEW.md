# Review of the v2 implementation contract

Reviewed 2026-12-01 against v1 and the existing source.

The original A–I requirements remain intact. v2 adds R28–R31 and 28 Phase J tasks: the complete tracked scope is now **93 tasks**. M0 additionally requires the J01–J04/J08/J09/J12/J24 foundation and ongoing J28 verification. M0 is still incomplete.

Two small document corrections were applied to v2: removed a blank line that broke the reference table before R28, and updated the final execution prompt to name the v2 file. No feature requirement was removed. AGENTS.md and the ledger now refer to v2; v1 is preserved.

The preferences requirements fit the architecture, with these practical dependency limits:

- J02 is foundational. A decorative settings page or localStorage-only desktop implementation does not satisfy it. The new source has a canonical registry and revisioned SQLite service; native compilation and restart acceptance are still blocked.
- J03/J14/J15 must update real graph, diff, editor and terminal consumers when those features exist. Six original UI palettes now work through shared tokens, but those absent consumers are not claimed complete.
- J08/J09/J12/J24 span Git scheduling, executable selection, credential stores and network policy. Only the implemented consumer-backed settings are shown. Default initial branch is wired; auto-fetch, Git executable browsing, keychain actions and proxy/CA controls remain pending.
- J10 profile management is separate from preference scoping. Backend preference records support profile isolation; the current UI has only Default, and the existing repository registry is not yet profile-isolated.
- Custom themes and remapped shortcuts remain independent extensions. No proprietary theme assets or service/account compatibility is implied.
- Full J28 evidence still needs a working native build, browser screenshots, manual OS changes, screen-reader checks and dependent Git workflows. Passing SQL/domain tests is not proof of native IPC or desktop behavior.

Implemented the first v2 preferences foundation: J01/J02 source, six J03 palettes and J04 system resolution, selected J06/J08/J26 consumers and ongoing J28 tests. Exact coverage and gaps are in PARITY.md and PROGRESS.md. Nothing has been promoted to verified without its required native and UI evidence.
