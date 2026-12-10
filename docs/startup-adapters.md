# Startup adapters (contract 1)

The compiled registry in startup.rs supplies platform-specific adapters to one explicitly requested, cancellable inventory. Each result includes completeness, source-specific identity, scope, trigger, configured state, independent runtime state and a mutation capability. The WebView never receives registry command lines or service arguments. It does not poll, elevate privileges or restore startup state from backups.

| Source | Inventory | Mutation |
| --- | --- | --- |
| Linux XDG autostart | User and system entries, user precedence, Hidden and session conditions | Existing unconditional user desktop entries; additionally, reversible current-user Hidden overrides for eligible system entries, with exclusive creation, original digest and exact generated-content comparison before removal. System files are never modified. |
| Linux systemd | User/system service, timer, socket and path units, native unit-file and runtime state | System units remain read-only. Eligible user units can be reviewed on demand and enabled/disabled after exact definition, session target, ownership and install-link checks. For separately reviewed simple user services, explicit start/stop/restart is available with runtime-state and definition rechecks; no implicit enable/disable. |
| Linux OpenRC | Native runlevel membership, runtime unknown | Read-only |
| Windows Startup folders and Run/RunOnce | Names, scope, registry view, trigger; approval state unknown | Read-only |
| Windows Task Scheduler | Logon/boot tasks, configuration and observed task state | Reviewed non-hidden, non-Microsoft, current-user interactive limited logon tasks with one execution action; exact task XML revision and read-back verification. Other tasks read-only. |
| Windows SCM | Services, native start type including delayed automatic, runtime | Read-only |
| macOS launchd | Explicit plist definitions in user/system/OS launch agent and daemon directories, exact labels | Explicit native domain overrides when recognized; eligible simple current-user launch agents can be reviewed and enabled/disabled via launchctl with exact definition and override recheck. Other agents/daemons remain read-only; unlisted entries and runtime remain unknown |

Unimplemented: Windows startup approval/packaged startup APIs, system-wide service mutations and runtime actions for unsupported or complex services, macOS login/background items and unconfirmed launchd defaults/runtime, tracked app creation/removal and exact ownership linkage. The roadmap remains open; these restrictions are not simulated as success. Windows and macOS native smoke tests are required before advertising support.

Windows and macOS can open their native startup settings directly for user-controlled approval and unsupported entries. No private login-item database is written. macOS explicit overrides are read from the current GUI domain or system domain, not inferred from a plist's presence.

The macOS mutation subset requires a unique label in the GUI domain, an exact label-named plist and one absolute user-owned executable under the local home, with no arguments, triggers beyond RunAtLoad, complex dependencies, or Apple labels. Only existing explicit overrides are eligible. Native `enable`/`disable` does not bootstrap, unload or stop a job; actual runtime and background approval remain unknown. A changed definition or failed read-back requires reconciliation. Native smoke verification is still required.
