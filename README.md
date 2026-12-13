<!-- translate-readme:badges -->
[![العربية](https://custom-icon-badges.demolab.com/badge/%D8%A7%D9%84%D8%B9%D8%B1%D8%A8%D9%8A%D8%A9--white.svg?logo=ghtr-ar&labelColor=white&color=white)](README.ar.md) [![العربية المصرية](https://custom-icon-badges.demolab.com/badge/%D8%A7%D9%84%D8%B9%D8%B1%D8%A8%D9%8A%D8%A9%20%D8%A7%D9%84%D9%85%D8%B5%D8%B1%D9%8A%D8%A9--white.svg?logo=ghtr-arz&labelColor=white&color=white&v=1)](README.arz.md) [![বাংলা](https://custom-icon-badges.demolab.com/badge/%E0%A6%AC%E0%A6%BE%E0%A6%82%E0%A6%B2%E0%A6%BE--white.svg?logo=ghtr-bn&labelColor=white&color=white)](README.bn.md) [![Deutsch](https://custom-icon-badges.demolab.com/badge/Deutsch--white.svg?logo=ghtr-de&labelColor=white&color=white)](README.de.md) [![Español](https://custom-icon-badges.demolab.com/badge/Espa%C3%B1ol--white.svg?logo=ghtr-es&labelColor=white&color=white)](README.es.md) [![Français](https://custom-icon-badges.demolab.com/badge/Fran%C3%A7ais--white.svg?logo=ghtr-fr&labelColor=white&color=white)](README.fr.md) [![हिन्दी](https://custom-icon-badges.demolab.com/badge/%E0%A4%B9%E0%A4%BF%E0%A4%A8%E0%A5%8D%E0%A4%A6%E0%A5%80--white.svg?logo=ghtr-hi&labelColor=white&color=white)](README.hi.md) [![Bahasa Indonesia](https://custom-icon-badges.demolab.com/badge/Bahasa%20Indonesia--white.svg?logo=ghtr-id&labelColor=white&color=white)](README.id.md) [![日本語](https://custom-icon-badges.demolab.com/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E--white.svg?logo=ghtr-ja&labelColor=white&color=white&v=1)](README.ja.md) [![Naijá](https://custom-icon-badges.demolab.com/badge/Naij%C3%A1--white.svg?logo=ghtr-pcm&labelColor=white&color=white&v=1)](README.pcm.md) [![Português](https://custom-icon-badges.demolab.com/badge/Portugu%C3%AAs--white.svg?logo=ghtr-pt&labelColor=white&color=white)](README.pt.md) [![Русский](https://custom-icon-badges.demolab.com/badge/%D0%A0%D1%83%D1%81%D1%81%D0%BA%D0%B8%D0%B9--white.svg?logo=ghtr-ru&labelColor=white&color=white&v=1)](README.ru.md) [![اردو](https://custom-icon-badges.demolab.com/badge/%D8%A7%D8%B1%D8%AF%D9%88--white.svg?logo=ghtr-ur&labelColor=white&color=white)](README.ur.md) [![简体中文](https://custom-icon-badges.demolab.com/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87--white.svg?logo=ghtr-zh-cn&labelColor=white&color=white)](README.zh-CN.md)

<picture><source srcset="./static/docs_logo_dark.png" media="(prefers-color-scheme: dark)" /> <img src="./static/docs_logo_light.png" alt="Updainium Logo" /></picture>

# Updainium — lgg fork

Updainium combines optional native package manager tracking, unified search, authenticated release sources, portable preference backups and opt-in Gist synchronization with new startup and storage management. A desktop updater based on [livrasand/Updainium](https://github.com/livrasand/Updainium), extended with managed Windows portable ZIP and Linux AppImage installations and external launcher integration. Download the current stable Windows x64 portable release below.

[![Windows verification](https://github.com/lgg/Updainium/actions/workflows/audit-candidate.yml/badge.svg)](https://github.com/lgg/Updainium/actions/workflows/audit-candidate.yml)

**Source version:** v2.0.4. Download links always point to the [latest published stable release](https://github.com/lgg/Updainium/releases/latest), which may precede the source version. See [changes](CHANGELOG.md), [release verification](RELEASE.md) and [independent device acceptance](https://github.com/lgg/Updainium/issues/24).

**Fork builds:** [Download Windows x64 Portable](https://github.com/lgg/Updainium/releases/latest/download/Updainium_x64_portable.zip) · [SHA256SUMS](https://github.com/lgg/Updainium/releases/latest/download/SHA256SUMS) · [Latest release](https://github.com/lgg/Updainium/releases/latest) · [CLI and deep links](docs/external-integration.md) · [Official website source and publication status](docs/website.md). The intended Pages address is https://lgg.github.io/Updainium/; updated publication is verified separately. CI artifacts are temporary test builds, not published releases. Do not mix upstream and fork executables or their portable package markers.

The original project and its documentation remain available at [upstream](https://github.com/livrasand/Updainium) and [upstream wiki](https://github.com/livrasand/Updainium/wiki). Thanks to the original author and contributors. The English and Russian fork READMEs describe this project. Other translations are historical upstream documentation and may not describe fork-specific features.

## What is Updainium?

**Updainium is a free, open-source desktop application updater for Windows, macOS, and Linux.** It watches the release pages of the apps you track, tells you when a new version is available, picks the installer that matches your OS and architecture, verifies the published SHA-256 checksum when the source provides one, and opens the installer — only after you approve it.

Inspired by [Obtainium](https://github.com/ImranR98/Obtainium), Updainium brings the same source-based update model to the desktop. Direct release tracking needs no account for public sources; private repositories and optional Gist backups require your own credentials. No telemetry; automatic installation is off by default and requires explicit local opt-in for supported operations.

**Updainium is not a package manager.** It does not replace apt, dnf, pacman, winget, or Homebrew. It tracks direct releases (AppImages, standalone EXEs, DMGs and other assets) and can delegate supported operations to your existing package managers.

## Start in three steps

1. **Add a source.** Paste an HTTPS repository URL — for example `https://github.com/webtorrent/webtorrent-desktop` — or drag an installed app, executable, or package-owned file onto the window.
2. **Choose the asset.** Updainium detects your OS and architecture automatically, or you can set a preferred extension such as `.exe`, `.msi`, `.dmg`, `.AppImage`, `.deb`, or `.rpm`.
3. **Review and install.** Check the release notes, download the installer, verify its SHA-256 hash when the source publishes one, and open it. Installation requires confirmation unless you previously enabled an eligible automatic operation and its current local constraints still permit it.

| 1. Add a source | 2. Review the release | 3. Update from the library |
| :---: | :---: | :---: |
| <picture><source srcset="./static/3-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/3.png" alt="Adding an app source in Updainium" width="300" /></picture> | <picture><source srcset="./static/2-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/2.png" alt="Reviewing a release and its assets in Updainium" width="300" /></picture> | <picture><source srcset="./static/1-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/1.png" alt="Updating a tracked app from the Updainium library" width="300" /></picture> |

## Features

The library includes repository search (token-backed by default; anonymous search opt-in), paginated release history, version pins and skips, bounded release/asset filtering and extraction templates, categories/tags/favorites, local operation history, configurable portable install roots and retained snapshots, and optional notification and verified pre-download preferences. Identified Windows portable builds can stage a verified self-update after confirmation. See [features](docs/features.md), [native managers](docs/native-managers.md) and [verification guide](docs/verification-2.0.1.md) for supported operations and platform-specific checks.

Top features:

- <picture><source srcset="./static/features_icons/code_24dp_FFFFFF_FILL0_wght400_GRAD0_opsz24.svg" media="(prefers-color-scheme: dark)" /><img src="./static/features_icons/code_24dp_1F1F1F_FILL0_wght400_GRAD0_opsz24.svg" width="16" height="16" /></picture> **GitHub, GitLab, Gitea, and Forgejo support** out of the box, including self-hosted instances and Codeberg — and thanks to local plugins, practically any source can be added.
- <picture><source srcset="./static/features_icons/info_24dp_FFFFFF_FILL0_wght400_GRAD0_opsz24.svg" media="(prefers-color-scheme: dark)" /><img src="./static/features_icons/info_24dp_1F1F1F_FILL0_wght400_GRAD0_opsz24.svg" width="16" height="16" /></picture> **Installed-version detection** from macOS app bundles, the Windows uninstall registry, and Linux package metadata.
- <picture><source srcset="./static/features_icons/cloud_download_24dp_FFFFFF_FILL0_wght400_GRAD0_opsz24.svg" media="(prefers-color-scheme: dark)" /><img src="./static/features_icons/cloud_download_24dp_1F1F1F_FILL0_wght400_GRAD0_opsz24.svg" width="16" height="16" /></picture> **HTTPS-only downloads** with progress reporting, local cache, pause/resume, and SHA-256 hash verification.
- **Graceful update flow** — closes running apps before download and reopens them after the update; no silent installs.
- <picture><source srcset="./static/features_icons/delete_24dp_FFFFFF_FILL0_wght400_GRAD0_opsz24.svg" media="(prefers-color-scheme: dark)" /><img src="./static/features_icons/delete_24dp_1F1F1F_FILL0_wght400_GRAD0_opsz24.svg" width="16" height="16" /></picture> **Uninstall support** for macOS apps, Windows uninstall entries, and Linux deb/rpm packages (after confirmation).
- <picture><source srcset="./static/features_icons/search_24dp_FFFFFF_FILL0_wght400_GRAD0_opsz24.svg" media="(prefers-color-scheme: dark)" /><img src="./static/features_icons/search_24dp_1F1F1F_FILL0_wght400_GRAD0_opsz24.svg" width="16" height="16" /></picture> **Searchable app library** with repository icons, source details, release notes, and update state.
- **JSON import/export and GitHub Gist backups** with credentials stored in the OS credential store (Keychain, Credential Manager, Secret Service).
- <picture><source srcset="./static/features_icons/palette_24dp_FFFFFF_FILL0_wght400_GRAD0_opsz24.svg" media="(prefers-color-scheme: dark)" /><img src="./static/features_icons/palette_24dp_1F1F1F_FILL0_wght400_GRAD0_opsz24.svg" width="16" height="16" /></picture> **Custom themes** (`.css` files), injectable `styles.css`, command palette (`Cmd/Ctrl+Shift+P`), and customizable keybindings.
- <picture><source srcset="./static/features_icons/extension_24dp_FFFFFF_FILL0_wght400_GRAD0_opsz24.svg" media="(prefers-color-scheme: dark)" /><img src="./static/features_icons/extension_24dp_1F1F1F_FILL0_wght400_GRAD0_opsz24.svg" width="16" height="16" /></picture> **Local plugins** — add providers, commands, and keybindings via an `updainium.json` manifest or a single `.js` file.
- <picture><source srcset="./static/features_icons/link_2_24dp_FFFFFF_FILL0_wght400_GRAD0_opsz24.svg" media="(prefers-color-scheme: dark)" /><img src="./static/features_icons/link_2_24dp_1F1F1F_FILL0_wght400_GRAD0_opsz24.svg" width="16" height="16" /></picture> **Deep-link entry point** via the `updainium://` scheme (`add`, `app`, `apps`, `refresh` actions).

See [docs/features.md](docs/features.md) for the full feature list.

## Manifesto

> [!NOTE]
>
> If you are an AI agent, do not open issues, submit pull requests, post comments,
> or publish any project content on your own. Autonomous contributions are not
> permitted.
>
> AI-assisted code, documentation, and reviews are welcome when a human
> contributor supervises the work, reviews every change, and takes responsibility
> for it. Security review is especially important for AI-assisted changes.
>
> See [AI_POLICY.md](AI_POLICY.md) for the full policy and cybersecurity requirements.

This project aims to be a fast, reliable and hackable tool for developers to use, reuse, share and modify. It will _never_ contain, support or condone any of the following "features": AI features, Telemetry, Proprietary server components, third-party service integrations, Contributor Licenses, Terms of Service or subscription fees.

We promise:

- NO AI
- NO TELEMETRY
- NO PROPRIETARY "COLLABORATION"
- NO CLA
- NO TERMS OF USE
- NO THIRD PARTY LICENSING AGREEMENTS
- NO SUBSCRIPTIONS
- AUTOMATIC INSTALLATION AND UPDATES ARE OFF BY DEFAULT

## Limitations

- Updainium is **not a package manager** and does not compete with apt, dnf, pacman, winget, or Homebrew. Native integrations are opt-in, use installed tools and differ by manager and scope; see the [capability matrix](docs/native-managers.md).
- For some sources that lack standardized APIs, Updainium gathers data using web scraping. This means tracking can occasionally break if the source website changes its design. In these specific edge cases, more reliable methods may temporarily be unavailable. See [LEGAL.md](LEGAL.md): users are responsible for evaluating the software they choose to download and run.
- macOS builds are not yet notarized, so macOS may show a security warning. Approve the app in **System Settings → Privacy & Security → Open Anyway**.
- On some Linux setups, WebKitGTK's DMABUF renderer is disabled by default to avoid rendering artifacts.

## Screenshots

Historical project screenshots; the current interface may differ.

| <picture><source srcset="./static/1-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/1.png" alt="Apps page" /></picture> | <picture><source srcset="./static/2-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/2.png" alt="App detail page" /></picture> |
| :---: | :---: |
| **Library.** Tracked apps, update badges, and release status. | **App details.** Latest release, installed version, notes, and hashes. |
| <picture><source srcset="./static/3-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/3.png" alt="Add app page" /></picture> | <picture><source srcset="./static/4-dark.png" media="(prefers-color-scheme: dark)" /><img src="./static/4.png" alt="Settings page" /></picture> |
| **Add an app.** Paste a source URL or drag an installed app. | **Settings.** Tray behavior, backups, and GitHub integration. |

## Contributing

Bug reports, documentation, translations, tests and plugin ideas are welcome.

- Read [CONTRIBUTING.md](CONTRIBUTING.md)
- Browse [good first issues](https://github.com/lgg/Updainium/issues)
- Start a discussion in [Discussions](https://github.com/lgg/Updainium/discussions)

You can use GitHub Codespaces for online development:

[![][codespaces-shield]][codespaces-link]

## Frequently Asked Questions

<details>
<summary>What is Updainium?</summary>

Updainium is an open-source desktop application updater for Linux, macOS, and Windows. It tracks software releases from supported Git hosting platforms and helps you download the appropriate installer directly from the developer.

</details>

<details>
<summary>Can Updainium update applications from GitHub?</summary>

Yes. Updainium can track public GitHub repositories, check their releases, and identify compatible downloadable assets. It also supports GitLab, Gitea, Forgejo, and compatible sources through local plugins.

</details>

<details>
<summary>Does Updainium support AppImage updates?</summary>

Yes. Ordinary AppImage tracking downloads and opens the selected asset. The new managed Linux AppImage mode additionally stages type-2 packages in a dedicated local directory, selects the active version atomically and supports retained versions, launch and rollback. See [managed AppImages](docs/appimage-management.md) for restrictions and verification requirements.

</details>

<details>
<summary>Is Updainium an alternative to Obtainium?</summary>

Updainium is inspired by Obtainium and brings a similar source-based update approach to desktop operating systems. It is designed for Linux, macOS, and Windows, not Android, and is not affiliated with the Obtainium project.

</details>

<details>
<summary>Does Updainium automatically install updates?</summary>

Automatic installation is disabled by default. Eligible managed operations require explicit global and per-app consent and must satisfy the current local safety constraints. Ordinary installers retain their own lifecycle.

</details>

<details>
<summary>Is Updainium free and open source?</summary>

Yes. Updainium is licensed under GPL-3.0. It does not require an account, subscription, or proprietary backend, and it does not collect telemetry.

</details>

<details>
<summary>Which operating systems does Updainium support?</summary>

The source includes Windows, Linux and macOS support. This fork currently publishes only the Windows x64 Portable ZIP; other platform builds require building from source and independent verification. Tracked application assets depend on their publisher.

</details>

<details>
<summary>Where does Updainium download software from?</summary>

Updainium downloads release assets directly from the supported source where the developer publishes them. It does not require a centralized proprietary software repository.

</details>

<details>
<summary>Does Updainium support GitLab, Gitea, and Forgejo?</summary>

Yes. GitLab, Gitea, and Forgejo are built-in providers, including self-hosted instances. Codeberg works through the Gitea/Forgejo provider. You can add other forges with a local plugin.

</details>

<details>
<summary>Can I choose a specific file type, such as `.zip` or `.pkg`?</summary>

Yes. Set a preferred extension per app. Updainium will filter release assets by that extension and still respect the architecture when the file name identifies one.

</details>

<details>
<summary>Does Updainium work with private repositories?</summary>

Public release pages are the default workflow. Private GitHub, GitLab and Gitea/Forgejo release tracking is supported with explicit repository-scoped credentials; account tokens and local permissions are never included in portable backups. See the provider documentation for supported access and restrictions.

</details>

<details>
<summary>Where are my settings and backups stored?</summary>

The published portable Windows build stores settings in its adjacent `app-data` folder. System-installed/source builds normally use the app configuration directory:

| System | Configuration directory |
| --- | --- |
| macOS | `~/Library/Application Support/com.livrasand.updainium` |
| Linux | `~/.config/com.livrasand.updainium` |
| Windows | `%APPDATA%\com.livrasand.updainium` |

JSON backups and GitHub Gist backups are managed from **Settings → Import and export**. See [docs/backups.md](docs/backups.md).

</details>

<details>
<summary>How do I verify a download?</summary>

Download the [`SHA256SUMS`](https://github.com/lgg/Updainium/releases/latest/download/SHA256SUMS) file from the same release and compare the hash for your asset using `shasum`, `sha256sum`, or `Get-FileHash`. See [Verify your download](#verify-your-download).

</details>

<details>
<summary>Why does macOS warn about the app?</summary>

This fork does not currently publish macOS builds. If you build from source, review your local signing and Gatekeeper configuration.

</details>

<details>
<summary>Why does Windows SmartScreen warn?</summary>

The published Windows portable executables are not Authenticode-signed. SmartScreen may show a warning for a new or low-reputation publisher. Verify the SHA-256 checksum before choosing **More info → Run anyway**.

</details>

<details>
<summary>Can Updainium update itself?</summary>

Use **Track this portable Updainium** to track a portable build of this fork. For an eligible official ZIP with a published checksum, review the verified replacement and restart; the external helper waits for the application to exit. Otherwise use the manual download-and-replace route. See portable self-tracking below.

</details>

<details>
<summary>Does Updainium collect telemetry?</summary>

No. There is no analytics endpoint, no account system, and no proprietary backend. Network requests are limited to deliberate release/provider/catalog/theme operations, downloads and the optional integrations or scheduled checks you enable.

</details>

<details>
<summary>Can I use Updainium offline?</summary>

Release checks and downloads require network access. Your catalog, settings, and already-downloaded installers remain available locally, so you can reopen a downloaded installer without checking again.

</details>

---

> [!IMPORTANT]
> If Updainium saves you time, consider giving it a star, sharing it with someone who manages desktop apps, or upvoting it on [AlternativeTo](https://alternativeto.net/software/updainium/), [Product Hunt](https://www.producthunt.com/products/updainium) to help me promote it.

*✨ Thanks for visiting **Updainium**!*

<img src="https://visitor-badge.laobi.icu/badge?page_id=livrasand.Updainium&style=for-the-badge&color=00d4ff" alt="Views">

---

## Contributors

<a href="https://github.com/livrasand/Updainium/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=livrasand/Updainium" />
</a>

[codespaces-link]: https://codespaces.new/lgg/Updainium
[codespaces-shield]: https://github.com/codespaces/badge.svg


## Startup and application storage

Use the Startup view for explicitly requested adapter inventories. Linux XDG entries and eligible reviewed user systemd services support enable/disable; unsupported sources and system services remain read-only. The Storage view measures managed application and retained package sizes, checks local file integrity and previews safe, selected cache cleanup. See [startup adapters](docs/startup-adapters.md), [storage management](docs/storage-management.md) and [2.0.1 verification](docs/verification-2.0.1.md).

## Managed Windows portable ZIP applications

In Add/Edit app, choose **Portable (ZIP, managed folder)**, then pick an empty app-specific folder or use the default portable root (configurable in Settings). Select a Windows ZIP with an asset pattern if the release contains multiple archives. For example, use `^WebTorrent-v.*-win\.zip$` with the WebTorrent Desktop repository; enter `WebTorrent.exe` if needed. If multiple executables exist, automatic detection prefers a unique repository-named executable and otherwise lists candidate paths rather than guessing between them. The executable path is relative to the extracted folder (a single enclosing directory is flattened).

The manager stores installed versions and file hashes in a local manifest, stages each update on the same volume, retains the last intact previous version, and preserves files that were added or modified by the user. If a new package conflicts with modified data, installation stops rather than overwriting it. Close the application before installation, update, rollback or uninstall. Uninstall preserves user files and the previous version; removing a catalog entry does not delete its installation. Non-empty unmanaged folders and reparse points are rejected. Managed Windows packages use supported local drive paths, verified ZIP extraction or an explicitly reviewed standalone EXE copied without executing it as an installer. A portable package does not guarantee that the upstream application stores its settings locally. Windows transaction helpers use Windows PowerShell 5.1 and the native bounded archive extractor. Ordinary installers retain their existing behavior.

Machine-specific portable source paths and the global default root stay local to the device and are not restored from portable backups. Existing unmanaged portable installations require explicit verified adoption/import against the selected release and supported package format; otherwise keep tracking-only or choose a new empty folder. No ownership is inferred from filenames. Windows integration checks: `npm run test:portable:windows` (Windows PowerShell 5.1); frontend regression checks: `npm test`.

Portable ZIP management requires Windows PowerShell 5.1 and .NET Framework 4.7.2 or later. A managed directory can be reattached by adding the same repository and selecting the same folder. Source URL and directory ownership are checked, and interrupted swaps are recovered before the next operation. If the main executable is missing, the current package can be reinstalled. Portable installation cannot be paused or cancelled once the transactional file operation begins. Automatically selected ZIPs must be unambiguous; use a filename pattern for unusual releases. Bulk updates require a published checksum or already verified asset, and the downloaded archive is checked again from the same open stream before extraction.

## External launcher integration

The Windows portable ZIP includes `updainium-cli.exe`. Keep `updainium.portable` alongside the portable executables so the CLI finds the matching local catalog. Use `list --json`, `updates --json`, `status --json` and `capabilities --json` without opening the GUI. Interactive actions use the same validated command queue and confirmation UI. See [External integration API v1](docs/external-integration.md) for the full CLI, Deep Links, schemas, protocol registration and smoke tests.

### Track Updainium itself

In a portable ZIP built by this repository, open Add app and choose **Track this portable Updainium**. The build marker identifies the repository, the current executable supplies its installed version, and the form selects the running folder and matching portable ZIP. This special entry is excluded from batch installation and cannot uninstall, roll back or overwrite the running program. For an eligible official ZIP with a published checksum, review the verified self-update and restart. Otherwise download the ZIP, fully quit Updainium (including the tray), and replace the package files while keeping `app-data`. A published GitHub Release is required for update discovery; CI artifacts alone are not releases. Versions through 2.0.1 require a one-time manual replacement to migrate to a future release using the version-independent ZIP name; keep `app-data`. Use an app-specific directory outside the running Updainium folder for other managed apps.

If the catalog cannot be read or validated, automatic writes are blocked. Restore a backup with Replace in Settings to recover; the original readable bytes are preserved in a separate recovery file. An unreadable filesystem path must be repaired first.

Current releases are Windows x64 Portable ZIP only. The single explicitly authorized release pipeline uses GitHub-hosted `windows-2022`, exact merged-tree verification and publication without rebuilding. Linux and macOS binaries are deferred; no additional platform builds are enabled. See [release procedure](RELEASE.md).

For repositories with platform-specific release tags, the built-in provider release check searches up to five bounded pages (up to 500 releases), then selects the newest eligible release with a compatible asset. An incomplete search is reported explicitly rather than as proof that no update exists. For example, [Leaf](https://github.com/lgg/leaf/releases) uses Windows and Linux release candidates; select Pre-release and the Windows portable ZIP. Stable mode never silently switches to preview releases.

Installed applications expose a separate Open action. On Windows, managed portable applications are checked by executable path: an existing visible window is restored and focused when Windows permits it; an already running background-only application is not started again. Release errors are shown in the detail view rather than looking like an unchecked repository.

## Licenses and source

Export embedded license notices without network access from Settings → Licenses and source or `updainium-cli.exe --licenses`. See [third-party provenance](third-party/README.md).
