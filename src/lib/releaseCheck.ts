import {isSelfAliasSelection,selectSelfAlias} from "./selfReleaseAsset.ts";
import {
  assetForExtension,
  assetForPattern,
  assetForPlatform,
  assetMatchesArchitecture,
  formats,
  isValidAssetPattern,
  normalizeAssetPatternMode,
  type Platform,
  type ReleaseAsset,
} from "./assets.ts";
import { resolveProvider, isBuiltInProvider } from "./providers/registry.ts";
import { privateAccess, privateAssetUrl, type PrivateAccess } from "./privateAccess.ts";
import type { TrackedSource } from "./catalog";
import type { Release } from "./providers/types";
import { getUpdateChannel } from "./updateChannels.ts";
import { legacyProviderChannel, releaseMatchesPreferences, normalizedReleaseVersion, isPreviewRelease, validReleasePreferences, type UpdateChannel } from "./releasePolicy.ts";
import { normalizeRelease } from "./providers/shared.ts";
import { isVersionSkipped } from "./versionComparison.ts";
import { t } from "./i18n.ts";
import { resolveReleasePageUrl } from "./providers/releaseLinks.ts";
import {refreshedCache} from "./downloadCache.ts";

export type ReleaseCheckDependencies = {
  fetchReleaseMetadata: (apiUrls: string[], access?:PrivateAccess,completeReleaseList?:boolean) => Promise<unknown>;
  selectBuiltinRelease?: (payload:unknown,source:TrackedSource,platform:Platform)=>Promise<{release:Release;asset:ReleaseAsset|null;downloadUrl?:string}|null>;
  fetchRepositoryIcon?: (apiUrl: string, access?:PrivateAccess) => Promise<string | null | undefined>;
  now?: () => string;
  active?:()=>boolean;
  trustedSelfRepository?:string;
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

import {safeReleaseAssets} from "./releaseAssetEvidence.ts";
import {publishedReleaseRows,validReleaseFlags} from "./releaseIdentityEvidence.ts";
import {validReviewTag} from "./releaseReview.ts";
export {safeReleaseAssets} from "./releaseAssetEvidence.ts";

const managedFormats: Record<string, readonly string[]> = {
  windows: [".zip", ".exe"], linux: [".appimage", ".zip", ".tar.gz"], macos: [".zip", ".dmg"],
};
const managedOsMarkers: Record<string, string> = {
  windows: "win(?:dows|32|64)?", linux: "linux", macos: "darwin|macos|osx|mac",
};
function marker(expression: string): RegExp {
  return new RegExp(`(?:^|[^a-z0-9])(?:${expression})(?:$|[^a-z0-9])`, "i");
}

export function selectReleaseAsset(
  source: TrackedSource,
  assets: ReleaseAsset[],
  platform: Platform | null | undefined,
): ReleaseAsset | undefined {
  if (!platform) return undefined;
  if(source.assetPatternMode!==undefined&&source.assetPatternMode!=="exact"&&source.assetPatternMode!=="regex"||
     source.assetPattern!==undefined&&!isValidAssetPattern(source.assetPattern,normalizeAssetPatternMode(source.assetPatternMode)))throw Error(t("errors.invalidAssetPattern"));
  assets = safeReleaseAssets(source, assets);
  if (source.portableDirectory) {
    const formats = managedFormats[platform.os];
    if (!formats) return undefined;
    const extension = source.assetExtension?.toLowerCase() || formats[0];
    if (!formats.includes(extension)) return undefined;
    if(platform.os==="windows"&&extension===".exe"&&!source.portableExecutable?.trim())return undefined;
    const foreign = marker([...Object.entries(managedOsMarkers).filter(([os]) => os !== platform.os).map(([,value]) => value),
      "android|ios|freebsd|openbsd|netbsd"].join("|"));
    const localFormats = assets.filter(asset => asset.name.toLowerCase().endsWith(extension) && !foreign.test(asset.name) && (extension!==".exe"||!marker("setup|installer|uninstaller|unins[0-9]*").test(asset.name)));
    assets = localFormats.filter(asset => assetMatchesArchitecture(asset.name, source.assetArchitecture ?? "auto", platform));
    if (!source.assetPattern) {
      const auxiliary = marker("source|sources|src|debug|symbols|pdb|sdk|checksum|checksums|sha256|sha512|signature|signatures|readme|license|changelog|notice");
      const nativeMarker = marker(managedOsMarkers[platform.os]);
      const installerArchive = marker("setup|installer|uninstaller|unins[0-9]*");
      const binaryCandidates = localFormats.filter(asset => !auxiliary.test(asset.name) && !(platform.os==="windows" && extension===".zip" && installerArchive.test(asset.name)));
      const native = binaryCandidates.filter(asset => nativeMarker.test(asset.name));
      if (native.length) return assetForExtension(native, extension, source.assetArchitecture ?? "auto", platform, true);
      const candidates = binaryCandidates.filter(asset => assetMatchesArchitecture(asset.name, source.assetArchitecture ?? "auto", platform));
      return candidates.length === 1 ? candidates[0] : undefined;
    }
    source = {...source, assetExtension: extension};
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
      true,
    );
  }
  const selectedPlatform = source.assetArchitecture && source.assetArchitecture !== "auto"
    ? {...platform,arch:source.assetArchitecture}
    : platform;
  return assetForPlatform(assets, selectedPlatform);
}

const isDraftRelease = (item: Record<string, unknown>) => item.draft === true;

function rankedReleases(payload: unknown, channel: UpdateChannel, normalize: (payload: unknown) => Release,
  preferences: Pick<TrackedSource,"releaseTagPattern"|"versionExtractionPattern"|"versionExtractionSource"> = {}) {
  const candidates = publishedReleaseRows((Array.isArray(payload) ? payload : [payload]).filter(isRecord),normalize).filter(item=>!isDraftRelease(item.raw));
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
  trustedSelfRepository?:string,
): { release: Release; asset: ReleaseAsset | undefined; normalizedVersion?: string } {
  const releases = rankedReleases(payload,channel,normalize,source).map(candidate => candidate.release);
  let firstCompatible: { release: Release; asset: ReleaseAsset; normalizedVersion?: string } | undefined;
  let extractionFailed = false;
  for (const release of releases) {
    const asset = platform&&trustedSelfRepository&&isSelfAliasSelection(source,platform,trustedSelfRepository)
      ?selectSelfAlias(source,release,platform,trustedSelfRepository):selectReleaseAsset(source, release.assets ?? [], platform);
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
  if (!validReviewTag(version)) return undefined;
  try {
    const { provider, reference } = resolveProvider(source.url,source.privateProvider);
    if (!provider.releaseByTagApiUrls) return undefined;
    const payload = await dependencies.fetchReleaseMetadata(provider.releaseByTagApiUrls(reference, version),privateAccess(source));
    const candidates = Array.isArray(payload) ? payload : [payload];
    const matches=publishedReleaseRows(candidates.filter(isRecord),raw=>provider.normalize(raw))
      .filter(item=>!isDraftRelease(item.raw)&&item.release.tag_name===version);
    return matches.length===1?matches[0].release.body??undefined:undefined;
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
      iconUrl: source.privateProvider?undefined:iconUrl ?? source.iconUrl,
      ...refreshedCache(source,sameAsset,asset.sha256??undefined),
    };
}

export type ReleaseObservation={
  release:Release;
  asset:ReleaseAsset;
  normalizedVersion?:string;
  downloadUrl:string;
  releasePageUrl?:string;
  iconUrl?:string;
  checkedAt:string;
};

function noCompatibleAsset(source:TrackedSource,release:Release,platform:Platform|null):Error{
  if(source.portableDirectory&&platform?.os==="windows"&&!source.assetPattern&&(!source.assetExtension||source.assetExtension.toLowerCase()===".zip")&&
     (release.assets??[]).some(asset=>asset.name.toLowerCase().endsWith(".zip")&&marker("setup|installer|uninstaller|unins[0-9]*").test(asset.name)&&assetMatchesArchitecture(asset.name,source.assetArchitecture??"auto",platform)))
    return new Error(t("errors.installerArchiveReview"));
  if(source.assetPattern)return new Error(t("errors.noAssetMatchesPattern",{pattern:source.assetPattern}));
  if(source.assetExtension){
    const architecture=source.assetArchitecture??"auto";
    const architectureLabel=t(({auto:"addApp.architectureAuto",x86_64:"addApp.architectureX86_64",aarch64:"addApp.architectureAarch64",x86:"addApp.architectureX86",arm:"addApp.architectureArm"})[architecture]);
    const extensions=[...new Set((release.assets??[]).map(asset=>(asset.name.match(/(?:\.tar\.gz|\.[^./]+)$/i)?.[0]??"").toLowerCase()).filter(Boolean))].sort();
    const availableLabel=extensions.length?t("errors.releaseOffers",{extensions:extensions.join(", ")}):"";
    const os=platform?.os??"";
    const nativeFormat=formats[os]?.find(format=>extensions.includes(format));
    const platformHint=nativeFormat&&nativeFormat!==source.assetExtension.toLowerCase()?t("errors.platformHint",{platformHint:" "+t("errors.nativeFormatHint",{os,nativeFormat})}):"";
    return new Error(t("errors.noAssetForExtension",{extension:source.assetExtension,architecture:architectureLabel,availableLabel,platformHint}));
  }
  return new Error(t("errors.noAssetMatchedAutomatically",{os:platform?.os??"",arch:platform?.arch??"",supported:formats[platform?.os??""]?.join(", ")??t("errors.noKnownFormats")}));
}

/** Shared provider request, selection, and cancellation pipeline for the GUI and
 * the standalone release flow. No network request or result is used after a
 * source's review binding is no longer current. */
export async function collectReleaseObservation(source:TrackedSource,platform:Platform|null,dependencies:ReleaseCheckDependencies):Promise<ReleaseObservation|undefined>{
  const active=dependencies.active??(()=>true);
  if(!active())return;
  if(!validReleasePreferences(source))throw Error(t("releasePolicy.invalid"));
  if(source.assetPatternMode!==undefined&&source.assetPatternMode!=="exact"&&source.assetPatternMode!=="regex"||
     source.assetPattern!==undefined&&!isValidAssetPattern(source.assetPattern,normalizeAssetPatternMode(source.assetPatternMode)))throw Error(t("errors.invalidAssetPattern"));
  const {provider,reference}=resolveProvider(source.url,source.privateProvider);
  const access=privateAccess(source);
  const apiUrls=provider.releaseApiUrls(reference,legacyProviderChannel(getUpdateChannel(source)));
  if(!active())return;
  const payload=await dependencies.fetchReleaseMetadata(apiUrls,access,isBuiltInProvider(provider,source.privateProvider));
  if(!active())return;
  const trustedSelfRepository=isBuiltInProvider(provider,source.privateProvider)?dependencies.trustedSelfRepository:undefined;
  const native=platform&&!isSelfAliasSelection(source,platform,trustedSelfRepository)&&dependencies.selectBuiltinRelease&&isBuiltInProvider(provider,source.privateProvider)
    ?await dependencies.selectBuiltinRelease(payload,source,platform):null;
  if(!active())return;
  const {release,asset,normalizedVersion}=native
    ?{release:native.release,asset:native.asset??undefined,normalizedVersion:undefined}
    :selectCompatibleRelease(payload,getUpdateChannel(source),candidate=>provider.normalize(candidate),source,platform,trustedSelfRepository);
  if(!validReviewTag(release.tag_name)||release.draft===true||!validReleaseFlags(release))throw Error("Provider returned an invalid exact release identity.");
  if(!asset)throw noCompatibleAsset(source,release,platform);
  if(!safeReleaseAssets(source,release.assets??[]).some(candidate=>candidate.name===asset.name&&candidate.browser_download_url===asset.browser_download_url&&candidate.apiUrl===asset.apiUrl&&candidate.sha256===asset.sha256))throw Error("Provider returned ambiguous or invalid release asset evidence.");
  const downloadUrl=privateAssetUrl(source,asset);
  if(!downloadUrl||native&&native.downloadUrl!==downloadUrl)throw new Error(t("privateProvider.noAsset"));
  let iconUrl=source.privateProvider?undefined:source.iconUrl;
  if(!source.privateProvider&&!iconUrl&&dependencies.fetchRepositoryIcon){
    if(!active())return;
    try{iconUrl=(await dependencies.fetchRepositoryIcon(provider.repoApiUrl(reference),access))??undefined;}
    catch{/* Optional presentation metadata must not fail the release check. */}
  }
  if(!active())return;
  return {release,asset,normalizedVersion,downloadUrl,releasePageUrl:resolveReleasePageUrl(provider,reference,release),iconUrl,checkedAt:(dependencies.now??(()=>new Date().toISOString()))()};
}

export async function checkSourceFlow(source:TrackedSource,platform:Platform|null,dependencies:ReleaseCheckDependencies):Promise<ReleaseCheckResult>{
  try{
    const observation=await collectReleaseObservation(source,platform,dependencies);
    if(!observation)return {source,ok:false,error:t("operations.notCompleted")};
    const {release,asset,normalizedVersion,downloadUrl,releasePageUrl,iconUrl,checkedAt}=observation;
    return {source:mergeReleaseObservation(source,release,asset,normalizedVersion,downloadUrl,releasePageUrl,iconUrl,checkedAt),ok:true};
  }catch(error){
    const detail=error instanceof Error?error.message:String(error);
    if(dependencies.active&&!dependencies.active())return {source,ok:false,error:t("operations.notCompleted")};
    return {source:{...source,checkedAt:(dependencies.now??(()=>new Date().toISOString()))(),releaseCheckSucceeded:false,error:detail},ok:false,error:detail};
  }
}
