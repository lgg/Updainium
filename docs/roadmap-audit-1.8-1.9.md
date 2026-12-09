# Roadmap implementation review (development, not release acceptance)

## v1.8.0

The dedicated v1.9 branch inherits the v1.8 changes. Audit changes include rejecting equal-ranked release assets, preserving locally recorded hashes during re-verification, rechecking cached installer identity after confirmation, explicit install confirmation, and blocking subsequent installation actions while an external installer remains unresolved. External installer launch intent is persisted before opening; persistence failure prevents launch, and an ambiguous launch result remains unresolved. Direct and native mutations share an exclusive gate. Verify actual Windows portable transactions (including the Ghost Downloader ZIP regression), the self-updater, and full deep-link acceptance on supported platforms before closing #16/#9/#10.

## v1.9.0

Implemented in this branch:
- Backup schema v2, portable appearance/preferences and package identities; device-local permissions, credentials, install paths and recovery journals excluded.
- Scheduled Gist backup with reviewed revision/fingerprint, conflict handling and conditional Git writes using an exact revision lease. Existing Gist updates require local Git.
- Explicit repository-scoped credentials in the OS keychain, authenticated GitHub/GitLab/Gitea release metadata and asset requests, restricted credential forwarding, and no anonymous retry for private sources.
- Centralized v1 native adapter contract, twelve manager entries, discovery, version queries, inventory, selected-source search with cancellation and paged results, update queries for supported adapters, native plans for supported scopes/identities, recovery journal, CLI read-only output and confirmation-gated actions.
- Exact/possible duplicate assessment, backend-verified APT and RPM tracking migration, scoped WinGet installer options, and candidate-specific APT/WinGet skip handling.
- Explicit local external adapter registration, reviewed executable/manifest fingerprint, read-only protocol and separate enablement.
- Exact APT install/update and guarded removal, local Chocolatey uninstall, guarded Pacman removal without partial upgrade, and recovery interlock across direct/native operations.
- Scoped Gitea/Forgejo release attachment resolution and private repository scope checks for catalog and backup imports.
- Regression fixtures for parsers, identity, options, cancellation, private URLs and operation recovery.
- DNF exact repository-pinned upgrades, MacPorts explicit active-port actions with existing authorization, Microsoft Store verified user-scope actions, Scoop and Flatpak explicit system scopes, case-insensitive Windows package deduplication, and exact WinGet upgrade comparison. Flatpak/Snap update plans bind native revision identifiers and verify them after execution.

Additional code in the current branch: Chocolatey community installation into an explicitly confirmed local identity, native configured-source upgrades, DNF repository-specific installs and origin verification against RPM inventory, dependency-checked RPM removal, DNF4/5 query formatting, PowerShell 7 WinGet client and independent native scope verification, native tracking-only migrations, foreign Arch inventory and manually reviewed AUR helper commands, and bounded concurrent search.

Backup restoration now rejects pending native operations and stale catalog snapshots, remaps colliding IDs on replacement, preserves unrelated local preferences on merge, and verifies appearance writes. Gist scheduling checks the selected account/main Gist before every automatic cycle, with tests for cancellation, account/visibility conflicts, clock rollback and no-op revision adoption. Native mutation policy also rejects conflicting aliases sharing one installation slot.

Remaining code-level limitations: cross-manager reinstall/data migration without independently established compatibility is blocked; AUR provenance is not inferred and the app does not execute build scripts or escalate helper privileges. External adapters are deliberately read-only. Exact native skip handling remains limited to supported candidate-pinning managers. Unsupported scope/authorization combinations remain explicit. No unsupported capability is advertised as a successful operation.

Remaining acceptance work: full frontend/Rust build and tests; actual manager smoke tests, native operation recovery, Windows portable regression, private-provider authentication/download behavior, backup migration and cross-device Gist sync. The version manifests target 1.9.0; this is not a release or a claim that the roadmap is complete. Do not start release CI or close #17/#14/#15 until the required code and verification are complete. Preserve full release verification and publication safeguards.
