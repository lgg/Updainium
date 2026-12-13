# Development branch reconciliation

Historical record: PR #20 merged `develop/v1.8.0-core-management` into `master`; PR #30 subsequently merged the verified audit branch. Current release preparation uses `release/v2.0.2` from master `4901ee4`. Do not resume work on either historical development branch.

## Reference snapshot

At the start of this audit the repository had exactly three branches: `master`, `develop/v1.8.0-core-management`, and `develop/v1.9.0-package-integrations`. PR #20 was the only open PR. The old v1.9.0 branch head is `6968f94813af4258fc0173aba30b45ee06fc76db`. Compared with the initial integration head `4755217a5949135e8dcc4b75e536acdbd4188426`, it has 53 commits not in the integration ancestry; the integration branch has 330 commits not in the old ancestry. A wholesale merge or replacement of the current tree would mix incompatible generations of the native adapter, catalog, and UI implementations.

## Reconciled in PR #20

- Retain the current shared compiled adapter contract, unified identity and review architecture rather than restoring the old parallel runtime extension layer.
- Restore guarded exact APT initial installation and removal, native bulk/pseudo-selector exclusions, conflict checks for competing native ownership, and pin/skip protection for floating update commands.
- Restore durable native package-operation recovery across restart, tied to the exact pending catalog attempt, with a shared installer interlock and explicit acknowledgement of uncertain outcomes.
- Restore MacPorts exact installed/candidate preflight and guarded removal, Chocolatey explicit community initial installation, DNF initial installation with exact version and unique repository, Scoop global and Flatpak system operation plans.
- Restore private Gitea scoped attachment metadata resolution; the binary URL is derived only after authenticated verification of the numeric asset ID, exact filename and UUID. No global attachment URL is accepted directly from the catalog. Preserve the newer 2.0.0 architecture and device-local authority/backup boundaries.

- Restore exact Flatpak commit and Snap store-revision update preflight and reconciliation, guarded non-cascading RPM removal, unique repository preflight for DNF upgrades and RPM tracking-only migration with separate scoped EVR observation.

- RPM repository-specific operations are restored through a separate explicit device-local repository binding on the stable RPM identity, with exact search selection, independent installed origin evidence, scoped update selection and post-operation verification. Old unbound records remain valid; no duplicate repository aliases for a single RPM slot.
- Restore the explicit version-1 external read-only native adapter protocol with local fingerprint approval, separate enablement, bounded manual queries and GUI/CLI discovery. The compiled catalog and mutation authority remain separate; external adapter results are not silently imported, scheduled, or granted mutation capability. The user must trust the binary; the process runner is not an OS sandbox.
- AUR read-only command review exposes exact candidates and interactive helper arguments without executing a package mutation or asserting foreign package provenance.
- WinGet mutation reconciliation checks unscoped installation evidence and conflicting scope, and MacPorts inventory selects the active version without treating inactive-only records as absent.

## Verification before retiring the reference branch

Compile and run the actual test suites and review the remaining roadmap acceptance criteria. Do not delete the old reference or claim its history has merged until this is done.

This document records a source audit, not a passing build or test report. CI is explicitly requested after implementation is ready; the active Windows portable pipeline uses GitHub-hosted `windows-2022` with workflow-managed toolchain setup.

Backup restore/recovery now acquires the shared transfer interlock and refuses a pending native journal. Catalog writes also preserve the pending exact source/history binding until explicit reconciliation, with final native journal publication serialized against settings changes. This retains operation evidence across failed installs, removal of tracked entries, and merge/replace restores.

Final adapter reconciliation follow-up: all MacPorts installed versions are scanned, WinGet requires positive global source evidence, and AUR manual review excludes existing official Pacman installations using independent local evidence.

The RPM repository evidence filter now has a dedicated frontend module and corresponding native validation, including malformed source/scope, newline/wildcard IDs, ambiguous version and partial inventory regressions.

## Candidate audit boundary

The reference branch was reviewed by its 53 unique commit subjects and changed-file set. Its backup, Gist, provider and history changes have newer equivalents in this integration architecture, while its package-manager features were individually reconciled above. The old unknown-scope WinGet and repository-specific RPM identity shapes are not reintroduced as duplicate catalog slots. The current native WinGet table parser supports recognized English and Russian output, fails closed on other unrecognized output, and does not require installing the PowerShell WinGet module. External adapters are explicitly approved manual read-only providers, not executable catalog authority. AUR remains a manual command review; unsupported or ambiguous native operations and unsafe cross-source switches remain blocked. These are deliberate compatibility/safety boundaries, not claims that all native platform combinations have been tested.

The five focused TypeScript RPM repository evidence tests passed on the exact source and test Git blobs at 2ff0657a8f6d1dc3cc84536082c8240c269fe305. This is not a full frontend or Rust verification result. The old branch remains available until the candidate is verified and owner review is complete. A final explicitly requested portable CI builds the trusted integration branch on GitHub-hosted `windows-2022`; it is a development candidate, not full cross-platform release authorization.


## v2.0.2 reconciliation checkpoint (2026-12-13)

Reference `cf72ae3cafcc9012938e7e89fec4e4a9720c8ce6` has 60 commits outside master ancestry: the 53 functional/history commits through 6968f94 already listed in the PR #20 review, plus seven legacy CI-disable commits (f5aeebd, 498190e, 7c7db32, 82fdb6e, 05ecc36, 3645104, cf72ae3). The latter must not replace the current authorized Windows pipeline. The comparison lists 77 legacy changed paths. The current master contains the newer native adapters, shared identity contract, operation recovery journal, provider credential scope, backup and Gist code. Rechecked representative adapter/extension/provider/backup implementations and corresponding native/package, identity, migration, download-cache, appearance, private-scope and backup regression fixtures. The 2026-12-13 Windows CI 49057829073 passed 787 JavaScript and 361 Rust tests and all four integration suites. WinGet's old PowerShell-client query path was intentionally superseded by bounded CLI table parsing (English/Russian, fail closed for ambiguous output), not silently reintroduced. Do not replace newer architecture with old code or restore obsolete CI policy.

The 60 commit subjects and 77-file inventory have been enumerated, but not every old patch and replacement line has been independently re-reviewed in this pass. No missing functionality confirmed in the inspected groups. Preserve the v1.9 reference branch until remaining patch-level and native acceptance are reconciled. The v1.8 branch has no unique commits relative to master (PR #20 merged); the Pages branch is separate. This does not claim that all native platform operations or all 109 audit acceptance criteria have been verified.


## Historical ancestry preservation (2026-12-13)

The v1.9 reference and static Pages snapshot are included as additional parents of an explicit archival reconciliation commit, retaining the current master tree plus reviewed infrastructure/documentation changes, not reintroducing older source. See [legacy-retirement.md](legacy-retirement.md) for all 77 changed paths, recovered behavior and limitations. Git ancestry preservation makes it possible to retire redundant branch refs without losing any old commit; it is not a claim that every legacy behavior or audit criterion has passed. Remaining semantic/code requirements are consolidated into #18; manual acceptance into #24.
