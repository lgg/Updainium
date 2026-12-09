# v1.8.0 verification and release gates

This is a test procedure, not a record of successful checks. Roadmap #16 includes #9 and #10. Merge and publication require successful verification on the final commit and owner acceptance of the test build.

## Automated checks

- `npm ci`, `npm run check`, `npm test`.
- `cargo test --locked --manifest-path src-tauri/Cargo.toml`.
- Final CI builds the Windows, Linux and both macOS targets, runs Windows native and portable transaction tests and checks CLI and portable bundles.
- Archive fixtures cover Store, Deflate, BZIP2, LZMA and Zstandard 20/93 plus corruption, limits, unsafe paths and collisions. Portable transaction fixtures verify ownership, failed replacement, selected snapshots, retention and interrupted recovery.

## Real Ghost-Downloader archive (explicit opt-in, Windows)

Run after building the application:

```powershell
.\tests\ghost-zip-integration.ps1 -ExtractorPath .\src-tauri\target\debug\updainium.exe
# Or use an already downloaded archive with -ArchivePath:
.\tests\ghost-zip-integration.ps1 -ExtractorPath .\src-tauri\target\debug\updainium.exe -ArchivePath C:\Downloads\Ghost-Downloader-v4.6.6-Windows-x86_64.zip
```

This checks the upstream v4.6.6 release asset's published SHA-256, extracts through the actual native executable, checks for program files, cleans up and never launches downloaded code. It does not run implicitly in CI.

## Interactive acceptance

| Area | Procedure |
| --- | --- |
| Provider and details | Use public GitHub, GitLab and Gitea sources. Verify attribution and exact release URLs for stable, preview and pinned releases; open a valid portable folder, reject missing/foreign folders; check keyboard and wrapping. |
| Search/history | No token: search disabled unless opted in. Configure a token, verify default and explicit disable; paginate only on request, test rate-limit messages and stale/incomplete data. |
| Version policy | Preview regex/tag and extraction rules; reject ambiguous assets; verify beta/alpha/nightly/custom matching, pin/unpin, skip/undo and bulk eligibility. |
| Portable | Install, update and rollback on Windows; select an older snapshot, preserve modified/unowned files, verify retention, try a corrupted ZIP and interrupted staging. Verify new root defaults without relocating existing installations. |
| Self-update | Use a disposable copy of the exact official fork portable package; confirm valid update and restart, retain app-data, test wrong repository/checksum and locked CLI, recover interrupted replacement. Unsupported builds use manual download. Do not mix upstream and fork packages. |
| Library/automation | CRUD categories, edit tags/favorites, combine filters and restart. Verify no startup release polling by default; enable intervals, notification preferences, and verified pre-download individually. Confirm no automatic install or open. |
| External installer | Open an installer, cancel it, and confirm history never reports installed until detection verifies the intended version. |
| Deep links | On Windows installed, macOS installed and Linux installed, open a browser link `updainium://add?url=https%3A%2F%2Fgithub.com%2Fwebtorrent%2Fwebtorrent-desktop` with the app closed and running. Verify add delivery without duplicate entries. On portable/unregistered builds, test existing CLI/direct opening and OS's unregistered protocol behavior; do not silently register or add a browser extension. |

Record the final workflow URLs and interactive outcomes before closing #16/#9/#10. Existing publication verification workflows remain required; test artifacts are not published releases.
