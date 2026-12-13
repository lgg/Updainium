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
