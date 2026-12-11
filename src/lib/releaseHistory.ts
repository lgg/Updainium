import type { Platform, ReleaseAsset } from "./assets.ts";
import { assetMatchesArchitecture } from "./assets.ts";
import type { TrackedSource } from "./catalog.ts";
import type { Release } from "./providers/types.ts";
import { resolveProvider } from "./providers/registry.ts";
import { privateAssetUrl } from "./privateAccess.ts";
import { resolveReleasePageUrl } from "./providers/releaseLinks.ts";
import { selectReleaseAsset } from "./releaseCheck.ts";
import {safeReleaseAssets} from "./releaseAssetEvidence.ts";
import { isReleaseBlocked } from "./versionComparison.ts";
import { normalizedReleaseVersion, validReleasePreferences } from "./releasePolicy.ts";
import { validReviewTag } from "./releaseReview.ts";
import {publishedReleaseRows,validReleaseFlags} from "./releaseIdentityEvidence.ts";

export type ProviderPage = { payload: unknown; hasNext: boolean | null; fetchedAt: number; cached: boolean };
export type HistoryEntry = { release: Release; url?: string; assets: ReleaseAsset[] };
export type HistoryPage = { entries: HistoryEntry[]; hasNext: boolean; fetchedAt: number; cached: boolean; incomplete:boolean };
export type RepositorySearchMode = "auto" | "disabled" | "anonymous";
export type RepositorySearchItem = { name: string; url: string; description?: string };

export function searchMode(value: unknown): RepositorySearchMode {
  return value === "disabled" || value === "anonymous" ? value : "auto";
}
export function searchEnabled(mode: RepositorySearchMode, token: boolean): boolean {
  return mode !== "disabled" && (token || mode === "anonymous");
}
function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
function https(value: unknown): URL | undefined {
  if (typeof value !== "string") return undefined;
  try {
    const url = new URL(value);
    return url.protocol === "https:" && !url.username && !url.password ? url : undefined;
  } catch { return undefined; }
}
export function parseRepositorySearch(page: ProviderPage): {
  items: RepositorySearchItem[]; hasNext: boolean; incomplete: boolean; fetchedAt: number; cached: boolean
} {
  const payload = page.payload;
  if (!record(payload) || !Array.isArray(payload.items)) throw new Error("Invalid GitHub search response.");
  const items: RepositorySearchItem[] = [];
  const seen = new Set<string>();
  let incomplete=payload.incomplete_results!==false||payload.items.length>100;
  for (const raw of payload.items.slice(0,100)) {
    if (!record(raw) || raw.private !== false || (raw.visibility!==undefined&&raw.visibility!=="public") || typeof raw.full_name !== "string" || !/^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/.test(raw.full_name)) {incomplete=true;continue;}
    const url = https(raw.html_url);
    if (!url || url.hostname !== "github.com" || url.port || url.search || url.hash ||
        url.pathname.split("/").filter(Boolean).length !== 2 ||
        url.pathname.slice(1).toLowerCase() !== raw.full_name.toLowerCase() ||
        seen.has(url.href.toLowerCase())) {incomplete=true;continue;}
    seen.add(url.href.toLowerCase());
    items.push({name:raw.full_name,url:url.href,description:typeof raw.description === "string" ? raw.description.slice(0,500) : undefined});
  }
  return {items,hasNext:page.hasNext === true,incomplete,fetchedAt:page.fetchedAt,cached:page.cached};
}
export function compatibleHistoryAssets(source: TrackedSource, release: Release, platform: Platform): ReleaseAsset[] {
  const foreign = {
    windows: /(?:^|[^a-z0-9])(?:linux|darwin|macos|osx|mac|android|ios)(?:$|[^a-z0-9])/i,
    linux: /(?:^|[^a-z0-9])(?:win(?:dows|32|64)?|darwin|macos|osx|mac|android|ios)(?:$|[^a-z0-9])/i,
    macos: /(?:^|[^a-z0-9])(?:win(?:dows|32|64)?|linux|android|ios)(?:$|[^a-z0-9])/i,
  }[platform.os as "windows" | "linux" | "macos"];
  if (!foreign) return [];
  const incompatibleExtension = {
    windows: /\.(?:dmg|pkg|appimage|deb|rpm)$/i,
    linux: /\.(?:exe|msi|dmg|pkg)$/i,
    macos: /\.(?:exe|msi|appimage|deb|rpm)$/i,
  }[platform.os as "windows" | "linux" | "macos"];
  const assets = safeReleaseAssets(source, release.assets ?? []);
  return assets.filter(asset => typeof asset.name === "string" &&
    asset.name.length <= 1024 && !foreign.test(asset.name) && !incompatibleExtension.test(asset.name) &&
    Boolean(https(asset.browser_download_url)) &&
    assetMatchesArchitecture(asset.name,source.assetArchitecture ?? "auto",platform) &&
    Boolean(selectReleaseAsset(source,[asset],platform)));
}

export async function fetchHistoryPage(source: TrackedSource, platform: Platform, page: number,
  fetchPage: (urls: string[]) => Promise<ProviderPage>): Promise<HistoryPage> {
  if (!Number.isInteger(page) || page < 1 || page > 1000) throw new Error("Invalid release-history page.");
  const {provider,reference} = resolveProvider(source.url,source.privateProvider);
  if (!provider.releasePageApiUrls) throw new Error("This provider does not implement release history.");
  const pageSize = 20;
  const response = await fetchPage(provider.releasePageApiUrls(reference,page,pageSize));
  if (!Array.isArray(response.payload)) throw new Error("Provider returned an invalid release page.");
  const rows=response.payload.slice(0,pageSize);
  if(response.payload.length>1000)throw Error("Provider returned an oversized release-history response.");
  const records=rows.filter(record);
  const displayed=new Set(records);
  const releases=publishedReleaseRows(response.payload.filter(record),raw=>provider.normalize(raw));
  const entries:HistoryEntry[]=releases.filter(item=>displayed.has(item.raw)&&item.raw.draft!==true).map(({release})=>({release,url:resolveReleasePageUrl(provider,reference,release),assets:compatibleHistoryAssets(source,release,platform)}));
  const validDrafts=records.filter(raw=>raw.draft===true&&validReleaseFlags(raw)&&validReviewTag(raw.tag_name)).length;
  const incomplete=response.payload.length>pageSize||entries.length+validDrafts!==rows.length;
  return {entries,incomplete,hasNext:page < 1000 && (response.hasNext ?? response.payload.length >= pageSize),
    fetchedAt:response.fetchedAt,cached:response.cached};
}
/** Exact lookup uses the provider's bounded by-tag endpoints, never a full history scan. */
export async function fetchHistoryTag(source:TrackedSource,platform:Platform,tag:string,
  fetchPage:(urls:string[])=>Promise<ProviderPage>):Promise<HistoryPage>{
  if(!validReviewTag(tag))throw Error("Invalid exact release tag.");
  const {provider,reference}=resolveProvider(source.url,source.privateProvider);
  if(!provider.releaseByTagApiUrls)throw Error("This provider does not implement exact release lookup.");
  const response=await fetchPage(provider.releaseByTagApiUrls(reference,tag));
  if(!record(response.payload)||!validReleaseFlags(response.payload)||response.payload.draft===true)throw Error("Exact published release was not returned.");
  const release=provider.normalize(response.payload);
  if(release.draft||!validReleaseFlags(release)||release.tag_name!==tag)throw Error("Exact published release was not returned.");
  return {entries:[{release,url:resolveReleasePageUrl(provider,reference,release),assets:compatibleHistoryAssets(source,release,platform)}],
    hasNext:false,incomplete:false,fetchedAt:response.fetchedAt,cached:response.cached};
}
export function canRepairHistorical(source:TrackedSource,release:Release,asset:ReleaseAsset,platform:Platform,installed:string|null|undefined):boolean{
  const candidate=historicalSource(source,release,asset,platform);
  return !!candidate?.portableDirectory&&typeof installed==="string"&&installed===candidate.version&&typeof candidate.sha256==="string"&&/^[a-f0-9]{64}$/i.test(candidate.sha256);
}
export function historicalSource(source: TrackedSource, release: Release, asset: ReleaseAsset, platform: Platform): TrackedSource | undefined {
  if (!validReviewTag(release.tag_name) || !validReleaseFlags(release) || release.draft ||
      !compatibleHistoryAssets(source,release,platform).some(candidate => candidate.name === asset.name &&
        candidate.browser_download_url === asset.browser_download_url && candidate.apiUrl === asset.apiUrl && candidate.sha256 === asset.sha256)) return undefined;
  if (!validReleasePreferences(source)) return undefined;
  let normalizedVersion: string|undefined;
  try { normalizedVersion=normalizedReleaseVersion(source,release.tag_name,asset.name); } catch { return undefined; }
  if (source.versionExtractionPattern && !normalizedVersion) return undefined;
  const downloadUrl=privateAssetUrl(source,asset);
  if(!downloadUrl)return undefined;
  const {provider,reference} = resolveProvider(source.url,source.privateProvider);
  const candidate: TrackedSource = {...source,version:release.tag_name,releaseTag:release.tag_name,normalizedVersion,releasePrerelease:release.prerelease,
    releasePageUrl:resolveReleasePageUrl(provider,reference,release),
    releaseDate:release.published_at ?? undefined,releaseNotes:release.body ?? undefined,
    assetName:asset.name,assetUrl:downloadUrl,sha256:asset.sha256 ?? undefined,
    releaseCheckSucceeded:true,error:"",downloadPath:undefined,downloadedSha256:undefined,hashVerified:undefined,
    verificationStatus:asset.sha256 ? "pending" : "unavailable",signatureStatus:undefined,signatureIdentity:undefined};
  return isReleaseBlocked(candidate) ? undefined : candidate;
}
