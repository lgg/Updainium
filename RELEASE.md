# Release procedure — GitHub-hosted Windows

GitHub Releases is the distribution channel. Use GitHub-hosted windows-2022 runners for the authorized Windows candidate; provision Node 24 and stable Rust x64 explicitly. No duplicate builds. Other platforms remain paused. Artifacts expire after one day.

## v2.0.1 candidate

After the complete audit, reconcile PR #20 with current master and mark it ready. Verify the base is an ancestor of the candidate. Only after explicit authorization, make an isolated commit changing **only** `.github/release-request.json` with schema 3, profile windows-portable, pr 20, tag v2.0.1, sourceSha equal to the exact preceding source commit and baseSha equal to the current master SHA. Use the existing release trigger marker. Do not edit the request file during ordinary source work; do not dispatch the development CI for the same candidate.

The dedicated release workflow verifies the isolated request, current ready PR, exact head/base, ancestry, manifest version and absent conflicting tag/release before compilation. All frontend, Rust, static-site, Windows transaction, CLI and pinned Ghost ZIP checks run on GitHub-hosted windows-2022. The package is built once; the extracted CLI is verified. The verified job emits the Git tree and independent ZIP/checksum digests. The publication job compares those outputs to the downloaded one-day artifact before mutation.

The publisher merges with the verified head SHA and merge-commit method. It requires the exact two authorized parents, identical tested tree and master at the merged commit. If the base moves or the merged tree differs, it refuses publication. GitHub must permit merge commits and the workflow token needs contents/pull-requests write permission for the publisher. A scoped Actions token may omit the repository merge preference; an explicitly disabled setting blocks preflight, while an omitted field defers enforcement to the explicit merge-method API and mandatory exact merged-tree/parent verification. No extra administration permission is requested. Repository protection may require owner action; do not bypass it. A retry of an already merged candidate verifies the same tree and parents; an existing public release is read-only, never overwritten. The new tag points to the merged commit; the ZIP is not rebuilt. Verify remote uploaded asset digests, names, tag and stable published status. v2.0.0 is immutable.

After publication, use the exact release checkout to build the static Pages site with the explicit published mode; see docs/website.md. Manual GUI acceptance, real self-update and native macOS/Linux verification remain #24. Windows binaries are not Authenticode-signed.

## Historical v2.0.0

The first Windows-only release was published from the tested development commit before merge, under the superseded schema 2 flow. Do not repeat this workflow or move the existing tag. Earlier mixed-platform CI failed due to a Windows WSL Bash invocation and Unix fixture issues; native macOS/Linux checks remain deferred.

Keep package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock and src-tauri/tauri.conf.json synchronized.

On a publisher failure, rerun only the failed publication job while the verified artifact remains available. The artifact name is tied to the verification attempt and both digest outputs; do not rebuild merely to retry a network or publication error. A full rerun after successful publication is rejected during preflight. If retention expires, a new authorized build of the exact candidate is required. Draft asset URLs are not treated as public URLs until stable publication readback. The release gate checks for the latest stable release after publishing.

The source checkout must remain clean before packaging and after Windows checks, with the original commit still checked out. The package digest captured immediately after ZIP verification must match the staged ZIP after all native tests; the publisher also checks its clean checkout before any mutations. The merge API accepts an exact head SHA but does not support a base-SHA compare-and-swap; keep master frozen during the authorized run. A concurrent base change is rejected on preflight or post-merge verification and cannot authorize publication. Do not retry by weakening the tree/parent gate.

The Windows portable worker transport regression checks run before compilation. The full portable transaction suite still runs against the built candidate; redirected stdin must use UTF-8 without a preamble, stdout must be valid JSON, and stderr/exit status are verified separately.

The early reclamation regression uses a clean generated PE fixture and the real Windows worker, including explicit ACL rejection, successful reclamation, stale journal rejection and one-tree/multi-tree recovery. Only disposable test ACLs are normalized. The full ZIP-based transaction suite remains mandatory after packaging.

Keep the Windows feature list in Cargo.toml in Tauri CLI canonical formatting (comma followed by a space). The build tool rewrites noncanonical manifests even when feature values are unchanged. The clean-checkout gate remains mandatory and prints changed paths instead of reverting or ignoring source changes.
