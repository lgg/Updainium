# Roadmap implementation review (development, not release acceptance)

## v1.8.0
The dedicated v1.9 branch inherits the v1.8 PR. Audit changes include rejecting equal-ranked release assets, preserving locally recorded hashes during re-verification, rechecking cached installer identity after confirmation, explicit install confirmation, and blocking subsequent installation actions while an external installer remains unresolved. History persistence failures retain unresolved outcomes in memory. This is not a substitute for persistence across crashes. Verify actual Windows portable transactions (including the Ghost Downloader ZIP regression), the self-updater, and full deep-link acceptance on supported platforms before closing #16/#9/#10.

## v1.9.0
Implemented in development: backup schema v2, portable appearance/preferences and package identities, opt-in Gist backup with revision checks and conflict state, local opt-in manager discovery and inventory import, exact package identities in CLI output, Flatpak search and scoped native operation planning, and scoped WinGet native plans. No claims of complete adapter support or successful builds are made.

Remaining implementation: authenticated private repository release and asset downloads; full manager-specific update detection, native capabilities and operations; common selected-source search, pagination/cancellation, reliable cross-source duplicate assessment, reviewed migrations and install options; CLI search/actions and adapter extension registration. AUR provenance and native smoke coverage remain incomplete. Verify backup migration, Gist conflict handling, process runners and operation state on actual platforms. Do not start release CI or close #17/#14/#15 until all required code is complete and verified. Keep full release verification and publication safeguards intact.

Subsequent code review added bounded APT and Homebrew search, selected enabled-source search with per-source errors, and native plan revalidation. Native update detection and the remaining cross-platform/private-repository requirements are still open. No CI or publication claim is made.

Native operation recovery now uses a device-local interlock before process execution and requires explicit acknowledgment for unknown outcomes. Added journal persistence and damaged-journal regression fixtures. Native process termination after an OS crash and actual manager behavior still require platform verification.

Added opt-in native update checks for APT, Flatpak, Homebrew and Pacman, surfaced through adapter capabilities in package detail, library badge and CLI. Unsupported adapters must not claim update availability. Native smoke verification remains outstanding.
