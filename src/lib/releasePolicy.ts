import {validVersionIdentity} from "./versionIdentity.ts";
import { safePatternMatches, capturedVersion, validSafePattern, validVersionPattern } from "./safePatterns.ts";
import sharedExtractionTemplates from "./extractionTemplates.json" with {type:"json"};

export const updateChannels = ["stable","pre-release","beta","alpha","nightly","custom"] as const;
export type UpdateChannel = typeof updateChannels[number];
export type VersionExtractionSource = "tag" | "asset";
export type ReleasePreferences = {
  updateChannel?: string;
  releaseTagPattern?: string;
  versionExtractionPattern?: string;
  versionExtractionSource?: VersionExtractionSource;
};
export const extractionTemplates = sharedExtractionTemplates as readonly {id:string;pattern:string}[];
export function isUpdateChannel(value: unknown): value is UpdateChannel {
  return typeof value === "string" && (updateChannels as readonly string[]).includes(value);
}
export function normalizeUpdateChannel(value: unknown): UpdateChannel {
  return isUpdateChannel(value) ? value : "stable";
}
export function legacyProviderChannel(value: UpdateChannel): "stable" | "pre-release" {
  return value === "stable" ? "stable" : "pre-release";
}
function channelWord(tag: string, word: string): boolean {
  return new RegExp(`(?:^|[^a-z])(?:${word})(?:$|[^a-z])`,"i").test(tag);
}
export function isPreviewRelease(tag: string, prerelease?: boolean): boolean {
  const value = tag.split("+",1)[0];
  return prerelease === true || channelWord(value,"beta|alpha|rc|pre|dev|nightly|preview|canary") ||
    (prerelease !== false && /^v?\d+(?:\.\d+)*-/i.test(value));
}
export function releaseMatchesPreferences(source: ReleasePreferences, tag: string, prerelease?: boolean): boolean {
  if(!validReleasePreferences(source)||!validVersionIdentity(tag)||prerelease!==undefined&&typeof prerelease!=="boolean")return false;
  const pattern = source.releaseTagPattern?.trim();
  if (pattern && !safePatternMatches(pattern,tag)) return false;
  const channel = normalizeUpdateChannel(source.updateChannel);
  if (channel === "stable") return !isPreviewRelease(tag,prerelease);
  if (channel === "pre-release") return true;
  if (channel === "custom") return Boolean(pattern);
  return channelWord(tag.split("+",1)[0],channel === "nightly" ? "nightly|canary|dev" : channel);
}
export function validReleasePreferences(source: ReleasePreferences): boolean {
  return (source.updateChannel===undefined||isUpdateChannel(source.updateChannel))&&
    (source.releaseTagPattern===undefined||validSafePattern(source.releaseTagPattern))&&
    (source.updateChannel!=="custom"||Boolean(source.releaseTagPattern?.trim()))&&
    (source.versionExtractionSource===undefined||source.versionExtractionSource==="tag"||source.versionExtractionSource==="asset")&&
    (source.versionExtractionPattern===undefined||validVersionPattern(source.versionExtractionPattern));
}
export function comparableVersion(value: string | null | undefined): boolean {
  if (typeof value!=="string"||!value||value.length>1024||/[\x00-\x1f\x7f-\x9f]/.test(value)) return false;
  const text = value.trim();
  return text.length <= 512 &&
    /^v?\d{1,32}(?:\.\d{1,32}){0,7}(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?(?:\+[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?$/i.test(text);
}
export function normalizedReleaseVersion(source: ReleasePreferences, tag: string, assetName: string): string | undefined {
  if(!validReleasePreferences(source))throw Error("Invalid release preferences.");
  const pattern = source.versionExtractionPattern?.trim();
  if (!pattern) return undefined;
  const extracted = capturedVersion(pattern,source.versionExtractionSource === "asset" ? assetName : tag);
  return comparableVersion(extracted) ? extracted!.trim() : undefined;
}
