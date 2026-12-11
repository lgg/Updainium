import type { TrackedSource } from "./catalog.ts";
import { hasTrackedVersionUpdate, getVersionChannel, resolveInstalledVersion, isVersionSkipped, releaseIdentity, isReleaseBlocked, validVersionIdentity, validSkippedVersions, maxSkippedVersions } from "./versionComparison.ts";

import { normalizeUpdateChannel, releaseMatchesPreferences, normalizedReleaseVersion, type UpdateChannel } from "./releasePolicy.ts";
export type { UpdateChannel } from "./releasePolicy.ts";

export function normalizeChannel(value: unknown): UpdateChannel {
  return normalizeUpdateChannel(value);
}

export function getUpdateChannel(source: TrackedSource | null | undefined): UpdateChannel {
  return normalizeChannel(source?.updateChannel);
}

export function isPrereleaseVersion(value: string | null | undefined): boolean {
  if (!value) return false;
  return getVersionChannel(value) !== "stable";
}

export function isStableVersion(value: string | null | undefined): boolean {
  return !isPrereleaseVersion(value);
}

export function isIgnored(
  source: TrackedSource | null | undefined,
  now: Date = new Date(),
): boolean {
  if (!source) return false;
  if (source.ignoreIndefinitely === true) return true;
  if (source.ignoredUntil) {
    const until = new Date(source.ignoredUntil);
    if (!Number.isNaN(until.getTime()) && now < until) return true;
  }
  return false;
}

export function isIgnoreExpired(
  source: TrackedSource | null | undefined,
  now: Date = new Date(),
): boolean {
  if (!source || source.ignoreIndefinitely) return false;
  if (!source.ignoredUntil) return false;
  const until = new Date(source.ignoredUntil);
  if (Number.isNaN(until.getTime())) return true;
  return now >= until;
}

export function shouldConsiderRelease(
  source: TrackedSource | null | undefined,
  releaseVersion: string | null | undefined,
  now: Date = new Date(),
): boolean {
  if (!source || !releaseVersion) return false;
  if (isIgnored(source, now)) return false;
  const current=releaseVersion===source.version;
  const tag=current?releaseIdentity(source):releaseVersion;
  try { if (!releaseMatchesPreferences(source,tag,current?source.releasePrerelease:undefined)) return false; } catch { return false; }
  return !isReleaseBlocked({...source,version:tag,releaseTag:tag});
}

export function isSkippedVersion(
  source: TrackedSource | null | undefined,
  version: string | null | undefined,
): boolean {
  return Boolean(source && version && isVersionSkipped(source, version === source.version ? releaseIdentity(source) : version));
}

export function skipVersion(source: TrackedSource, version: string): TrackedSource {
  if (!validVersionIdentity(version)) throw new Error("Invalid release identity.");
  if(source.skippedVersions!==undefined&&!validSkippedVersions(source.skippedVersions))throw Error("Invalid skipped-release policy.");
  const versions = [...new Set([...(source.skippedVersions??[]), version])];
  if (versions.length > maxSkippedVersions) throw new Error("Skipped-release limit reached; restore a release first.");
  // A legacy display-version skip is broader than an exact release tag.
  // An unrelated edit must preserve its original semantics.
  return { ...source, skippedVersions: versions };
}

export function unskipVersion(source: TrackedSource, version?: string): TrackedSource {
  if(version===undefined)return {...source,skippedVersion:undefined,skippedVersions:undefined};
  if(!validVersionIdentity(version)||source.skippedVersions!==undefined&&!validSkippedVersions(source.skippedVersions))throw Error("Invalid skipped-release policy.");
  const versions=(source.skippedVersions??[]).filter(item=>item!==version);
  return {...source,skippedVersion:source.skippedVersion===version?undefined:source.skippedVersion,skippedVersions:versions.length?versions:undefined};
}

export const reconsiderSkippedVersion = unskipVersion;
export const restoreSkippedVersion = unskipVersion;

export function ignoreAppTemporarily(
  source: TrackedSource,
  until: string | Date,
): TrackedSource {
  const untilString = until instanceof Date ? until.toISOString() : String(until);
  return { ...source, ignoredUntil: untilString, ignoreIndefinitely: false };
}

export function ignoreAppForDuration(
  source: TrackedSource,
  durationMs: number,
  now: Date = new Date(),
): TrackedSource {
  return ignoreAppTemporarily(source, new Date(now.getTime() + durationMs));
}

export function ignoreAppIndefinitely(source: TrackedSource): TrackedSource {
  return { ...source, ignoreIndefinitely: true, ignoredUntil: undefined };
}

export function ignoreApp(source: TrackedSource, until?: string | Date): TrackedSource {
  if (!until) return ignoreAppIndefinitely(source);
  return ignoreAppTemporarily(source, until);
}

export function restoreApp(source: TrackedSource): TrackedSource {
  const { ignoredUntil: _i, ...rest } = source;
  return { ...rest, ignoreIndefinitely: false } as TrackedSource;
}

export const unignoreApp = restoreApp;
export const resumeApp = restoreApp;
export const restoreUpdates = restoreApp;

export function setUpdateChannel(source: TrackedSource, channel: UpdateChannel): TrackedSource {
  return { ...source, updateChannel: normalizeChannel(channel) };
}

export function withChannel(source: TrackedSource, channel: UpdateChannel): TrackedSource {
  return setUpdateChannel(source, channel);
}

export function isUpdateEligible(
  source: TrackedSource,
  latestVersion: string,
  installedVersions?: Record<string, string | null | undefined>,
  now: Date = new Date(),
): boolean {
  if (isIgnored(source, now)) return false;
  if(!shouldConsiderRelease(source,latestVersion,now))return false;
  const detected = installedVersions?.[source.id];
  const installed = source.portableDirectory ? detected : resolveInstalledVersion(source, detected);
  if (!installed) return false;
  if(latestVersion===source.version)return hasTrackedVersionUpdate(source,installed);
  // A tag-only candidate has no verified asset or prerelease metadata.
  // Never reuse normalization or metadata from a different release.
  try{
    const normalizedVersion=source.versionExtractionSource==="asset"?undefined:normalizedReleaseVersion(source,latestVersion,"");
    return hasTrackedVersionUpdate({...source,version:latestVersion,releaseTag:latestVersion,releasePrerelease:undefined,normalizedVersion},installed);
  }catch{return false;}
}

export const isEligibleForUpdates = isUpdateEligible;
export const canReceiveUpdate = isUpdateEligible;

export function filterReleasesForChannel(
  releases: string[],
  channel: UpdateChannel,
): string[] {
  return (releases ?? []).filter((release) => releaseMatchesPreferences({updateChannel:channel},release));
}

export function getIgnoredApps(sources: TrackedSource[], now?: Date): TrackedSource[] {
  return (sources ?? []).filter((source) => isIgnored(source, now ?? new Date()));
}

export function getActiveApps(sources: TrackedSource[], now?: Date): TrackedSource[] {
  return (sources ?? []).filter((source) => !isIgnored(source, now ?? new Date()));
}
