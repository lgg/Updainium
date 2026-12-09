import type { TrackedSource, ExternalStatus } from "./catalog.ts";
import { hasTrackedVersionUpdate, isReleaseBlocked, comparableInstalledVersion } from "./versionComparison.ts";
import { comparableVersion, releaseMatchesPreferences } from "./releasePolicy.ts";

export type NativeUpdate={state:"available"|"current"|"unknown";installedVersion:string|null;candidateVersion:string|null};
export function nativePolicyBlocked(source:TrackedSource,candidate:string|null|undefined,mutation=false):boolean{
  if(source.pinnedVersion)return true;
  const skipped=[...(source.skippedVersions??[]),...(source.skippedVersion?[source.skippedVersion]:[])];
  if(!skipped.length)return false;
  return !candidate||skipped.includes(candidate)||(mutation&&!(source.package&&["winget","apt","dnf","chocolatey"].includes(source.package.manager)));
}
export function externalStatusFor(source: TrackedSource, observedAt: number | undefined,
  detected: string | null | undefined, now = Date.now(), native?:NativeUpdate): ExternalStatus {
  if(source.package){
    const installedVersion=typeof detected==="string"&&detected.trim()?detected:undefined;
    const valid=observedAt!==undefined&&native?.installedVersion===detected&&!!installedVersion;
    const blocked=nativePolicyBlocked(source,native?.candidateVersion);
    return {
      installedVersion,latestVersion:valid?(native?.candidateVersion??undefined):undefined,
      installedCheckedAt:observedAt,releaseCheckedAt:valid||detected===null?observedAt:undefined,
      releaseSucceeded:!!valid||detected===null,
      updateState:detected===null?"not-installed":valid&&!blocked&&native?.state==="available"?"update-available":valid&&native?.state==="current"?"up-to-date":"unknown"
    };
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
        if(releaseMatchesPreferences(source,source.releaseTag||latestVersion,source.releasePrerelease)) updateState = hasTrackedVersionUpdate(source, installedVersion) ? "update-available" : "up-to-date";
      } catch { /* Invalid imported rules leave update status unknown. */ }
    }
    else if (!installedVersion && detected === null) updateState = "not-installed";
  }
  return { installedVersion, latestVersion, releaseCheckedAt, installedCheckedAt, releaseSucceeded, updateState };
}
