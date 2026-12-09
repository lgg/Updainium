import {
  assetForExtension,
  assetForPattern,
  assetForPlatform,
  isValidAssetPattern,
  normalizeAssetPatternMode,
  type Platform,
  type ReleaseAsset,
} from "./assets.ts";
import { giteaProvider } from "./providers/gitea.ts";
import { githubProvider } from "./providers/github.ts";
import { gitlabProvider } from "./providers/gitlab.ts";
import type { TrackedSource } from "./catalog";
import type { Release } from "./providers/types";
import { getUpdateChannel } from "./updateChannels.ts";
import { t } from "./i18n.ts";
import { resolveReleasePageUrl } from "./providers/releaseLinks.ts";

export type ReleaseCheckDependencies = {
  fetchReleaseMetadata: (apiUrls: string[]) => Promise<unknown>;
  fetchRepositoryIcon?: (apiUrl: string) => Promise<string | null | undefined>;
  now?: () => string;
};

export type ReleaseCheckResult = {
  source: TrackedSource;
  ok: boolean;
  error?: string;
};

const providers = [githubProvider, gitlabProvider, giteaProvider];

function resolveProvider(input: string | URL): { provider: (typeof providers)[number]; reference: import("./providers/types.ts").SourceReference } {
  let url: URL;
  try {
    url = typeof input === "string" ? new URL(input) : input;
  } catch {
    throw new Error(t("validation.enterValidUrl"));
  }
  if (url.protocol !== "https:" || url.username || url.password) {
    throw new Error(t("validation.httpsUrl"));
  }
  const provider =
    providers.find((candidate) => candidate.match(url)) ?? providers[providers.length - 1];
  const reference = provider.reference(url);
  if (reference.repositoryPath.split("/").length < 2) {
    throw new Error(t("validation.publicRepository"));
  }
  return { provider, reference };
}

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
  if (source.portableDirectory) {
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
const isPrereleaseRelease = (item: Record<string, unknown>) => item.prerelease === true;

function rankedReleases(payload: unknown, channel: "stable" | "pre-release"): Record<string, unknown>[] {
  const candidates = (Array.isArray(payload) ? payload : [payload])
    .filter(isRecord).filter((item) => !isDraftRelease(item));
  if (!candidates.length) throw new Error(t("errors.noPublishedReleases"));
  const newestFirst = (left: Record<string, unknown>, right: Record<string, unknown>) => publishedAt(right) - publishedAt(left);
  const stable = candidates.filter((item) => !isPrereleaseRelease(item)).sort(newestFirst);
  if (channel === "stable") {
    if (!stable.length) throw new Error(t("errors.noStableRelease"));
    return stable;
  }
  return [...candidates.filter(isPrereleaseRelease).sort(newestFirst), ...stable];
}

export function pickRelease(payload: unknown, channel: "stable" | "pre-release"): unknown {
  return rankedReleases(payload, channel)[0];
}

export function selectCompatibleRelease(
  payload: unknown,
  channel: "stable" | "pre-release",
  normalize: (payload: unknown) => Release,
  source: TrackedSource,
  platform: Platform | null | undefined,
): { release: Release; asset: ReleaseAsset | undefined } {
  const releases = rankedReleases(payload, channel).map((candidate) => normalize(candidate));
  for (const release of releases) {
    const asset = selectReleaseAsset(source, release.assets ?? [], platform);
    if (asset) return { release, asset };
  }
  return { release: releases[0], asset: undefined };
}

export async function fetchReleaseNotesForVersion(
  source: TrackedSource,
  version: string | undefined,
  dependencies: Pick<ReleaseCheckDependencies, "fetchReleaseMetadata">,
): Promise<string | undefined> {
  if (!version?.trim()) return undefined;
  const { provider, reference } = resolveProvider(source.url);
  const apiUrls = provider.releaseByTagApiUrls
    ? provider.releaseByTagApiUrls(reference, version)
    : provider.releaseApiUrls(reference);
  try {
    const payload = await dependencies.fetchReleaseMetadata(apiUrls);
    const release = provider.normalize(payload) as Release;
    return release.body ?? undefined;
  } catch {
    return undefined;
  }
}

export async function checkSourceFlow(
  source: TrackedSource,
  platform: Platform | null,
  dependencies: ReleaseCheckDependencies,
): Promise<ReleaseCheckResult> {
  const now = dependencies.now ?? (() => new Date().toISOString());
  try {
    const { provider, reference } = resolveProvider(source.url);
    let iconUrl = source.iconUrl;
    if (!iconUrl && dependencies.fetchRepositoryIcon) {
      try {
        const fetchedIcon = await dependencies.fetchRepositoryIcon(provider.repoApiUrl(reference));
        iconUrl = fetchedIcon ? fetchedIcon : undefined;
      } catch {
      }
    }

    const apiUrls = provider.releaseApiUrls(reference, getUpdateChannel(source));
    const payload = await dependencies.fetchReleaseMetadata(apiUrls);
    const { release, asset } = selectCompatibleRelease(payload, getUpdateChannel(source), (candidate) => provider.normalize(candidate), source, platform);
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

    const sameAsset =
      source.assetUrl === asset.browser_download_url &&
      (source.sha256 ?? undefined) === (asset.sha256 ?? undefined);
    const updated: TrackedSource = {
      ...source,
      version: release.tag_name || release.name || t("cards.unversionedRelease"),
      releaseDate: release.published_at ?? undefined,
      releasePageUrl: resolveReleasePageUrl(provider, reference, release),
      releaseTag: release.tag_name,
      releaseNotes: release.body ?? undefined,
      assetName: asset.name,
      assetUrl: asset.browser_download_url,
      sha256: asset.sha256 ?? undefined,
      checkedAt: now(),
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
      signatureStatus: source.signatureStatus ?? "unavailable",
    };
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
