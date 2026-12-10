import { comparableVersion, normalizedReleaseVersion, releaseMatchesPreferences, type ReleasePreferences } from "./releasePolicy.ts";

export type InstalledVersionSource = "detected" | "manual";

export type ReleaseChannel = "stable" | "pre-release" | "canary";

export interface VersionedSource {
  id: string;
  version: string;
  lastKnownInstalledVersion?: string;
  installedVersionSource?: InstalledVersionSource;
}

export function extractVersionNumbers(value: string | null | undefined): number[] | null {
  if (!value) return null;
  const parts = value.match(/\d+/g)?.map(Number);
  return parts && parts.length > 0 ? parts : null;
}

function normalizeChannel(value: unknown): ReleaseChannel {
  const normalized = String(value ?? "").trim().toLowerCase();
  if (normalized === "canary") return "canary";
  if (normalized === "pre-release" || normalized === "beta") return "pre-release";
  return "stable";
}

function channelRank(channel: ReleaseChannel): number {
  if (channel === "canary") return 0;
  if (channel === "pre-release") return 1;
  return 2;
}

function versionChannel(value: string | null | undefined): ReleaseChannel {
  const text = String(value ?? "").split("+", 1)[0];
  if (/canary/i.test(text)) return "canary";
  if (/beta|alpha|rc|pre|dev|nightly|preview/i.test(text) || /-/.test(text)) return "pre-release";
  return "stable";
}

export function getVersionChannel(value: string | null | undefined): ReleaseChannel {
  return versionChannel(value);
}

export function getReleaseChannel(value: string | null | undefined): ReleaseChannel {
  return versionChannel(value);
}

export function releaseChannelFromVersion(value: string | null | undefined): ReleaseChannel {
  return versionChannel(value);
}

export function isStableReleaseVersion(value: string | null | undefined): boolean {
  return versionChannel(value) === "stable";
}

function parseCore(value: string | null | undefined): number[] {
  const match = String(value ?? "").trim().match(/^v?(\d+(?:\.\d+)*)/i);
  if (!match) return extractVersionNumbers(value) ?? [];
  return match[1].split(".").map((part) => Number(part));
}

function splitPrerelease(value: string | null | undefined): { core: number[]; prerelease: string } {
  const text = String(value ?? "").trim().split("+", 1)[0];
  const match = text.match(/^v?(\d+(?:\.\d+)*)(.*)$/i);
  if (!match) {
    return { core: extractVersionNumbers(text) ?? [], prerelease: "" };
  }
  let prerelease = match[2].trim();
  if (prerelease.startsWith("-")) prerelease = prerelease.slice(1);
  return { core: match[1].split(".").map((part) => Number(part)), prerelease };
}

function comparePrereleaseIdentifiers(left: string, right: string): number {
  const leftParts = left ? left.split(".") : [];
  const rightParts = right ? right.split(".") : [];
  const length = Math.max(leftParts.length, rightParts.length);
  for (let index = 0; index < length; index += 1) {
    const leftPart = leftParts[index];
    const rightPart = rightParts[index];
    if (leftPart === undefined) return rightPart === undefined ? 0 : -1;
    if (rightPart === undefined) return 1;
    const leftNumeric = /^\d+$/.test(leftPart);
    const rightNumeric = /^\d+$/.test(rightPart);
    if (leftNumeric && rightNumeric) {
      const leftNumber = leftPart.replace(/^0+(?=\d)/, "");
      const rightNumber = rightPart.replace(/^0+(?=\d)/, "");
      if (leftNumber.length !== rightNumber.length) return leftNumber.length < rightNumber.length ? -1 : 1;
      if (leftNumber !== rightNumber) return leftNumber < rightNumber ? -1 : 1;
      continue;
    }
    if (leftNumeric !== rightNumeric) {
      return leftNumeric ? -1 : 1;
    }
    // SemVer compares non-numeric identifiers lexically. Applying the release
    // eligibility policy to identifier fragments would incorrectly rank alpha above beta.
    if (leftPart !== rightPart) return leftPart < rightPart ? -1 : 1;
  }
  if (leftParts.length !== rightParts.length) {
    return leftParts.length < rightParts.length ? -1 : 1;
  }
  return 0;
}

export function compareVersions(
  left: string | null | undefined,
  right: string | null | undefined,
): number {
  const leftParsed = splitPrerelease(left);
  const rightParsed = splitPrerelease(right);
  const length = Math.max(leftParsed.core.length, rightParsed.core.length);
  for (let index = 0; index < length; index += 1) {
    const leftPart = leftParsed.core[index] ?? 0;
    const rightPart = rightParsed.core[index] ?? 0;
    if (leftPart !== rightPart) return leftPart < rightPart ? -1 : 1;
  }
  const leftHasPrerelease = Boolean(leftParsed.prerelease);
  const rightHasPrerelease = Boolean(rightParsed.prerelease);
  if (!leftHasPrerelease && !rightHasPrerelease) return 0;
  if (!leftHasPrerelease) return 1;
  if (!rightHasPrerelease) return -1;
  const leftChannel = versionChannel(left);
  const rightChannel = versionChannel(right);
  if (channelRank(leftChannel) !== channelRank(rightChannel)) {
    return channelRank(leftChannel) < channelRank(rightChannel) ? -1 : 1;
  }
  return comparePrereleaseIdentifiers(leftParsed.prerelease, rightParsed.prerelease);
}

export function compareVersionStrings(
  left: string | null | undefined,
  right: string | null | undefined,
): number {
  return compareVersions(left, right);
}

export function resolveInstalledVersion(
  source: VersionedSource,
  detected: string | null | undefined,
): string | null {
  if (source.installedVersionSource === "manual" && source.lastKnownInstalledVersion?.trim()) {
    return source.lastKnownInstalledVersion.trim();
  }
  if (typeof detected === "string" && detected.trim()) {
    return detected.trim();
  }
  if (detected === null && source.installedVersionSource !== "manual") {
    return null;
  }
  return source.lastKnownInstalledVersion?.trim() || null;
}

export function versionsEqual(left: string | null | undefined, right: string | null | undefined): boolean {
  if (!left?.trim() || !right?.trim()) return false;
  if (!comparableVersion(left) || !comparableVersion(right)) return left.trim() === right.trim();
  return compareVersions(left, right) === 0;
}

export function hasUpdate(
  installedVersion: string | null | undefined,
  latestVersion: string | null | undefined,
  installedChannel?: ReleaseChannel | string | null,
  latestChannel?: ReleaseChannel | string | null,
): boolean {
  if (!comparableVersion(installedVersion) || !comparableVersion(latestVersion)) return false;
  const installedCh = normalizeChannel(installedChannel ?? versionChannel(installedVersion));
  const latestCh = normalizeChannel(latestChannel ?? versionChannel(latestVersion));
  if (installedCh === "stable" && latestCh !== "stable") return false;
  if (installedCh === "pre-release" && latestCh === "canary") return false;
  return compareVersions(latestVersion, installedVersion) > 0;
}

export function isInstalledVersionCurrent(
  installedVersion: string | null | undefined,
  latestVersion: string | null | undefined,
): boolean {
  return Boolean(installedVersion?.trim()) && versionsEqual(installedVersion, latestVersion);
}

export function isMajorVersionChange(
  installedVersion: string | null | undefined,
  latestVersion: string | null | undefined,
): boolean {
  const installedParts = extractVersionNumbers(installedVersion ?? "");
  const latestParts = extractVersionNumbers(latestVersion ?? "");
  if (!installedParts || !latestParts) return false;
  return (latestParts[0] ?? 0) > (installedParts[0] ?? 0);
}

export const isMajorUpdate = isMajorVersionChange;
export const hasMajorVersionChange = isMajorVersionChange;

export type VersionPolicy = {
  version: string;
  releaseTag?: string;
  pinnedVersion?: string;
  skippedVersion?: string;
  skippedVersions?: string[];
};

export const maxSkippedVersions = 1000;

export function validVersionIdentity(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0 && value.length <= 1024 && !/[\u0000-\u001f\u007f]/.test(value);
}

export function validSkippedVersions(value: unknown): value is string[] {
  return Array.isArray(value) && value.length <= maxSkippedVersions &&
    value.every(validVersionIdentity) && new Set(value).size === value.length;
}

export function releaseIdentity(source: Pick<VersionPolicy, "version" | "releaseTag">): string {
  return source.releaseTag || source.version;
}

export function skippedReleaseIdentities(source: Pick<VersionPolicy, "skippedVersions" | "skippedVersion">): string[] {
  return [...new Set([...(source.skippedVersions ?? []), ...(validVersionIdentity(source.skippedVersion) ? [source.skippedVersion] : [])])];
}

export function isVersionSkipped(source: Pick<VersionPolicy, "skippedVersions" | "skippedVersion">, identity: string): boolean {
  if (!identity) return false;
  if (source.skippedVersions?.includes(identity)) return true;
  // Old catalogs stored a single display version rather than an exact provider tag.
  return Boolean(source.skippedVersion && versionsEqual(source.skippedVersion, identity));
}

export function isReleaseBlocked(source: VersionPolicy): boolean {
  const identity = releaseIdentity(source);
  return Boolean(source.pinnedVersion && source.pinnedVersion !== identity) || isVersionSkipped(source, identity);
}

export type InstalledNormalization = { tag: string; version: string; pattern: string; source: "tag" | "asset" };
export function comparableInstalledVersion(source: VersionPolicy & ReleasePreferences & {normalizedVersion?:string; installedNormalization?:InstalledNormalization}, installed:string|null|undefined): string | null {
  if (!installed?.trim()) return null;
  if (comparableVersion(installed)) return installed;
  if (!source.versionExtractionPattern) return null;
  if (installed === releaseIdentity(source) && comparableVersion(source.normalizedVersion)) return source.normalizedVersion!;
  const known=source.installedNormalization;
  if (known && known.tag === installed && known.pattern === source.versionExtractionPattern && known.source === (source.versionExtractionSource ?? "tag") && comparableVersion(known.version)) return known.version;
  if (source.versionExtractionSource !== "asset") {
    try { return normalizedReleaseVersion(source,installed,"") ?? null; } catch { return null; }
  }
  return null;
}

/** A tracked source's channel and version policy govern update eligibility. */
export function hasTrackedVersionUpdate(
  source: VersionPolicy & ReleasePreferences & { normalizedVersion?: string; installedNormalization?:InstalledNormalization; releasePrerelease?: boolean; releaseCheckSucceeded?: boolean },
  installed: string | null | undefined,
): boolean {
  const version = source.normalizedVersion ?? source.version;
  const current = comparableInstalledVersion(source,installed);
  if (source.releaseCheckSucceeded === false || isReleaseBlocked(source) || !current || !comparableVersion(version)) return false;
  if (source.versionExtractionPattern && !source.normalizedVersion) return false;
  try {
    if (!releaseMatchesPreferences(source,releaseIdentity(source),source.releasePrerelease)) return false;
  } catch { return false; }
  return compareVersions(version, current) > 0;
}
