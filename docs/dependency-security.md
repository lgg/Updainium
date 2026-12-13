# Dependency security evidence

This fork uses the committed npm and Cargo locks, including target-specific dependencies and the pinned GTK fork. A dependency inventory describes the resolved graph; it does not by itself prove runtime reachability, license compliance or absence of vulnerabilities.

## v2.0.4 candidate remediation

Registry metadata and dependency constraints reviewed on 2026-12-13 using the public crates.io API. All four selected versions were reported non-yanked. Existing compatible locked dependency edges were retained; `url` 2.5.9 requires `form_urlencoded` ^1.2.3, so that dependency was updated in the same change.

| Package | Previous | Selected | Reason |
| --- | --- | --- | --- |
| serde_json | 1.0.151 | 1.0.157 | RUSTSEC-2026-0649, -0650, -0659 |
| url | 2.5.8 | 2.5.9 | RUSTSEC-2026-0592 |
| rustix | 1.1.5 | 1.1.6 | RUSTSEC-2026-0486 |
| form_urlencoded | 1.2.2 | 1.2.3 | Required by selected url version |

Registry checksums are recorded in Cargo.lock. Source: [serde_json](https://crates.io/api/v1/crates/serde_json/1.0.157), [url](https://crates.io/api/v1/crates/url/2.5.9), [rustix](https://crates.io/api/v1/crates/rustix/1.1.6), [form_urlencoded](https://crates.io/api/v1/crates/form_urlencoded/1.2.3). The lock edit is not a successful Cargo resolver or compilation result. Require locked resolution and final native verification before publishing.

The previous full OSV inventory review is recorded in [issue #35](https://github.com/lgg/Updainium/issues/35). Maintenance-only notices for chrono, proc-macro-error, zbus_names, zvariant and zvariant_derive must remain explicitly tracked; they are not classified as confirmed exploitable vulnerabilities. The GTK3 Git patch requires separate provenance review against RUSTSEC-2024-0429. A fresh advisory check is independent of binary compilation.

## Producer gate

The single candidate producer has an independent locked-dependency stage. It resolves Cargo metadata with `--locked` for the whole graph (not just the Windows runtime), inventories npm lock paths and registry integrity, checks license expressions and queries OSV in bounded batches. Unknown advisory IDs, malformed/incomplete responses and unreviewed licenses fail the gate. The report retains exact lock hashes and package identities; maintenance-only dispositions are specific to package/version/advisory and expire on 2027-01-13. Publication requires successful compatible evidence not older than 24 hours; refreshing only this proof does not rerun compile or application tests. A license eligibility result is not a declaration that all notices have been distributed.

The pinned GTK fork commit [ea720152](https://github.com/jcfs/gtk-rs-core/commit/ea720152f28e293ef4362ee844ee5cc499f32d2a) was inspected: the actual VariantStrIter::impl_get backport changes the out pointer to a mutable variable and passes `&mut p`, matching the documented UB fix. The gate checks this exact source and six Git lock entries from the resolved graph. This is specific backport provenance, not general proof that the archived GTK3 stack has no vulnerabilities.

The R06 dependency review identified `libbz2-rs-sys` 0.2.7 as the only unreviewed license expression. The [SPDX bzip2-1.0.6 text](https://spdx.org/licenses/bzip2-1.0.6.html) permits redistribution subject to retaining the required notices, accurately identifying origin and marking modified source. The exact SPDX identifier is now eligible; unknown expressions remain blocked. The offline distribution-notice collector and packaged CLI notice check still apply. The failed review artifact is diagnostic only and cannot authorize publication.
