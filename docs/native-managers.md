# Native package managers

Native integration is optional per device and off by default. Updainium does not install package managers, run arbitrary shell commands or automatically elevate privileges. Discovery checks the local executable and platform; enable a manager in Settings to use it in the GUI. Select explicit sources in the unified search. Import tracks exact identities without changing installed software.

## Capability matrix (implementation, not a platform test report)

| Manager | Discovery / inventory / search | Confirmed native operations implemented |
| --- | --- | --- |
| WinGet | Version, scoped installed/update inventory, search | Install, exact-version upgrade, uninstall; user/machine scope; installer architecture and interaction; optional initial version and requested local installation directory |
| Microsoft Store | Version, scoped inventory, search | User-scope install, exact-version upgrade and uninstall when inventory is confirmed; native account authentication and agreements, no automatic consent |
| Scoop | Version and installed inventory; structured search/update for supported PowerShell shim | User-scope install/update/uninstall excluding Scoop itself; ambiguous ownership blocks mutation |
| Chocolatey | Version, inventory, updates, search | Exact-version update and uninstall of existing packages excluding Chocolatey itself |
| Homebrew | Version, formula/cask inventory, updates, search | Install/update/uninstall qualified formula/cask |
| MacPorts | Version, inventory, updates, search | Update qualified installed port |
| Flatpak | Version, user/system inventory, updates, search | User-scope install/update/uninstall of exact app reference |
| Snap | Version, inventory, updates, search, observed tracking channel | Install (optional channel), refresh, remove; no confinement override |
| APT | Version, architecture-qualified inventory, updates, search | Exact-version upgrade with no package removals |
| DNF | Version, RPM inventory, updates, search | Exact epoch/version/release/architecture upgrade |
| Pacman | Version, inventory, updates, search | Remove exact installed package with native dependency checks; no partial-system upgrade |
| AUR helper | Version, local foreign-package inventory, helper update hints and AUR search | Read-only tracking of foreign local packages; AUR provenance is not asserted and no build is executed |

Operations use the installed native manager and its own dependency, permission and repository policies. A successful process exit does not prove installation: check exact inventory before execution and reconcile after. Ambiguous or partial results block unsafe actions. Some localized or older manager output formats may not be recognized. The capability matrix is intentionally not a promise of successful execution for every version or OS.

Version pins and skipped versions are Updainium's local offer-selection rules, not native package-manager locks. Native options are local device preferences and are excluded from backups. Initial WinGet version and Snap channel are not silently applied to updates. Source switching is tracking-only: independently verify both installed versions, review the exact identity, and confirm the same app; no reinstall, file migration, or user data copy is performed. Duplicate names are suggestions, never proof of identity.

Each compiled adapter module under package_managers/adapters owns its query and action planning. The shared process module owns bounded execution and capture; platform-specific output parsing is separate from query orchestration. APT inventory retains held installed packages and reports malformed or transitional dpkg states as incomplete instead of treating them as proof of absence. The shared versioned src/lib/nativeManagerContract.json declares platform, executable candidates, scopes, sources and operation capabilities used by Rust and TypeScript. To extend it, add a reviewed Rust adapter and register its typed planners in the central registry, then declare its contract and add fixture tests. No runtime scripts or arbitrary command strings are accepted; installing a local UI plugin does not grant native execution capability. See [external integration](external-integration.md) and [verification](verification-1.9.0.md).

WinGet installation location is an explicit initial-install preference; a native installer may ignore it. Only absolute local drive directories are accepted, not UNC/device paths, traversal, or arbitrary options. It is not applied on upgrade and is excluded from backups. Native GUI queries and operations also enforce enabled-manager settings in Rust; execution rechecks the saved catalog identity and options before launching a manager.

Flatpak search uses the local default architecture to construct candidate references; installation requires the selected remote to confirm the exact application ID, architecture and branch. Existing installations from another remote or a different Homebrew tap are never replaced implicitly. An empty cache-only DNF update query is treated as unknown, not as evidence that everything is current.

Exact Windows package identity comparison is case-insensitive and includes manager, source and scope; differently scoped installs are not merged. Import excludes ambiguous rows and retains selection across pages. Related catalog entries are classified as exact, different scope/source, matching OS identifier, or name-only. Name and identifier hints never authorize a source switch. Existing duplicate tracking entries must be resolved before native mutation.

The shared identity schema contains anchored package/remote/variant patterns, source and scope lists, case policy and reserved package IDs. The same fixtures are consumed by Rust and TypeScript. New reviewed adapters add a contract entry and a compiled planner registration, not new manager-specific branches in the common identity validator. Store operations use WinGet's documented source, scope, exact ID and authentication options (https://learn.microsoft.com/en-us/windows/package-manager/winget/install and https://learn.microsoft.com/en-us/windows/package-manager/winget/uninstall). Initial install requires exact catalog identity confirmation, including the case-sensitive ID used by WinGet. Unknown versions, unsupported native account prompts or scopes remain blocked or reconciliation-required.

### Output parsing and regression boundaries

WinGet English and Russian table headings are recognized without changing machine locale. Rows with ambiguous display widths, truncated IDs, conflicting sources, or unknown installed versions are treated as incomplete, never as proof of absence. Chocolatey malformed update rows also propagate incomplete inventory. The query regression suite exercises injected command runners (no real package mutations), both WinGet scopes, cancellation/error propagation, and every advertised compiled query planner. Other WinGet locales may still require explicit support; actual package-manager and OS smoke tests are required before release.

Disabling a manager or restoring settings that disable it cancels its in-flight GUI read-only queries after the settings write succeeds; other enabled managers are unaffected. Already-running native mutation commands are deliberately not terminated midway. The operation-plan fixture suite compares every trackable manager/scope and operation against the advertised capability matrix, including unsupported combinations.

Tracking-only source switching now requires positive OS identity evidence: a unique Windows uninstall registry key matching the WinGet ID or a unique Debian package identifier matching APT, a complete fresh native inventory, and equal detected versions. Other native managers do not expose enough correlation data and cannot be selected for migration; a manual add/remove-tracking workflow is available without changing installed software. Confirmation is invalidated by changes to the source's ownership, execution or release preferences. Native mutations require complete inventory rather than an apparently matching row from partial output.

AUR inventory uses `pacman -Qm` only when an already-installed yay or paru helper is enabled. Its source is explicitly `foreign`, not `aur`: foreign packages may originate outside AUR. `-Qua` update hints are intersected with unique locally installed foreign identities; missing helper results never prove up-to-date status, and an empty local foreign inventory does not call the helper. See [yay manual](https://jguer.github.io/yay/man.html) and [paru documentation](https://github.com/Morganamilo/paru). AUR search remains separate from installed ownership. No unattended PKGBUILD execution or elevation is supported.

Direct-to-native source switching also checks the Windows uninstall registry hive against the selected user/machine scope. Debian migration uses Debian installation evidence only; RPM detection is not a fallback for APT ownership.

Native and direct applications share the same favorites, categories, tags, operation history and per-app check/notification settings. Native packages do not offer installer pre-download. A saved pin or skip policy also protects initial installation after restore: if an exact allowed version cannot be selected, resolve the policy explicitly before installing.

A manual or scheduled library-wide refresh reuses one installed and one update inventory per enabled manager within that sweep. It does not retain those snapshots for later mutation or later sweeps. Exact targeted queries remain available for managers that support them. Native mutation cannot overlap a library-wide refresh.

Native action controls distinguish a matching inventory row from a complete inventory. Partial results may inform tracking, but installation, upgrade and removal require complete fresh observations (upgrade also needs a complete offer). WinGet can refine a partial full inventory with a targeted exact query. The operation confirmation displays the manager, source, scope, package and variant; an unobservable process exit requires reconciliation rather than an automatic retry.

APT and Homebrew search rows lacking an architecture or a tap are resolved on explicit request, using native package metadata rather than guessing. The resulting exact identities are displayed before the user adds tracking; unsupported, conflicting or missing metadata cannot be added through resolution. Homebrew initial installation independently verifies the selected tap again. The same read-only resolver is available through `manager-resolve MANAGER SOURCE ID` in the CLI.
