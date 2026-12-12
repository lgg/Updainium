# Catalogs and website — development status

The currently published Windows portable v2.0.0 predates these changes. The implementation is in PR #20; #22 and #23 remain open until their requirements and acceptance checks are verified.

## Catalogs

Open Catalogs from the library. Review a public HTTPS URL, a local JSON manifest, or an exact GitHub repository/ref/path with the existing GitHub credential. A preview or deep link never installs applications or grants subscription consent. Review compatible variants, select at most 100, and add explicitly. Existing tracked sources remain unchanged.

Subscriptions are manual by default. Opt in to automatic checks and choose an interval from 1 to 720 hours. Private refresh requires the same credential scope; access failures or changed credentials require review. Public cached manifests have a shared 512 KiB budget; private manifests are memory-only and are not exported. Backups restore public subscriptions paused. Exports of library, favorites, category, or selected applications exclude explicit private sources and machine execution details. Review the JSON before saving or publishing.

See the source schema and example in site/catalog-schema.json and site/example-catalog.json. The supported repository variants are GitHub, GitLab.com, Codeberg, and exact supported native manager identities; other platforms can be represented as metadata.

## Static website

Source: site/ in the integration branch. Deployment snapshot: gh-pages branch, root, including six existing real screenshots (light/dark) from static/. No new screenshot was represented as a capture from the current release. The site has English pages, theme preferences, language selection with English fallback, docs navigation and search, and verified release-asset selection. All 55 relative resource links across the four HTML pages were checked against the deployment tree.

The Pages setting could not be read or changed through the available GitHub connector. Enable Settings → Pages → Deploy from a branch → gh-pages → /(root), subject to the owner's deployment/runner policy. Then confirm the actual site URL and smoke-test desktop/mobile, download selection, navigation, and the light/dark theme. Do not mark the site live before the real URL works. Future deployments should copy the site/ tree and matching assets; do not use a hosted CI build.

## Remaining verification and scope

- New TypeScript/Rust/Svelte code and regression tests must be run on the approved Windows self-hosted runner; no new CI was dispatched during this code pass.
- Independent credential references for multiple private catalog accounts, durable private offline behavior without exposing revoked content, full private-entry diff and mocked HTTP/credential-revocation integration coverage need completion/review.
- Full localized site and interface are part of #19, not the current English site.
- #24 tracks manual acceptance separately. Do not overwrite the existing v2.0.0 release; publish a distinct follow-up version only after verification.
