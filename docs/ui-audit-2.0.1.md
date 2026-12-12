# 2.0.1 P0 source audit — #26

Scope: [#26](https://github.com/lgg/Updainium/issues/26), [#18](https://github.com/lgg/Updainium/issues/18). Source checkpoint dad6db7. Preserve Updainium's design identity; no release or intermediate CI. This document distinguishes source fixes, isolated tests, and integrated/manual acceptance. It is not a Windows GUI acceptance report.

| Screen / workflow | Source changes and evidence | Remaining verification |
|---|---|---|
| Global shell / navigation | 192ffc7 restores hidden header, persistent labeled navigation, independent scroll; dad6db7 corrects workspace height; global shortcuts exclude modal/repeat events; clipboard/command errors surfaced. | Integrated Svelte and real Windows window resize/keyboard/theme checks. |
| Library / filter / search | 192ffc7 visible counts, persistent actions; f64bbac separate scroll positions for library, detail and editor; existing favorites and filtering retained. | Combined search/filter/sort and provider failure fixtures. |
| Detail / editor / release | Sticky native detail identity, exact release links, safe managed folder opener retained; dad6db7 manual/observed/last-known version labels and durable installer-opened review. | Real detail/edit/back navigation, long names, exact link and folder opening. |
| Installation / queue / history | f64bbac refuses blank registered native version as confirmed absence. dad6db7 binds verified outcome to original appIdentifier; rechecks after watcher, refuses unknown or rebound identity. Earlier P0 cancellation fixes retained. | BrowserOS setup and ZIP, ContextMenuManager standalone EXE, Ghost-Downloader 4.6.6 actual archive, install/update/repair and restart persistence. |
| Settings / backup / authentication | Jump navigation, background readback/rollback errors surfaced, unknown mode disabled; prior settings/authorization fixes retained. | Integrated preference persistence, restore/Gist and real authorization. |
| Inventory / native classification | Reviewed local observations, route/authority separation, exact identity/path/build binding, conflict and stale review. | Real native queries and classification/CLI parity. |
| Startup / services | Prior retained complete observation and read-only stale/error state; dad6db7 viewport sizing. | Real service/task/registry operations and cancellation/refresh. |
| Storage | Cancellation state labels and workspace sizing; prior cleanup restrictions retained. | Real scan/cancel and destructive cleanup confirmation. |
| Catalogs / themes / website | Existing surfaces inspected; no scope expansion in P0. | Complete ordered stages 2–4 after inherited gaps. |

## Evidence

- Exact committed libraryView module and tests, Node 22.16: 3/3 passed; strict TypeScript check of that isolated module passed. Blob hashes 218d9c49ae7f983ae3f402a2be4021e0bae62877 and fb60191ce30c2e6dedb4fe1339ae2a80fbef94f0.
- Seven library-status cases and one new operation-history binding case passed isolated JavaScript evaluation with annotations removed; the history case used an exact-string version comparison stub. Not full-suite execution.
- Isolated Chromium shell model: five viewport sizes (1280×800, 1024×768, 800×600, 640×480, 480×360), light and dark, DPR 2, 10/10 checks for persistent header, independent content scrolling and horizontal overflow. Model used relevant CSS, not built Svelte application or Windows GUI; no screenshot acceptance claimed.
- Release fixture source: tests/fixtures/builtin-release-selection.json, tests/fixtures/extraction-template-parity.json, tests/ghost-zip-integration.ps1. Ghost v4.6.6 SHA256 20e0793e19f972055b272183c895fd2cd034aea8583d8c147b49ed0086f7b568. Source archive decoder covers Store, Deflate, BZIP2, LZMA and Zstandard, including deprecated method 20. No actual Windows archive extraction or installer execution in this pass.

The full checkout is unavailable locally (GitHub DNS), Cargo and full dependencies unavailable. Final exact-source Svelte/TS/Rust/integration CI and #26 native GUI checks remain open. No desktop MCP inquiry until the owner's explicit announcement. No claim that all owner-reported installation failures have been reproduced or eliminated. Continue source-only gap work where independent of the pending integration, respecting ordered roadmap gates.

## Follow-up source regression checkpoint

- fc9e76c: independent explicit confirmed uninstall action (install/update never falls through to removal), strict native version identity, native ID filter, correct translation enabled/language preferences and full filter reset.
- 92256fc and ab69058: preserve library search/filter/scroll within the session; distinguish an unconfirmed candidate from a verified version; revalidate repair and self-update; platform-correct portable root overlap guard.
- d357262: direct operation history and batch eligibility depend on current native observation, not manual display values; cached installer launch records the durable attempt before opening. Uncertain failure remains reconciliation-required.
- Exact Git blob local tests 14/14: libraryStatus 9, libraryView 4, portablePaths 1. Strict isolated TS check passed. Native watcher, retention and self-update regression cases added but not run. Actual BrowserOS, ContextMenuManager and Ghost-Downloader acceptance remains pending final native execution. #26 remains open; no desktop MCP access or intermediate CI.
