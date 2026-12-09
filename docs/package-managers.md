# Package manager integration (v1.9 development)

Contract v1. Discovery checks executable availability without running a manager. Explicit device-local enablement is required for inventory, manager-version queries, searches, update checks and operations. No manager is installed automatically; enabling one does not authorize mutations. Backups exclude device-local permissions and recovery journals.

## Implemented capability surface

| Manager | Inventory | Search | Update query | Native mutation plans |
| --- | --- | --- | --- | --- |
| WinGet | Export; on-demand scope verification | Structured client | Structured client | Exact source and verified scope |
| Microsoft Store | Export + structured identity | Structured client | Structured client | Exact product, verified user scope; native account requirements |
| Scoop | Export | Bucket search | Native status | Exact bucket and scope; existing administrator authorization for global operations |
| Chocolatey | Local list | Public community catalog | Native outdated | Exact community install into local identity; local upgrade/removal |
| Homebrew | Formula/cask JSON | Formula/cask catalog | Native outdated | Exact tap and type |
| Flatpak | Installed refs | Remote refs | Native update listing | Explicit user/system scope and exact origin; native authorization |
| Snap | Installed list | Store search | Native refresh listing | Exact system identity/channel |
| APT | dpkg database | Cached candidates | Debian version comparison | Exact install/update; guarded removal |
| DNF | RPM database | Repository query | Native update query | Exact repository install/upgrade; dependency-checked RPM removal |
| Pacman | Local database | Cached sync database | Native update query | Guarded exact removal; no partial upgrades |
| AUR helper | Foreign Pacman records (unverified origin) | Helper query | Informational exact catalog comparison | Reviewed manual command; no automatic build execution |
| MacPorts | Active installed ports | Native search | Native outdated | Exact active port; existing authorization only |

These are code-level capabilities, not claims of successful native-platform verification. WinGet structured queries use locally installed PowerShell 7 and Microsoft.WinGet.Client; no automatic installation. Exact native scope-filtered list probes establish user/machine ownership independently of export JSON, which often omits scope. A missing dependency or ambiguous output fails closed. Inventory omissions do not establish absence. Search results do not prove installed ownership; Chocolatey community results can be imported into a local record only with explicit confirmation; search never establishes installed ownership, and AUR results do not prove provenance of locally installed foreign packages.

## Operations and identity

The selected-source search runs at most three manager queries concurrently per request, preserves selected order, propagates cancellation to each worker and returns separate errors and paged results. No disabled manager is queried. Native actions require a reviewed plan, then revalidate executable, identity, installed state and candidate. Exact supported installer options are passed as separate arguments. WinGet architecture/version can be portable preferences, but a custom install location stays on the device. Unknown scope or provenance blocks unsafe operations. Pins block version-changing mutations until removed. For APT, DNF, Chocolatey and WinGet, a newer exact candidate can proceed when it is not skipped. Other adapters conservatively block mutations if a skip cannot be respected safely.

A device-local `native-package-pending.json` interlock is flushed before starting a mutating process and survives restart. A failed or ambiguous result requires reconciliation or explicit acknowledgment that the process has stopped; acknowledgment is not proof of success. Damaged journals fail closed. Native exit codes alone are insufficient to establish completion. The observed installed version must match the reviewed candidate (MacPorts compares its version/revision base). Unknown candidates or mismatched results require reconciliation. Flatpak updates additionally bind the exact remote commit and Snap updates bind the exact store revision; both are revalidated before execution and checked afterward. Native authorization or unavailable pinned revisions may prevent execution. Direct and native mutations share an exclusive backend gate; the native recovery journal also blocks direct mutations. External installers persist an unresolved launch intent before opening, and ambiguous launch failures retain that intent.

Import previews exact and possible matches. Uncertain cross-source matches require review; they are not merged automatically. A verified direct Linux dpkg or RPM record can be switched to its native tracking identity without modifying its installation or application data. The backend verifies ownership before preview and again before committing the change; ambiguous records cannot be switched. RPM inventory omits ambiguous multi-version identities without hiding unrelated packages. An unknown WinGet/Store scope can be refined after independent native scope verification and explicit confirmation. Generic RPM and repository-specific records can be switched only if installed origin and version agree. These tracking-only migrations preserve native version policies and library identity, do not reinstall or modify data, and reject conflicting tracked slots. Switching installed managers or different repositories without verified compatibility remains unsupported.

## CLI

- `updainium-cli managers --json`: local discovery and enablement
- `updainium-cli manager-version MANAGER --json`: explicit local version query
- `updainium-cli package-search-many MANAGER[,MANAGER...] QUERY --json`: selected-source search
- `updainium-cli package-update MANAGER SOURCE SCOPE ID --json`: read-only update check
- `updainium-cli package-install --id ID`, `package-upgrade --id ID`, `package-uninstall --id ID`: forward a request to the app for review and confirmation; do not directly execute a mutation

## Trusted external adapters

The v1 contract accepts explicitly approved native executables for read-only queries. Select a local JSON manifest, review the canonical executable and manifest fingerprint, approve it, then enable the adapter. No shell scripts, automatic execution on registration, or externally supplied mutation plans are supported. The binary runs with the user's permissions; this is a trust mechanism, not an operating-system sandbox. Do not approve untrusted software. Executable changes require removal of the approval and renewed review. Trust and enablement are device-local and not portable backup data.

Example manifest (adjust the platform and absolute path):

```json
{
  "contractVersion": 1,
  "id": "ext-example",
  "name": "Example inventory",
  "platform": "linux",
  "executable": "/opt/example/bin/adapter",
  "inventory": true,
  "search": true,
  "updateCheck": true
}
```

The application passes separate arguments: `--updainium-contract 1 version`, `inventory`, `search TERM`, or `check-update SOURCE SCOPE ID`. Every successful response is UTF-8 JSON with `contractVersion: 1`. Version responses contain `version`; inventory and search responses contain `items` of `{identity:{manager,source,scope,id},version}` with the approved manager ID. Update responses contain the exact `identity`, `installedVersion`, `state` (available/current/unknown), and optional `candidateVersion`. The app rejects mismatched identities and versions. Inventory and search have limits of 20,000 and 500 items respectively. Nonzero exits, invalid output and timeouts are errors. Cancellation stops the directly launched query process; do not spawn detached children.

Native smoke tests and complete build verification remain outstanding. DNF upgrades require an exact NEVRA and unique enabled repository; core and ambiguous install-only system packages are not exposed. New RPM installs require a selected repository and exact NEVRA; subsequent checks verify native DNF history ownership against the RPM database. Generic rpmdb and repository-specific records for the same installed slot block mutations until reviewed. Removal uses RPM's native dependency checks, without forced removal or dependency cascading. Chocolatey new installs pin the exact community version and confirm local database ownership after execution. Upgrades use its configured sources and pin the exact reviewed version; community catalog results are not treated as installed-source provenance. Bulk and package-manager-self commands are rejected. MacPorts rejects pseudo-port selectors and ambiguous/inactive-only identities; removal never purges inactive versions. Root-owned MacPorts installations use only a protected executable with existing noninteractive administrator authorization; other installations run with the current user's permissions. No password collection or automatic authorization changes. Microsoft Store operations require a verified user-scope identity and explicit review; unknown or machine scope remains read-only. Source agreements and account requirements are not automatically accepted. AUR uses an already-installed helper for catalog queries and imports foreign Pacman records under a separate `foreign` source, never as verified AUR installations. Its native version comparison is informational because provenance remains unverified. An explicit review exposes a literal helper command with interactive review flags for the user to copy into their terminal. Updainium never launches the build, elevates privileges, reports simulated completion, or performs a partial Arch upgrade. The bulk release-update flow is distinct from individually confirmed native plans.
