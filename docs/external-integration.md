# External integration API v1

The Windows distribution includes the native console companion **updainium-cli.exe** beside Updainium.exe. Call it by absolute path (e.g. from Flow Launcher) or add its folder to PATH. For a portable copy, keep both executables and the bundled portable marker file (updainium.portable) together. No administrator access, HTTP server or daemon is needed for catalog queries. macOS and Linux release packaging also produces a target-specific CLI ZIP; extract the executable, keep it executable, and set UPDAINIUM_GUI to the actual installed GUI executable for interactive commands if it is not adjacent. The GUI remains the sole installer and update manager.

## CLI
```powershell
.\updainium-cli.exe --version
.\updainium-cli.exe capabilities --json
.\updainium-cli.exe list --json
.\updainium-cli.exe updates --json
.\updainium-cli.exe status --json
.\updainium-cli.exe history --json
.\updainium-cli.exe history --id <catalog-id> --json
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

install is an alias for add: it opens the form, never installs unattended. review --all opens the updates view, not Update All. launch and remove show a confirmation in the GUI; remove removes the catalog entry only. IDs are stable catalog IDs, not repository names or installed package IDs. Unknown IDs and invalid inputs do not mutate anything.

Exit codes: 0 = success (interactive requests were handed to the OS, not necessarily completed in the GUI); 2 = invalid arguments; 3 = dispatch/registration failure; 4 = unreadable, corrupt or incompatible local catalog. Diagnostics go to stderr. Read-only verbs output JSON only, even when no catalog exists. capabilities returns apiVersion and supported verbs.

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
updainium://action/settings
```

Legacy host/path forms such as updainium://open/add?url=... and app/apps JSON payloads remain accepted. app imports one object; apps imports an array. Each object must provide a repository URL. Import is confirmed, adds tracking entries only and ignores untrusted execution fields, paths and secrets. Other URLs must be HTTPS repository URLs without credentials, queries or fragments. Duplicate or unknown query fields, invalid IDs, malformed encoding and oversized inputs are rejected.

The application queues valid external commands in the single running process until the library is ready; delivery is FIFO with explicit acknowledgement. Repeated intentional commands have distinct delivery IDs. Queue capacity is 128 requests and 8 MiB of payloads. Queue persists across UI navigation/reload, not process termination. Interactive commands may wait for an in-progress operation or dialog. A rejected or cancelled request is consumed; no automatic installation or uninstallation occurs.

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

list returns all valid entries in stable case-insensitive name/ID order. updates returns confirmed update-available entries only; status returns counts with an empty apps array. state is ready, partial, missing or error. Unknown/stale items are not represented as up-to-date. Cached version checks expire after 24 hours; lastCheckedAt is Unix milliseconds or null. updateState is unknown, not-installed, up-to-date or update-available. installedVersion/latestVersion may be null. sourceUrl is optional; only simple repository URLs on recognized public hosting domains are exposed. Native entries include a structured packageIdentity instead of a repository URL. Private repository URLs are omitted. No asset URLs, secrets, launch arguments, environment variables or filesystem paths are returned.

The CLI reads the existing settings.json, written atomically by the GUI. There is no competing catalog database, network call or GUI launch for read-only catalog commands (list, updates, status, capabilities). Explicit native-manager queries can contact that manager’s configured repositories, but do not install or remove packages. Default Windows location is %APPDATA%\com.livrasand.updainium. A portable ZIP includes updainium.portable and the CLI automatically reads its adjacent app-data\settings.json, even before the first GUI launch. For a custom data directory or a separately located CLI set UPDAINIUM_CONFIG_DIR to the absolute directory holding settings.json. Installed and portable copies share the single-instance application identity; close the other copy before dispatching interactive commands to a portable library. Missing/corrupt data is not repaired or overwritten by a query. Duplicate catalog IDs are rejected rather than projected as distinct applications. A config override is only a read-only snapshot; it cannot authorize native live queries. History returns up to 200 existing GUI operation records, newest first, optionally filtered by stable catalog ID (including removed applications). It preserves reconciliation-required outcomes, omits source references, arbitrary errors and local paths, and returns partial for invalid records. No operation is executed by history.

## Windows smoke test

1. Build the installer and portable ZIP. Verify the GUI and CLI are both present; run capabilities --json with the GUI closed.
2. Run list/status with no catalog, then add a repository through the CLI; confirm the normal Add form opens and allows selecting Portable ZIP and a custom folder.
3. Refresh, install manually in the GUI, check list and updates, then close the GUI and repeat read-only queries. Confirm no window opens.
4. While the GUI is open, minimized and hidden in the tray, send two distinct search/review commands. Confirm one window is restored and commands are processed once in order.
5. Try invalid IDs, malformed percent encoding, duplicate query keys and launch/remove. Confirm invalid requests do not mutate the catalog and actions require confirmation.
6. On an unregistered portable copy, use direct CLI invocation. Inspect protocol-status; register-protocol only if desired. Verify a conflicting handler is left unchanged.
7. Test a portable update/rollback using the existing UI. Run the Windows integration suite and native/JS unit tests.

The Windows CI and release workflow use the same `scripts/package-windows-portable.ps1` packaging script, with a dedicated Tauri portable configuration. CI verifies the compiled CLI and the exact ZIP contents, including a read-only query from the extracted portable distribution. Build paths explicitly use the Rust target triple; missing artifacts are errors.

Portable ZIPs now include a JSON `updainium.portable` marker containing the build repository URL. The GUI can track its own running portable installation with its compiled version; the CLI sees that entry as a normal tracked application. Updating itself is intentionally download-only while the GUI runs. Quit it completely before replacing the package files and keep `app-data`. The old marker containing only `1` still identifies the CLI's portable data directory, but does not identify a repository for self-tracking.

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

Discovery reports platform support, executable availability, query capabilities and local enabled status. Explicit CLI queries do not enable a GUI integration or schedule background work. Query results include exact manager, package ID, source, scope, optional variant and tracking channel where detected; a truncated inventory cannot prove that a package is absent. See [native managers](native-managers.md). No CLI command executes an installation or removal directly.

### Native tracking and operation review

`native-track '{"manager":"winget","id":"Vendor.App","source":"winget","scope":"user"}'` opens a confirmed tracking import. Existing identical entries are selected without duplication. `native-install --id ID`, `native-update --id ID`, and `native-uninstall --id ID` refresh the selected tracked package and open the ordinary GUI confirmation for that exact supported operation. An unavailable, disabled, ambiguous, pinned or stale operation is rejected. CLI success means dispatch only; there is no unattended native mutation. Deep links use the same verb and a URL-encoded `json` or `id` argument.

All explicit native CLI queries now honor the same persisted local opt-in as GUI queries. `managers` remains a local executable discovery query and does not run disabled managers. Disabled native integrations return an error before executing any subprocess.

The `manager-resolve MANAGER SOURCE ID` command resolves incomplete search results on demand for supported enabled managers. Examples: `manager-resolve apt apt curl` and `manager-resolve homebrew formula git`. It returns exact architecture-qualified APT or tap-qualified Homebrew identities without changing the catalog or installing packages.
