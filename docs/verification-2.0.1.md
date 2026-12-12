# v2.0.1 verification — current candidate

Authority: #18, #23, #24, #26; the older verification-2.0.0.md is historical and its hosted matrix and owner-before-merge instructions are superseded. Preserve its substantive regression cases. No execution is implied by listing a case here.

| Area | Source/contract cases for the single approved Windows candidate | Native acceptance or boundary |
|---|---|---|
| Provider and credentials | provider_http.rs scope/cache/rate/cancellation; private_provider.rs exact asset and redirect policy; release_native.rs shared selection fixtures; download_control.rs identity, resume and cancel | Test only synthetic credentials; do not publish secrets. |
| Versions, identity, CLI | versionComparison.test.mjs, versionPolicy.test.mjs, numeric-version-gate.json, prerelease-precedence.json, extraction-template-parity.json, external-cli-windows.ps1 and extracted verify-cli.mjs | Same release tag and same asset identity; native package managers retain their own comparison evidence. |
| Portable, installers, storage | portable-windows.ps1 standalone EXE/ZIP, rollback/relocation/recovery, modified evidence and ADS; ghost-zip-integration.ps1 pinned real archive; archive.rs and installer_location.rs fixtures; storage.rs bounds | Native signing, install and file-system semantics on owner-provisioned platforms tracked by #24. |
| Native inventory/startup | package_managers/actions.rs/query.rs/process.rs, inventoryLink.test.ts, inventoryReconciliation.test.ts, startupContract.test.ts, startup-runtime.test.ts, manager fixtures | No native mutation on user's actual installed software; use disposable fixtures. Unsupported or incomplete observations are not proof of absence. |
| Queues/automation/UI | operationCoordinator.test.ts, automaticConsent.test.mjs, automaticUpdates.test.mjs, automationPolicy.test.mjs, automationJobs.test.mjs, batchGate.test.mjs, automation_runner.rs | Native authorization and durable history claim precede execution. Manual UI/desktop acceptance tracked by #24/#26. |
| Settings/backup/sync | backup.test.mjs, gistSyncCycle.test.mjs, gistSyncJournal.test.ts, settingsModel.test.mjs, backup.rs/external_store.rs and appearance.rs | Exact revision, portable preferences vs device consent, restore and recovery; verify native vault and atomic replace on each OS. |
| Catalog/theme/plugin | sharedCatalog.test.mjs, catalogNotifications.test.mjs, themePreview.test.mjs, theme_package.rs, theme_manager.rs, plugin_import.rs, pluginContracts.test.mjs | Public/private credentials scoped; remote CSS palettes inert; local JS explicitly trusted. |
| Site/release | site.test.mjs, releaseGate.test.mjs, releaseWorkflow.test.mjs, static route/assets, manifest version parity, artifact hashes and exact merged-tree proof | Live Pages publication follows stable release, not source verification. |

Run one explicitly authorized release request on updainium-runner-win-ci after audit closure. Require all frontend type checks including warnings, all existing tests, native Rust tests, one portable build, extracted CLI checks and Windows transaction/Ghost fixtures. Do not separately dispatch the development CI for this candidate. See RELEASE.md. Owner native acceptance for Linux/macOS Intel/Apple Silicon, manual Windows GUI and real self-update remains #24; record unverified behavior accurately and do not claim those binaries are available.

Do not close #18 or #23 solely because sources or fixture files exist. The final audit report and traceability matrix identify the remaining source review and execution gates.
