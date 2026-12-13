# Stable Windows release — resumable CI

The active pipeline is `.github/workflows/release-candidate.yml`. Every job runs on GitHub-hosted `windows-2022`. It publishes only stable numeric `vMAJOR.MINOR.PATCH` Windows x64 Portable ZIP releases (plus SHA256SUMS). macOS/Linux remain deferred. Historical release tags/assets must never be modified.

## Authorize a candidate

1. Finish code, audit and documentation; synchronize package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock and src-tauri/tauri.conf.json.
2. Use branch `release/vMAJOR.MINOR.PATCH`, PR targeting master, with master an ancestor and PR ready. Keep master and the release branch frozen until publication completes.
3. After explicit authorization, push one isolated commit changing only `.github/release-request.json`:
```json
{"schema":4,"profile":"windows-portable","pr":123,"tag":"v3.4.5","branch":"release/v3.4.5","sourceSha":"<exact preceding commit SHA>","baseSha":"<current master SHA>"}
```
Use commit marker `[verify windows release]`. Do not dispatch legacy workflows or run a second release for the same candidate. Schema 3 requests are historical.

## Job graph and checkpoints

| Job | Inputs | Durable output / retry |
| --- | --- | --- |
| preflight | Authorized request, ready PR, exact base, manifests, absent conflicting tag/release | Exact tree/version |
| frontend | Exact checkout | Typecheck and frontend tests |
| native | Exact checkout | Locked Rust tests and transport safety probes |
| build | Successful checks | Compiled GUI and CLI, independent SHA-256, tree; retained 14 days |
| package | Verified binary artifact | ZIP + SHA256SUMS, independent digests; retained 14 days |
| integration | Verified ZIP | Independent portable, CLI and Ghost tests against extracted release binaries, plus the source-based Reclaim safety suite |
| publish | All mandatory checks successful | Exact merge, stable release, verified latest readback |

Frontend and native checks run in parallel. The compilation job runs once; packaging never compiles. The integration jobs download the exact ZIP and independently check both digests before and after each suite. The publisher never builds or runs tests. All checkpoints are scoped to the same workflow run and exact source tree; job outputs carry the artifact names from the producing attempt, so retries do not accidentally select another attempt.

## Recovery

In the existing GitHub Actions run choose **Re-run failed jobs**, or rerun only a specific failed job and its dependents. Never choose Re-run all jobs merely because a later job failed. A failed package uses the retained binaries; a failed integration or publication uses the retained ZIP. An upload failure before a checkpoint exists or an expired/missing artifact may require re-executing the producing job. A new source commit requires new verification under the exact-tree policy; this workflow does not silently reuse proof from a different commit. Do not edit the source or request file for transient runner/network failures.

If publication was interrupted after merge, rerun only the publisher: it verifies existing merge parents, exact tree, tag and asset digests, resumes a matching draft, or verifies a matching public release without mutation. All stages enforce clean checkout; unexpected source changes are errors, never reset or ignored. Keep Tauri CLI manifest formatting canonical.

## Stable publication and safeguards

Only the publisher receives contents/pull-requests write permission. It merges the exact tested head using a merge commit, checks both authorized parents and identical tree, then uploads exact ZIP and checksums to a temporary draft with prerelease=false. After verifying assets and tag it sets draft=false, prerelease=false and make_latest=true; readback must confirm latest stable status, digest, asset set and URLs. The draft is not a public prerelease. Historical releases remain immutable.

GitHub does not expose a base-SHA compare-and-swap merge operation; the exact parent/tree checks remain mandatory. If master moves, reconcile before another authorized candidate. Manual GUI acceptance, real self-update and native macOS/Linux verification remain #24. Windows binaries are not Authenticode-signed. Pages publication is separate; see docs/website.md.

## Pipeline maintenance

The manual `Release pipeline smoke (no build or publish)` workflow runs release-contract unit tests and the real artifact handoff/package-only path with inert fixture files on separate Windows runners. It never compiles the application or publishes anything. Run it only when changing release infrastructure; normal source releases already run their own mandatory checks. Do not use the smoke result as application release authorization.

## Permanent download names

Publish `Updainium_x64_portable.zip` and `SHA256SUMS` without a version suffix in the filenames. Version identity remains bound to the exact stable tag, source tree, manifest versions and digest. Permanent links: https://github.com/lgg/Updainium/releases/latest/download/Updainium_x64_portable.zip and https://github.com/lgg/Updainium/releases/latest/download/SHA256SUMS. The v2.0.1 name migration retains the old ZIP as a byte-identical compatibility alias; both names must have the same digest and be listed in its checksum manifest. Future releases use only the permanent filename. The already published v2.0.1 executable accepts only versioned names for automatic replacement, so its users may need a one-time manual portable update; preserve app-data. New binaries accept the exact stable name and exact legacy name for the running architecture, with all tag, URL and hash checks unchanged.

Packaging validates PE architecture, exact archive contents, embedded distribution marker and byte-for-byte binary hashes without executing the CLI. The single mandatory CLI integration runs against the sealed extracted ZIP, including its initial empty portable catalog, version, capabilities and read-only/security contracts. The optional local `-VerifyCli` packaging flag remains available for standalone development; candidate workflows do not use it to repeat the integration suite.

For explicitly authorized verification without merge or publication, see [verification-only candidate workflow](docs/audit-candidate-verification.md). It supports the same versioned release branches but uses a distinct isolated request and read-only permissions. Choose one gate for the current goal; never initiate both automatically.
