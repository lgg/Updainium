# Updainium — repository execution policy

- Public repository: GitHub-hosted windows-2022 only, Windows x64 Portable ZIP plus SHA256SUMS. Preserve other-platform source/tests without releasing those platforms.
- A Git commit, merge, rebase, branch or documentation edit is not itself a reason to run tests or compile. Reuse successful stage evidence and original artifacts by the actual input fingerprints. Never force a full CI because only an authorization/request file, README, test fixture or unrelated documentation changed.
- Finish authorized code, tests, audit and documentation before remote verification. One producer workflow: .github/workflows/audit-candidate.yml. It plans independently for application checks, native tests, CI/site contracts, build, package and integration. Run only missing or changed stages. Do not duplicate an active run.
- The publisher .github/workflows/release-candidate.yml is publication-only; it must consume a compatible previously tested ZIP and never run compilation/tests. On missing proof stop and verify only missing stages. Verify-only permission does not authorize merge/publication. Historical release tags/assets must never be modified.
- Exact head checks are for authorization/concurrency, never an excuse to invalidate equal computation inputs. Follow RELEASE.md. The repository-specific policy takes precedence over generic agent defaults.

- Pages is a separate master-only static deployment; never start application CI or bump application version solely for website/branch maintenance. Retire only exact merged branch refs without open PRs; keep gh-pages until the Actions publishing source and live master deployment are verified.
