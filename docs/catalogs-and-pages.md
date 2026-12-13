# Catalogs and website

Catalogs, subscriptions and themes are part of the stable v2.0 line. See the [latest Windows x64 Portable release](https://github.com/lgg/Updainium/releases/latest). The v2.0.4 source contains the follow-up fixes tracked in #35; see the published release and #24 for independent manual acceptance. A source change or a passed automated fixture is not itself a published release.

## Catalogs

Open Catalogs from the library. Review a public HTTPS URL, a local JSON manifest, or an exact GitHub repository/ref/path with the global GitHub API token or a separately approved dedicated token. A preview or deep link never installs applications or grants subscription consent. Review compatible variants, select at most 100, and add explicitly. Existing tracked sources remain unchanged.

Subscriptions are manual by default. Opt in to automatic checks and choose an interval from 1 to 720 hours. Private refresh requires the same credential scope; access failures or changed credentials require review. Public cached manifests have a 512 KiB per-snapshot limit and an 8 MiB aggregate budget. Private offline reuse is opt-in and requires a previously reviewed scope: accepted snapshots and a diff baseline persist in a separate bounded device cache (user-bound DPAPI on Windows, owner-only file permissions on Unix). Known revocation or changed credentials cannot authorize stale content. Private subscription references and cache are omitted from portable backups; public subscriptions restore paused. Public exports exclude private catalog provenance and machine execution details. Review JSON before publishing.

The authoritative credential, refresh and notification contract is [shared-catalogs.md](shared-catalogs.md). See the [schema](../site/catalog-schema.json) and [example](../site/example-catalog.json) for format details. Unsupported platform entries are metadata, not installation permission.

## Static website

The canonical source is site/ in master. [website.md](website.md) describes the master-only static build and Pages deployment workflow. The six historical screenshots are explicitly labelled, not represented as current GUI evidence. The site has English pages, theme preferences, language selection with English fallback, docs navigation/search and verified release-asset selection.

The master-based build passed in Actions run 49069986931 (132 links, 25 sections). GitHub Pages still requires the repository owner to select Settings → Pages → Source → GitHub Actions, then run Publish master website on master. The existing gh-pages ref is retained until a verified live deployment. No application compilation or tests are required for website-only publication.

## Remaining verification

The shared Windows automated CI has exercised catalog schema, backup and credential/transport fixtures. Actual device vault use, account rotation, offline/restart and mounted UI behavior, as well as live site/download checks, remain in #24. Code/audit gaps remain in #18; full localization is #19. See the exact run evidence in the roadmap rather than treating an old source checkpoint as current release status.
