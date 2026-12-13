# Changelog

## v2.0.4

Source version. The [release page](https://github.com/lgg/Updainium/releases) is authoritative for publication and downloadable assets. Scope: consolidated fixes tracked in [#35](https://github.com/lgg/Updainium/issues/35) after the [v2.0 audit](https://github.com/lgg/Updainium/issues/34).

- Bound foreground and background download time, cache space, cancellation and ownership. Retain the native operation lease until the actual worker or child settles.
- Improve exact-version and native-revision authorization, recovery journals, portable replacement and scheduler safety.
- Separate private catalog transport from the committed subscription baseline, fence credential changes and persist notification handoff intent.
- Reject ambiguous, partial and malformed provider, manager, keymap and release-date evidence rather than treating unknown state as success.
- Pin reviewed build tools, refresh locked dependency advisory evidence, separate compile/package proof, and verify exact portable binaries and ZIP contents.
- Preserve the three-file Windows x64 portable distribution format and include offline license and corresponding-source notices. Record the pinned vendored translation engine provenance.
- Remove redundant internal aliases and align documentation, website and source manifests.

The automated Windows producer and exact-artifact publisher are documented in [RELEASE.md](RELEASE.md). Independent live device, GUI and Pages acceptance remains tracked in [#24](https://github.com/lgg/Updainium/issues/24). No claim of release or completed manual acceptance is made by this source changelog.

## v2.0.3 and earlier

See the [published release history](https://github.com/lgg/Updainium/releases).
