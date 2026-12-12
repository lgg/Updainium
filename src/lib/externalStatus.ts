import type { TrackedSource, ExternalStatus } from "./catalog.ts";
import { hasTrackedVersionUpdate, isReleaseBlocked, comparableInstalledVersion, versionsEqual } from "./versionComparison.ts";
import { comparableVersion, releaseMatchesPreferences } from "./releasePolicy.ts";
import { nativeVersionState } from "./packageIdentity.ts";

export function externalStatusFor(source: TrackedSource, observedAt: number | undefined,
  detected: string | null | undefined, now = Date.now()): ExternalStatus {
  if(source.packageIdentity){
    const installedVersion=typeof detected==="string"?detected:undefined;
    const releaseSucceeded=source.releaseCheckSucceeded===true;
    const checked=Date.parse(source.checkedAt);
    const state=observedAt===undefined?"unknown":nativeVersionState(source,detected);
    return {installedVersion,latestVersion:releaseSucceeded?source.version||undefined:undefined,releaseCheckedAt:Number.isFinite(checked)?checked:undefined,installedCheckedAt:observedAt,releaseSucceeded,updateState:state==="installed"||state==="blocked"?"unknown":state};
  }
  const manual = !source.portableDirectory && source.installedVersionSource === "manual" ? source.lastKnownInstalledVersion : undefined;
  const installedVersion = manual || (typeof detected === "string" && detected.trim() ? detected : undefined);
  const latestVersion = source.version || undefined;
  const parsed = Date.parse(source.checkedAt);
  const releaseCheckedAt = Number.isFinite(parsed) ? parsed : undefined;
  const installedCheckedAt = manual ? (observedAt ?? source.externalStatus?.installedCheckedAt ?? now) : observedAt;
  const releaseSucceeded = source.releaseCheckSucceeded === true;
  let updateState: ExternalStatus["updateState"] = "unknown";
  if (releaseSucceeded && latestVersion && installedCheckedAt !== undefined && !isReleaseBlocked(source)) {
    if (installedVersion && comparableInstalledVersion(source,installedVersion) && comparableVersion(source.normalizedVersion ?? latestVersion) && (!source.versionExtractionPattern || source.normalizedVersion)) {
      try {
        if(releaseMatchesPreferences(source,source.releaseTag||latestVersion,source.releasePrerelease)){
          if(hasTrackedVersionUpdate(source,installedVersion))updateState="update-available";
          else if(versionsEqual(comparableInstalledVersion(source,installedVersion),source.normalizedVersion??latestVersion))updateState="up-to-date";
        }
      } catch { /* Invalid imported rules leave update status unknown. */ }
    }
    else if (!installedVersion && detected === null) updateState = "not-installed";
  }
  return { installedVersion, latestVersion, releaseCheckedAt, installedCheckedAt, releaseSucceeded, updateState };
}
