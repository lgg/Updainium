# External integration API v1

The Windows distribution includes the native console companion **updainium-cli.exe** beside Updainium.exe. Call it by absolute path (e.g. from Flow Launcher) or add its folder to PATH. For a portable copy, keep both executables and the bundled portable marker file (updainium.portable) together. No administrator access, HTTP server or daemon is needed for catalog queries. This fork currently publishes only Windows x64 Portable. For local macOS/Linux source builds, keep the target-specific CLI executable and set UPDAINIUM_GUI to the actual GUI executable if it is not adjacent. The GUI remains the installer and update manager; the CLI also supports explicit native live checks.

## CLI
```powershell
.\updainium-cli.exe --version
.\updainium-cli.exe capabilities --json
.\updainium-cli.exe list --json
.\updainium-cli.exe updates --json
.\updainium-cli.exe status --json
.\updainium-cli.exe history --json
.\updainium-cli.exe history --id <catalog-id> --json
.\updainium-cli.exe check --id <catalog-id> --json
.\updainium-cli.exe check --favorites --json
.\updainium-cli.exe check --all --json
.\updainium-cli.exe update --id <catalog-id>
.\updainium-cli.exe install-tracked --id <catalog-id>
.\updainium-cli.exe uninstall --id <catalog-id>
.\updainium-cli.exe repair --id <catalog-id>
.\updainium-cli.exe rollback --id <catalog-id>
.\updainium-cli.exe open-folder --id <catalog-id>
.\updainium-cli.exe release-history --id <catalog-id>
.\updainium-cli.exe release-review --id <catalog-id> --tag "v1.2.3"
.\updainium-cli.exe pin --id <catalog-id> --version "v1.2.3"
.\updainium-cli.exe unpin --id <catalog-id>
.\updainium-cli.exe skip --id <catalog-id> --version "v2.0.0"
.\updainium-cli.exe unskip --id <catalog-id> --version "v2.0.0"
.\updainium-cli.exe open
.\updainium-cli.exe library
.\updainium-cli.exe add https://github.com/webtorrent/webtorrent-desktop
.\updainium-cli.exe search "Web Torrent"
.\updainium-cli.exe refresh --all
.\updainium-cli.exe review --id <catalog-id>
.\updainium-cli.exe launch --id <catalog-id>
.\updainium-cli.exe remove --id <catalog-id>
.\updainium-cli.exe settings
.\updainium-cli.exe protocol-status --json
.\updainium-cli.exe register-protocol
```

install is an alias for add: it opens the form, never installs unattended. `install-tracked` requests installation of an existing catalog entry only after a fresh absence check and explicit confirmation. `uninstall` requests removal of the installed application, keeping its catalog entry; `repair` reviews a managed portable installation at its exact supported version. These actions use the existing GUI lifecycle, reject tracking-only and delegated routes, and do not silently substitute update or remove. Native packages support install-tracked and uninstall where the manager permits them. review --all opens the updates view, not Update All. launch and remove show a confirmation in the GUI; remove removes the catalog entry only. IDs are stable catalog IDs, not repository names or installed package IDs. Unknown IDs and invalid inputs do not mutate anything.

Exit codes: 5 = partial live check or incomplete native-manager query; 6 = catalog writer busy (no changes made by this check); 0 = success (interactive requests were accepted into the GUI queue, not necessarily completed); 2 = invalid arguments; 3 = dispatch/registration failure; 4 = unreadable, corrupt or incompatible local catalog. Interactive commands print a JSON delivery receipt with `operationCompleted: false`: `accepted` (0), `rejected` (6), `timeout` or `dispatched-unconfirmed` (5). A custom `UPDAINIUM_GUI` override cannot confirm delivery; it reports `dispatched-unconfirmed`. The receipt has an eight-second claim lifetime; an unclaimed expired request is rejected rather than delivered later. A timeout is not proof of rejection because the GUI may already have claimed the request; inspect the GUI before retrying. Diagnostics go to stderr. Read-only verbs output JSON only, even when no catalog exists. capabilities returns apiVersion and supported verbs.

Set UPDAINIUM_GUI to an absolute executable path if the GUI is not adjacent to the CLI. This direct launch works even when no URI handler is registered. On Windows, register-protocol is an explicit per-user registration/repair command; it refuses existing unrelated or machine-wide associations. Installer-created associations are recognized when pointing to the same executable. On macOS/Linux registration is managed by the platform installer.

## Deep links

Canonical form: updainium://action/<verb> with URL-encoded query values.
```text
updainium://action/open
updainium://action/library
updainium://action/add
updainium://action/add?url=https%3A%2F%2Fgithub.com%2Fwebtorrent%2Fwebtorrent-desktop
updainium://action/search?q=Web%20Torrent
updainium://action/refresh
updainium://action/review?id=CATALOG_ID
updainium://action/launch?id=CATALOG_ID
updainium://action/remove?id=CATALOG_ID
updainium://action/update?id=CATALOG_ID
updainium://action/install-tracked?id=CATALOG_ID
updainium://action/uninstall?id=CATALOG_ID
updainium://action/repair?id=CATALOG_ID
updainium://action/rollback?id=CATALOG_ID
updainium://action/open-folder?id=CATALOG_ID
updainium://action/release-history?id=CATALOG_ID
updainium://action/release-review?json=%7B%22id%22%3A%22CATALOG_ID%22%2C%22tag%22%3A%22v1.2.3%22%7D
updainium://action/settings
```

Legacy host/path forms such as updainium://open/add?url=... and app/apps JSON payloads remain accepted. app imports one object; apps imports an array. Each object must provide a repository URL. Import is confirmed, adds tracking entries only and ignores untrusted execution fields, paths and secrets. Other URLs must be HTTPS repository URLs without credentials, queries or fragments. Duplicate or unknown query fields, invalid IDs, malformed encoding and oversized inputs are rejected.

The application queues valid external commands in the single running process until the library is ready; delivery is FIFO within each of two lanes with explicit acknowledgement. Queue review/control requests have a bounded priority lane so a paused batch can be resumed or cancelled even if ordinary requests are waiting for it. Repeated intentional commands have distinct delivery IDs. Queue capacity is 128 requests and 8 MiB of payloads, with eight request slots reserved for queue controls. Queue persists across UI navigation/reload, not process termination. Interactive commands may wait for an in-progress operation or dialog. A rejected or cancelled request is consumed; no automatic installation or uninstallation occurs.

## Read-only JSON
```json
{
  "apiVersion": 1,
  "state": "ready",
  "total": 1,
  "unknown": 0,
  "updateCount": 1,
  "apps": [
    {
      "id": "catalog-id",
      "name": "webtorrent-desktop",
      "sourceUrl": "https://github.com/webtorrent/webtorrent-desktop",
      "installedVersion": "v0.23.0",
      "latestVersion": "v0.24.0",
      "updateState": "update-available",
      "portable": true,
      "lastCheckedAt": 1796803200000,
      "stale": false
    }
  ]
}
```

list returns all valid entries in stable case-insensitive name/ID order. updates returns confirmed update-available entries only; status returns counts with an empty apps array. state is ready, partial, missing or error. Unknown/stale items are not represented as up-to-date. Cached version checks expire after 24 hours; lastCheckedAt is Unix milliseconds or null. updateState is unknown, not-installed, up-to-date or update-available. installedVersion/latestVersion may be null. sourceUrl is optional; only simple repository URLs on recognized public hosting domains are exposed; sources with private provider or private catalog provenance have no source URL in this projection. Native entries include a structured packageIdentity instead of a repository URL. Private repository URLs are omitted. No asset URLs, secrets, launch arguments, environment variables or filesystem paths are returned.

The CLI reads the existing settings.json, written atomically by the GUI. There is no competing catalog database, network call or GUI launch for read-only catalog commands (list, updates, status, capabilities). Explicit native-manager queries can contact that manager’s configured repositories, but do not install or remove packages. Default Windows location is %APPDATA%\com.livrasand.updainium. A portable ZIP includes updainium.portable and the CLI automatically reads its adjacent app-data\settings.json, even before the first GUI launch. For a custom data directory or a separately located CLI set UPDAINIUM_CONFIG_DIR to the absolute directory holding settings.json. Installed and portable copies share the single-instance application identity; close the other copy before dispatching interactive commands to a portable library. Missing/corrupt data is not repaired or overwritten by a query. Duplicate catalog IDs are rejected rather than projected as distinct applications. A config override is only a read-only snapshot; it cannot authorize native live queries. History returns up to 200 existing GUI operation records, newest first, optionally filtered by stable catalog ID (including removed applications). It preserves reconciliation-required outcomes, omits source references, arbitrary errors and local paths, and returns partial for invalid records. No operation is executed by history.

## Windows smoke test

1. Build the Windows x64 portable ZIP. Verify the GUI and CLI are both present; run capabilities --json with the GUI closed.
2. Run list/status with no catalog, then add a repository through the CLI; confirm the normal Add form opens and allows selecting Portable ZIP and a custom folder.
3. Refresh, install manually in the GUI, check list and updates, then close the GUI and repeat read-only queries. Confirm no window opens.
4. While the GUI is open, minimized and hidden in the tray, send two distinct search/review commands. Confirm one window is restored and commands are processed once in order.
5. Try invalid IDs, malformed percent encoding, duplicate query keys and launch/remove. Confirm invalid requests do not mutate the catalog and actions require confirmation.
6. On an unregistered portable copy, use direct CLI invocation. Inspect protocol-status; register-protocol only if desired. Verify a conflicting handler is left unchanged.
7. Test a portable update/rollback using the existing UI. Run the Windows integration suite and native/JS unit tests.

The Windows producer workflow uses `scripts/package-windows-portable.ps1` with a dedicated Tauri portable configuration. Publication reuses the previously verified ZIP without building again. CI verifies the compiled CLI and the exact ZIP contents, including a read-only query from the extracted portable distribution. Build paths explicitly use the Rust target triple; missing artifacts are errors.

Portable ZIPs now include a JSON `updainium.portable` marker containing the build repository URL. The GUI can track its own running portable installation with its compiled version; the CLI sees that entry as a normal tracked application. For eligible verified releases, review self-update in the GUI and restart; the external helper waits for the original process to exit before replacement. Otherwise use the manual download-only route, quit completely before replacing files and keep `app-data`. The old marker containing only `1` still identifies the CLI's portable data directory, but does not identify a repository for self-tracking.

## Native manager discovery

`updainium-cli managers --json` lists the known native manager identities and reports whether a candidate executable is present on the current platform. It checks absolute PATH entries and known macOS/Linux prefixes without launching a manager, refreshing a package catalog, installing anything, or opening the GUI. A discovered executable is not proof of a usable installation or supported operations (for example, Microsoft Store shares WinGet's executable). This command does not enable any integration.

Explicit read-only queries: `manager-version MANAGER`, `manager-installed MANAGER`, and `manager-search MANAGER QUERY`. Manager discovery reports which query types are implemented for the executable. Settings contains the same on-demand query interface. Search may contact a configured native source (Chocolatey); installed listing does not refresh catalogs. Output is bounded, commands use structured arguments and a 30-second deadline, and unsupported query types return errors. No manager is enabled for updates or treated as a catalog source solely because it is discovered.

## Native manager queries

```sh
updainium-cli managers --json
updainium-cli manager-version winget
updainium-cli manager-installed winget
updainium-cli manager-updates winget
updainium-cli manager-search winget curl
```

Discovery reports platform support, executable availability, query capabilities and local enabled status. Explicit CLI queries do not enable a GUI integration or schedule background work. Query results include exact manager, package ID, source, scope, optional variant and tracking channel where detected; a truncated inventory cannot prove that a package is absent. Single-manager queries preserve their JSON result, including truncation and partial rows, and exit 5 when truncated, 0 when complete or 4 on query failure. See [native managers](native-managers.md). No CLI command executes an installation or removal directly.

### Native tracking and operation review

`native-track '{"manager":"winget","id":"Vendor.App","source":"winget","scope":"user"}'` opens a confirmed tracking import. Existing identical entries are selected without duplication. `native-install --id ID`, `native-update --id ID`, and `native-uninstall --id ID` refresh the selected tracked package and open the ordinary GUI confirmation for that exact supported operation. An unavailable, disabled, ambiguous, pinned or stale operation is rejected. CLI success means queue acceptance only; there is no unattended native mutation. Deep links use the same verb and a URL-encoded `json` or `id` argument.

All explicit native CLI queries now honor the same persisted local opt-in as GUI queries. `managers` remains a local executable discovery query and does not run disabled managers. Disabled native integrations return an error before executing any subprocess.

The `manager-resolve MANAGER SOURCE ID` command resolves incomplete search results on demand for supported enabled managers. Examples: `manager-resolve apt apt curl` and `manager-resolve homebrew formula git`. It returns exact architecture-qualified APT or tap-qualified Homebrew identities without changing the catalog or installing packages.

## Live headless native checks and automation

`check` is separate from cached `updates`: it selects catalog IDs (or favorites/all), queries explicitly enabled native managers through the existing adapters, validates exact installed/package-source identity, honors pin/skip, and persists the resulting observation in the same catalog. It never installs or launches the GUI. Built-in repository-release entries with supported native selection rules are checked through the shared native provider pipeline; custom providers and unsupported regex/extraction configurations remain explicitly unsupported/unknown and require GUI refresh. Incomplete native inventory is unknown, not up-to-date. It returns partial (exit 5) for any such entry. The current headless check requires a closed GUI; both processes hold an exclusive OS-released catalog writer lease, and cached reads remain available. A config override cannot grant live execution permission.

`update`, `rollback` and `open-folder` dispatch to the library, revalidate the tracked identity and use the normal review and confirmation flow. Folder/rollback are currently limited to supported managed portable installations on Windows, Linux and macOS; update also supports eligible native packages. These verbs do not grant background execution permission.

The fork permits unattended same-major managed updates only with explicit global and device-local per-app authorization, a published and verified SHA-256, appropriate signature state, and an unchanged, non-running managed installation. Weekly internal jobs can opt into this permission, persist the claimed slot before execution and record completion or review/interruption. They operate while the library is running (including its tray window), not as a separate daemon. They and automatic-install consent are excluded from portable backup/sync. Optional native OS scheduling and built-in direct-repository headless checks are implemented as described below; platform acceptance is still required.

### Optional native scheduler

The GUI's update settings can register a single least-privilege user-session trigger on Windows Task Scheduler, macOS launchd or Linux systemd user timers, when the native backend and a stable installed CLI are available. It invokes only `automation-tick --json`; the device-local authorization journal binds the exact CLI, cache and catalog. Disable removes only a matching owned native registration, not other user jobs. No scheduler is created by import, backup, startup or CLI invocation alone. The closed-GUI runner claims a weekly slot before checking and uses the existing checksum/signature and managed transaction gates for an authorized same-major installation. Unsupported policies, changed identities, running apps and uncertain results remain review-required; no forced close or GUI launch. With the GUI open the catalog writer prevents concurrent headless work; the current GUI library scheduler handles weekly jobs. Native registration and lifecycle still require platform acceptance.

### Local inventory observations

`updainium-cli local-inventory --json` returns the separate device-local observation collection (schema API version 1), including stable local ID, name (null when path- or credential-shaped evidence is withheld), adapter, detected and user-assigned classification, and observation timestamp. All entries report installed state unknown and read-only; no path, native identifier, source URL or execution binding is exposed. These observations are not targets in the interactive tracked-source API. Entries also include `stale` (true for observations at least seven days old or dated in the future). The cached `list` and `status` responses include an additive `localInventory` section with `state`, `observationCount` and `staleCount`; `list` additionally includes the same redacted entries. Counts refer to observations, not unique installed applications. Tracked `total`, `unknown`, `updateCount`, `apps` and the `updates` response retain their existing meaning. Invalid inventory data yields a partial list/status response with an inventory error state and null inventory counts, not a misleading zero. All sections come from the same settings snapshot.

Tracked-app JSON adds optional `installationOrigin`, `updateAuthority` and `lifecycleAllowed` fields. The latter is a classification restriction only, not a statement that all other action requirements are satisfied. Native actions, managed lifecycle and unattended installation recheck this policy against the current catalog. Cached release installer opening checks the saved source binding; older unbound non-content-addressed cache entries retain the explicit manual opener contract.

### Exact release review

`release-history --id ID` opens the tracked source's paginated history. `release-review --id ID --tag TAG` opens the exact published tag using the provider's by-tag endpoint (no full history scan). Tags are opaque case-sensitive identities, including valid slash and Unicode tags. The GUI verifies the exact returned tag, rejects drafts, displays only compatible validated assets and requires the ordinary historical-install confirmation. The command carries neither a download URL nor an installation authorization. Unsupported providers, native packages, delegated sources and unknown IDs cannot initiate an install through this command. CLI success means dispatch, not successful lookup or installation.

### Version policy requests

`pin`, `unpin`, `skip`, and `unskip` require GUI confirmation and revalidate the tracked source and existing policy before saving. Version strings are exact, opaque identities (a provider tag or native package version). No downloads or installations are authorized by these commands. The canonical link is `updainium://action/version-policy?json=...` with a percent-encoded JSON object such as `{"id":"CATALOG_ID","operation":"skip","version":"v2.0.0"}`; omit version for unpin. Legacy single-version skip matching is preserved until the exact legacy value is removed. Existing catalog membership and other preferences are preserved.

### Update queue review

`queue-review` or `updainium://action/queue-review` opens the update queue in the GUI (or eligible updates when idle). The user can pause between items, resume, skip a pending item or cancel remaining work. A pause never suspends a running native installer, and cancellation never pretends that an already-entered native transaction was stopped. `queue-pause`, `queue-resume`, `queue-cancel` and `queue-skip --id ID` ask for explicit GUI confirmation on the active batch. Equivalent URIs are `updainium://action/queue-pause`, `updainium://action/queue-resume`, `updainium://action/queue-cancel` and `updainium://action/queue-skip?id=ID`. The active manager and pending state are rechecked after confirmation; idle or changed queues do not execute the request. There is no remote force-cancel, unattended batch start or persistent external queue mutation. Control requests bypass blocked ordinary requests while preserving FIFO within both lanes. An already-dispatched interactive confirmation is not interrupted; the same active batch and action eligibility are checked again after confirmation.

Historical installation now revalidates the exact provider tag and asset URL/name/published checksum in the native backend using the tracked repository, rather than accepting a historical flag as provenance. The proof is process-local, short-lived, and bound to the exact source configuration. Only supported built-in provider endpoints can authorize historical installation; custom provider results without independently verifiable metadata may still be inspected but cannot authorize a native historical mutation. Rate limits or unavailable metadata defer the operation rather than trusting a stale external argument.

`migration-review --id ID` (`updainium://action/migration-review?id=ID`) opens the existing direct-to-native package-manager migration card for an eligible tracked installation. The external request does not choose a manager/package, change authority or install anything. The user must select the exact native package and confirm the existing installed-version and identity review.

Capability discovery reports `portableFormats` as the supported managed lifecycle formats for the running OS; this is a format-level capability, not a promise that an arbitrary artifact, directory or architecture is eligible. The CLI companion used for optional OS scheduling must be installed beside the stable GUI executable. A separately extracted CLI with `UPDAINIUM_GUI` supports interactive dispatch, but is not sufficient for registering that scheduler; temporary AppImage mounts are not registered.

Closed-GUI built-in release checks support the two shared built-in numeric/SemVer extraction templates for tag or asset filenames in the bounded ASCII subset. Exact release identities remain distinct from extracted comparison versions. Installed normalization is used only for the exact tag/pattern/source binding; missing asset-derived evidence stays unknown. Arbitrary custom regex, tag filters and custom providers still require GUI checks; no automatic installation is authorized by extraction. The GUI continues using its original RE2JS engine for these rules.

Public version projections share a bounded allowlist across cached list/status, live checks and operation history. Native version strings retain epochs, revisions and Homebrew comma-separated build identities without generic SemVer conversion. Unsupported or sensitive/path-like values are withheld rather than truncated, and redacted installed evidence cannot become a confirmed absence. An ignored update is not offered by a live check. Duplicate operation history IDs are excluded instead of returning an arbitrary occurrence.

Headless direct-release checks retain bounded exact local installed and release identities even when ordering is unknown or the public CLI cannot display the text. Public projection remains independently redacted; a withheld value never establishes absence. An interrupted automatic install pauses subsequent automatic transfers until verified completion of the exact claim or renewed local per-app authorization.

### Local external adapter extension protocol

Explicitly approved, enabled ext-* native adapters support the same manual read-only manager-version, manager-installed, manager-search and manager-updates CLI routes (device catalog only). The managers JSON discovery marks them external and does not publish executable paths or fingerprints. They are never automatically executed or granted catalog tracking/mutation authority. The shared manual runner covers fingerprint validation and process execution with one 30-second budget; the GUI additionally supports request-scoped cancellation. Their local approval and manual GUI review are documented in [native managers](native-managers.md).

Local inventory responses also include `distinctGroupCount`, the number of exact scope/product/directory observation groups plus separate ungroupable observations. It is not a verified installation count. The library uses the same conservative grouping, with raw observation counts separately labeled; tracked application totals remain unchanged. A stored timestamp in the future after clock rollback remains visible as stale instead of invalidating the collection.

Cached `list`/`updates`/`status` and headless checks use a shared exact package/repository identity key. Ambiguous duplicate or malformed bindings are unknown rather than actionable, including when a second malformed record claims the same package. Disabled native integrations cannot report lifecycle permission. `capabilities.liveCheck` names the command and supported scopes; `automationTick` is explicitly scheduler-only. `check` reports a specific bounded selection error; local inventory errors have a JSON envelope. Windows direct CLI dispatch also rejects hard-link aliases of itself.


### Multi-manager search and exact package observation

`manager-search-many MANAGER[,MANAGER...] QUERY [--json]` queries up to 28 distinct known manager IDs, with at most three built-in queries at once and serialized external adapter calls. Results preserve input order, include each manager's result or error, and retain truncation evidence. Exit 5 indicates incomplete results. The legacy name `package-search-many` is an alias.

`manager-check-update MANAGER SOURCE SCOPE ID [--variant VARIANT] [--repository REPO] [--json]` checks an exact identity without adding or updating catalog entries, with the same device consent and observation rules as existing queries. Flatpak requires the contract variant (architecture/branch); the optional repository is specific to DNF. External adapters must be explicitly approved and enabled; their inventory and check-update evidence is revalidated. States are available, current, not-installed or unknown; exit 5 indicates unknown evidence. Neither command installs, changes policy, opens the GUI or accepts a catalog override as device consent. The legacy name `package-update` is an alias. The response follows the current API evidence contract rather than copying the old experimental JSON shape.
