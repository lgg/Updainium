# Scheduled Gist backup

Off by default. Choose an owned Gist and account, confirm its visibility and schedule, and enroll only against reviewed matching contents. Sync compares a deterministic portable-backup fingerprint (excluding the export timestamp) and the last known revision. It uploads only local changes when the remote revision and fingerprint still match, never automatically imports remote changes, and stops on a conflict or ambiguous write.

Updates to an existing Gist use local Git with an explicit lease on the reviewed remote revision. The write creates a direct child of that revision, modifies the backup file while preserving unrelated files, and pushes only if the remote still matches the expected revision. It does not fall back to an unconditional REST PATCH or blind force push. Git must be installed locally for existing-Gist updates; creating a new Gist and local file export do not require it. A rejected or ambiguous push requires refreshing and reviewing the remote state before retrying.

To resolve a conflict, review Gist revision history and use manual restore or confirmed upload, then enroll again. Disabling cancels pending requests and prevents a late result from updating local sync state; a push that has already started may have completed remotely and must be reconciled. No sync state or credentials are exported. Public Gists reject backups containing private repository identities. Backoff is bounded and duplicate scheduled jobs are prevented. Large/truncated authenticated Gists require manual operation.

Cross-device verification against real GitHub Gists is still required before release.
