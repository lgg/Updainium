# Legacy history and source reconciliation — v2.0.2

## Why the branch diverged

The legacy branch tip `cf72ae3cafcc9012938e7e89fec4e4a9720c8ce6` and the released master `4567f6b71061f0aee6ac2a880915dd81b11a4ccf` diverged at `8ce04e5a76275a601cb1653435aaa3bfe16949aa`. Before archival, legacy had 60 unique commits (53 functional/history commits, 7 obsolete CI-disable commits); master had 997 unique commits. A different ancestry does not mean that functionality was absent. PR #20 and subsequent v2.0.2 reconciliation deliberately retained the newer shared adapter/identity/review architecture, recovering missing legacy behaviors rather than applying the old entire tree. See [branch-reconciliation.md](branch-reconciliation.md), [audit-2.0.2-checkpoint.md](audit-2.0.2-checkpoint.md) and #18.

The technical history reconciliation includes the exact legacy tip and old Pages output `b0256641454168bf993d11eaabffcbb3de97415d` as additional parents. The tree is based on the verified master; the only changes are static-site infrastructure, contract tests and documentation. No application source or manifests are reverted. This preserves all historical Git objects in master ancestry, allowing branch refs to be retired after exact ancestry checks without losing work. It is explicitly not a wholesale code merge or proof of full semantic equivalence.

## Concrete behavior reviewed

- The old `package-install`, `package-upgrade`, `package-uninstall` names existed on the unpublished legacy branch. All three public fork releases v2.0.0, v2.0.1 and v2.0.2 use `native-install`, `native-update`, `native-uninstall` with tracked-ID validation and explicit native operation review. No published fork CLI compatibility contract was lost; do not reintroduce duplicate command implementations merely to match old names.
- Existing direct portable installation and self-update admission use the shared GUI mutation guard, transfer lock, tracked authority and native-idle/journal checks. The old direct-mutation-permit function is superseded, not copied back. External status and history now bind exact current source/version/attempt and distinguish unknown native evidence; installer intent is preserved by durable journals rather than the old installer-starting enum.
- The previous audit recovered CSS credential/image restrictions, private/tracking-only/manual-version migration restrictions, missing unsigned cache baseline rejection, provider host validation, translation-language backup, and native organization validation. Those app changes are included in the verified v2.0.2 binary. Free-form filter strings remain device-local for privacy.
- WinGet old PowerShell-client queries were replaced by bounded CLI parsing; unsupported/localized ambiguous output fails closed. Native Linux/macOS operations and platform-specific acceptance are not proven by a Windows CI. Exact provider permissions, private backup projection, per-manager source/scope/revision rules and current adapter contracts remain authoritative.
- Verified release: [v2.0.2](https://github.com/lgg/Updainium/releases/tag/v2.0.2), CI 49065108529 (799 JS, 362 Rust, all four integration suites), targeted CI 49068536641 and publisher 49068664495. No new binary is justified merely by preserving history or migrating Pages.
- This is a complete **path inventory**, prior risk-focused source review and history preservation, not a claim that every line or all A01–A109 criteria have been independently accepted. Remaining real code/contract gaps remain in #18 and all manual acceptance in #24. Historic issues closed as consolidated are not marked completed.

## All legacy changed paths

| Legacy path | Changed lines | Disposition | Current source or replacement path(s) |
| --- | ---: | --- | --- |
| `.github/workflows/ci.yml` | 222 | Retired CI | `.github/workflows/audit-candidate.yml`, `.github/workflows/release-candidate.yml` |
| `.github/workflows/malmoi-i18n.yml` | 6 | Retired CI | `.github/workflows/audit-candidate.yml`, `.github/workflows/release-candidate.yml` |
| `.github/workflows/release.yml` | 73 | Retired CI | `.github/workflows/audit-candidate.yml`, `.github/workflows/release-candidate.yml` |
| `.github/workflows/test.yml` | 215 | Retired CI | `.github/workflows/audit-candidate.yml`, `.github/workflows/release-candidate.yml` |
| `.github/workflows/translate-readme.yml` | 3 | Retired CI | `.github/workflows/audit-candidate.yml`, `.github/workflows/release-candidate.yml` |
| `.github/workflows/unit-tests.yml` | 7 | Retired CI | `.github/workflows/audit-candidate.yml`, `.github/workflows/release-candidate.yml` |
| `.github/workflows/validate-release-verification.yml` | 7 | Retired CI | `.github/workflows/audit-candidate.yml`, `.github/workflows/release-candidate.yml` |
| `docs/backup-v2.md` | 3 | Replacement paths | `docs/backups.md` |
| `docs/features.md` | 2 | Current path retained/reworked | `docs/features.md` |
| `docs/gist-sync.md` | 9 | Replacement paths | `docs/backups.md` |
| `docs/package-managers.md` | 61 | Replacement paths | `docs/native-managers.md` |
| `docs/roadmap-audit-1.8-1.9.md` | 27 | Replacement paths | `docs/branch-reconciliation.md`, `docs/traceability-2.0.1.md` |
| `package-lock.json` | 4 | Current path retained/reworked | `package-lock.json` |
| `package.json` | 2 | Current path retained/reworked | `package.json` |
| `src-tauri/Cargo.lock` | 2 | Current path retained/reworked | `src-tauri/Cargo.lock` |
| `src-tauri/Cargo.toml` | 2 | Current path retained/reworked | `src-tauri/Cargo.toml` |
| `src-tauri/src/bin/updainium-cli.rs` | 58 | Current path retained/reworked | `src-tauri/src/bin/updainium-cli.rs` |
| `src-tauri/src/external.rs` | 21 | Current path retained/reworked | `src-tauri/src/external.rs` |
| `src-tauri/src/external_store.rs` | 20 | Current path retained/reworked | `src-tauri/src/external_store.rs` |
| `src-tauri/src/gist_git.rs` | 126 | Current path retained/reworked | `src-tauri/src/gist_git.rs` |
| `src-tauri/src/github.rs` | 79 | Current path retained/reworked | `src-tauri/src/github.rs` |
| `src-tauri/src/lib.rs` | 66 | Current path retained/reworked | `src-tauri/src/lib.rs` |
| `src-tauri/src/package_managers/apt.rs` | 231 | Replacement paths | `src-tauri/src/package_managers/adapters/apt.rs` |
| `src-tauri/src/package_managers/aur.rs` | 130 | Replacement paths | `src-tauri/src/package_managers/adapters/aur.rs` |
| `src-tauri/src/package_managers/brew.rs` | 174 | Replacement paths | `src-tauri/src/package_managers/adapters/homebrew.rs` |
| `src-tauri/src/package_managers/chocolatey.rs` | 127 | Replacement paths | `src-tauri/src/package_managers/adapters/chocolatey.rs` |
| `src-tauri/src/package_managers/dnf.rs` | 230 | Replacement paths | `src-tauri/src/package_managers/adapters/dnf.rs` |
| `src-tauri/src/package_managers/extension.rs` | 252 | Current path retained/reworked | `src-tauri/src/package_managers/extension.rs` |
| `src-tauri/src/package_managers/flatpak.rs` | 150 | Replacement paths | `src-tauri/src/package_managers/adapters/flatpak.rs` |
| `src-tauri/src/package_managers/macports.rs` | 130 | Replacement paths | `src-tauri/src/package_managers/adapters/macports.rs` |
| `src-tauri/src/package_managers/mod.rs` | 442 | Replacement paths | `src-tauri/src/package_managers.rs`, `src-tauri/src/package_managers/adapters.rs` |
| `src-tauri/src/package_managers/operations.rs` | 486 | Replacement paths | `src-tauri/src/package_managers/actions.rs`, `src-tauri/src/package_managers/journal.rs` |
| `src-tauri/src/package_managers/pacman.rs` | 84 | Replacement paths | `src-tauri/src/package_managers/adapters/pacman.rs` |
| `src-tauri/src/package_managers/runner.rs` | 176 | Replacement paths | `src-tauri/src/package_managers/process.rs`, `src-tauri/src/package_managers/query.rs` |
| `src-tauri/src/package_managers/scoop.rs` | 123 | Replacement paths | `src-tauri/src/package_managers/adapters/scoop.rs` |
| `src-tauri/src/package_managers/snap.rs` | 126 | Replacement paths | `src-tauri/src/package_managers/adapters/snap.rs` |
| `src-tauri/src/package_managers/winget.rs` | 213 | Replacement paths | `src-tauri/src/package_managers/adapters/winget.rs` |
| `src-tauri/src/portable.rs` | 7 | Current path retained/reworked | `src-tauri/src/portable.rs` |
| `src-tauri/src/private_repositories.rs` | 323 | Replacement paths | `src-tauri/src/private_provider.rs`, `src-tauri/src/provider_http.rs` |
| `src-tauri/src/provider_http.rs` | 39 | Current path retained/reworked | `src-tauri/src/provider_http.rs` |
| `src-tauri/src/self_update.rs` | 1 | Current path retained/reworked | `src-tauri/src/self_update.rs` |
| `src-tauri/tauri.conf.json` | 2 | Current path retained/reworked | `src-tauri/tauri.conf.json` |
| `src/lib/PackageImport.svelte` | 190 | Replacement paths | `src/lib/NativeInventoryPreview.svelte`, `src/lib/ManagerDiscovery.svelte` |
| `src/lib/PrivateRepositoryAccess.svelte` | 41 | Replacement paths | `src/lib/PrivateProviderSettings.svelte`, `src/lib/privateAccess.ts` |
| `src/lib/ReleaseHistory.svelte` | 7 | Current path retained/reworked | `src/lib/ReleaseHistory.svelte` |
| `src/lib/assets.ts` | 11 | Current path retained/reworked | `src/lib/assets.ts` |
| `src/lib/backup.ts` | 115 | Current path retained/reworked | `src/lib/backup.ts` |
| `src/lib/backupAppearance.ts` | 56 | Replacement paths | `src/lib/appearanceModel.ts`, `src-tauri/src/appearance.rs` |
| `src/lib/backupPreferences.ts` | 100 | Replacement paths | `src/lib/backup.ts`, `src-tauri/src/backup.rs` |
| `src/lib/cachedIntegrity.ts` | 6 | Replacement paths | `src/lib/downloadCache.ts` |
| `src/lib/catalog.ts` | 11 | Current path retained/reworked | `src/lib/catalog.ts` |
| `src/lib/downloadFlow.ts` | 10 | Current path retained/reworked | `src/lib/downloadFlow.ts` |
| `src/lib/externalActions.ts` | 2 | Current path retained/reworked | `src/lib/externalActions.ts` |
| `src/lib/externalStatus.ts` | 20 | Current path retained/reworked | `src/lib/externalStatus.ts` |
| `src/lib/gistSync.svelte.ts` | 58 | Current path retained/reworked | `src/lib/gistSync.svelte.ts` |
| `src/lib/gistSync.ts` | 58 | Current path retained/reworked | `src/lib/gistSync.ts` |
| `src/lib/operationHistory.test.ts` | 2 | Current path retained/reworked | `src/lib/operationHistory.test.ts` |
| `src/lib/operationHistory.ts` | 16 | Current path retained/reworked | `src/lib/operationHistory.ts` |
| `src/lib/packageIdentity.ts` | 61 | Current path retained/reworked | `src/lib/packageIdentity.ts` |
| `src/lib/packageMatches.ts` | 43 | Replacement paths | `src/lib/nativeMigration.ts`, `src/lib/packageIdentity.ts` |
| `src/lib/privateRepositories.ts` | 30 | Replacement paths | `src/lib/privateAccess.ts`, `src/lib/providers/registry.ts` |
| `src/lib/providers/registry.ts` | 8 | Current path retained/reworked | `src/lib/providers/registry.ts` |
| `src/lib/releaseCheck.ts` | 4 | Current path retained/reworked | `src/lib/releaseCheck.ts` |
| `src/lib/releaseHistory.ts` | 2 | Current path retained/reworked | `src/lib/releaseHistory.ts` |
| `src/lib/settingsModel.ts` | 3 | Current path retained/reworked | `src/lib/settingsModel.ts` |
| `src/lib/updateAll.ts` | 8 | Current path retained/reworked | `src/lib/updateAll.ts` |
| `src/locales/en.json` | 127 | Current path retained/reworked | `src/locales/en.json` |
| `src/routes/+layout.svelte` | 9 | Current path retained/reworked | `src/routes/+layout.svelte` |
| `src/routes/+page.svelte` | 467 | Current path retained/reworked | `src/routes/+page.svelte` |
| `src/routes/settings/+page.svelte` | 78 | Current path retained/reworked | `src/routes/settings/+page.svelte` |
| `tests/assets.test.mjs` | 8 | Current path retained/reworked | `tests/assets.test.mjs` |
| `tests/backup.test.mjs` | 9 | Current path retained/reworked | `tests/backup.test.mjs` |
| `tests/backupRestoreIdentity.test.mjs` | 33 | Replacement paths | `tests/backup.test.mjs`, `tests/backupRestoreReview.test.ts` |
| `tests/cachedIntegrity.test.mjs` | 2 | Replacement paths | `tests/downloadCache.test.ts` |
| `tests/gistSync.test.mjs` | 39 | Current path retained/reworked | `tests/gistSync.test.mjs` |
| `tests/packageIdentity.test.mjs` | 106 | Replacement paths | `tests/packageIdentity.test.ts`, `tests/nativeMigration.test.ts` |
| `tests/privateRepositories.test.mjs` | 11 | Replacement paths | `tests/privateAccess.test.mjs`, `tests/privateEndpointPolicy.test.mjs` |

## All 60 legacy commits preserved by ancestry

- `b3865e05d90d78b3c4355af42288934e2e154277` — Audit v1.8: reject ambiguous assets and preserve unresolved installer integrity
- `ca06786b7f373857d0e4b92bae7256b368e77ad1` — Introduce reviewed v2 backup schema with local data redaction and offline appearance
- `358121f243bfbf7098dc6d51e35d2e6d4a576fe2` — Add opt-in Gist backup scheduling with revision conflict detection and safe restore guards
- `cab51c482c2a92565d722ecffebc59b9555d87c7` — Introduce native package manager registry and bounded read-only inventories
- `79fb7dc37a4c9eaae7c91913c004291b4b44b034` — Integrate selective package inventory imports, scoped identities and CLI discovery
- `b17b037a9247fb288dea8da712d5597df57ce49e` — Audit backup identity mapping, sync write uncertainty and package isolation
- `bc5f0b61e1e240b799396ae311fab3a6d8fbcd66` — Add scoped native operation planning and Flatpak search with verified outcomes
- `d5e2fc671dee7d27565fe3adf3f7f2692e381c33` — Audit native identity checks, confirmation boundaries and outstanding roadmap scope
- `eb1ceb044a63a4ca6249266b49127b58b8f26cb7` — Centralize adapter capabilities and add read-only package CLI queries
- `92f2bc982e3369011595c18197df66f9e9977f18` — Add bounded APT and Homebrew search, multi-source queries and native plan revalidation
- `846f8948934fd9156dd606f49ed37ad66fac03c8` — Persist native package operation interlock and expose explicit recovery review
- `cab17259fd5d683e9a8781364a3ee604e60d06ff` — Implement adapter-native read-only update checks for APT, Flatpak, Homebrew and Pacman
- `54d6d29e82e6580aa28e3f9e4c31afcead0985fd` — Surface native update capabilities in library and CLI, preserve unknown state
- `cbd45ae9584c643192c9c4ca19a568ad9c0f6e65` — Add repository-scoped keychain credentials and authenticated provider requests
- `f56d2e68eb1d8ac8917fb8616b8be022af693423` — Route private release assets through scoped authenticated downloads and credential-free redirects
- `589366acf0a8b4313e4d56c806f55c9b19b5e0b5` — Wire private repository selection, credentials, history and downloads into catalog and backup flows
- `f4a56469a3d128c697daf607406df6a6078a25af` — Expand Windows native adapters with structured WinGet and Scoop queries and Chocolatey update detection
- `687896306315a86d00c4930b57cdc5136ecc6388` — Expand Homebrew native operations and Linux/macOS package search and update adapters
- `de098e8a6ab9d47ee94ab41b26807e23187d7e4c` — Add selected-source cancellable package searches, paged previews and explicit WinGet scope
- `7881dafa4609aa39fa94c9d97b888255f00ee591` — Make Gist updates revision-conditional and block public private-repository backups
- `d997dd4f35bc80750ef9e2a4914b5543c02361a2` — Revalidate exact native candidates, detect Flatpak commit updates and project native status to CLI
- `21861a32c03efacd2752eb9ecc761d16bd99a633` — Add native Snap mutations and validated per-app WinGet installer options
- `61343622bec5581b1136650f094098bebbffb179` — Distinguish possible cross-source duplicates and review verified APT tracking migration
- `eba8a2a243cfe2ac5e10d8b8d8c5f759ca976061` — Expose local manager versions and confirmation-gated native CLI actions
- `dbe69b1d22e563c02f86fd1898eb5b6bc20fde21` — Add explicit Chocolatey community catalog search
- `80a1c9479e989d6fad6cf53c49bba03b28550c2c` — Prepare 1.9.0 version manifests and document implemented capability boundaries
- `62cbfbcd20298788024393aeee0a2e80949caa74` — Label native confirmation with the actual operation
- `1cb59f65dcf29f0afcce36e2a9738a455a90e5e8` — Register explicitly trusted fingerprint-pinned read-only native package adapters
- `1eaeccaa8096a2058a9ef512d399a0f0d8c0c69d` — Add exact APT operations and guarded local Chocolatey and Pacman removal
- `90e234b4bb722121d3e80f067fc5bd1f604759bb` — Enforce exact native version targets and allow newer non-skipped candidates
- `dec835c4e86ba787e35b318167e4c1b44a675148` — Resolve Gitea private assets through scoped attachment metadata and sanitize redirects
- `1eeae7940ab5a03ece4ca0681aca494ca3243bf7` — Coordinate native and direct mutations and refresh native updates explicitly
- `40cbbbce89bab5c20053b41a12bedb98e3e8c034` — Require backend ownership proof for APT and RPM tracking migration
- `8177b110f1e8e051fa11f0ea0ba8967c2d74158e` — Persist external installer launch intent before opening and preserve uncertain outcomes
- `f4473bb0b6c8a320d233b62294256d5f84d9a249` — Keep unambiguous RPM inventory visible and validate private backup scopes
- `bf635eaad3f6780d3de81623b13fbbe5bd70323b` — Bound external adapter fingerprint memory and document current native capabilities
- `10e30f03419b136d3026f0b251a52a862dbab54f` — Add repository-pinned DNF upgrades and protect privileged executable resolution
- `3d05be73f5e452caa4ad2253b0507a56b861ba38` — Implement bounded MacPorts operations with exact selectors and existing authorization
- `49d14c04ee4d3eb209097f364a0e8841a1b7df7c` — Integrate exact user-scope Microsoft Store actions and tighten native identity checks
- `c8a37a66b47d00d29a31b18651fe6276fba54a04` — Deduplicate native identities across imports and backups and preserve migration policies
- `482d58bed1d37d4d64067bb278549ab5ae2c2b97` — Extend exact native scope support and qualify APT and AUR catalog records
- `1ced9f06b7d70af14668c02e97c39e3d38f96e69` — Validate exact upgrade targets and preserve independent scope choices
- `20daa10a6d8d7baf9a8f06a01913200b36c59b61` — Bind Flatpak and Snap update revisions and test query process safeguards
- `91389981328d44d82d042573f1858064009e38c3` — Support exact Chocolatey upgrades and dependency-checked RPM removal with DNF version-specific queries
- `662014a7fcb66af437ddec06d81bc4405850b6c1` — Install repository-specific RPM packages and verify native recorded origin before changes
- `80633501e7d021c90b8c4e174957f74726765c6f` — Enable explicitly reviewed Chocolatey community installs into local package identity
- `7d42d8081a4d046f34c0bda472691f68c94c09f1` — Use supported PowerShell 7 WinGet client and verify actual installed scope independently
- `05bfc9a4e5b21449dc35702f1c8f5f21e81063af` — Add verified native tracking refinement for WinGet scopes and RPM repository ownership
- `30871a6198755f51bee90dcbf94257b50cd4a6e9` — Integrate foreign Arch inventory and explicit interactive AUR helper review without automatic builds
- `47a210b3458537b621db62cfa036960b7633219e` — Run bounded concurrent manager searches with shared cancellation and document safe capability limits
- `1861a507c5eb6f73b9b7d3cfdec94f84f78fdb31` — Protect backup restoration against pending operations, identity collisions and preference loss
- `ff1dfaa4fb12b3ce401dbf0ce6d9b8cdc2705b9d` — Bind automatic Gist synchronization to the selected account and main backup
- `6968f94813af4258fc0173aba30b45ee06fc76db` — Reject conflicting native installation aliases and update release audit
- `f5aeebd552ea4416cbe791795e18a71f70073651` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `498190eadf3de50073e28265ffae4465133f5704` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `7c7db3287f28423146df47582a01ac13eab12342` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `82fdb6e2c4e739fdc5e04a551f1e66556361ca89` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `05ecc361c5fb09713eb1474563b9f23d845308e6` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `364510410c634cbbd92f9491ce84ca80ef8d0d6a` — ci: prevent hosted runner use on legacy development branch [skip ci]
- `cf72ae3cafcc9012938e7e89fec4e4a9720c8ce6` — ci: prevent hosted runner use on legacy development branch [skip ci]


## Follow-up exact CLI gaps

The legacy CLI also exposed `package-search-many` and `package-update` for untracked package identities. Single-manager search and catalog-bound checks do not fully replace these. The follow-up candidate restores these capabilities through the current shared identity, native evidence and approved external-adapter contracts; it does not restore legacy mutation code. Completion remains subject to candidate verification and release. Other semantic and manual acceptance remains tracked in #18 and #24.


The v2.0.3 native tests for the follow-up CLI changes passed in [49070516978](https://github.com/lgg/Updainium/actions/runs/49070516978) (366/366 Rust; four new tests). Packaging, exact-ZIP integration and publication are separately verified; this note is not a release claim.
