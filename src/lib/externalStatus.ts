import type { TrackedSource, ExternalStatus } from "./catalog.ts";
import { hasTrackedVersionUpdate, isReleaseBlocked } from "./versionComparison.ts";
import { comparableVersion } from "./releasePolicy.ts";

export function externalStatusFor(source: TrackedSource, observedAt: number | undefined,
  detected: string | null | undefined, now = Date.now()): ExternalStatus {
  const manual = !source.portableDirectory && source.installedVersionSource === "manual" ? source.lastKnownInstalledVersion : undefined;
  const installedVersion = manual || (typeof detected === "string" && detected.trim() ? detected : undefined);
  const latestVersion = source.version || undefined;
  const parsed = Date.parse(source.checkedAt);
  const releaseCheckedAt = Number.isFinite(parsed) ? parsed : undefined;
  const installedCheckedAt = manual ? (observedAt ?? source.externalStatus?.installedCheckedAt ?? now) : observedAt;
  const releaseSucceeded = source.releaseCheckSucceeded === true;
  let updateState: ExternalStatus["updateState"] = "unknown";
  if (releaseSucceeded && latestVersion && installedCheckedAt !== undefined && !isReleaseBlocked(source)) {
    if (installedVersion && comparableVersion(installedVersion) && comparableVersion(source.normalizedVersion ?? latestVersion) && (!source.versionExtractionPattern || source.normalizedVersion)) {
      updateState = hasTrackedVersionUpdate(source, installedVersion) ? "update-available" : "up-to-date";
    }
    else if (!installedVersion && detected === null) updateState = "not-installed";
  }
  return { installedVersion, latestVersion, releaseCheckedAt, installedCheckedAt, releaseSucceeded, updateState };
}
