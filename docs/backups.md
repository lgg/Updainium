# Settings backups

Open **Settings → Import and export** to save or load `updainium-settings.json`.
Version 2 backups contain tracked repository URLs, stable native package source identities, provenance/authority classifications, asset and release preferences, library organization, favorites, sorting and rollback retention. Library organization is normalized to at most 100 categories and 30 categories/tags per application; labels are bounded to 64 UTF-16 code units. The native outbound validator also rejects duplicate or untrimmed labels, unknown category assignments and orphaned IDs. Release caches, downloaded files, local paths, launch arguments and environment, arbitrary plugin data, account selections, and credentials are excluded. Startup, background and automatic download permissions stay local. Version 1 JSON and Gists remain readable, but unsafe legacy fields are discarded. Imports validate before preview; merge keeps matching URLs, and replace replaces the catalog after confirmation, preserving the local managed-installation identity and launch configuration of matching sources. Unrelated applications never inherit another local application’s ID. Applying portable library preferences is optional. Review file preferences when moving to another operating system. For matching existing managed installations, replace preserves their local package format, filename/architecture selection and any asset-dependent version extraction, so a backup from another OS cannot switch an installed application's archive lifecycle. New entries receive the imported tracking preferences without a local managed path. Locally bound non-manager sources restore tracking-only on a different device, and legacy direct native identifiers are discarded. Existing local classification and launch configuration are preserved for matching same-device entries. Explicit review is required before re-establishing a device-local execution binding. A deliberate local change of package format remains subject to installation checks. Backups are limited to 5 MB.

## GitHub token connection

GitHub backups use a personal access token. Click **Create GitHub token** in
Settings to open GitHub's classic token creation page with the `gist` scope and
Updainium description selected. Choose an expiration, generate the token, paste
it into Settings, and click **Connect token**. A fine-grained token with Gists
read/write permission also works. No OAuth app registration is required.
See [GitHub's token documentation](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens).

Tokens persist in this computer's OS credential store: macOS Keychain, Windows
Credential Manager, or Linux Secret Service. Linux needs an available Secret
Service (such as GNOME Keyring or KWallet). Saved credentials are loaded when
opening Settings, so restarting the app does not require signing in again.
Disconnect removes both saved and in-memory credentials. Tokens are never saved
in localStorage, sent to raw gist hosts, or included in JSON or gist exports.

## Gist migration

After connecting with a token, the app finds your existing Updainium backup gists.
Opening Settings does not contact GitHub: it reuses the list loaded earlier in
the current app session. After restarting the app, click **Load backups** to fetch
the list; click **Refresh** when you want to check for remote changes. If there
is only one, it becomes the main backup automatically. If there are several,
choose the main backup once; the choice is remembered locally per GitHub account.
Existing gists are never deleted or combined automatically.

With no existing backup, choose **Secret** or **Public** and click **Create backup**.
With a main backup selected, **Update backup** becomes the primary action. Updates
reuse the same gist, preserve its visibility, and retain older revisions in GitHub's
history. Before confirmation, the app fetches the latest update time. Before
uploading, it checks that the revision has not changed since that review; a newer
revision asks you to refresh and review again. Existing Gists are updated using an installed Git executable and a single-branch exact revision lease. The new commit is a child of the reviewed revision, preserves other Gist files, and is pushed only if the remote branch still has the reviewed revision. No remote files are checked out. GitHub does not guarantee conditional REST PATCH for Gists, so the app does not fall back to a potentially destructive REST update. Creating a new Gist still uses the REST API. If Git is unavailable, install it separately or export JSON; the app never installs Git automatically. After a cancelled or ambiguous push, refresh before retrying.

**Restore backup** loads revision history. Choose **Latest version** or a dated
older revision and click **Preview restore**. The existing import preview lets you
add missing apps or clean and replace the catalog, and optionally apply portable library
preferences. Restoring an older version only changes local data; it does not rewind
the gist. **Open gist** opens the main backup in your default browser.

**Create a separate backup** is an optional action for a different app collection.
It becomes the main backup while the previous gist is kept. Secret gists are
unlisted but anyone with their link can read them; public gists are visible to
everyone and discoverable on GitHub.

To import someone else's catalog, paste a gist URL or ID under **Import from a
shared gist**, without signing in. Shared imports default to keeping your portable library
preferences. Upload and restore are manual. Disconnecting removes the local
session and saved credentials without deleting gists or revoking the token on
GitHub. All GitHub requests show a cancellable progress dialog.

GitHub calls happen in the Rust backend to avoid WebView CORS restrictions.
Requests use HTTPS, timeouts, bounded responses, and disabled redirects.
See [GitHub's Gists API](https://docs.github.com/en/rest/gists/gists).

## Validation

```sh
node --test tests/*.test.mjs
npm run check
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

Live token connection and gist operations require a real GitHub token. For a
manual check, export a catalog, merge and replace it from JSON, sign in, create a
gist, update the same gist after confirmation, and restore both the latest and
an older revision. Verify your main gist selection survives reopening Settings. Verify cancelling a file dialog
or import leaves the catalog untouched; malformed JSON shows an error; cancelling
restarting the app keeps your account connected;
both public and secret creation respect the chosen visibility; shared gist imports
work while disconnected; and disconnect requires signing in again.

## Optional automatic Gist backups

Enable automatic backup only after selecting an owned Gist and detecting Git. The schedule runs while Updainium is running (including its optional tray mode) and is disabled by default. It records a local account/Gist-specific baseline of the validated portable content. Identical content is a no-op; local-only changes use an exact remote Git revision lease. On the first divergent check, incoming changes, or simultaneous edits, the schedule pauses. Use the existing manual Restore backup preview or Update backup confirmation to resolve the conflict, then Check now. No remote catalog is imported automatically. Disabling or disconnecting cancels scheduled requests. A cancelled push may already have reached GitHub: check remote state before retrying. Local sync settings, baseline and credentials are excluded from exports. Read/network errors back off until the next permitted check. An uncertain write pauses the schedule for manual review; Check now can recognize identical content but cannot perform an automatic upload while review is pending.

The release-notes translation language is portable when library preferences are applied. Translation model/download consent is never exported; restoring a different language disables translation until it is explicitly enabled on this device. Free-form library search filters remain local because they can contain sensitive text that is not represented by the backed-up source identities.

Update-check intervals are portable, but restoring them requires a separate unchecked-by-default consent. Notification and pre-download permissions, enabled native managers, installer interaction/architecture options and sync state are local-only. Matching native tracking entries retain their own local installer options. Gist comparison remaps device-specific catalog IDs to canonical source identities, so importing a catalog on a second device does not by itself create a sync conflict.

Manual import, upload and main-backup changes suspend scheduled Gist synchronization until the operation completes. A scheduled check must still match the locally selected main Gist. Native initial installation version and channel selections stay local alongside architecture and interaction preferences.

Private repository identities may be sensitive even without credentials. A local JSON export can include them. Gist uploads require separate explicit consent when the backup contains private repository names/URLs; the automatic setting is per selected Gist and off by default. Secret Gists are not encrypted or access-controlled backups. Never share a Gist link containing sensitive repository identities.

Manual restore clears the automatic sync baseline and pauses the schedule for review; checking again only adopts a matching remote or requests review, never treats an old restore as a routine local change. Selecting another main Gist or another account revokes the old synchronization opt-in. Matching local installation bindings are preserved during replace; ambiguous duplicate ownership blocks restoration, and the combined catalog is subject to the 1,000-entry limit. Partial backups that omit library labels retain valid local labels but discard references to removed entries.

Scheduled Gist reads and uploads also validate the persisted device-local account, selected main Gist and consent in Rust, before the network operation and again before a leased write. Passing a frontend flag alone cannot authorize private identity sharing.

Manual Gist operations and local restores use a single exclusive gate: queued manual operations prevent automatic synchronization from starting, and wait for an active automatic request to settle. A manually uploaded revision that cannot be confirmed pauses automatic writes for review; it is not treated as a successful synchronization baseline.

Automatic Git writes require a valid persisted baseline and a resolved review state in the native backend, not just the frontend. The account and local Gist permission are rechecked directly before the leased push. The native Git worker holds the same exclusive write lease as its async request; cancelling or switching to manual sync waits for that lease to settle, and overlapping writes are refused. Cancellation can still leave an uncertain remote outcome if the push already reached GitHub. Git helpers use bounded native process containment, opened output handles, and iterative scratch-directory resource accounting. The normal manual confirmation and exact remote revision lease remain mandatory.

Before automatic upload, the frontend persists a local-only pending-write journal containing the reviewed remote revision, SHA-256 of the exact UTF-8 backup bytes, and timestamp. The native backend requires that fresh exact journal, and repeats the check immediately before pushing. If cancellation or a crash loses the result, the journal remains paused across restart. Check now can recognize identical content but cannot retry a divergent write automatically. Malformed pending journals also require review. The journal is excluded from exported backups.

Catalog writes and explicit corrupt-file recovery are bound to an exact on-disk byte revision, including invalid UTF-8 and a distinct absent-file state. If another editor changes the file, the running GUI refuses to overwrite it and asks the user to restart and review. Recovery retains the original bytes. The GUI/headless writer lease serializes cooperating processes; arbitrary external writers cannot be made transactional and must not edit the file concurrently.

Portable rollback disk budget (1–128 GiB) is exported and restored alongside the snapshot count; old backups that omit the budget preserve the local value. Matching source replacement preserves exact local URL spelling, native identity and credential scope (including public access). Replacement always revokes unattended installation and resume consent, even when portable preferences are not applied; removed source preferences and signature rules are pruned. Existing local signature restrictions stay attached to matching sources. Legacy local-only directory hints restore as tracking-only without importing a path.

Local JSON export stages and flushes a new file beside the explicitly selected destination before atomic replacement. It refuses linked destinations, changed destination evidence, and paths inside the live application configuration or download cache (including canonical aliases). Import opens only an ordinary bounded file. This prevents accidental overwrite of live settings through the export dialog; arbitrary concurrent external writers are outside the final rename guarantee.

Backup application (merge, replace, and invalid-catalog recovery) is blocked during a native/managed installation or transfer and while a native package operation has unresolved journal evidence. Ordinary catalog writes cannot erase or reassign that exact pending attempt or change its execution preferences; acknowledge recovery only after confirming the native installer has stopped. This is separate from the backup payload, which never contains the journal.


Automatic Gist synchronization also requires the exact previously synchronized Git revision before uploading a local change. Equivalent portable settings are not sufficient if the remote revision changed: the projection excludes timestamps and unrecognized fields. Such a change pauses upload for explicit review. If the local and remote portable contents already agree, a read-only check can establish a new revision baseline without writing.


Appearance restore rejects case-insensitive theme filename collisions and filesystem aliases rather than silently replacing a differently named local theme. Theme inventory has a bounded entry count. If a failed restore encounters a file changed independently after it was written, rollback preserves that newer edit and reports the incomplete rollback rather than overwriting it. The existing multi-file restore remains a best-effort transaction across files; arbitrary external edits or a process crash can still require manual reconciliation.


GitHub account and Gist REST operations now use the same in-process rate-limit lease and cooldown as release/history requests using the same API origin and credential. The repository-search primary rate bucket remains separate. Cooldowns are kept for active leases, are never shortened by a later response, and are checked again after waiting for another request. There is no automatic replay of a failed Gist write. Rate state is process-local, not a cross-device quota service.

Truncated Gist downloads use only the immutable raw file URL for the requested Gist ID and backup filename; a mutable raw URL or unrelated owner/file is rejected. Scheduled snapshots containing private repository identities also require the selected Gist's explicit private-source consent before processing or returning content. Local scheduling rejects invalid clocks and journal identifiers must be exactly the expected hexadecimal length. Credential storage and its in-memory GitHub API token are updated under one lock, and private provider metadata requests recheck the selected credential before and after the network request.

The private repository identity validator is shared by asset selection, IPC access and JSON/Gist backup parsing. Unsupported paths are rejected rather than being restored as unusable credential bindings. Restore also refuses to reinterpret an invalid existing local native/private binding as the valid imported one.

New local JSON exports and Gist writes are validated again in the native layer against the version 2 portable field allowlist, including nested preferences, appearance and paused public subscriptions. Native publication serializes the inspected JSON value, not uninspected input bytes; duplicate JSON keys cannot retain overwritten values in the exported artifact. The scheduled write authorization remains bound to the exact original reviewed input digest. Legacy v1 reads remain supported. Explicit user-authored text (for example labels or CSS) is still user content: do not put secrets in it.

Scheduled Gist uploads debounce changed portable content: the same SHA-256 projection must be observed again at least 60 seconds later. Continuous edits restart the local observation without fetching the remote backup. The observation survives restart, is excluded from exports, and is cleared by restore, account/target changes, and durable write authorization. Clock rollback restarts the delay. Manual checks may skip this delay but never skip conflict or revision checks.

Gist writes return the verified written revision alongside the existing summary. Automatic synchronization compares the post-write remote snapshot against that exact revision as well as the portable projection. A different or missing revision requires review even if the projection is identical. Before establishing a no-op baseline and after a confirmed write, synchronization observes the current local projection again; an intervening local edit is not silently marked synchronized. Credential and Gist write admission remains held by the actual blocking worker even if the IPC caller is cancelled.


Manual uploads and automatic sync are distinct authorizations. After a successful manual upload to the configured sync Gist, Updainium checks the exact returned remote revision and portable content, then re-reads the current local portable catalog. Local changes made during upload remain pending instead of being reported as synchronized. A manual private backup does not enable automatic private-source synchronization; the separate consent is still required. A newer remote revision requires review, and cancellation or a changed account/selection does not authorize applying a late confirmation.


New JSON exports are published exclusively: if another process creates the selected filename while the backup is staged, Updainium refuses replacement. Existing files explicitly selected for overwrite retain checked atomic replacement; this is not a lock or compare-and-swap against arbitrary concurrent external editors. Filesystems without exclusive publication support reject new exports instead of silently using an overwriting fallback.


A merge preserves existing local installation routes and release credentials. If the matching incoming backup explicitly marks the source as originating in a private catalog, that provenance is retained (and cannot be cleared by a public backup), so later public export and automatic Gist consent checks remain conservative. Portable repository URLs must fit the native 4,096-byte identity limit and cannot contain control characters or surrounding whitespace.


Shared Gist imports read the latest revision. A URL pinned to a historical revision is rejected rather than silently restoring current content; use the signed-in revision history to preview and restore an older revision. The portable sync hash treats derived GitHub repository labels with or without the generated hostname prefix as the same repository label, while preserving custom display labels. Existing baselines using the old derived-label projection can require a fresh no-write comparison or manual review.


Repository backup identities and release-page links reject raw empty query/fragment delimiters, backslashes, embedded ASCII whitespace, missing HTTPS authority, and explicit user-info syntax even if a browser would normalize them. Legitimate percent-encoded path characters are preserved; an exact release tag may still contain encoded question/hash characters.
