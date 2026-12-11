# Release procedure — self-hosted only

GitHub Releases is the public distribution channel. GitHub Actions may orchestrate jobs only on the owner's approved self-hosted runners. Never use hosted compute, including auxiliary verification, reporting or publishing. Do not install system toolchains on the existing Windows runner. Linux and macOS workflows remain paused until dedicated runners are configured and approved. Temporary artifacts expire after one day.

## First Windows release (v2.0.0)

The dedicated `.github/workflows/release-candidate.yml` workflow runs both its verification and publication jobs on `[self-hosted, Windows, X64, updainium-runner-win-ci]`, with Windows PowerShell, not Bash/WSL. An explicitly authorized, isolated commit to `.github/release-request.json` (schema 2, profile windows-portable, exact preceding source SHA, PR 20, tag v2.0.0) with the marker `[verify windows release]` requests the release. Ordinary development commits do not request CI.

One verification job checks the existing toolchain, frontend types/tests, Rust tests, builds the portable package, verifies the extracted CLI and runs the portable transaction and CLI contracts. It stages the verified ZIP and SHA256SUMS in a one-day artifact. The separate publication job retrieves that exact package, verifies both checksums and the unchanged PR head, creates a draft GitHub Release, verifies server-side asset digests, binds the tag to the tested commit, then publishes. It does not rebuild or install tools. Failed checks block publication; existing public releases are never overwritten.

The initial public release is Windows x64 Portable only. The integration PR remains open until the deferred cross-platform acceptance and merge; the release tag identifies the exact tested development commit. Windows GUI manual acceptance and future-version self-update remain to be tested by the owner. The release is not signed with Authenticode.

## Previous failed attempt

Run 48784292531 failed on Windows before compilation because the explicitly selected Bash shell resolved to Windows' WSL launcher and could not open the temporary script path. Linux compilation also exposed a missing test-only DirBuilderExt import; two macOS fixtures used a symlinked temporary-directory ancestor, rejected by the production safety check. The import and canonical fixture path were corrected; these Unix fixes are not yet reverified and no Linux/macOS jobs are requested. The previous mixed-hosted workflow is superseded.

Keep package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock and src-tauri/tauri.conf.json versions consistent for future releases. Redesign the paused multi-platform gates once the owner provisions native runners. Do not treat this Windows-only release as cross-platform verification.
