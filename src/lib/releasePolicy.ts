import { safePatternMatches, capturedVersion, validSafePattern, validVersionPattern } from "./safePatterns.ts";

export const updateChannels = ["stable","pre-release","beta","alpha","nightly","custom"] as const;
export type UpdateChannel = typeof updateChannels[number];
export type VersionExtractionSource = "tag" | "asset";
export type ReleasePreferences = {
  updateChannel?: string;
  releaseTagPattern?: string;
  versionExtractionPattern?: string;
  versionExtractionSource?: VersionExtractionSource;
};
export const extractionTemplates = [
  { id: "semver", pattern: String.raw`([vV]?\d+(?:\.\d+){0,7}(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?)` },
  { id: "numeric", pattern: String.raw`(\d+(?:\.\d+){0,7})` },
] as const;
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
  const pattern = source.releaseTagPattern?.trim();
  if (pattern && !safePatternMatches(pattern,tag)) return false;
  const channel = normalizeUpdateChannel(source.updateChannel);
  if (channel === "stable") return !isPreviewRelease(tag,prerelease);
  if (channel === "pre-release") return true;
  if (channel === "custom") return Boolean(pattern);
  return channelWord(tag.split("+",1)[0],channel === "nightly" ? "nightly|canary|dev" : channel);
}
export function validReleasePreferences(source: ReleasePreferences): boolean {
  return (!source.releaseTagPattern || validSafePattern(source.releaseTagPattern)) &&
    (source.updateChannel !== "custom" || Boolean(source.releaseTagPattern?.trim())) &&
    (!source.versionExtractionPattern || validVersionPattern(source.versionExtractionPattern));
}
export function comparableVersion(value: string | null | undefined): boolean {
  if (!value) return false;
  const text = value.trim();
  return text.length <= 512 &&
    /^v?\d{1,32}(?:\.\d{1,32}){0,7}(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?(?:\+[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?$/i.test(text);
}
export function normalizedReleaseVersion(source: ReleasePreferences, tag: string, assetName: string): string | undefined {
  const pattern = source.versionExtractionPattern?.trim();
  if (!pattern) return undefined;
  const extracted = capturedVersion(pattern,source.versionExtractionSource === "asset" ? assetName : tag);
  return comparableVersion(extracted) ? extracted!.trim() : undefined;
}
