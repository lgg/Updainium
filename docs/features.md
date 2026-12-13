# Features

Updainium is an open-source update manager for tracked applications. It is built with **Tauri v2 (Rust)** for the native backend and **Svelte 5 + SvelteKit + Vite + TypeScript** for the frontend. Development branch: v2.0.4 candidate (not published; GPL-3.0-only). The current release target is Windows x64 Portable.

## Release tracking

### Supported providers

Out of the box Updainium tracks releases from:

- **GitHub** — github.com and its official API, with optional bearer-token authentication.
- **GitLab** — self-hosted instances and GitLab.com.
- **Gitea** — self-hosted instances.
- **Codeberg and other Forgejo instances** — use the Gitea-compatible provider.

> Forgejo is listed in project materials but is **not** a separately implemented provider in the current codebase (`src/lib/providers/` contains `github.ts`, `gitlab.ts`, `gitea.ts` only).

Provider definitions live in `src/lib/providers/` and are registered in `src/lib/registry.ts` (`src/lib/registry.ts:55`). The frontend calls the Rust command `fetch_release_metadata` (`src-tauri/src/lib.rs`), which fetches release data over HTTPS only (`https_client()` with a strict redirect policy and `parse_https_url`), sends a bearer token for `api.github.com` when configured, falls back to anonymous access otherwise, and returns the release JSON payload.

### What is tracked per app

- **Latest release metadata** — tag name, publication date, release notes/body, and the list of downloadable assets (name, URL, size, content type).
- **Update badges and last-checked times** — shown in the library so you can see at a glance which apps have updates pending and when each source was last polled.
- **Installed-version detection** — resolved locally so Updainium can compare the installed version against the latest release:
  - **macOS:** locates app bundles via `mdfind` by `CFBundleIdentifier`, reads `Contents/Info.plist`, and resolves `CFBundleIdentifier`, `CFBundleShortVersionString`, and `CFBundleVersion` through bounded direct plist parsing (plus exact `pkgutil` receipt metadata as a fallback). Path-based identification uses `identify_app_identifier_from_path`.
  - **Windows:** queries the uninstall registry roots `HKLM` and `HKCU` under `...\Uninstall` (including `WOW6432Node`) with native registry APIs and reads `DisplayVersion` only from an unambiguous entry.
  - **Linux:** reads package metadata with `dpkg-query` (deb) and `rpm` (rpm).
  - You can also **manually set an older installed version** to preview an available update.

### Update checking behavior

- **Tray mode** and **start on login** are both optional and off by default.
- Release checks run on deliberate requests or an enabled schedule. Local installed-version detection is separate. Scheduled checks are disabled by default.
- Release-check scheduling and channel logic live in `src/lib/releaseCheck.ts` and `src/lib/releaseChannels.ts`; release notes rendering is in `src/lib/releaseNotes.ts`.

## Downloads and verification

### Download pipeline

- **Platform-aware asset selection** — picks the best asset for your OS, architecture, and preferred file extension.
- **HTTPS-only downloads** through the Rust backend, with progress reporting and a local cache.
- Commands in `src-tauri/src/lib.rs`:
  - `download_release_asset` — basic download.
  - `download_release_asset_resilient` — pause/resume/cancel/retry with HTTP range requests, a `.meta` sidecar for resume state, and exponential backoff.
- Files are written to a `.download` temp file in the app cache dir (`app.path().app_cache_dir()`), then atomically renamed into place. `.appimage` files are `chmod 755`.
- Progress is emitted as `download-progress` events with phase `downloading` / `verifying` and `received` / `total` bytes.
- Controls: `cancel_download`, `pause_download`, `resume_download`, backed by a `DownloadsState` manager.

### Checksum verification

- **SHA-256 hash certificate** — computed with `sha2::Sha256` and compared against the checksum published by the source. The expected digest accepts a `sha256:` prefix and is normalized before comparison. On mismatch the temp file is deleted.

### Installation policy

- **Explicit installation authority.** Direct downloads open the reviewed installer; native operations use structured manager arguments after explicit confirmation and verify the resulting inventory. Unattended updates remain off by default and require separate global and exact local per-app authorization for supported verified managed installations.
- **Graceful update flow** — a confirmed manual update verifies the exact downloaded artifact before requesting supported graceful closure. Reopening requires the corresponding local consent and verified installed identity; unattended operations never force a running app to close.
- **Self-update:** supported Windows portable builds can stage a verified replacement after confirmation. Other distributions use manual replacement or their own installation lifecycle.
- **Reopen downloaded installers** without re-downloading them.

## Uninstall

Command `uninstall_app` (`src-tauri/src/lib.rs`) dispatches to platform-specific routines, always after user confirmation:

- **macOS** (`uninstall_macos_app`) — requires an exact unique supported bundle identity and passes its path as data to Finder for Trash.
- **Windows** — reads the exact unambiguous native uninstall registry entry, parses the registered command via the Windows argv API, and invokes only a validated MSI product or absolute local EXE directly, without a shell.
- **Linux** — exact architecture-qualified native package identity, then `pkexec dpkg --remove` (deb) or `pkexec rpm -e` (rpm), with native dependency checks and no automatic removal of unrelated packages.

## Library and desktop integration

- **Searchable app library** — repository icons, source details, release notes, and update state per tracked app.
- **Drag and drop** — drop an installed app, executable, or package-owned file to help identify its source (`identify_app_identifier_from_path` / platform-specific resolvers).
- **Per-app source settings** — extension, architecture, and installed-app identifier are configurable per tracked app.
- **Start on login** and **keep running in the background** (tray) options.
- **Persistent settings** — stored in a versioned `settings.json` in the app configuration directory (`BaseDirectory.AppConfig`). Schema version is `1`; other versions are rejected by `parseSettings`. Legacy `localStorage` keys (`updainium.sources.v1`, etc.) are migrated into `settings.json` (`src/lib/settings.svelte.ts`).

## Backups and migration

- **JSON import and export** — commands `export_settings_file` and `import_settings_file` (`src-tauri/src/backup.rs`) use native file dialogs, write/read JSON, and cap files at `MAX_BACKUP_BYTES` (5 MB). Supports full preview, merge, and replace modes.
- **GitHub Gist backups** — commands `github_*` (`src-tauri/src/github.rs`) for connect/disconnect, token management, backup list, history, read, and write. Frontend support in `src/lib/gists.ts` and `src/lib/backup.ts` (gist-ID parsing). Includes revision history, restore previews, shared-gist imports, and optional main-backup selection per account. Full details: [backups.md](backups.md).
- **Credential-safe by design** — tokens live in the OS credential store via the `keyring` crate:
  - macOS: Keychain (`apple-native`)
  - Windows: Credential Manager (`windows-native`)
  - Linux: Secret Service (`sync-secret-service`)
  - Tokens are never stored in `localSettings`/`localStorage` or inside backup files.

## Customization and extensibility

### Themes

- **Custom themes** through CSS variables and installable `.css` files. Drop a theme into `themes/` (AppConfig dir, or the dev `themes/` folder) and activate it from the command palette.
- The active theme name is stored in a `theme` file; CSS is injected via `<style id="updainium-active-theme">`, mapping `--up-*` variables to page/surface tokens (`THEME_BRIDGE_CSS` in `src/lib/themes.ts`).
- See [themes.md](themes.md).

### Injectable styles

- **`styles.css`** for quick UI tweaks without a full theme; injected into `#updainium-custom-styles`.

### Startup scripts

- Legacy `init.js` is not executed automatically. Use the supported explicitly trusted plugin registration mechanism where appropriate.

### Command palette and keybindings

- **Command palette** opened with `Cmd/Ctrl+Shift+P` (default binding `command.palette` = `mod+shift+p` in `src/lib/keymap.ts`).
- **Customizable keybindings** stored in `keymap.json` in the AppConfig directory (`src/lib/keymap.ts`).
- UI: `src/lib/CommandPalette.svelte`, command registry in `src/lib/commands.ts`.

### Local plugins (platform extension point)

- Plugins are Updainium's competitive advantage — they turn it into a platform, not just an updater.
- A plugin is either a directory with an `updainium.json` manifest (`PluginManifest` in `src/lib/registry.ts`) or a single `.js` file, loaded from `plugins/` (AppConfig) or the dev `plugins/` folder.
- Plugins can register **providers** (`registerProvider`), **commands** (`registerCommand`), and **keybindings** (`registerKeybinding`).
- Engine version gating via `engines.updainium` with `satisfiesEngine`.
- Anyone can write a plugin for their preferred forge — GitLab, Codeberg, Gitea, Bitbucket, Sourcehut, or any Git hosting platform. See [providers.md](providers.md).

### Deep links

- Updainium registers the `updainium://` scheme (`SCHEME` in `src-tauri/src/deep_link.rs`).
- Validated actions in the native layer: `Open`, `Add`, `App`, `Apps`, `Refresh` (paths `/add`, `/refresh`, `/app`, `/apps`, `/add/...`; query params `url`, `id`, `json`).
- A pending queue with ordered `peek_pending_deep_link` / `ack_pending_deep_link` commands; the frontend consumes `deep-link://action` wake events. Ready for launcher and automation integrations.

## Security notice

> [!WARNING]
> Local plugins are explicitly trusted code and are **not sandboxed**. Legacy `init.js` is not automatically executed. CSS themes follow the separate appearance validation contract; remote themes are restricted to reviewed literal color palettes. Install only content you have reviewed.

## Project stance

This project aims to be a fast, reliable, and hackable tool for developers. It will **never** contain, support, or condone: AI, telemetry, proprietary server components, third-party service integrations, contributor license agreements, terms of service, or subscription fees. See [AI_POLICY.md](../AI_POLICY.md).


### Version preferences

Pin the installed version (or the selected release when no installed version is known) from application details to prevent installing a different release. Skipped releases are stored as exact release identities, and multiple skips can coexist; restore each from application details. Pin and skip preferences apply to individual and bulk installs and are included in backups. Release metadata remains visible when an installation is blocked; later releases with different identities are not blocked by a skip. Catalogs with the previous single skipped-version field remain readable.


### Managed portable ZIP archives (Windows)

Portable packages use native Rust extraction (Store 0, Deflate 8, BZIP2 12, LZMA 14 and Zstandard 20/93). Encrypted entries, links, reparse points, special files, duplicate/case-conflicting paths, reserved Windows names and malformed archives are rejected. The extraction limit is 100,000 entries and 8 GiB of expanded data; LZMA dictionaries and Zstandard windows are capped at 128 MiB. The archive is verified using the SHA-256 of the same open file handle before extraction. No installed archive utility is required. PowerShell continues coordinating the existing owned-directory transaction and rollback, but does not decompress ZIP data. Failed extraction is confined to the transaction stage; no downloaded program is executed by extraction.


### Repository search and release history

Add App offers deliberate GitHub repository searches by name, description and qualifiers such as `user:owner`. Search is enabled automatically with a configured API token, disabled without one unless anonymous search is explicitly enabled, and can be disabled regardless of token status. Public results are paged in groups of twenty. Release history is loaded only when opened and supports paging through the provider contract. A compatible asset from a specific tagged release can be selected after confirmation; managed portable installation uses the existing transaction while external installers remain responsible for downgrade support. Opening an installer is not proof of installation. Historical downloads do not overwrite the latest release metadata. Pins and skips block historical installations until explicitly changed.


### Advanced release rules

Filename regex and release-tag regex use a bounded, linear-time RE2 engine rather than JavaScript backtracking. The regex limit is 256 characters; matching inputs are capped at 1,024 characters. Backreferences and unsupported lookarounds are rejected with an actionable validation error; exact filename matching remains case-insensitive. Stable releases exclude preview metadata and names; Beta, Alpha, Nightly and custom tag channels never silently fall back to stable. The optional version extraction rule uses a capture group from the original tag or asset name, with reusable SemVer and dotted-numeric presets. The original provider tag remains the identity for links, skips and history; the extracted value is used only for safe comparison. Unknown version formats do not invent an automatic update ordering. Preview is a deliberate API request and displays the selected tag, comparable version and asset.


### Portable lifecycle, organization and automation

Settings provides a validated default managed portable root. Existing applications are never moved by changing that setting. Per-app paths remain local. The rollback count defaults to one and can be set to five; the storage budget is configurable, with protected recovery copies retained. Snapshots are checked before restore and live user data is preserved. See [storage management](storage-management.md) and [portable adoption](portable-adoption.md) for supported operations and exclusions. In application details, repository attribution and exact release versions open provider pages in the system browser; the portable folder button requires an existing managed directory and valid ownership.

Categories, multiple tags, favorites and combined filters are managed locally. Tags and category names match without case-sensitive duplicates; favorites migrate from older per-source flags to a canonical local list, preserving explicit removals. History keeps the most recent 200 operation records and categorical errors, never raw request URLs or tokens. External installers are recorded as opened, not verified until installed-version detection confirms the target. Native download retry is bounded; install, rollback and uninstall are not automatically repeated.

Scheduled checks, notifications and verified pre-download are disabled by default. Per-app overrides can inherit or replace global preferences. Malformed overrides and invalid ignore deadlines suppress unattended work rather than silently enabling it. An automatic download is authorized again against the current reviewed release and local consent before it starts. Only a compatible asset with a published checksum can be prefetched; cache usage is capped at 1 GiB and individual prefetches at 256 MiB. Pre-download neither opens nor installs the asset. Cached data is checked again before an explicit install.

On recognized Windows portable distributions, stable self-update assets must match the running build repository, platform, exact release and published SHA-256. A staged external helper waits for the GUI and tray process to exit and replaces distribution files with the GUI last. The journal allows recovery on next launch; app-data and unrelated files are not changed. Unsupported or unverified distributions retain the explicit manual download-only route. See [verification](verification-1.8.0.md).

Cached installers are rehashed at the native open boundary, including the reopen action. A published SHA-256 takes precedence; when no published digest exists, the locally recorded download hash detects later corruption but does not authenticate the publisher. A mismatch prevents opening and requires another download. Resume validates full Content-Range bounds and strong ETag or valid Last-Modified metadata. External update watchers wait for the intended version rather than treating an older installed version as completion.

## Native package managers and private releases

See [native manager capabilities](native-managers.md) for the exact operations supported by each adapter, local permissions, import and migration constraints. Private release providers use explicit repository identity, host-scoped credentials in the OS credential store, and authenticated asset downloads. See [providers](providers.md) for access and redirect limitations. [Backups](backups.md) cover portable settings and optional Gist synchronization.

Weekly jobs reject repeated run IDs, invalid clocks and execution before creation or before the previous run. A completed claim must match the exact persisted running attempt; a stale release callback cannot clear a later execution lease. Unattended managed updates also reject malformed binding fields, non-boolean consent, invalid exact checksums and blocked release policy before an attempt is recorded. Native authorization still independently checks fresh observations, signatures, power and the installation window.
