# Startup adapters (contract 1)

The compiled registry in startup.rs supplies platform-specific adapters to one explicitly requested, cancellable inventory. Each result includes completeness, source-specific identity, scope, trigger, configured state, independent runtime state and a mutation capability. The WebView never receives registry command lines or service arguments. It does not poll, elevate privileges or restore startup state from backups.

| Source | Inventory | Mutation |
| --- | --- | --- |
| Linux XDG autostart | User and system entries, user precedence, Hidden and session conditions | Existing unconditional user desktop entries only; content revision checked, staged rewrite of Hidden, original command retained, read-back verified |
| Linux systemd | User/system service, timer, socket and path units, native unit-file and runtime state | Read-only until unit ownership, dependencies and authorization are verified |
| Windows Startup folders and Run/RunOnce | Names, scope, registry view, trigger; approval state unknown | Read-only |
| Windows Task Scheduler | Logon/boot tasks, configuration and observed task state | Read-only |
| Windows SCM | Services, native start type including delayed automatic, runtime | Read-only |
| macOS launchd | Explicit plist definitions in user/system/OS launch agent and daemon directories, exact labels | Read-only; effective overrides and runtime not yet confirmed |

Unimplemented: system override creation, Windows startup approval/packaged startup APIs, service mutations, macOS login/background items and launchd effective state, OpenRC, tracked app creation/removal and exact ownership linkage. The roadmap remains open; these restrictions are not simulated as success. Windows and macOS native smoke tests are required before advertising support.
