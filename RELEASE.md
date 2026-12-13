# Windows CI and releases — reuse by actual inputs

**One producer, one publisher.** GitHub-hosted windows-2022 only; Windows x64 Portable ZIP and SHA256SUMS only. No installer or other-platform builds. The publisher never runs application tests, compiles or repackages.

## Input-scoped evidence

The verification planner in scripts/ci-evidence.mjs compares Git tracked file paths, modes and blob content hashes for each stage, not commit or branch names. SHA-256 fingerprints cover the Windows stable profile and the actual stage inputs. Unknown runtime paths are conservatively included. The repository has three JavaScript groups: app, release contracts, and site contracts. Site and release documentation can require lightweight site/contract checks but cannot invalidate native or binary evidence.

| Change | Work that may be needed |
| --- | --- |
| Merge, rebase or request-only commit with identical inputs | None; preflight reuses evidence |
| README / docs / site | Site contracts only when their inputs change; existing app, native and ZIP remain valid |
| Release workflow / CI contract tests | Release contract tests, not Rust or app compilation |
| Application JS test file | Application test group/typecheck; existing binary and native evidence retained |
| Native or frontend runtime/dependency/manifest change | Affected checks and binary build; version changes are real binary inputs |
| CLI integration test | CLI integration only, against the existing ZIP |
| Portable/Reclaim test | The two suites sharing that script only, against the existing ZIP |
| Missing ZIP but retained compatible compiled binaries | Package those binaries; no compilation |
| Expired or missing proof | Only the missing stage is eligible to run |

The planner reads completed same-repository push runs of the verification workflow via authenticated Actions APIs. Failed jobs and untrusted workflows cannot supply passing evidence. Successful stages in a partly failed run can still be reused. The known historical verification recipe is explicitly supported, including the 2.0.2 run produced before this migration. Later direct results are matched against the relevant job recipe, not an unrelated workflow edit; reused evidence also requires the compatible planning policy. Changes to evidence policy can invalidate a reuse chain, but actual successful jobs with unchanged recipe and inputs remain eligible. Native input keys exclude ordinary frontend UI source and retain shared data, native source, manifests, fixtures and build configuration. Literal Rust include dependencies are checked before planning. Historical runs are not rerun merely because their head SHA differs.

Artifact IDs, producer runs and the GitHub archive SHA-256 are checked against the Actions API. The downloaded archive is hashed before extraction; only expected filenames are accepted, and the original inner ZIP and SHA256SUMS are verified. No rebuilding, recompression or rewriting of a reusable ZIP. For a partially successful integration run, the same ZIP bytes can be handed forward; only unverified suites execute. If every suite has passed, the original ZIP is referenced directly and both build and package jobs are skipped. New binaries and ZIP artifacts are retained for 90 days. If storage expires, only missing evidence/artifacts can require work; no claim that an expired binary can be recovered.

## Verify (no merge or publication)

Finish the code and tests. On release/vMAJOR.MINOR.PATCH, push one isolated change to .github/audit-ci-request.json:
```json
{"schema":1,"profile":"windows-audit-only","sourceSha":"<preceding source commit>"}
```

Use commit marker [verify audit candidate]. The request SHA authenticates which source is being reviewed, not whether old successful computation can be reused. Preflight derives the content-based plan and records the source run IDs and artifact IDs. The only producer is .github/workflows/audit-candidate.yml; it has read-only permissions. All unchanged successful stages are skipped. Do not trigger a second request for an in-progress candidate. For transient failures use failed-job retry on the existing run; do not make a source commit merely to retry infrastructure.

## Publish existing ZIP

Only on explicit publication authorization:

- For an unmerged, ready PR, use the existing isolated .github/release-request.json schema 4 request with marker [verify windows release], current PR number, tag, branch, authorized preceding source and current master base. This authorizes the merge, not a new verification run.
- For an already merged master, run **Publish existing verified Windows portable** manually on master, enter the stable tag matching the version and optionally a prior Actions verification run ID. No new PR or artificial source commit is needed.
- The publication workflow finds compatible prior application/native/integration evidence and a retained ZIP; if missing, it stops before merging or publishing. Verify only missing inputs first. It never silently rebuilds or retests the app.
- Exact checkout/current PR/base checks protect authorization and prevent concurrent changes during merge/publication. They do not compare the artifact's producer commit/tree with the publication commit. Compatibility is determined by input fingerprints. The stable tag targets the authorized current master; release notes identify the actual producer run/artifact/source SHA.
- The publisher checks the manifests, original artifact bytes, exact two release assets, tag and latest stable readback. Existing tags/assets are immutable. If a matching draft exists after an interrupted release, resume publication without rebuilding. Manual GUI acceptance and real self-update remain separate audit criteria.

Publication files: Updainium_x64_portable.zip and SHA256SUMS. Binaries are unsigned. The older v2.0.1 compatibility alias remains historical; do not mutate it. Website/Pages publication is separate in `.github/workflows/pages.yml`: master-only static source, successful publisher completion or relevant site changes, no application tests/build. Exact merged release refs are retired only after ancestry, head and open-PR checks; historical branch cleanup is documented in docs/legacy-retirement.md. All retired duplicate application workflows remain removed.

## Reviewed release toolchain

The Windows producer pins Node.js 24.23.0 and Rust 1.100.1 (rustc commit 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf), with npm 11.21.3 verified on native/build jobs. These are the observed successful versions in [the previous producer run](https://github.com/lgg/Updainium/actions/runs/49070516978), not an arbitrary moving stable alias. The runner reports its image identity and exact compiler/runtime; action implementations are SHA-pinned. A deliberate toolchain revision changes the affected job recipe and requires compatible evidence. The compile-only script is separate from the packaging script: changing ZIP assembly does not by itself invalidate the raw binary input fingerprint. Native probes and coverage remain within the single native verification stage.

The dependency stage is independent of application/native tests and compilation. Publication additionally requires a successful exact-lock advisory/license inventory from the previous 24 hours. An expired security proof is refreshed through the same candidate producer without rebuilding compatible binaries; unknown advisories or unreviewed licenses block release. See [dependency security](docs/dependency-security.md).

### Offline distribution notices

The Windows compile stage collects local locked dependency notices and the pinned fxtranslate source provenance before embedding the bundle in both binaries. The exact ZIP integration checks the offline CLI notice output. No extra entry is added to the three-file ZIP. Unknown license texts or an incomplete bundle block distribution. GUI export and independent live-device verification remain separate from the automated CLI test. Security evidence must still be fresh at publication, not just at preflight.
