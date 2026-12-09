# Package manager integration (v1.9 development)

Contract v1. Discovery checks executable availability without running a manager. Explicit device-local enablement is required for inventory, manager-version queries, searches, update checks and operations. No manager is installed automatically; enabling one does not authorize mutations. Backups exclude device-local permissions and recovery journals.

## Implemented capability surface

| Manager | Inventory | Search | Update query | Native mutation plans |
| --- | --- | --- | --- | --- |
| WinGet | Export | Structured client | Structured client | Exact source and known scope |
| Microsoft Store | Export | Structured client | Structured client | Not exposed |
| Scoop | Export | Bucket search | Native status | Exact local bucket and scope |
| Chocolatey | Local list | Public community catalog | Native outdated | Not exposed |
| Homebrew | Formula/cask JSON | Formula/cask catalog | Native outdated | Exact tap and type |
| Flatpak | Installed refs | Remote refs | Native update listing | User scope, exact origin |
| Snap | Installed list | Store search | Native refresh listing | Exact system identity/channel |
| APT | dpkg database | Cached candidates | Debian version comparison | Not exposed |
| DNF | RPM database | Repository query | Native update query | Not exposed |
| Pacman | Local database | Cached sync database | Native update query | Not exposed |
| AUR helper | Not exposed | Helper query | Not exposed | Not exposed |
| MacPorts | Installed list | Native search | Native outdated | Not exposed |

These are code-level capabilities, not claims of successful native-platform verification. WinGet structured queries require a locally installed Microsoft.WinGet.Client module. A missing dependency or ambiguous output fails closed. Inventory omissions do not establish absence. Search results do not prove installed ownership; Chocolatey community results are distinct from local records, and AUR results do not prove provenance of locally installed foreign packages.

## Operations and identity

The selected-source search is bounded and cancellable, with separate errors and paged results. Native actions require a reviewed plan, then revalidate executable, identity, installed state and candidate. Exact supported installer options are passed as separate arguments. WinGet architecture/version can be portable preferences, but a custom install location stays on the device. Unknown scope or provenance blocks unsafe operations. Native pin/skip policies currently conservatively block installation or updates until resolved, rather than silently overriding the policy.

A device-local `native-package-pending.json` interlock is flushed before starting a mutating process and survives restart. A failed or ambiguous result requires reconciliation or explicit acknowledgment that the process has stopped; acknowledgment is not proof of success. Damaged journals fail closed. Native exit codes alone are insufficient to establish completion.

Import previews exact and possible matches. Uncertain cross-source matches require review; they are not merged automatically. A verified direct Linux dpkg record can be switched to APT tracking without modifying its installation or application data. Broader native source switching remains unsupported.

## CLI

- `updainium-cli managers --json`: local discovery and enablement
- `updainium-cli manager-version MANAGER --json`: explicit local version query
- `updainium-cli package-search-many MANAGER[,MANAGER...] QUERY --json`: selected-source search
- `updainium-cli package-update MANAGER SOURCE SCOPE ID --json`: read-only update check
- `updainium-cli package-install --id ID`, `package-upgrade --id ID`, `package-uninstall --id ID`: forward a request to the app for review and confirmation; do not directly execute a mutation

The adapter registry is centralized and versioned, but runtime registration of external adapters still needs a reviewed trust/permission design. Native smoke tests and complete build verification remain outstanding.
