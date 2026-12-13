import {validSourceId} from "./sourceId.ts";
import {hasVerifiedCacheEvidence,type CacheFields} from "./downloadCache.ts";
import type { Architecture, AssetPatternMode } from "./assets";
import {validAuthority,validOrigin,type Authority,type Origin} from "./localInventory.ts";
import { validPackageSource, nativeRevisionValid, type PackageIdentity, type NativeOptions } from "./packageIdentity.ts";
import { isPrivateProvider, type PrivateProvider } from "./privateAccess.ts";
import { validVersionIdentity, validSkippedVersions, isMajorVersionChange as compareMajorVersion, type InstalledNormalization } from "./versionComparison.ts";
import { isUpdateChannel, type UpdateChannel, type VersionExtractionSource } from "./releasePolicy.ts";

export type ExternalStatus = {
  installedVersion?: string;
  latestVersion?: string;
  releaseCheckedAt?: number;
  installedCheckedAt?: number;
  releaseSucceeded: boolean;
  updateState: "unknown" | "not-installed" | "up-to-date" | "update-available";
};

export type TrackedSource = CacheFields & {
  id: string;
  repo: string;
  url: string;
  privateProvider?: PrivateProvider;
  privateCatalogOrigin?: true;
  packageIdentity?: PackageIdentity;
  nativeOptions?: NativeOptions;
  nativeInstalledRevision?:string;
  nativeTargetRevision?:string;
  appIdentifier?: string;
  installerDirectory?: string;
  trackingOnly?: boolean;
  installationOrigin?: Origin;
  updateAuthority?: Authority;
  portableDirectory?: string;
  portableExecutable?: string;
  releaseCheckSucceeded?: boolean;
  externalStatus?: ExternalStatus;
  launchArguments?: string;
  launchEnvironment?: string;
  assetExtension?: string;
  assetArchitecture?: Architecture;
  assetPattern?: string;
  assetPatternMode?: AssetPatternMode;
  version: string;
  releaseDate?: string;
  releasePageUrl?: string;
  releaseTag?: string;
  releaseNotes?: string;
  installedReleaseNotes?: string;
  installedReleaseNotesVersion?: string;
  assetName: string;
  assetUrl: string;
  checkedAt: string;
  error: string;
  iconUrl?: string;
  sha256?: string;
  lastKnownInstalledVersion?: string;
  installedVersionSource?: "detected" | "manual";
  updateChannel?: UpdateChannel;
  releaseTagPattern?: string;
  versionExtractionPattern?: string;
  versionExtractionSource?: VersionExtractionSource;
  normalizedVersion?: string;
  installedNormalization?: InstalledNormalization;
  releasePrerelease?: boolean;
  skippedVersion?: string;
  skippedVersions?: string[];
  pinnedVersion?: string;
  ignoredUntil?: string;
  ignoreIndefinitely?: boolean;
  favorite?: boolean;
  favorited?: boolean;
  favourite?: boolean;
  isFavorite?: boolean;
  isFavorited?: boolean;
  isFavourite?: boolean;
  discontinued?: boolean;
  archived?: boolean;
  isDiscontinued?: boolean;
  isArchived?: boolean;
  discontinuedOrArchived?: boolean;
  upstreamDiscontinued?: boolean;
  upstreamArchived?: boolean;
  checkFailed?: boolean;
  checkFailure?: boolean;
  updateCheckFailed?: boolean;
  lastCheckFailed?: boolean;
  failedCheck?: boolean;
  intelOnly?: boolean;
  intel_only?: boolean;
  isIntelOnly?: boolean;
  intelCompatible?: boolean;
  providesIntelBinaries?: boolean;
  intel_compatible?: boolean;
  recent?: boolean;
  isRecent?: boolean;
  recentlyAdded?: boolean;
  recentlyUpdated?: boolean;
  isRecentlyAdded?: boolean;
  isRecentlyUpdated?: boolean;
  addedAt?: string;
  createdAt?: string;
  added?: string;
  updatedAt?: string;
  lastUpdatedAt?: string;
  lastUpdated?: string;
  discontinuedAt?: string;
  archivedAt?: string;
};

const architectureValues = ["auto", "x86_64", "aarch64", "x86", "arm"];

export function normalizeSavedSource(input: unknown): unknown {
  if (Array.isArray(input)) return input.map(normalizeSavedSource);
  if (typeof input === "object" && input !== null) {
    return Object.fromEntries(
      Object.entries(input as Record<string, unknown>).map(([key, value]) => [
        key,
        value === null ? undefined : normalizeSavedSource(value),
      ]),
    );
  }
  return input;
}

export function removeSourceFromCatalog(
  sources: TrackedSource[],
  sourceOrId: TrackedSource | string,
): TrackedSource[] {
  const id = typeof sourceOrId === "string" ? sourceOrId : sourceOrId?.id;
  return sources.filter((source) => source.id !== id);
}

export const removeSource = removeSourceFromCatalog;
export const removeTrackedSource = removeSourceFromCatalog;
export const removeApp = removeSourceFromCatalog;
export const removeAppFromCatalog = removeSourceFromCatalog;
export const removeFromCatalog = removeSourceFromCatalog;
export const removeSourceFromSources = removeSourceFromCatalog;

export { removeSourceFlow } from "./removeFlow.ts";

export function isVerifiedSource(source: { verificationStatus?: string; hashVerified?: boolean } | null | undefined): boolean {
  return hasVerifiedCacheEvidence(source);
}

export function isMajorVersionChange(
  installedVersion: string | null | undefined,
  latestVersion: string | null | undefined,
): boolean {
  return compareMajorVersion(installedVersion,latestVersion);
}

export function isValidTrackedSource(value: unknown): value is TrackedSource {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  const source = value as Record<string, unknown>;
  return (
    validSourceId(source.id) &&
    typeof source.repo === "string" &&
    typeof source.url === "string" &&
    (source.packageIdentity === undefined ? !source.url.startsWith("pkg:") && source.nativeOptions===undefined : validPackageSource(source)) &&
    (source.privateProvider === undefined || isPrivateProvider(source.privateProvider)) &&
    (source.privateCatalogOrigin === undefined || source.privateCatalogOrigin === true) &&
    [source.nativeInstalledRevision,source.nativeTargetRevision].every(v=>v===undefined||nativeRevisionValid((source.packageIdentity as PackageIdentity|undefined)?.manager??"",v)) &&
    (source.appIdentifier === undefined || typeof source.appIdentifier === "string") &&
    (source.trackingOnly === undefined || typeof source.trackingOnly === "boolean") &&
    (source.installationOrigin === undefined || validOrigin(source.installationOrigin)) &&
    (source.updateAuthority === undefined || validAuthority(source.updateAuthority)) &&
    (source.trackingOnly !== true || (!source.packageIdentity && !source.portableDirectory && !source.installerDirectory)) &&
    (source.installerDirectory === undefined || (typeof source.installerDirectory === "string" && source.installerDirectory.length <= 1024 && !/[\x00-\x1f\x7f]/.test(source.installerDirectory))) &&
    (source.portableDirectory === undefined || (typeof source.portableDirectory === "string" && source.portableDirectory.trim().length > 0)) &&
    (source.portableExecutable === undefined || typeof source.portableExecutable === "string") &&
    (source.releaseCheckSucceeded === undefined || typeof source.releaseCheckSucceeded === "boolean") &&
    (source.launchArguments === undefined || typeof source.launchArguments === "string") &&
    (source.launchEnvironment === undefined || typeof source.launchEnvironment === "string") &&
    (source.assetExtension === undefined || typeof source.assetExtension === "string") &&
    (source.assetArchitecture === undefined ||
      typeof source.assetArchitecture==="string"&&architectureValues.includes(source.assetArchitecture)) &&
    (source.assetPattern === undefined || typeof source.assetPattern === "string") &&
    (source.assetPatternMode === undefined ||
      source.assetPatternMode === "exact" ||
      source.assetPatternMode === "regex") &&
    typeof source.version === "string" &&
    (source.releaseDate === undefined || typeof source.releaseDate === "string") &&
    (source.releasePageUrl === undefined || typeof source.releasePageUrl === "string") &&
    (source.releaseTag === undefined || typeof source.releaseTag === "string") &&
    (source.releaseNotes === undefined || typeof source.releaseNotes === "string") &&
    (source.installedReleaseNotes === undefined || typeof source.installedReleaseNotes === "string") &&
    (source.installedReleaseNotesVersion === undefined || typeof source.installedReleaseNotesVersion === "string") &&
    typeof source.assetName === "string" &&
    typeof source.assetUrl === "string" &&
    typeof source.checkedAt === "string" &&
    typeof source.error === "string" &&
    (source.lastKnownInstalledVersion === undefined ||
      typeof source.lastKnownInstalledVersion === "string") &&
    (source.installedVersionSource === undefined ||
      source.installedVersionSource === "detected" ||
      source.installedVersionSource === "manual") &&
    (source.sha256 === undefined || typeof source.sha256 === "string") &&
    (source.downloadedSha256 === undefined || typeof source.downloadedSha256 === "string") &&
    (source.hashVerified === undefined || typeof source.hashVerified === "boolean") &&
    (source.verificationStatus === undefined ||
      typeof source.verificationStatus==="string"&&["verified", "pending", "unverified", "failed", "unavailable"].includes(source.verificationStatus)) &&
    (source.signatureStatus === undefined ||
      typeof source.signatureStatus==="string"&&["valid", "invalid", "unavailable"].includes(source.signatureStatus)) &&
    (source.signatureIdentity === undefined || typeof source.signatureIdentity === "string") &&
    (source.iconUrl === undefined || typeof source.iconUrl === "string") &&
    (source.updateChannel === undefined || isUpdateChannel(source.updateChannel)) &&
    (source.releaseTagPattern === undefined || typeof source.releaseTagPattern === "string") &&
    (source.versionExtractionPattern === undefined || typeof source.versionExtractionPattern === "string") &&
    (source.versionExtractionSource === undefined || source.versionExtractionSource === "tag" || source.versionExtractionSource === "asset") &&
    (source.normalizedVersion === undefined || typeof source.normalizedVersion === "string") &&
    (source.installedNormalization === undefined || (source.installedNormalization !== null && typeof source.installedNormalization === "object" && typeof (source.installedNormalization as InstalledNormalization).tag === "string" && typeof (source.installedNormalization as InstalledNormalization).version === "string" && typeof (source.installedNormalization as InstalledNormalization).pattern === "string" && ["tag","asset"].includes((source.installedNormalization as InstalledNormalization).source))) &&
    (source.releasePrerelease === undefined || typeof source.releasePrerelease === "boolean") &&
    (source.skippedVersion === undefined || typeof source.skippedVersion === "string") &&
    (source.pinnedVersion === undefined || validVersionIdentity(source.pinnedVersion)) &&
    (source.skippedVersions === undefined || validSkippedVersions(source.skippedVersions)) &&
    (source.ignoredUntil === undefined || typeof source.ignoredUntil === "string") &&
    (source.ignoreIndefinitely === undefined || typeof source.ignoreIndefinitely === "boolean") &&
    (source.favorite === undefined || typeof source.favorite === "boolean") &&
    (source.favorited === undefined || typeof source.favorited === "boolean") &&
    (source.favourite === undefined || typeof source.favourite === "boolean") &&
    (source.isFavorite === undefined || typeof source.isFavorite === "boolean") &&
    (source.isFavorited === undefined || typeof source.isFavorited === "boolean") &&
    (source.isFavourite === undefined || typeof source.isFavourite === "boolean") &&
    (source.discontinued === undefined || typeof source.discontinued === "boolean") &&
    (source.archived === undefined || typeof source.archived === "boolean") &&
    (source.isDiscontinued === undefined || typeof source.isDiscontinued === "boolean") &&
    (source.isArchived === undefined || typeof source.isArchived === "boolean") &&
    (source.discontinuedOrArchived === undefined || typeof source.discontinuedOrArchived === "boolean") &&
    (source.upstreamDiscontinued === undefined || typeof source.upstreamDiscontinued === "boolean") &&
    (source.upstreamArchived === undefined || typeof source.upstreamArchived === "boolean") &&
    (source.checkFailed === undefined || typeof source.checkFailed === "boolean") &&
    (source.checkFailure === undefined || typeof source.checkFailure === "boolean") &&
    (source.updateCheckFailed === undefined || typeof source.updateCheckFailed === "boolean") &&
    (source.lastCheckFailed === undefined || typeof source.lastCheckFailed === "boolean") &&
    (source.failedCheck === undefined || typeof source.failedCheck === "boolean") &&
    (source.intelOnly === undefined || typeof source.intelOnly === "boolean") &&
    (source.intel_only === undefined || typeof source.intel_only === "boolean") &&
    (source.isIntelOnly === undefined || typeof source.isIntelOnly === "boolean") &&
    (source.intelCompatible === undefined || typeof source.intelCompatible === "boolean") &&
    (source.providesIntelBinaries === undefined || typeof source.providesIntelBinaries === "boolean") &&
    (source.intel_compatible === undefined || typeof source.intel_compatible === "boolean") &&
    (source.recent === undefined || typeof source.recent === "boolean") &&
    (source.isRecent === undefined || typeof source.isRecent === "boolean") &&
    (source.recentlyAdded === undefined || typeof source.recentlyAdded === "boolean") &&
    (source.recentlyUpdated === undefined || typeof source.recentlyUpdated === "boolean") &&
    (source.isRecentlyAdded === undefined || typeof source.isRecentlyAdded === "boolean") &&
    (source.isRecentlyUpdated === undefined || typeof source.isRecentlyUpdated === "boolean") &&
    (source.addedAt === undefined || typeof source.addedAt === "string") &&
    (source.createdAt === undefined || typeof source.createdAt === "string") &&
    (source.added === undefined || typeof source.added === "string") &&
    (source.updatedAt === undefined || typeof source.updatedAt === "string") &&
    (source.lastUpdatedAt === undefined || typeof source.lastUpdatedAt === "string") &&
    (source.lastUpdated === undefined || typeof source.lastUpdated === "string") &&
    (source.discontinuedAt === undefined || typeof source.discontinuedAt === "string") &&
    (source.archivedAt === undefined || typeof source.archivedAt === "string")
  );
}
