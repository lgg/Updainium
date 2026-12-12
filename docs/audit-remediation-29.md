# Issue #29 remediation

Baseline: 8c57ea96e16a1a31014f95a193e67c34ee94194c. All A01–A109 remain tracked in [Issue #29](https://github.com/lgg/Updainium/issues/29); no issue is closed by this checkpoint. No intermediate CI or release.

## First implementation batch (source changes; tests not executed)

- A62: retain original ignore deadline when the displayed duration was not edited.
- A82/A91: native directory chooser for ordinary Windows installer and supported native-manager install location.
- A83/A84: editor-instance and form-binding guards around native selection/inspection and persistence; disable form during save. Remaining navigation and full interactive verification still required.
- A92/A93: split history reads from mutation eligibility; preserve last public result on page fetch failure; private results cleared before fresh read.
- A101/A102/A103: do not report enabling translation if persistence failed; keep pending dialog on Escape; frequency slider restores committed value on failure. Native model cancellation still open (A24).
- A97: navigation feedback while parent settings operation is busy; child operation lifecycle still open.

## Acceptance

Run focused editorIntegrity regressions and full existing checks only at the authorized final gate. No coverage assertions or native visual verification claimed. Preserve exact platform permissions and all prior tests. Remaining findings include app-lifetime scheduling, download center/queue lifecycle, storage, IPC, package managers, backup durability, self-update, native GUI acceptance and roadmap evidence. See #29 for full criteria. No master merge or release until the consolidated implementation is ready.

## Second implementation batch — appearance

- A77/A78/A79/A87/A90/A94/A95 (partial): explicit persisted Light and true Black presets using existing portable theme manager and Default reset; fixed style layer creation order; safe fallback palette variables, effective color-scheme and contrast foreground for literal root palette; exclude destructive buttons from primary bridge; native package and filter contrast corrections; inert root-only preview, initial loading state. Imported arbitrary CSS recovery, all component contrasts, remote cancellation and rendered platform checks remain open. Built-in name collisions are rejected, never overwrite a local theme. Presets retain existing appearance backup format. New palette tests not executed. No claim of full theme acceptance.

## Third implementation batch — transfer events

- A81/A89: byte percentages only during transfer/paused phase (floor until complete); batch emits attempt-bound transfer events separately from queue counters and routes native progress to owning manager. Added transferPresentation and updateAll regression tests, not executed. Global presentation and route-owned lifetime still open (A80/A01).

## Fourth implementation batch — operation center

- A80 (partial): root-level Downloads and operations panel, current transfer with controls, batch counters, persisted recent history and safe application/installation review handoff. Existing route-owned operation lifetime and navigation guards are deliberately retained pending A01/A80 architecture work; no claim that active transfers can yet survive route destruction. No direct mutation bypass or new installer authority. A54/A55 remain open for complete batch outcomes and selected batch lifecycle. UI not rendered or platform-tested. English labels added, remaining locales use existing fallback until the localization pass.

## Fifth implementation batch — native responsiveness and service review

- A02 (partial): release the shared cache mutex before network and credential operations, retain per-provider rate-budget serialization, recheck public cache after acquiring the budget, reuse clients with separate redirect policies and bound network fallback requests. Full multi-provider integration test remains required.
- A04: move pending native journal read and acknowledgment (including settings lock) to blocking workers, preserving the original lock order and token checks.
- A72 (partial): review systemd NeedDaemonReload, include it in revision and deny runtime actions until manager definition is current; enablement inspection remains available. Added fail-closed regression test. Actual systemd integration remains pending.

## Sixth implementation batch — catalog policy and destructive selection

- A52 (partial): release channel, skip/unskip, version pin and ignore/restore policy use revision-checked durable catalog mutations, not optimistic UI changes. Confirmation feedback is shown only after persistence. Additional concurrent observation and restart tests remain pending.
- A53: selection is intersected with currently visible sources, delete confirmation lists exact repositories and rechecks visibility after confirmation. Added pure selection regression test.

## Checkpoint acceptance status

Source changes cover 26 findings in whole or in part; these are not accepted or closed findings. All remaining 83 findings have no remediation claim at this checkpoint.

- Touched: A02, A04, A52, A53, A62, A72, A77, A78, A79, A80, A81, A82, A83, A84, A87, A89, A90, A91, A92, A93, A94, A95, A97, A101, A102, A103.
- Remaining: A01, A03, A05, A06, A07, A08, A09, A10, A11, A12, A13, A14, A15, A16, A17, A18, A19, A20, A21, A22, A23, A24, A25, A26, A27, A28, A29, A30, A31, A32, A33, A34, A35, A36, A37, A38, A39, A40, A41, A42, A43, A44, A45, A46, A47, A48, A49, A50, A51, A54, A55, A56, A57, A58, A59, A60, A61, A63, A64, A65, A66, A67, A68, A69, A70, A71, A73, A74, A75, A76, A85, A86, A88, A96, A98, A99, A100, A104, A105, A106, A107, A108, A109.

Local focused verification: Node 22.16.0, `node --experimental-strip-types --test` on editorIntegrity, transferPresentation, visibleSelection, themePreview. 10 tests passed, zero failures. The nine source/test files were copied from GitHub and their Git blob SHA-1 hashes matched exactly before execution. These are isolated pure-module tests, not application integration tests. Full checkout unavailable from the local sandbox (GitHub DNS failure); no Rust toolchain available there. Native regressions and full Svelte/Tauri build are unverified. No remote CI triggered. Do not merge or publish yet.

The global center still needs app-lifetime scheduling/ownership (A01/A80); native durability, backup and recovery, IPC, self-update, package-manager coverage, full localization, accessibility, responsive UI and three-platform acceptance remain required. Keep every Issue #29 criterion and roadmap obligation open until evidence exists.

## Seventh implementation batch — atomic native intent and credential ordering

- A40 (source implementation): journal bytes are staged and flushed before atomic no-replace publication on Linux, macOS and Windows. Existing pending evidence is never overwritten; incomplete stages are not interpreted as dispatched operations. Corrupt legacy final files still fail closed. Added stage/no-clobber regression. Native crash/disk-full tests and platform execution remain required.
- A45 (partial): per-provider/origin bounded weak registry and generation-checked serialized keychain mutations; a slow verification cannot overwrite a subsequently admitted clear/save. Added ordering and origin-isolation regression. UI pending-state continuity across remount and actual keychain tests remain open.

## Eighth implementation batch — preserve pending history, weekly drafts and time-based views

- A51 (partial): retain unresolved intent and latest unverified direct installer/self-update when pruning the 200-row history; refuse new attempts at saturated capacity rather than evict protected intent. Same pruning in headless runner. Regression cases cover 250 unrelated predownloads, persistence round-trip, capacity and reconciliation. Separate unresolved ledger, explicit resolution for all uncertain attempts and full restart integration remain pending.
- A100 (source implementation): weekly job draft snapshot and reviewed job revision, single-flight saving, form and navigation interlock. Actual component concurrency tests remain pending.
- A50/A63/A65 (source implementation): refresh inventory review and library ignored/recent evidence at 30-second intervals while visible and on focus; use true ignore state for badges; name filter matches app name instead of owner/host. Native visual acceptance pending.

## Ninth implementation batch — catalog review binding and settings feedback

- A104: invalidate remote catalog previews when source/credential/offline fields change; populate source fields when opening subscriptions, show exact reviewed address or local filename. Existing private revalidation remains.
- A105: export review tied to name, scope, selection and deterministic public-export projection of current catalog; invalidate Save/Copy on mismatch, show count and lock inputs during native save. Existing private filtering remains.
- A56 (partial): separate desired notifications from OS permission status, request only on explicit enable/request action and recheck on focus/visibility; per-app permission flow still needs integration.
- A107 (partial): disclose mode transition and exact preference categories removed in native confirmation, keep original reviewed binding; alternative managed-link workflow remains open.
- A108 (partial): capability-aware anchor list in visual order and focus destination; explicit portable query error/retry still open.
- A109 (partial): action-specific pending status, distinguish loaded empty list, invalidate results during reload and revalidate enabled registration/fingerprint after query. Native integration pending.

## Tenth implementation batch — bounded process operations

- A14 (source implementation): bound macOS launch helper to 15 seconds; timeout reports uncertain handoff, kills only the helper, not the launched application.
- A71 (partial): Windows exact process detection rejects missing path evidence for plausible same-name candidates, validates returned process rows and collects matches before requesting closure. Actual elevated/exit/PID-reuse tests remain required.
- A76 (partial): share one 15-second deadline across Windows quit inspection, close request and polling. Exact launch path registry observation still needs end-to-end native timing evidence. Added strict process evidence parser regression; Rust tests not executed.

## Eleventh implementation batch — logical shortcuts and modal suppression

- A57: retain logical mod in stored defaults and edits; explicit empty binding overrides defaults; resolve physical modifiers for dispatch only, preserve legacy physical bindings, allow empty binding in portable TS and Rust validation. Added cross-platform pure regression.
- A58 (partial): disable ambiguous collisions irrespective of insertion order, expose conflict mapping to consumers, resolve available reviewed command before consuming the keystroke. Conflict review UI and reserved-shortcut platform tests remain open.
- A59 (partial): central visible native/ARIA modal guard for layout and palette, suppress composing Enter and repeated Enter in palette. Full focus ownership and native keyboard tests remain open.

## Twelfth implementation batch — exact self-release alias evidence

- A03 (partial): only a built-in provider for the native-identified running portable distribution, exact repository and existing self-tracking regex may resolve published stable versioned/alias ZIP pairs. Require architecture, exact tag endpoint and valid equal SHA-256; conflicting or duplicate evidence fails closed, prefer versioned name for compatibility. Generic selection unchanged. Regression fixture uses the actual GitHub v2.0.1 asset names and SHA-256. Released binary migration, native self-update and new release acceptance remain open. No historical asset renamed or deleted.

## Thirteenth implementation batch — notification priority and live preferences

- A64 (partial): persistent errors, bounded deduplicated error queue with overflow count, coalesce queued progress, hold active notification during pointer/focus interaction, clipboard result tied to notice identity. Pure queue regressions added; full accessibility and durable error history still open.
- A66 (partial): app-lifetime debounced filter persistence, serialized latest snapshots, flush on route disposal and remount reads pending snapshot. Failure reported, but committed-view restoration, external concurrent preference conflict and native quit handshake remain open.
- A98 (partial): Svelte reactive locale subscription shared by t()/getLocale() calls; update document lang immediately; static precomputed labels and command registrations still need conversion and native visual acceptance.

## Current consolidated checkpoint (supersedes earlier count)

- Source implementation touched 49/109 findings; 60 have no remediation claim. **0/109 have final acceptance**; preserve all Issue #29 checkboxes and acceptance requirements.
- Touched: A02, A03, A04, A14, A40, A45, A50, A51, A52, A53, A56, A57, A58, A59, A62, A63, A64, A65, A66, A71, A72, A76, A77, A78, A79, A80, A81, A82, A83, A84, A87, A89, A90, A91, A92, A93, A94, A95, A97, A98, A100, A101, A102, A103, A104, A105, A107, A108, A109.
- Remaining: A01, A05, A06, A07, A08, A09, A10, A11, A12, A13, A15, A16, A17, A18, A19, A20, A21, A22, A23, A24, A25, A26, A27, A28, A29, A30, A31, A32, A33, A34, A35, A36, A37, A38, A39, A41, A42, A43, A44, A46, A47, A48, A49, A54, A55, A60, A61, A67, A68, A69, A70, A73, A74, A75, A85, A86, A88, A96, A99, A106.
- Local Node 22.16.0 focused tests: 19 passed, 0 failed, 0 skipped. The previous ten isolated editor/theme/progress/selection cases plus six self-release and shortcut cases and three notification queue cases. Copied source/test blobs verified against GitHub SHA-1, including release asset evidence and private access dependencies. Not a complete repository test run; native and mounted Svelte behavior is unverified. No full checkout (GitHub DNS failure in sandbox), no Rust toolchain. No intermediate remote CI, merge or release.
- Roadmap #18 remains open. App-lifetime operation ownership and scheduling, complete native durability and backup/recovery, cancellation/IPC, package-manager coverage, full localization/accessibility, visual acceptance and all three platforms remain unfinished. No roadmap completion claim. Do not start the final CI until remaining implementation and source review are complete.

## Fourteenth implementation batch — source normalization, reviewed cleanup and discovery

- A46 (partial): matching release and saved installed extraction evidence take precedence over numeric display versions, tag extraction before numeric fallback in GUI/native. Arbitrary patterns stay GUI-only; distinguishing already-normalized native labels from unmatched numeric raw managed tags still needs explicit provenance. Added regression assertions; not executed.
- A48 (partial): restore only unchanged local installed normalization for exact persisted raw version and matching extraction policy on an existing local binding. Never import foreign installed evidence; added replace/merge/mismatch cases. Native re-observation and managed evidence integration remain required.
- A106 (source implementation): explicitly require selected-only review, list exact names and byte sizes in native confirmation, preserve revision validation; native confirmation of large selections remains unverified.
- A96 (partial): distinct source discovery status, cancel/retry and coalesce an in-flight discovery within component lifetime; aggregate separate provider errors. Native cancellation and cross-remount coalescing remain open.
- A39: direct security reports to the maintained fork rather than upstream, explain secret Gist privacy and remove unsupported response promises. Private reporting form availability not verified.


## Fifteenth implementation batch — cancellation, library lifecycle and transfer limits

- A22 (partial): bounded early-cancellation tombstones with a 60-second lifetime, no silent eviction on saturation, distinct internal request owners, and exact cancellation registration for native inventory, storage, startup and package queries. Native cancellation integration, external adapters and remaining commands need review. New Rust registry tests not executed.
- A06 (partial): coalesce plugin initialization and use explicit reload after plugin changes; short-lived bounded same-binding cache for completed installed observations, preserving the original observation time and invalidating on lifecycle/catalog mutations. Pending direct installer observations bypass cache. Full off-route service ownership and native integration remain open.
- A12 (partial): prevent disposed library pages from publishing late tray status. Native tray delivery ordering needs integration verification.
- A17 (partial): limit foreground assets to 8 GiB, top-level cache to 32 GiB, reserve 512 MiB free disk space, enforce two-hour active transfer deadline excluding pause; check declared and actual bytes and resume offsets, verify free space before writes. Cache subdirectories, cross-process concurrency, native disk-full and deadline tests remain open. Limits are explicit conservative implementation choices, not a configurable UI policy yet.
- A18 (partial): move foreground chunk writes, durable resume checkpoints and final flush onto blocking workers; existing hash worker now shares byte/deadline limits. Remaining filesystem operations and platform responsiveness need review. Native tests not executed.

## Sixteenth implementation batch — draft ownership and navigation

- A99 (partial): snapshot all editable fields on opening, require confirmation only for changed drafts, bind confirmation to the exact editor generation and current fields, invalidate outstanding identification/preview when leaving, centralize Add/Edit, route, header and tray guards. Keep dirty editor open after native package import. Browser navigation is guarded; exact back/forward history semantics and native quit handshake remain unverified. Rendered Svelte tests not executed.
- A86 (partial): header links expose disabled state visually and via ARIA, give feedback when navigation is blocked, share a revalidated route helper. Remaining cross-page navigation and accessibility review pending.

## Latest consolidated checkpoint (supersedes prior counts)

- Source implementation touched 61/109 findings; 48 have no remediation claim. **0/109 have final acceptance.** No finding closed; all acceptance criteria and roadmap #18 remain open.
- Touched: A02, A03, A04, A06, A100, A101, A102, A103, A104, A105, A106, A107, A108, A109, A12, A14, A17, A18, A22, A39, A40, A45, A46, A48, A50, A51, A52, A53, A56, A57, A58, A59, A62, A63, A64, A65, A66, A71, A72, A76, A77, A78, A79, A80, A81, A82, A83, A84, A86, A87, A89, A90, A91, A92, A93, A94, A95, A96, A97, A98, A99.
- Remaining: A01, A05, A07, A08, A09, A10, A11, A13, A15, A16, A19, A20, A21, A23, A24, A25, A26, A27, A28, A29, A30, A31, A32, A33, A34, A35, A36, A37, A38, A41, A42, A43, A44, A47, A49, A54, A55, A60, A61, A67, A68, A69, A70, A73, A74, A75, A85, A88.
- This continuation: 12 newly touched findings, six source commits before this checkpoint commit. Two new isolated Node tests for library observation cache passed, 0 failed, 0 skipped; the source and test Git blob hashes match the committed files exactly. Previous checkpoint's 19 isolated passes are historical evidence, not a rerun against this tree. New normalization, restore and Rust tests have not executed. No full checkout (GitHub DNS failure in sandbox), no Rust toolchain, no full Svelte/Tauri or platform tests. No intermediate remote CI, merge or release.
- Priority: A01/A80 operation/scheduling ownership, remaining cancellation and IPC, storage and cache durability, backup/restore and self-update, package-manager coverage, full localization/accessibility, visual acceptance and platform evidence. A85 and other untouched findings still require source work. Do not start final CI while implementation and code audit remain incomplete.

## Seventeenth implementation batch — manager identity, retired cleanup, translation

- A44 (partial; 2e90c2c): canonical executable identity deduplication and refusal of ambiguous distinct Homebrew executables in queries and actions. Discovery UX and persisted prefix binding across disappearance/reselection remain open.
- A73 (partial; 2e90c2c): persist fair rotation of blocked retired packages in Unix portable manifests; retain blocked evidence, bound automatic work and inspect later reviewed candidates. Installed-state cleanup restriction, per-candidate timing and native integration remain open.
- A23/A24 (partial; 85f6a6a): persist validated translation manifests in IndexedDB with 24-hour freshness; verify cached artifacts by SHA-256, permit complete offline cache use, remove false loaded state, bound combined model bytes to 512 MiB and pass remaining decompression budget to native worker. Reset previous worker before allocating another pair. Full cache eviction/cancellation, offline restart, compressed-only caching and actual WASM memory ceiling remain open.

## Eighteenth implementation batch — subscriptions, notification intent, editor and accessible cards

- A21 (source implementation; f1eb268): persist all sixteen valid public subscription snapshots (512 KiB per feed, 8 MiB aggregate), preserve portable export separation. Public snapshot integration fixture not executed.
- A25 (partial; f1eb268): persist pending/uncertain catalog notification intent; permission check before dispatch and journal uncertain handoff before OS API. Explicitly acknowledge uncertain delivery rather than blindly retry it. OS delivery is not guaranteed by API completion. Denied permission retries at a subsequent scheduled fresh refresh; multi-revision queue and native restart tests remain open.
- A85 (partial; 9c0d0ba): explicit tracking/link/direct/managed editor modes with capability-derived fields and validation, require link identifier, preserve exact prior identifier as read-only tracking evidence, confirm removal of inactive execution configuration. Rendered migration and mode-transition tests remain open.
- A60 (source implementation; 22df846): separate accessible card open/select button, aria-pressed selection state, author/version description, and launch/copy/disclosure controls; remove nested button semantics. Native keyboard/screen-reader/visual acceptance remains open.

## Nineteenth implementation batch — cache durability and independent control lane

- A69/A70 (partial; f40ddbf): explicitly reviewed aged partial/orphan candidates (24-hour age threshold), sibling and reference validation, exact recheck under existing transfer lease; no automatic deletion of questionable files. Journal observed digest/length before promotion and recover the exact source/cache-key payload after interrupted publication; sync directory on Unix. Observed digest is not publisher verification. Prefetch publication, verified-cache-hit stale intent cleanup, classification of all invalid resumable bytes and native crash fault-injection remain open.
- A68 (partial; 3ba9890): independent normal/control consumer lanes and native lane-specific peek; retain per-lane FIFO acknowledgment and deduplication; library modal and confirmation checks remain authoritative. Native IPC and route lifecycle integration remain open.

## Latest consolidated checkpoint (supersedes prior counts)

- Source implementation touched 72/109 findings; 37 have no remediation claim. **0/109 have final acceptance.** No finding closed; all acceptance criteria and roadmap #18 remain open.
- Newly touched in this continuation: A21, A23, A24, A25, A44, A60, A68, A69, A70, A73, A85.
- Touched: A02, A03, A04, A06, A12, A14, A17, A18, A21, A22, A23, A24, A25, A39, A40, A44, A45, A46, A48, A50, A51, A52, A53, A56, A57, A58, A59, A60, A62, A63, A64, A65, A66, A68, A69, A70, A71, A72, A73, A76, A77, A78, A79, A80, A81, A82, A83, A84, A85, A86, A87, A89, A90, A91, A92, A93, A94, A95, A96, A97, A98, A99, A100, A101, A102, A103, A104, A105, A106, A107, A108, A109.
- Remaining: A01, A05, A07, A08, A09, A10, A11, A13, A15, A16, A19, A20, A26, A27, A28, A29, A30, A31, A32, A33, A34, A35, A36, A37, A38, A41, A42, A43, A47, A49, A54, A55, A61, A67, A74, A75, A88.
- Seven new source commits since 65d063b before this checkpoint commit. Focused Node 22.16.0 tests: 19 passed, 0 failed, 0 skipped (editor integrity, external consumer, catalog notifications and translation metadata). All nine copied source/test file Git blob hashes verified against commit 3ba9890. These are isolated tests, not the full project or mounted Svelte/native integration. New public snapshot fixture and Rust tests not executed. GitHub DNS resolution blocks full checkout in local sandbox; no Rust toolchain. No intermediate remote CI, merge or release.
- Explicit implementation limits chosen in this pass: 512 MiB combined model bytes (not total process RAM); 24-hour translation manifest freshness and aged cache review; 512 KiB per public snapshot / 8 MiB for sixteen. Further review must verify those limits and full lifecycle semantics on actual platforms.
- Priority remains app-lifetime scheduling/operations, persistence and recovery, IPC, dependency/release provenance and self-update, package-manager coverage, full localization/accessibility, visual acceptance and roadmap #18 evidence. Do not start final CI while source implementation and control audit remain incomplete.


## Twentieth implementation batch — library responsiveness, settings and dependency maintenance

- A08 (partial; 88d7538): update-status sort keys computed lazily once per visible source, only for update sorting/filtering; card icons use browser lazy loading and async decoding. Full virtualization/pagination, indexed source updates and measured WebView budgets remain open.
- A09 (partial; 4e39437, c44197c): avoid one redundant catalog clone while retaining a detached updater and validation; byte-identical native writes now skip temporary-file creation/replacement after exact revision and existing native/shortcut guards. Added native unchanged-write assertion; not executed. Bounded queue/coalescing and concurrent interruption stress tests remain open.
- A10 (partial; f90ef98, 371f733): decouple optional public repository icons from release selection completion; application-lifetime deduplicated icon lane with 2 workers, 128 pending/cache entries and ten-minute positive/negative cache. Revalidate source ID/URL/privacy before applying late icon. Adaptive release page size, provider quota evidence, headless icon handling and native integration remain open.
- A11 (partial; 3b1515b): no remote token validation on every Settings remount; explicit verification button, loading and unknown local credential-status UI. Other settings mount queries, native credential race and OS status lifecycle remain open.
- A13 (partial; 05ff822): separate read-only leftover inspection from catalog mutation, discard disposed/stale results, show scan status; deletion remains reviewed/guarded. Native cancellation, bounded scan progress and full native tests remain open.
- A29 (partial; 92b9d02): valid weekly npm, Cargo and GitHub Actions Dependabot ecosystems. Live advisory/license audits, inventory and exact lockfile/patch provenance gate remain open.

## Twenty-first implementation batch — catalog locale resources and selected batch controls

- A16 (partial; 0049671, 2c4ee19): catalog UI labels, review/confirmation messages and interpolated counts now resolve through the locale resource system, with English fallback. Prevent locale tracking from retriggering destructive preview-reset effects. Actual translated dictionaries, dynamic existing message relocalization and mounted long-label/keyboard tests remain open.
- A54 (partial; c24073f): selected installs retain explicit verified/installer-opened/downloaded-only/reconciliation-required/cancelled/failed/skipped outcomes; separate summary and reviewable per-app results. Generic progress and the existing Update All path still need unified typed outcome semantics, durable result history and safe retry UX.
- A55 (partial; 58c730a, c24073f, 68dab73): use BatchGate at reviewed dispatch boundaries for selected delete/check/install. Pause/resume or stop after current item without interrupting an irreversible active mutation; record skipped/cancelled targets and keep last results visible until dismissal/next batch. Atomic preferences retain their original semantics. Per-target skip UI, durable restart review, route-level ownership and integrated native tests remain open.

## Latest consolidated checkpoint (supersedes prior counts)

- Source implementation touched 81/109 findings; 28 have no remediation claim. **0/109 have final acceptance.** No finding closed; all acceptance criteria and roadmap #18 remain open.
- Newly touched in this continuation: A08, A09, A10, A11, A13, A16, A29, A54, A55.
- Touched: A02, A03, A04, A06, A08, A09, A10, A11, A12, A13, A14, A16, A17, A18, A21, A22, A23, A24, A25, A29, A39, A40, A44, A45, A46, A48, A50, A51, A52, A53, A54, A55, A56, A57, A58, A59, A60, A62, A63, A64, A65, A66, A68, A69, A70, A71, A72, A73, A76, A77, A78, A79, A80, A81, A82, A83, A84, A85, A86, A87, A89, A90, A91, A92, A93, A94, A95, A96, A97, A98, A99, A100, A101, A102, A103, A104, A105, A106, A107, A108, A109.
- Remaining: A01, A05, A07, A15, A19, A20, A26, A27, A28, A30, A31, A32, A33, A34, A35, A36, A37, A38, A41, A42, A43, A47, A49, A61, A67, A74, A75, A88.
- Actual starting checkpoint was 55a97e3 (already 72 touched), not the older requested 65d063b. Preserved all intervening changes. 19 source/test/config commits before this documentation commit; 12 changed files in this continuation before documentation.
- Focused verification: Node 22.16.0 native type stripping, four new tests passed, zero failed/skipped. All seven copied source/test Git blob hashes matched GitHub exactly. Isolated strict TypeScript check passed with available Node typings. Full checkout still fails DNS resolution for github.com in the sandbox; Rust toolchain absent. New native regression, full Svelte/Tauri checks, mounted GUI and all platform acceptance remain unexecuted. Prior test results are historical, not rerun. No intermediate remote CI requested, no merge or release.
- Priority remains app-lifetime scheduling/operations, persistence and recovery, IPC, dependency/release provenance and self-update, package-manager coverage, full localization/accessibility, visual acceptance and roadmap #18 evidence. Do not start final CI while source implementation and control audit remain incomplete.


## Twenty-second implementation batch — durable recovery, bounded native work and appearance recovery

- A19 (partial; 74d5095, 8d09cdd, e3db7c1, 54ccbbc, 5e97a12): bounded revision-bound appearance restore journal, durable evidence before mutations, roll back old or roll forward committed new catalog revision, preserve conflicting external edits. GUI/headless/automation recovery under catalog writer lease. Same-revision interrupted appearance-only restoration conservatively rolls back. Native crash-point tests, Windows durability, conflicts and integration remain unverified.
- A28 (partial; 63ee7cc, 59584c6): oldest attempted observation first, RFC3339 and HTTP date ordering, 30-second direct metadata per-source budget, overall headless deadline and explicit not-attempted result without advancing untouched observations. Native query fairness, hard total deadline and integration remain open.
- A32 (partial; d6d089f): compare staged user-file bytes and security metadata, directory/root ACLs; refuse unsupported security metadata changes rather than overwrite original. Native Windows tests for inherited/explicit ACLs, owner and race behavior remain open.
- A33 (partial; 495d030): persist digest-bound preparation intent before archive extraction; quarantine known interrupted stages within bounded inventory, never discard uncertain legacy staging or attached DMG. Repair-path integration, stale intent and native crash recovery remain open.
- A34 (partial; 5216549, d6d089f, ab03962, c91d3fb): flush extracted/copied files and manifest, bind ready evidence to full staged tree including manifest and verify promoted tree before cleanup; keep originals on uncertainty. Legacy recovery compatibility and native interruption/durability tests remain open.
- A35 (partial; 4a4f8bd, 7c080ca, 83d8605, ccaba51, 9ebe1fe): bounded native plugin source read confined to validated app-config plugin paths; per-file 1 MiB and aggregate 8 MiB / 128 read-attempt budget in discovery/activation. Dev-only filesystem reads are post-read bounded; discovery enumeration, execution isolation, lifecycle deadlines, safe plugin mode and integration remain open.
- A49 (partial; 6f07538, ae9cc0a, 51201e8): bounded, sanitized per-root diagnostic categories and localized presentation; no raw path or underlying error text in diagnostic rows. Client-side invalid-row detail, localization and native fixtures remain open.
- A61 (partial; 510e446, 5b94493, 13a93f6, 654c9f3): native tray recovery action and --safe-appearance startup flag; session-only safe appearance latch, suppress user CSS until native state known, guard late CSS injection. Persisted theme indication, rollback UX and native acceptance remain open.

## Latest consolidated checkpoint (supersedes prior counts)

- Source implementation touched 89/109 findings; 20 have no remediation claim. **0/109 have final acceptance.** No finding closed; roadmap #18 remains open.
- Newly touched in this continuation: A19, A28, A32, A33, A34, A35, A49, A61.
- Touched: A02, A03, A04, A06, A08, A09, A10, A11, A12, A13, A14, A16, A17, A18, A19, A21, A22, A23, A24, A25, A28, A29, A32, A33, A34, A35, A39, A40, A44, A45, A46, A48, A49, A50, A51, A52, A53, A54, A55, A56, A57, A58, A59, A60, A61, A62, A63, A64, A65, A66, A68, A69, A70, A71, A72, A73, A76, A77, A78, A79, A80, A81, A82, A83, A84, A85, A86, A87, A89, A90, A91, A92, A93, A94, A95, A96, A97, A98, A99, A100, A101, A102, A103, A104, A105, A106, A107, A108, A109.
- Remaining: A01, A05, A07, A15, A20, A26, A27, A30, A31, A36, A37, A38, A41, A42, A43, A47, A67, A74, A75, A88.
- Starting checkpoint c790bbf; 24 source/test commits, 15 changed files before this documentation commit. No prior changes intentionally reverted.
- Added native regression assertions/fixtures but no tests executed in this continuation. Full checkout failed due to github.com DNS resolution in local environment; Cargo unavailable. Previous test results are historical, not rerun. No intermediate CI manually dispatched, no merge or release.
- Continue remaining source implementation and partial acceptance criteria before final CI. The roadmap is not complete.


## Twenty-third implementation batch — startup dispatch, request cancellation, tray delivery and release identity

- A01 (partial; 9904d3e, 4627714, 74f5b98, 3db6c48, 05197d4, 510a323, e028d39): route tray review/check through the application-owned pending queue, wake the layout consumer and retain native origin through delivery. Preserve the tray-specific check notification and ignore policy. Scheduled checking, mutations and installer watchers still depend on library route lifetime; full runtime ownership and native GUI acceptance remain open.
- A05 (partial; 1e8ec9c, 295eab3, 40e696e, 2104fd4, 7c61526, 94dc0be, a98707d): separate bounded abortable metadata request registry (8 concurrent requests with explicit IDs), isolated early cancellation, release history close/source changes, theme discovery/preview disposal and editor preview invalidation. Existing callers without request IDs remain compatible. General release-refresh cancellation, credential change and native integration remain open.
- A07 (partial; 0210926, af4d697, 81d07bb): monotonic ten-minute observation budget, increasing intervals from 2.5 seconds to 30 seconds, at most 64 polling attempts; discard late observations and stop dispatching after the deadline. Added two fake-clock regression cases. Pending native invocation is not itself forcibly timed out; watcher is not yet application-owned or durable across restart.
- A30 (partial; f3bbaa1): pin six third-party GitHub Actions to exact resolved upstream commit IDs; explicitly select Rust stable and record resolved toolchain versions. Exact Node/Rust version pinning, action content and transitive review, artifact attestations and reproducibility remain open. No workflow dispatched.
- A37 (partial; a44cbd7, ca20bb6): bind new portable distribution marker to selected release version and architecture; check both PE machine and PE32+ headers at packaging and self-update verification. Existing running legacy marker stays supported; new target without reviewed metadata is rejected. Independent embedded binary version and publisher provenance, Windows integration and recovery acceptance remain open.
- A47 (partial; 3e97a4b): preserve a valid multi-keg Homebrew package identity as locally ambiguous (no confirmed version), instead of marking unrelated observations globally incomplete; malformed inventory still fails closed. Native fixture added. Exact active/linked keg evidence and native manager acceptance remain open.
- A74 (partial; a00c024): refuse tray Quit while the native transfer or settings transaction locks are held; show the main window and report the blocked action. Other shutdown paths, frontend queue drain, full mutation admission interlock, startup/native operation coordination and explicit durable checkpoint remain open.
- A75 (partial; fe01bbe, e681ba9, 73e3656, 239f12c, c4d95ab, 821aa1b): publish uncertain startup journal evidence at the actual mutation boundary rather than before the reviewed adapter validation. Retain uncertainty after dispatch, preserve no-op and rejected review behavior. Windows revalidates in its mutation script after the boundary, conservatively retaining uncertainty on races. Regression tests added for repeated rejected reviews and no-ops; native fault injection and actual platform acceptance remain open.

## Latest consolidated checkpoint (supersedes prior counts)

- Source implementation touched 97/109 findings; 12 have no remediation claim. **0/109 have final acceptance.** No finding closed; roadmap #18 remains open.
- Newly touched in this continuation: A01, A05, A07, A30, A37, A47, A74, A75.
- Touched: A01, A02, A03, A04, A05, A06, A07, A08, A09, A10, A11, A12, A13, A14, A16, A17, A18, A19, A21, A22, A23, A24, A25, A28, A29, A30, A32, A33, A34, A35, A37, A39, A40, A44, A45, A46, A47, A48, A49, A50, A51, A52, A53, A54, A55, A56, A57, A58, A59, A60, A61, A62, A63, A64, A65, A66, A68, A69, A70, A71, A72, A73, A74, A75, A76, A77, A78, A79, A80, A81, A82, A83, A84, A85, A86, A87, A89, A90, A91, A92, A93, A94, A95, A96, A97, A98, A99, A100, A101, A102, A103, A104, A105, A106, A107, A108, A109.
- Remaining: A15, A20, A26, A27, A31, A36, A38, A41, A42, A43, A67, A88.
- Starting checkpoint 9530f3a; 28 source/test/config commits across 22 changed files before this documentation commit. Previous changes retained.
- Added regression tests; not executed in this continuation. Local sandbox has Node 22.16.0 but github.com DNS remains unavailable and Cargo is absent. Full Svelte, native compilation, platform integration and all final acceptance remain unverified. No intermediate remote CI dispatched; no merge or release.
- Continue remaining source implementation and partial acceptance criteria before final CI. Roadmap is not complete.


## Twenty-fourth implementation batch — reconciliation of the previously unrecorded commits

Evidence base: `ca399165bc23f7ceff1fa02770a6d14c93770566` → `a63febc2b7abeb151377966ad69c9ee0e319ce78` (57 commits, 40 changed files), plus `a63febc` → `771f574ca77fc7399c5c6fc95ea84f7e0e683743` (18 commits, 13 changed files). The ranges are cumulative source evidence, not successful builds. The previous checkpoint's 97 touched findings remain partial unless independently accepted.

| Finding | Reconciled source evidence | Remaining acceptance / gaps |
|---|---|---|
| A15 | This checkpoint, traceability and final-audit amendments reconcile the omitted implementation ranges and outstanding roadmap rows. | Full row-by-row integrated/native evidence, actual stable release and live Pages verification, #12/#13/#22/#23/#26 gates. |
| A20 | `shared_catalog/private_cache.rs` and `shared_catalog.rs`: bounded per-location, credential-scope and request-key snapshot; Windows user-bound DPAPI, Unix owner-only directory/files, replacement and token rotation/revocation. `46e11d6` invalidates the exact private location when credentials disappear between fetch and acceptance. | Verify actual restart/304/offline/revoked access, credential changes and backup boundaries; Unix permission and Windows DPAPI tests, cache cleanup and cancellation races. No at-rest encryption claim on Unix. |
| A26 | `external_store.rs`, `lib.rs`: bounded lease acquisition and actionable Windows contention dialog; `fcbb622`, `771f574` distinguish contention from filesystem errors, offer two user-triggered retry attempts without interrupting the owning process, and add contention/release fixture. | Real concurrent GUI/headless acceptance including crash/long install. Non-Windows still exits with an actionable error, not read-only GUI. |
| A27 | `sharedCatalog.ts`, catalogs route, `catalog.ts`, backup/Gist and source editor: explicit per-variant auth, declared private provider, conservative private-feed legacy default, separate private catalog provenance retained in editor/restore and excluded from public exports. `738a19f` also withholds CLI source URL independent of authentication, `1af0eda` adds mixed/self-hosted GitLab fixture. | Actual review and migration, no accidental credential/URL leakage across remaining export surfaces, provider integration, full catalog/backup tests. |
| A31 | `self_update.rs`, layout readiness command: exact package hashes, journal revision, process ID/creation and readable settings before new GUI acknowledgment; old package retained on uncertainty. `0e62379` adds verified automatic package rollback after confirmed failed spawn/early exit when settings remain unchanged, no process termination, fixture for package conflict and user data. | Real helper/GUI replacement and interruption tests, full settings/data compatibility, rollback of partially replaced files and locked process behavior. Timeout with a live process retains recovery data rather than forcibly terminating it. |
| A36 | `shortcuts.rs`, startup association: durable device-local last launch outcome bound to shortcut digest, surfaced in startup status. | Ordinary unknown user files still cause conservative startup refusal; explicit reviewed safe data handling and native login launch/revocation tests remain open. No extension-only allowlist added. |
| A38 | Candidate workflow records JS coverage artifact; `self_update.rs` adds real child early-exit test fixture. `0e62379` adds rollback file fixture. | Full process-level old/new GUI disposable fixture, successful readiness/lock/crash cases, native coverage baseline and critical branch inventory/gates, actual CI execution. |
| A41 | `package_managers/journal/process_identity.rs`: Linux boot ID + /proc start time, Windows creation time, explicit running/exited/unknown; journal and recovery UI refuse acknowledgment of known running manager. | macOS identity, descendant installers and interrupted spawn/publication ambiguity, real restart and PID reuse verification. Unknown status is not proof of process exit. |
| A42 | `package_managers.rs`, actions/journal: bounded caller wait and retained native supervisor. `a2acb04`, `4318424`, `33e75ff`, `0c7194b` release independent download/cache transfer ownership after durable native process admission; preserve ACTION/journal mutation interlock, self-update and tray Quit protection. | Stalled fake manager and independent transfer test, complete admission-path review, elapsed/diagnostic/progress UX, exit/restart/native integration. No indiscriminate process termination. |
| A43 | Flatpak commit and Snap revision carried in native query, frontend observations, reviewed operations, persisted source and history. `d04e337`, `67a6d3d`, `479e031` add headless parity and invalidate old/contradictory revision evidence; `6c040a9`, `afb331b`, `d678940` withhold contradictory/incomplete GUI evidence; `82a5a16`, `d21c121` add regression fixtures. | Verify all native query fixtures, actual same-display-version package update, exact revision pre/postflight, revision history display and policy UX; integrated tests pending. |
| A67 | `cli_delivery.rs`, CLI, deep-link queue: bounded local digest-bound request receipt with expiry, claim and acceptance/rejection/timeout; no operation-completion claim. | Cold/secondary GUI, saturation, process crash/retry, durable receipt lifecycle and duplicate-execution tests. |
| A88 | `nativeControls.css` imported by layout, scoped reusable plain native controls in startup/catalog/settings/native package UI: radius, minimum height, focus, error/disabled states and forced-color fallback. | Consolidate remaining controls and overrides; real all-route screenshots and visual regression, platform WebViews, DPI, long labels and all appearance modes (#26). |

Also A74: `0c7194b` retains tray Quit interlock when the native manager releases the independent transfer lane. Full shutdown ownership remains open.

### Current consolidated checkpoint (supersedes prior counts)

- **109/109 findings now have documented remediation work or evidence-matrix updates; 0/109 have final acceptance.** A15 is a documentation/evidence criterion, not a code fix. This is coverage of findings, not a claim that 109 defects are fixed. No audit finding closed; roadmap #18 remains open.
- Prior 97 partial findings are retained. The final 12 now have the specific evidence and remaining work above. 75 implementation/test commits across 43 changed paths after ca39916 before this documentation update; 57 already present at a63febc and 18 subsequent. No reimplementation of the existing 57.
- Actual local verification: 26/26 isolated Node 22.16 tests of the exact extracted revision-state functions from packageIdentity.ts blob 8534f293481efac7e0eafa5180e83211cd7af561, using exact dependency blobs d600b73d4932a684f135d792ebb11aa856c58602 and 255e5f115547601e0aa2458e25f9ae4877418b85 (both Git blob hashes verified). Standalone strict TypeScript passed for this extracted module and dependencies. This is not a full packageIdentity.ts, nativeActionReview.test.ts, Svelte or Rust suite pass.
- Local full Git checkout remains blocked by github.com DNS; Cargo unavailable. New repository fixtures and native integration remain unexecuted. No intermediate remote CI dispatched; no merge or release.
- The inherited 115-row roadmap still has 92 source-implemented, two resolved conditional decisions, eight missing/evidence and 13 owner-dependent native rows; no artificial increase from merely touching audit findings. See traceability and final-audit documents for the remaining rows.

Follow-up contract parity (A15/A20/A27/A67): eb852f2 adds optional per-release auth to the published structural schema and forbids it on native/metadata variants; 906b231 updates the catalog cache/provenance guide; 651360a documents actual CLI receipt statuses and URL redaction. Source/docs parity improved; complete schema validation, integrated transport and CLI process tests remain pending. These three commits and the preceding matrix commits are additional to the 75-source-commit comparison above.


## Twenty-fifth implementation batch — bounded installer observation, native recovery and exit protection

Exact source checkpoint `68a77be1f9411ef3ecd37283ba33d3f073231e5f`, 15 source/test commits, 14 changed paths after 8d41972. Previous changes retained.

- A07 (partial; 4bb02bc, 423dcd2, aeaf4ce, bbcd920, 68a77be): bound every ordinary installer observation to the remaining watch budget and at most 30 seconds; hung native requests terminate the watch as unknown rather than accumulating additional polls or immediately dispatching another readback. A late native result or rejection cannot certify completion. Underlying native cancellation is not claimed. Watcher still depends on the library route; application-lifetime ownership, durable restart, native process detection and full integration remain open.
- A41 (partial; 52af173, 72b88f2, 911d11b): add macOS process identity via proc_pidinfo BSD creation timestamp, require explicit ESRCH evidence before classifying inaccessible PID as exited, retain existing Windows/Linux behavior. Durably record the original child-handle exit independently of lookup success and before post-install inventory reconciliation. New journal revision invalidates stale acknowledgment; fixtures cover persisted exit evidence and refusal while known process is running. Detached installers, interrupted spawn/publication, actual restart and native platform tests remain open. Observed child exit is not proof of descendant termination or successful installation.
- A67 (partial; a640374): align claim lifetime with the eight-second caller budget, create unique stage paths and clean only owned writes; bounded pruning recognizes valid expired staged receipts and preserves unknown/malformed files. Added expired claim, stale stage, collision and replay regression fixtures. The result remains unknown if a claim occurred before timeout; no unattended action or completion claim. Cold/secondary GUI, saturation and restart integration remain pending.
- A74 (partial; 5a7bc8a, 4dc6082, 91db5c3, 3ac8ddb, d583be8, 9104365): unify native window-close, tray Quit and runtime exit checks for active transfer, native manager, internal startup/review worker and settings transaction; retain native-aware refusal on failed background hide; surface specific localized error instead of generic external-command rejection. No indiscriminate interruption or force exit added. Frontend pending-save drain, complete shutdown/mutation admission handshake, checkpoint/force-exit UX and native lifecycle tests remain open.

Actual local verification: Node 22.16.0 executed all four tests in tests/boundedObservation.test.ts (4/4 passed); standalone strict TypeScript for the module and test passed. Both local Git blob hashes verified against branch: src/lib/boundedObservation.ts 8e614535912a733bef76782a3328cef6b373f528; tests/boundedObservation.test.ts 61814aff916e7b30a9918cb403c41308876bb9dc. Full installWatchBudget suite and native fixtures authored but not executed; local full repository access still fails GitHub DNS and Cargo/Rust compiler are absent. No intermediate remote CI, merge or release.

Consolidated accounting remains 109/109 findings with recorded remediation/evidence, zero final acceptances. Roadmap baseline 92 source-implemented + two resolved conditional decisions, eight missing/evidence and 13 owner-dependent native rows; 94/115 source/decision classifications, not a fully accepted release. Continue outstanding implementation and integration without repeating these fixes.


## Twenty-sixth implementation batch — library preference transaction (A66)

- A66: bind debounced filter drafts to the exact previously reviewed preference revision; compare within the serialized settings transaction so a concurrent restore or other preference write cannot be overwritten by stale UI. A failed predecessor discards dependent drafts, restores the last committed filter view, and reports the failure. Initial hydration and failure restoration are not new edits; untracked scheduling avoids reacting to unrelated settings writes. Added four deterministic queue regressions; full mounted Svelte behavior, native quit handshake and final CI remain pending. No acceptance count increased.

- A66 local verification: 4/4 isolated Node 22.16 queue tests passed; strict standalone TypeScript passed. Exact local source and test blob SHA-1 match be6ddd9704c0216311d320e447a238ab2f2ba840 and abb9d6e4430a703395a8ce5a0880769cf40675dc. No mounted or native test claim.
- A58: add always-accessible Settings shortcut review with resolved device bindings, conflicts (including unavailable commands), unbound and route-unavailable states. Observe plugin/keymap and command registry changes; open the existing native keymap editor directly from Settings even when the palette shortcut conflicts. No new mutation mechanism or silent priority introduced. Added review regression; full WebView and reserved OS shortcut acceptance pending.

- A58 local verification: the new review test extracted without modification from the exact committed shortcutModel.test.mjs blob e5559d8b4019c8537e6ee2151857b03aac448495 passed (1/1); source blob c772b2dd1ccc3380103eabcc89c108772889ee6d matched locally and strict standalone TypeScript passed. Existing appearance-dependent test suite and mounted Settings remain unexecuted.
- A59: command palette now uses the native modal dialog top layer and browser focus isolation, keeps DOM focus on the combobox during pointer selection and Tab, restores the prior connected focus on close, and handles native cancel without invoking a command. Opening is rechecked against existing modal ownership at the actual show boundary. Other custom dialogs and actual WebView focus/keyboard acceptance remain pending. No remote CI.

- A07: move ordinary installer polling ownership out of the library route into an application-lifetime service. Exact persisted installer attempt and source binding fence every poll and independent bounded final readback; route disposal only detaches its view observer. Resume recent durable attempts on application startup within the original ten-minute wall-clock window, bound simultaneous watches to four, coalesce duplicate attempts, retain cancellation ownership until old worker settles, and never auto-bind a discovered identity. Commit verified history off-route; invalidate observation cache and refresh mounted library after verification. The service does not directly overwrite catalog source observations. Native process identity/descendant detection, OS interruption and full restart/WebView integration remain open; added registry tests, no acceptance increase.

- A07 registry local verification: 3/3 tests passed and standalone strict TypeScript passed on exact blobs f16aa7775f984c15542884234d5ccbce85784f8c and d4f0036ddd7d38d5b7d1340a28823930f805aae0. Follow-up allows one short, bounded startup readback of an older bound pending attempt without restarting its original polling deadline; expired unbound attempts remain manual review. Added deadline regression. Native requests whose bounded wrapper expires are not claimed to be physically cancelled; no integrated restart or native acceptance.
- A59 follow-up: handle keyboard events within the native dialog, preserve native button activation and IME composition, suppress native cancel during active composition. Mounted WebView checks pending.

- Final A07 watch-window regression verification: 4/4 isolated Node tests passed on the exact committed source/test blobs `eb750a82e098e673604886a5395beb245edff95e` and `ff8ede3355438b4d5523b2ed8340adc00bdb4ba5`; strict standalone TypeScript passed. Total this pass: nine distinct isolated passing regressions (A66 4, A58 1, A07 4), not a full suite. No final acceptance promoted: 109/109 audit findings have remediation/evidence, 0/109 final accepted; roadmap classification remains 94/115 (92 source implemented, 2 conditional decisions resolved), with 8 missing/evidence and 13 owner-dependent native rows. Full checkout unavailable (DNS), Cargo unavailable locally; mounted Svelte/WebView/native integration remains pending. No intermediate CI dispatched, no merge or release.


## Twenty-seventh implementation batch — Windows portable and GUI exit

- A32/A34 (`623bd70`, `37faa01`): owned file replacement now checks ACL even when original package bytes are unchanged; removed package files require ordinary supported inherited metadata. Schema-3 ready evidence binds bytes, tree layout and supported NTFS attributes/owner/group/DACL, plus original tree digest before and after promotion. Older schema-2 byte evidence remains readable. Added ACL-only replacement and interrupted-promotion recovery fixtures. SACL, actual NTFS/power-loss and Windows worker acceptance remain pending.
- A74 (`e111ba2`, `fe543bd`, route-participant follow-up): exact one-use native shutdown request with 20-second fail-closed expiry, UI drain/veto and native lock revalidation before exit. Settings writes are admitted before async load, tracked through the serial queue; filters drain checks failures; library route flushes pending source observations. Existing busy/unsaved review guards participate on the major routes; normal controls and external action dispatch are suspended during exit preparation. Self-update now requests the same drain after durable preparation, rather than exiting immediately. Full cross-native admission interlock, all nested editors, actual window/tray/runtime shutdown and self-update integration remain open. No force exit or CI.

- A31 (`f90781c`, `ec859ee`): schema-3 self-update uses separate exact-process ready and confirmed receipts; helper requires two seconds of continued child liveness before confirmation and cleanup. An independently initialized replacement may confirm only after evidence that the earlier readiness process exited. Existing schema-1/2 plans remain readable. Sync old package/helper bytes and publish plan with write-through. The frontend readiness gate requires valid settings, initialized appearance/keymap and library runtime after a mounted tick; a short stabilization interval follows. Real helper crash/restart, file locks, settings compatibility and native compilation remain open.
- A01/A80 (`9f4bd7b`, `669fbf3`, `a2faa5c`): root layout owns one persistent LibraryWorkspace; route entry renders only the library view, while scheduler, progress subscriptions, update queue and confirmation owner remain mounted. Focus/visibility wakes use a single scheduler flight. Tray check runs without changing screen, queue controls route to the persistent owner. Other-route catalog writes rebase against acknowledged rows, invalidate changed evidence, preserve independent observations and report collisions. Internal navigation during an owned transfer is allowed without discarding the owner; other mutations, drafts, modal reviews and actual unload retain guards. Exact persisted binding and release evidence are checked again before mutations. Library palette declarations no longer override root-level theme defaults. Actual mounted Svelte behavior, every route with active transfer/queue, shared mutation admission, pause/resume, hidden window and restart remain unverified.
- A74 follow-up (`669fbf3`): pending/approved exit phases share one atomic request token, with request-bound veto/timeout events. New request handling fences superseded replies; no forced exit. Native tests still required.

Local evidence: 13/13 isolated Node 22.16 regressions passed on the exact Git blobs for guiShutdown (6), startupReadiness (2), catalogWorkspace (3) and workspaceNavigation (2). Standalone strict TypeScript passed for guiShutdown, startupReadiness and workspaceNavigation. This does not constitute a mounted Svelte build or Rust/PowerShell test. Direct GitHub checkout is blocked by DNS and Cargo/PowerShell are unavailable. Windows ACL and self-update native fixtures were authored but not executed. No intermediate CI, merge or release. Accounting remains 109/109 findings with evidence, 0/109 final acceptance, and 94/115 roadmap source/decision classifications (92 implemented + two conditional decisions; eight missing/evidence and 13 owner-dependent native rows). Do not promote incomplete acceptance criteria.
