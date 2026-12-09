import {
  assetForExtension,
  assetForPattern,
  assetForPlatform,
  isValidAssetPattern,
  normalizeAssetPatternMode,
  type Platform,
  type ReleaseAsset,
} from "./assets.ts";
import { resolveProvider } from "./providers/registry.ts";
import { privateAccess, privateAssetUrl, type PrivateAccess } from "./privateAccess.ts";
import type { TrackedSource } from "./catalog";
import type { Release } from "./providers/types";
import { getUpdateChannel } from "./updateChannels.ts";
import { legacyProviderChannel, releaseMatchesPreferences, normalizedReleaseVersion, isPreviewRelease, validReleasePreferences, type UpdateChannel } from "./releasePolicy.ts";
import { normalizeRelease } from "./providers/shared.ts";
import { isVersionSkipped } from "./versionComparison.ts";
import { t } from "./i18n.ts";
import { resolveReleasePageUrl } from "./providers/releaseLinks.ts";

export type ReleaseCheckDependencies = {
  fetchReleaseMetadata: (apiUrls: string[], access?:PrivateAccess) => Promise<unknown>;
  fetchRepositoryIcon?: (apiUrl: string, access?:PrivateAccess) => Promise<string | null | undefined>;
  now?: () => string;
};

export type ReleaseCheckResult = {
  source: TrackedSource;
  ok: boolean;
  error?: string;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function publishedAt(item: Record<string, unknown>): number {
  const value =
    item.published_at ?? item.released_at ?? item.created_at;
  const time = typeof value === "string" ? Date.parse(value) : 0;
  return Number.isFinite(time) ? time : 0;
}

export function selectReleaseAsset(
  source: TrackedSource,
  assets: ReleaseAsset[],
  platform: Platform | null | undefined,
): ReleaseAsset | undefined {
  if (!platform) return undefined;
  assets=assets.filter(asset=>Boolean(privateAssetUrl(source,asset)));
  if (source.portableDirectory && platform.os==="linux") {
    assets=assets.filter(asset=>/\.appimage$/i.test(asset.name));
    source={...source,assetExtension:".appimage"};
  } else if (source.portableDirectory) {
    if (platform.os !== "windows") return undefined;
    assets = assets.filter((asset) => /\.zip$/i.test(asset.name));
    if (!source.assetPattern) {
      const foreign = /(?:^|[^a-z0-9])(?:linux|darwin|macos|osx|mac|android|ios|freebsd|openbsd|netbsd)(?:$|[^a-z0-9])/i;
      const auxiliary = /(?:^|[^a-z0-9])(?:source|sources|src|debug|symbols|pdb|sdk|checksums)(?:$|[^a-z0-9])/i;
      const windowsMarker = /(?:^|[^a-z0-9])win(?:dows|32|64)?(?:$|[^a-z0-9])/i;
      const candidates = assets.filter((asset) => !foreign.test(asset.name) && !auxiliary.test(asset.name));
      const windows = candidates.filter((asset) => windowsMarker.test(asset.name));
      if (windows.length) return assetForExtension(windows, ".zip", source.assetArchitecture ?? "auto", platform);
      // A generic ZIP may be a binary release, but multiple unlabelled ZIPs are ambiguous.
      const compatible = candidates.filter((asset) => assetForExtension([asset], ".zip", source.assetArchitecture ?? "auto", platform));
      return compatible.length === 1 ? compatible[0] : undefined;
    }
    source = { ...source, assetExtension: ".zip" };
  }
  if (source.assetPattern) {
    const mode = normalizeAssetPatternMode(source.assetPatternMode);
    if (!isValidAssetPattern(source.assetPattern, mode)) {
      throw new Error(t("errors.invalidAssetPattern"));
    }
    return assetForPattern(
      assets,
      source.assetPattern,
      mode,
      source.assetArchitecture ?? "auto",
      platform,
      source.assetExtension,
    );
  }
  if (source.assetExtension) {
    return assetForExtension(
      assets,
      source.assetExtension,
      source.assetArchitecture ?? "auto",
      platform,
    );
  }
  return platform ? assetForPlatform(assets, platform) : undefined;
}

const isDraftRelease = (item: Record<string, unknown>) => item.draft === true;

function rankedReleases(payload: unknown, channel: UpdateChannel, normalize: (payload: unknown) => Release,
  preferences: Pick<TrackedSource,"releaseTagPattern"|"versionExtractionPattern"|"versionExtractionSource"> = {}) {
  const candidates = (Array.isArray(payload) ? payload : [payload]).filter(isRecord)
    .filter(item => !isDraftRelease(item)).map(raw => ({raw,release:normalize(raw)})).filter(item => !item.release.draft);
  if (!candidates.length) throw new Error(t("errors.noPublishedReleases"));
  if (!validReleasePreferences({...preferences,updateChannel:channel})) throw new Error(t("releasePolicy.invalid"));
  const matches = candidates.filter(({release}) => releaseMatchesPreferences({...preferences,updateChannel:channel},
    release.tag_name || release.name || "",release.prerelease));
  if (!matches.length) {
    if (channel === "stable" && !preferences.releaseTagPattern) throw new Error(t("errors.noStableRelease"));
    throw new Error(t("releasePolicy.noMatchingRelease"));
  }
  const newestFirst = (left: typeof matches[number], right: typeof matches[number]) =>
    (Date.parse(right.release.published_at ?? "") || publishedAt(right.raw)) -
    (Date.parse(left.release.published_at ?? "") || publishedAt(left.raw));
  matches.sort(newestFirst);
  if (channel === "pre-release") return [
    ...matches.filter(({release}) => isPreviewRelease(release.tag_name || release.name || "",release.prerelease)),
    ...matches.filter(({release}) => !isPreviewRelease(release.tag_name || release.name || "",release.prerelease)),
  ];
  return matches;
}

export function pickRelease(payload: unknown, channel: UpdateChannel): unknown {
  return rankedReleases(payload,channel,normalizeRelease)[0].raw;
}

export function selectCompatibleRelease(
  payload: unknown,
  channel: UpdateChannel,
  normalize: (payload: unknown) => Release,
  source: TrackedSource,
  platform: Platform | null | undefined,
): { release: Release; asset: ReleaseAsset | undefined; normalizedVersion?: string } {
  const releases = rankedReleases(payload,channel,normalize,source).map(candidate => candidate.release);
  let firstCompatible: { release: Release; asset: ReleaseAsset; normalizedVersion?: string } | undefined;
  let extractionFailed = false;
  for (const release of releases) {
    const asset = selectReleaseAsset(source, release.assets ?? [], platform);
    if (!asset) continue;
    const tag = release.tag_name || release.name || "";
    const normalizedVersion = normalizedReleaseVersion(source,tag,asset.name);
    if (source.versionExtractionPattern && !normalizedVersion) { extractionFailed = true; continue; }
    firstCompatible ??= { release, asset, normalizedVersion };
    if (!isVersionSkipped(source,tag)) return { release, asset, normalizedVersion };
  }
  if (!firstCompatible && extractionFailed) throw new Error(t("releasePolicy.noExtractedVersion"));
  return firstCompatible ?? { release: releases[0], asset: undefined };
}

export async function fetchReleaseNotesForVersion(
  source: TrackedSource,
  version: string | undefined,
  dependencies: Pick<ReleaseCheckDependencies, "fetchReleaseMetadata">,
): Promise<string | undefined> {
  if (!version?.trim()) return undefined;
  try {
    const { provider, reference } = resolveProvider(source.url,source.privateProvider);
    if (!provider.releaseByTagApiUrls) return undefined;
    const payload = await dependencies.fetchReleaseMetadata(provider.releaseByTagApiUrls(reference, version),privateAccess(source));
    const candidates = Array.isArray(payload) ? payload : [payload];
    for (const candidate of candidates) {
      if (!isRecord(candidate) || isDraftRelease(candidate)) continue;
      const release = provider.normalize(candidate);
      if (!release.draft && release.tag_name === version) return release.body ?? undefined;
    }
    return undefined;
  } catch {
    return undefined;
  }
}

export function sameReleaseAsset(left:TrackedSource,right:TrackedSource):boolean{
  return left.id===right.id&&left.url===right.url&&left.privateProvider===right.privateProvider&&
    (left.releaseTag??left.version)===(right.releaseTag??right.version)&&left.assetName===right.assetName&&
    left.assetUrl===right.assetUrl&&left.sha256===right.sha256;
}

export function mergeReleaseObservation(source:TrackedSource,release:Release,asset:ReleaseAsset,normalizedVersion:string|undefined,downloadUrl:string,releasePageUrl:string|undefined,iconUrl:string|undefined,checkedAt:string):TrackedSource{
    const version = release.tag_name || release.name || t("cards.unversionedRelease");
    const sameAsset = sameReleaseAsset(source,{...source,version,releaseTag:release.tag_name,assetName:asset.name,assetUrl:downloadUrl,sha256:asset.sha256??undefined});
    return {
      ...source,
      version,
      releaseDate: release.published_at ?? undefined,
      releasePageUrl,
      releaseTag: release.tag_name,
      releasePrerelease: release.prerelease,
      normalizedVersion,
      releaseNotes: release.body ?? undefined,
      assetName: asset.name,
      assetUrl: downloadUrl,
      sha256: asset.sha256 ?? undefined,
      checkedAt,
      releaseCheckSucceeded: true,
      error: "",
      iconUrl: iconUrl ?? source.iconUrl,
      downloadPath: sameAsset ? source.downloadPath : undefined,
      downloadedSha256: sameAsset ? source.downloadedSha256 : undefined,
      hashVerified: sameAsset ? source.hashVerified : undefined,
      verificationStatus: sameAsset && source.hashVerified === true
        ? "verified"
        : sameAsset && source.hashVerified === false
          ? "failed"
          : asset.sha256
            ? "pending"
            : "unavailable",
      signatureStatus: sameAsset ? source.signatureStatus ?? "unavailable" : "unavailable",
      signatureIdentity: sameAsset ? source.signatureIdentity : undefined,
    };
}

export async function checkSourceFlow(
  source: TrackedSource,
  platform: Platform | null,
  dependencies: ReleaseCheckDependencies,
): Promise<ReleaseCheckResult> {
  const now = dependencies.now ?? (() => new Date().toISOString());
  try {
    const { provider, reference } = resolveProvider(source.url,source.privateProvider);
    let iconUrl = source.iconUrl;
    if (!iconUrl && dependencies.fetchRepositoryIcon) {
      try {
        const fetchedIcon = await dependencies.fetchRepositoryIcon(provider.repoApiUrl(reference),privateAccess(source));
        iconUrl = fetchedIcon ? fetchedIcon : undefined;
      } catch {
      }
    }

    const apiUrls = provider.releaseApiUrls(reference, legacyProviderChannel(getUpdateChannel(source)));
    const payload = await dependencies.fetchReleaseMetadata(apiUrls,privateAccess(source));
    const { release, asset, normalizedVersion } = selectCompatibleRelease(payload, getUpdateChannel(source), (candidate) => provider.normalize(candidate), source, platform);
    const assets = release.assets ?? [];

    if (!asset) {
      if (source.assetPattern) {
        throw new Error(t("errors.noAssetMatchesPattern", { pattern: source.assetPattern }));
      }
      if (source.assetExtension) {
        const architecture = source.assetArchitecture ?? "auto";
        const availableExtensions = [
          ...new Set(
            assets
              .map((item) => (item.name.match(/\.[^./]+$/)?.[0] ?? "").toLowerCase())
              .filter(Boolean),
          ),
        ].sort();
        const availableLabel = availableExtensions.length
          ? t("errors.releaseOffers", { extensions: availableExtensions.join(", ") })
          : "";
        throw new Error(
          t("errors.noAssetEndsWith", { extension: source.assetExtension, architecture, availableLabel }),
        );
      }
      const supported = platform ? (assets.length ? "see release assets" : "no known formats") : "no platform";
      throw new Error(
        `No release asset matched ${platform?.os ?? "this system"} ${platform?.arch ?? ""} automatically. Preferred formats: ${supported}.`,
      );
    }

    const downloadUrl=privateAssetUrl(source,asset);
    if(!downloadUrl)throw new Error("No supported authenticated asset endpoint.");
    const updated = mergeReleaseObservation(source,release,asset,normalizedVersion,downloadUrl,resolveReleasePageUrl(provider,reference,release),iconUrl,now());
    return { source: updated, ok: true };
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    return {
      source: { ...source, checkedAt: now(), releaseCheckSucceeded: false, error: detail },
      ok: false,
      error: detail,
    };
  }
}
