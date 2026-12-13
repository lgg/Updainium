# v2.0.2 — legacy commit reconciliation and audit checkpoint

Baseline master `4901ee4fe29f015116f5c215fba35dbf1b8787b4`; legacy reference `cf72ae3cafcc9012938e7e89fec4e4a9720c8ce6`. This is a risk-oriented source/contract review, not a fully repeated line-by-line patch review. Historical reconciliation is documented in [branch-reconciliation.md](branch-reconciliation.md) and merged PR #20; old commits are not ancestors of master. The mapping below accounts for every one of the 60 unique commit subjects and their feature groups. No legacy code is wholesale merged; the reference branch stays intact.

## Assets, cache, direct installer and shared operation safeguards

Current evidence: src/lib/assets.ts, src/lib/downloadCache.ts, src/lib/downloadFlow.ts, src/lib/operationHistory.ts; tests/assets.test.mjs, tests/downloadCache.test.ts, tests/downloadFlow.test.mjs; native journal/interlock.

- `b3865e0` — Audit v1.8: reject ambiguous assets and preserve unresolved installer integrity
- `1eeae79` — Coordinate native and direct mutations and refresh native updates explicitly
- `8177b11` — Persist external installer launch intent before opening and preserve uncertain outcomes

## Backup, preferences, identity and Gist

Current evidence: src/lib/backup.ts, src/lib/appearanceModel.ts, src/lib/gistSyncCycle.ts, src/lib/gistSync.svelte.ts, src-tauri/src/gist_git.rs, src-tauri/src/package_managers/journal.rs; tests/backup.test.mjs, tests/appearanceModel.test.ts, tests/gistSyncCycle.test.mjs, tests/packageIdentity.test.ts.

- `ca06786` — Introduce reviewed v2 backup schema with local data redaction and offline appearance
- `358121f` — Add opt-in Gist backup scheduling with revision conflict detection and safe restore guards
- `b17b037` — Audit backup identity mapping, sync write uncertainty and package isolation
- `7881daf` — Make Gist updates revision-conditional and block public private-repository backups
- `49d14c0` — Integrate exact user-scope Microsoft Store actions and tighten native identity checks
- `1861a50` — Protect backup restoration against pending operations, identity collisions and preference loss
- `ff1dfaa` — Bind automatic Gist synchronization to the selected account and main backup
- `6968f94` — Reject conflicting native installation aliases and update release audit

## Manager registry, discovery, import, query and CLI

Current evidence: src/lib/nativeManagerContract.json, src/lib/packageIdentity.ts, src-tauri/src/package_managers/adapters.rs, query.rs, actions.rs, extension.rs, journal.rs, src-tauri/src/bin/updainium-cli.rs; tests/packageIdentity.test.ts, tests/nativeActionReview.test.ts, tests/inventoryPackages.test.ts.

- `cab51c4` — Introduce native package manager registry and bounded read-only inventories
- `79fb7dc` — Integrate selective package inventory imports, scoped identities and CLI discovery
- `d5e2fc6` — Audit native identity checks, confirmation boundaries and outstanding roadmap scope
- `eb1ceb0` — Centralize adapter capabilities and add read-only package CLI queries
- `92f2bc9` — Add bounded APT and Homebrew search, multi-source queries and native plan revalidation
- `846f894` — Persist native package operation interlock and expose explicit recovery review
- `cab1725` — Implement adapter-native read-only update checks for APT, Flatpak, Homebrew and Pacman
- `54d6d29` — Surface native update capabilities in library and CLI, preserve unknown state
- `f4a5646` — Expand Windows native adapters with structured WinGet and Scoop queries and Chocolatey update detection
- `6878963` — Expand Homebrew native operations and Linux/macOS package search and update adapters
- `de098e8` — Add selected-source cancellable package searches, paged previews and explicit WinGet scope
- `eba8a2a` — Expose local manager versions and confirmation-gated native CLI actions
- `62cbfbc` — Label native confirmation with the actual operation
- `1cb59f6` — Register explicitly trusted fingerprint-pinned read-only native package adapters
- `bf635ea` — Bound external adapter fingerprint memory and document current native capabilities
- `47a210b` — Run bounded concurrent manager searches with shared cancellation and document safe capability limits

## Private provider and catalog trust

Current evidence: src-tauri/src/private_provider.rs, src-tauri/src/provider_http.rs, src/lib/privateAccess.ts, src/lib/backup.ts; tests/privateAccess.test.mjs, tests/privateEndpointPolicy.test.mjs, tests/backup.test.mjs.

- `cbd45ae` — Add repository-scoped keychain credentials and authenticated provider requests
- `f56d2e6` — Route private release assets through scoped authenticated downloads and credential-free redirects
- `589366a` — Wire private repository selection, credentials, history and downloads into catalog and backup flows
- `dec835c` — Resolve Gitea private assets through scoped attachment metadata and sanitize redirects
- `f4473bb` — Keep unambiguous RPM inventory visible and validate private backup scopes

## Exact native mutations, candidate revision and migration

Current evidence: src-tauri/src/package_managers/adapters/{apt,aur,winget,macports,dnf,flatpak,snap,chocolatey,pacman,scoop,homebrew}.rs, actions.rs, query.rs; tests/nativeActionReview.test.ts, tests/nativeMigration.test.ts, tests/nativeRepositoryEvidence.test.ts, tests/packageIdentity.test.ts.

- `bc5f0b6` — Add scoped native operation planning and Flatpak search with verified outcomes
- `d997dd4` — Revalidate exact native candidates, detect Flatpak commit updates and project native status to CLI
- `21861a3` — Add native Snap mutations and validated per-app WinGet installer options
- `6134362` — Distinguish possible cross-source duplicates and review verified APT tracking migration
- `dbe69b1` — Add explicit Chocolatey community catalog search
- `1eaecca` — Add exact APT operations and guarded local Chocolatey and Pacman removal
- `90e234b` — Enforce exact native version targets and allow newer non-skipped candidates
- `40cbbbc` — Require backend ownership proof for APT and RPM tracking migration
- `10e30f0` — Add repository-pinned DNF upgrades and protect privileged executable resolution
- `3d05be7` — Implement bounded MacPorts operations with exact selectors and existing authorization
- `c8a37a6` — Deduplicate native identities across imports and backups and preserve migration policies
- `482d58b` — Extend exact native scope support and qualify APT and AUR catalog records
- `1ced9f0` — Validate exact upgrade targets and preserve independent scope choices
- `20daa10` — Bind Flatpak and Snap update revisions and test query process safeguards
- `9138998` — Support exact Chocolatey upgrades and dependency-checked RPM removal with DNF version-specific queries
- `662014a` — Install repository-specific RPM packages and verify native recorded origin before changes
- `8063350` — Enable explicitly reviewed Chocolatey community installs into local package identity
- `7d42d80` — Use supported PowerShell 7 WinGet client and verify actual installed scope independently
- `05bfc9a` — Add verified native tracking refinement for WinGet scopes and RPM repository ownership
- `30871a6` — Integrate foreign Arch inventory and explicit interactive AUR helper review without automatic builds

## Superseded version manifests

Current evidence: Current package/Cargo/Tauri manifests and lockfiles target 2.0.2; do not restore version 1.9.0..

- `80a1c94` — Prepare 1.9.0 version manifests and document implemented capability boundaries

## Obsolete legacy CI policy

Current evidence: Direct comparison 6968f94..cf72ae3 changes seven legacy workflow files; do not restore retired runner policy. CLI smoke assertions recovered into tests/external-cli-windows.ps1 without running a duplicate suite..

- `f5aeebd` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `498190e` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `7c7db32` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `82fdb6e` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `05ecc36` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `3645104` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `cf72ae3` — ci: prevent hosted runner use on legacy development branch [skip ci]

## Verified changes in this candidate

- Version manifests and lockfiles: application version 2.0.2; dependency versions preserved. The already published v2.0.1 tag and assets remain immutable.
- Site publication was hardcoded to v2.0.1 and rejected the next tag. Updated exact reviewed source version and all four pages, replaced obsolete development-branch links with current-source links, retained strict publication conversion to the exact tag and rejection of unreviewed wording, regenerated all 25 search entries. No live publication performed.
- All 15 README files now point to the fork's actual portable download and checksum. English/Russian describe the fork, other 13 historical translations retain their body with explicit localized scope notice and no stale direct upstream asset buttons.
- Release workflow runs Reclaim once in its independent mandatory integration job, after the exact package handoff, rather than coupling it to Rust test execution. Same suite and assertions; publisher still depends on all integration jobs. Transport-only probe remains in native job.
- Restored missing packaged Windows CLI smoke assertions from the older verification script: exact binary version/capabilities, manager override denial even with imported opt-in, malformed queue/migration requests, and history projection/filter/redaction. Existing hard-link, portable config, Unicode dispatch, and unconfirmed delivery checks retained.
- Isolated exact committed site functions: 13/13 checks passed using V8, including correct tag/release identity, rejection of wrong tags/draft/mismatched commit/unreviewed candidate copy/old branch link, all four pages and 25 valid search rows. Not a full filesystem or live website build.
- Exact releaseWorkflow.test.mjs test bodies executed in an isolated V8 assertion harness with current repository file contents: 4/4 cases, 86 assertions. This is static contract evidence, not execution through Node's full repository test runner.
- Targeted test marker scan: 12 critical test files including CLI/portable, release, site, backup, Gist and native review tests; no matches for skip/todo/only, ignored assertions, trivial assert(true), or suspicious workaround markers. Also inspected native adapter, journal, provider, backup and cache sources; one comment about not bypassing pin/skip protection explains an invariant. This is not exhaustive semantic/comment review of the 502 enumerated code/config files.
- Previous exact Windows CI 49057829073 verified the master application code before this release-version and test/site/workflow preparation; do not transfer that green status to the new candidate. Full local checkout remains blocked by GitHub DNS, Cargo and Windows PowerShell unavailable. No new remote CI or publication authorized.

## Outstanding gates

The full 60-commit subject/path ledger is complete, but some legacy patch-level equivalence and platform-specific acceptance are still unverified. Keep develop/v1.9.0-package-integrations. Do not mark all A01–A109 accepted, close #29/#18, or declare full audit complete from these targeted checks. Native WinGet query architecture is deliberately different from the legacy PowerShell-client path; exact CLI table parsing fails closed when evidence is ambiguous. All current adapter/native acceptance boundaries remain in docs/native-managers.md.

The user requested preparation without intermediate CI or publication. Keep the candidate in release/v2.0.2 until remaining audit is resolved and explicit final release authorization is given under RELEASE.md. No tag or release request mutation.


## Subsequent legacy patch reconciliation (2026-12-13)

This section supersedes the earlier "no missing functionality confirmed" statement for the groups below. The reference branch remains intact.

### Recovered behavior

| Candidate commit | Confirmed difference and resolution |
|---|---|
| `e51c281` | Portable appearance lost the legacy restrictions on CSS image functions and recognizable credential markers, including raw comments. Restored paired TS/Rust guards and regression cases. |
| `c7404c0` | Legacy private repository tracking was not eligible for native switching. Restored that boundary in UI/deep-link and pure migration logic. Retain private-catalog provenance for permitted switches and bind it to the confirmation signature. |
| `e002458` | Local hash rechecking could accept previously unrecorded unsigned cache bytes. Require prior digest or published checksum; preserve legitimate new-download behavior. Recovered mismatched private-provider host and empty URL-delimiter rejection; added corresponding native/TS checks. Restored legacy rejection of spaces immediately preceding the CSS extension, without forbidding ordinary spaced names. |
| `9a79e66` | Portable backup had lost release-note translation language. Restore the selected language using the exact 52 supported UI values and a shared TS/Rust contract. Do not export translation enablement, credentials or model consent; a changed restored language requires explicit local enabling, an unchanged language retains existing local consent. Update the mounted settings controls after import. |

Free-form library search filters remain device-local rather than being sent in JSON/Gist backups. This is a deliberate privacy boundary: the text can contain sensitive identities or secrets not captured by the source-list private sharing check. The legacy filter preference block has not been restored wholesale. A future portable filter design would need an independently reviewed privacy projection and UI restore lifecycle.

### Legacy files and superseded contracts

The 77-path legacy comparison has 30 paths absent by name from the current tree. The missing-name inventory was checked against the modern tree, including the following replacement groups. These are architecture mappings, not claims that every old line has a one-to-one equivalent.

- Four historical documents (backup-v2, gist-sync, package-managers, roadmap-audit-1.8-1.9) have current counterparts in docs/backups.md, docs/native-managers.md, docs/branch-reconciliation.md and the audit/traceability reports.
- Eleven manager-specific Rust files moved into package_managers/adapters (brew became homebrew). The old mod/operations/runner files are represented by package_managers.rs, actions.rs, query.rs, process.rs and journal.rs. Exact scope, candidate revision and local manager authorization remain mandatory.
- private_repositories.rs, PrivateRepositoryAccess.svelte and privateRepositories.ts are represented by private_provider.rs, PrivateProviderSettings.svelte and privateAccess.ts. Recovered the older explicit provider-host validation above.
- PackageImport.svelte and packageMatches.ts are represented by ManagerDiscovery.svelte, NativeInventoryPreview.svelte, packageIdentity.ts and nativeMigration.ts. Exact scoped identities replace the old unknown-scope stored package model; RPM repository is a local native option rather than another package identity. No stale unknown-scope or alternate RPM origin aliases are imported as executable authority.
- backupAppearance.ts and backupPreferences.ts are represented by appearance.rs, appearanceModel.ts and backup.ts. Local paths, credentials, execution switches, unreviewed translation activation and free-form filters remain excluded.
- cachedIntegrity.ts is represented by downloadCache.ts; restored its missing unsigned baseline rejection.
- The four removed test files (backupRestoreIdentity, cachedIntegrity, packageIdentity, privateRepositories) were compared with the current backup.test.mjs, appearanceModel.test.ts, downloadCache.test.ts, packageIdentity.test.ts, nativeMigration.test.ts and privateAccess.test.mjs tests. The identified gaps above now have explicit regression assertions in current test files.
- Old explicit asset-extension selection rejects equal-ranked downloads in the current production releaseCheck.ts path (requireUnique=true). The generic helper also supports explicit caller-selected behavior; do not infer production ambiguity from that default in isolation.
- Installer-intent preservation now uses native operation-attempt journals and protected history rather than the old installer-starting history enum. Scope refinement, RPM origin, native operation conflict checks and independent observed-version evidence must not be weakened to reproduce the older identity schema.

### Evidence in this continuation

- 9 isolated CSS conditions and 5 migration conditions passed (exact committed function bodies with minimal type stripping; migration uses dependency fixtures).
- 10 isolated new cache/theme conditions passed; the URL checks could not execute in that V8 environment.
- 15 private-provider assertions passed in local Node 22 using a verbatim committed source excerpt and Node's real URL parser. This does not constitute a complete checkout test.
- 9 isolated translation backup projection/restoration/contract checks passed, including all 52 language choices and no imported model activation. The Gist canonicalizer retains the projected language through its existing plugin projection.
- Additional marker scan of 12 files: nativeObservation.ts, nativeActionReview.ts, nativeCompletionHistory.ts, nativeInventoryAdapter.ts, gistSyncPrivacy.ts, gistSyncJournal.ts, backupInput.ts and five related native/Gist/backup review tests. No matches for the reviewed skip/ignore/trivial-assertion/TODO/workaround patterns. Previous scan of 12 largest sources also found no such markers. A marker scan is not a semantic review of every source or test.
- DNS still prevents a local GitHub checkout; Cargo and Windows PowerShell are unavailable. The new Rust and full Node test suites have not been executed. Do not promote the previous 2.0.1 CI to this changed candidate.

### Remaining release boundaries

All 60 unique legacy commit subjects are accounted for in the ledger and the 77-file inventory has been compared with the current tree; the recovered regressions are committed. The semantic review of every old patch, every source/test file and live installed GUI/native behavior is not complete. Keep the legacy v1.9 reference branch, draft PR #31, and the original audit issues open until those criteria are resolved. Master and the published v2.0.1 release remain unchanged. No intermediate CI or publication was requested or initiated; final verification remains GitHub-hosted windows-2022, Windows x64 Portable ZIP only.


## Continuation from 0464334 — migration and native backup boundaries

- `ad08c1e`: manual installed-version overrides were still eligible for a direct-to-native source switch. Reject them in the pure migration model and both UI admission paths; bind the installed-version source to the reviewed migration signature so a subsequent manual override invalidates the confirmation. The new regression also checks ordinary detected evidence is still admitted.
- `79286d2`: the ordinary detail-card migration path did not enforce the tracking-only restriction already checked in the deep-link route. Reject tracking-only sources in the pure model and direct UI operation, hide the inappropriate action, and update the confirmation/hint to describe RPM support, exact version policy preservation and clearing direct download/custom launch preferences. Explicit user confirmation remains required.
- `6758bca`: native backup egress previously accepted arbitrary string arrays for categories and tags, unlike the bounded normalized frontend. Require 100 categories, 30 entries per application, 1–64 UTF-16 code units per label, no control characters, trim/case-unique labels, known application IDs and assignments to actual canonical categories. Added Rust regression fixtures for malformed labels, unknown categories, duplicate case variants, Unicode and size limits. Added frontend projection and round-trip regression in this documentation/test checkpoint.
- Four isolated conditions for the manual-version change and four additional isolated conditions for the tracking-only change passed. These used exact changed function bodies with type stripping and native inventory/identity fixtures; the latter also executed the real lifecycle authority predicates. Six frontend organization assertions plus one static Rust source guard check passed. The added full backup round-trip and Rust tests have not executed.
- Additional marker scan of 12 files (automation_policy.rs, automation_runner.rs, automation_schedule.rs, os_scheduler.rs, signature.rs, signature/detached.rs, ordinaryInstallWatch.ts, resumeSessions.ts, automaticUpdates.ts, detachedSignaturePolicy.ts, guiShutdown.ts, installWatchRegistry.ts) read 1,690 lines with no reviewed TODO/skip/ignore/trivial-assertion/workaround matches. Reviewed ordinary install readback, resume-session binding, unattended update and detached signature policy, and GUI shutdown ownership. No blanket claim of semantic coverage of the full tree.
- The previous exact Windows integration is still baseline-only evidence. GitHub DNS, Cargo and PowerShell remain unavailable in the local container. No new remote CI, merge, or publication was initiated. The complete semantic review and new-candidate Windows verification remain open; preserve the legacy branch and draft PR #31. The next verification must use GitHub-hosted windows-2022 and Windows x64 Portable ZIP only.


## Continuation from d6975a0 — candidate verification boundaries and CI deduplication

- `cf9c502` / `dab4153`: both candidate workflows used -VerifyCli during package construction and then executed the same CLI contract again in a separate integration job. Remove that duplication from both remote candidate pipelines. Keep PE architecture, exact archive membership, repository/version/architecture marker and extracted-byte SHA-256 checks in the packaging stage. The optional local packaging switch remains available. The sole mandatory Windows CLI integration now also checks the actual extracted ZIP's empty portable catalog before using an isolated config override, verifies the read-only denial diagnostic, and checks that empty catalog responses contain no apps. Existing hard-link, dispatch, version, capabilities, privacy, history, and malformed-command assertions remain.
- `01c9429` / `1191d5c`: the audit-only workflow was hardcoded to the former audit/fix-29 branch, which has already been merged/deleted. Permit stable version-matched release/v* branches, only with the explicit isolated audit request and marker. Preflight still binds the exact parent and previous pushed commit. It now also checks the release branch against the stable package version. Read-only permissions, Windows x64, all six job definitions and four integration suites are unchanged. During the static check an intermediate PowerShell guard edit was found malformed; corrected it from the previous verified workflow content before freezing the candidate.
- New static regression cases execute 24 assertions (13 for the single mandatory CLI suite and 11 for isolated verification-only authorization). Both passed against exact committed repository files in an isolated V8 harness. No Windows PowerShell or actual GitHub job executed.
- Marker scan of 39 additional files (5,005 lines), including native cache permission/transfer budgets/control, headless checks, provider transport, release observation/authority, self-update, release evidence, review/queue/control and their associated frontend tests. No matches for the reviewed TODO/skip/ignore/trivial-assertion/workaround patterns. Inspected selected semantic paths for self-update published asset/digest binding, native download authorization, operation queue serialization, transfer acknowledgement fencing and duplicate release evidence. No additional confirmed application defect in those inspected paths.
- Local environment rechecked: Node v22.16.0 available; Cargo, PowerShell and GitHub DNS resolution unavailable. No claim of full Node test runner or new Rust test execution; no claim that all source files or legacy patches have undergone exhaustive semantic review.

### Final candidate handoff

The source candidate is prepared for the next explicitly authorized verification-only Windows gate. No request commit is created here, no automatic publication or merge is authorized. The historical .github/audit-ci-request.json and .github/release-request.json remain unchanged. The final candidate requires execution of the changed Node/Rust/PowerShell tests on GitHub-hosted windows-2022, Windows x64 Portable ZIP only. The previous green 2.0.1 CI cannot substitute for this changed tree. If the owner requests publication instead, use the combined release pipeline only after its own preconditions and audit acceptance are met; do not run both automatically. Preserve draft PR #31, master, old reference branch, published v2.0.1 and unresolved live/semantic audit criteria. This is a source-preparation checkpoint, not a fully accepted audit or release.

CI accounting: GitHub automatically registered failed workflow record [49063950094](https://github.com/lgg/Updainium/actions/runs/49063950094) for the transient malformed YAML at `01c9429`. The jobs API returned an empty list: no runner, compilation, tests or artifact production took place. No explicit audit/release request was made. The corrected workflow `1191d5c` and source-preparation checkpoint `35bbc67` have zero push runs. This records the intermediate editing error rather than treating the failed workflow record as a product/test failure or hiding it.


## CI policy correction — content-based reuse, not commit-based repetition

The owner explicitly rejected duplicate full CI for an unchanged application or test-only correction. The previous entire-tree SHA policy and combined verify-and-publish workflow are superseded by RELEASE.md and the new evidence planner. Verification and publication are now separate: the producer selects successful stage evidence by real inputs, and the publisher consumes a previously verified ZIP without building or testing. Historical SHA checks in earlier sections are historical facts, not current invalidation rules. The already-running CI #49065108529 uses the previous workflow and may finish its first v2.0.2 ZIP; its compatible evidence is explicitly supported. No new remote request or release was initiated by this infrastructure edit.

Concurrent CI-policy commits 760fa7b and e41a8fd were retained in history and reconciled into the single stage-scoped planner. The owner-only evidence provenance and integration-to-package attempt binding are retained. The alternate all-or-nothing reuse implementation is superseded, rather than leaving two competing policies.
