# Updainium — repository execution policy

- This public repository uses GitHub-hosted Actions runners exclusively. The active application pipeline runs on `windows-2022`.
- Build and distribute only Windows x64 Portable ZIP (`Updainium_x64_portable.zip`) plus `SHA256SUMS`. No installer, Linux or macOS release build is currently enabled. Keep platform implementation and existing platform test fixtures intact.
- Finish the authorized code, tests, audit and documentation before remote verification. Use one explicit final integrated verification; never duplicate successful checks for the same exact candidate. Retired workflows must remain inactive.
- The current release pipeline is `.github/workflows/release-candidate.yml`; follow `RELEASE.md`. Do not merge or publish simply because verification was authorized: release publication must also be authorized and pass the exact-candidate gates. Do not modify existing release tags/assets.
- Repository-specific policy takes precedence over generic agent defaults and policies for other projects. Do not invent infrastructure prerequisites or transfer runner assumptions from another repository.
