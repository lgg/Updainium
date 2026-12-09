# Verification for 2.0.0 (development candidate)

This document is a release gate, not evidence that checks have passed. Do not start CI until the remaining implementation work in #18 is complete.

- Preserve all 1.8.0 and 1.9.0 regression and release gates: [verification 1.8.0](verification-1.8.0.md) and [verification 1.9.0](verification-1.9.0.md).
- Check startup inventory adapters on disposable Windows, macOS and Linux fixtures. Distinguish runtime, startup modes, incomplete inventories and duplicate identities. Exercise cancel, timeouts, permission denial, stale revisions, XDG user ownership and systemd user-unit review. Never mutate real system/security services in tests.
- Measure managed roots and retained package files on isolated fixtures. Test ownership mismatch, links, mount boundaries, interrupted operations, overlapping roots, partial counts, changed file hashes and cache candidates that become protected between preview and deletion.
- Exercise Linux AppImage installation, update, rollback, launch, logical uninstall, process detection and interruption recovery using disposable known packages and separately preserved user files. Confirm path restrictions and retained/retired cleanup. Verify target architecture and actual native behavior.
- Add separate targeted verification for the remaining relocation, adoption, installer capability, shortcuts, leftover cleanup and additional portable formats before the final candidate.
- Run the full frontend and Rust checks, target builds and packaged CLI smoke tests on the exact candidate. Owner acceptance is required before merge and publication.
