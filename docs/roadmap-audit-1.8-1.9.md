# Roadmap implementation review (development, not release acceptance)

## v1.8.0

The dedicated v1.9 branch inherits the v1.8 changes. Audit changes include rejecting equal-ranked release assets, preserving locally recorded hashes during re-verification, rechecking cached installer identity after confirmation, explicit install confirmation, and blocking subsequent installation actions while an external installer remains unresolved. History persistence failures retain unresolved outcomes in memory. Verify actual Windows portable transactions (including the Ghost Downloader ZIP regression), the self-updater, and full deep-link acceptance on supported platforms before closing #16/#9/#10.

## v1.9.0

Implemented in this branch:
- Backup schema v2, portable appearance/preferences and package identities; device-local permissions, credentials, install paths and recovery journals excluded.
- Scheduled Gist backup with reviewed revision/fingerprint, conflict handling and conditional Git writes using an exact revision lease. Existing Gist updates require local Git.
- Explicit repository-scoped credentials in the OS keychain, authenticated GitHub/GitLab/Gitea release metadata and asset requests, restricted credential forwarding, and no anonymous retry for private sources.
- Centralized v1 native adapter contract, twelve manager entries, discovery, version queries, inventory, selected-source search with cancellation and paged results, update queries for supported adapters, native plans for supported scopes/identities, recovery journal, CLI read-only output and confirmation-gated actions.
- Exact/possible duplicate assessment, verified APT tracking migration, explicit scoped WinGet installer options and conservative pin/skip handling.
- Regression fixtures for parsers, identity, options, cancellation, private URLs and operation recovery.

Remaining code-level limitations: trusted runtime registration of external adapters, broader verified cross-source migration, exact native policy handling and additional safe mutation support for managers that currently expose only read operations. AUR provenance remains unresolved. No unsupported capability is advertised as a successful operation.

Remaining acceptance work: full frontend/Rust build and tests; actual manager smoke tests, native operation recovery, Windows portable regression, private-provider authentication/download behavior, backup migration and cross-device Gist sync. The version manifests target 1.9.0; this is not a release or a claim that the roadmap is complete. Do not start release CI or close #17/#14/#15 until the required code and verification are complete. Preserve full release verification and publication safeguards.
