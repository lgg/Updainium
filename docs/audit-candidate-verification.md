# Verification-only Windows workflow

The only application producer is .github/workflows/audit-candidate.yml. It accepts the historical audit/fix-29 and stable versioned release branches. Trigger only an explicit isolated .github/audit-ci-request.json request commit with marker [verify audit candidate]. No merge or publication permissions.

Preflight reads the actual tracked input fingerprints and authenticated prior Actions job results. Successful application, native, CI/site contracts, compiled binaries, ZIP and individual integration suites can be reused across commits and branches. A documentation-only merge does not invalidate application or ZIP evidence. The original archive is checked against its authenticated SHA-256; a partial integration retry uses the same bytes. With a fully verified matching package, build, package and integration jobs are skipped.

See RELEASE.md for the change matrix, trust model and publication-only path. Historical exact-tree audit records document the old policy; they are not current execution instructions. No automatic release is authorized by an audit request. Full installed GUI/WebView acceptance, real self-update, live Pages and deferred platform checks remain distinct from the automated Windows gate.
