# Verification for 1.9.0

This checklist describes the required verification, not completed tests. Run after the code is complete on the exact candidate commit.

- Run npm ci, npm test, npm run check, npm run build, and cargo test --locked --manifest-path src-tauri/Cargo.toml. Do not waive failed assertions.
- Run the existing Windows portable regression suite and the [1.8.0 checklist](verification-1.8.0.md).
- Verify Windows, macOS and Linux CLI JSON against a clean temporary catalog, the installed distribution and the target-specific companion archive. Check version, architecture, checksums and GUI dispatch.
- With all native managers disabled, verify no background queries run. Enable one installed manager and inspect discovery, import preview, exact identity/scope, update state, partial output, cancellation, pin/skip, and duplicate handling. Test supported operations only on disposable applications and check their native inventory. Exercise disabled and unsupported paths, failed privilege prompts and state changes between confirmation and execution. Do not install every manager just for the smoke test.
- Check direct tracking independently, private GitHub/GitLab/Gitea/Forgejo with restricted test credentials, token revocation, rejected redirects, transient retry and asset verification.
- Check JSON v1 migration, v2 preference round-trip, rejected unsafe fields and appearance restore rollback. With two separate catalogs and a disposable Gist, exercise first sync, unchanged checks, local-only changes, remote-only changes, divergent edits, changed main selection, manual overlap, cancellation and credential removal. Verify no local installation permissions or secrets are exported.
- Run final CI and Verify on the exact candidate, review evidence and obtain owner acceptance before merging/publishing. Publication requires the existing exact-commit verification gate.

The main CI is manually dispatched after code completion and runs the frontend checks once, then the Linux, Windows, Intel macOS and Apple Silicon macOS build/test matrix. Windows portable packaging requires a trusted Windows x64 self-hosted runner with the additional `updainium` label; there is no hosted fallback. See [development profiles](verification-2.0.0.md). Windows portable transaction tests use the compiled extractor; Unix CLI checks run against both the built binary and the extracted companion archive. The focused Unit tests workflow remains manual to avoid duplicate automatic jobs. CI produces candidate artifacts; Verify and Publish retain their separate release authorization roles.
