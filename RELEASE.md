# Runner policy — owner restriction (2026-12-11)

**Self-hosted runners only.** GitHub Actions may orchestrate jobs on the approved dedicated Windows x64 runner; do not use GitHub-hosted compute, including auxiliary verification, publication or reporting jobs. No automatic full matrix, release or translation workflows. Linux and macOS runner labels in the paused workflows are reserved placeholders, not approved or verified runner registrations. Do not start their jobs until the owner configures and approves those runners. Do not install system tools on the existing Windows runner. Finish code first; request Windows CI only once at the end. GitHub Releases remains the public distribution channel.

The previous hosted release-candidate run 48784292531 is not authorization to publish or merge. Its source is superseded and Windows and Linux verification failed. The release-candidate and other non-Windows workflows are paused with job-level guards. Only explicitly requested portable CI on the integration branch remains enabled. Before the next release, redesign the release gate and publication path to use exclusively approved self-hosted execution and exact verified binaries.

---

## Historical procedure (paused; not current authorization)

# Release procedure

Keep the versions in package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock and src-tauri/tauri.conf.json consistent. Use a reviewed, exact source commit.

## First public v2.0.0 release

The dedicated workflow `.github/workflows/release-candidate.yml` requires a single isolated request commit containing only `.github/release-request.json`. Its source SHA must match the preceding commit, its base must match master, and PR #20 must point to the exact candidate. The request commit must contain the marker `[verify release]`. Ordinary development commits do not request verification.

The release workflow runs frontend checks, native Rust tests, native CLI smoke checks, Windows portable transaction tests and packaged GUI launch checks. It builds once per supported native target. Windows x64 builds only on the existing dedicated self-hosted runner, without system toolchain installation; the exact portable ZIP is launched in a disposable hosted Windows environment rather than the owner's desktop. Linux x64 and macOS Intel/Apple Silicon build and launch natively on hosted runners. Only the exact packages that passed these gates can be published.

First release distribution: Windows x64 portable ZIP (GUI and CLI), Linux x64 AppImage/deb/rpm and CLI ZIP, macOS x64 and arm64 DMG and CLI ZIP, plus SHA256SUMS. Extra cross-compiled Windows/Linux ARM64 and macOS universal distributions are not part of this first native-tested set; the separate existing manual release workflow retains its broader build matrix. The macOS application is ad-hoc signed, not notarized. Windows binaries are not Authenticode-signed.

After every gate succeeds, the write-permission job validates the exact expected package set, checks that the PR and master have not changed, merges using the exact candidate head SHA, verifies the merged tree matches the tested tree, creates the exact tag and uploads a draft release. It verifies all uploaded asset names, lengths and SHA-256 digests before publishing the public release. A failed gate stops publication; permission or upload failures after merge can require explicit recovery of the tag or draft. Do not retry by rebuilding or changing a published tag.

## Other releases and verification

The existing manual Verify and Publish release workflows remain available for other release versions and targets. Never use an unrelated or obsolete Verify run as authorization. Temporary Actions artifacts have one-day retention in all uploading workflows. Verification screenshots stay in temporary artifacts, not in GitHub Releases. Published release assets are not temporary artifacts.

Users should obtain builds from the repository Releases page and compare their downloads against SHA256SUMS from the same release. The v2.0.0 Windows portable distribution contains the repository identity marker used for release discovery and reviewed self-update. Test actual update discovery and an eligible future self-update with the next published version; a single initial version cannot demonstrate an upgrade to a later version.
