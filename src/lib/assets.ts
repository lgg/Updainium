import { compileSafePattern, validSafePattern, boundedPatternText } from "./safePatterns.ts";

export type Platform = { os: string; arch: string };
export type Architecture = "auto" | "x86_64" | "aarch64" | "x86" | "arm";
export type AssetPatternMode = "exact" | "regex";
export type ReleaseAsset = { name: string; browser_download_url: string; sha256?: string | null; apiUrl?: string; integrityInvalid?: boolean };

export const formats: Record<string, string[]> = {
  windows: [".msi", ".exe", ".zip"],
  macos: [".dmg", ".pkg"],
  linux: [".appimage", ".deb", ".rpm"],
};

export const archAliases: Record<string, string[]> = {
  x86_64: ["x86_64", "amd64", "x64"],
  aarch64: ["aarch64", "arm64", "armv8"],
  x86: ["i386", "i686", "ia32", "x86"],
  arm: ["armv7", "armhf", "arm"],
};

/**
 * OS marker fragments that positively identify the platform in an asset
 * filename, so extensionless executables can be recognized automatically.
 */
const osKeywordSets: Record<string, string[]> = {
  linux: ["linux"],
  macos: ["macos", "darwin", "osx", "mac"],
  windows: ["windows", "win32", "win64", "win"],
};

/** Matches "universal" binary names that support any architecture. */
const universalPattern = /(^|[^a-z0-9])universal2?($|[^a-z0-9_])/i;

const allArchitectureAliases = Object.values(archAliases).flat();

function wordBoundaryRegExp(fragments: string[]): RegExp {
  return new RegExp(`(^|[^a-z0-9])(?:${fragments.join("|")})($|[^a-z0-9_]|_(?![0-9]))`, "i");
}

function mentions(name: string, fragments: string[]): string[] {
  return fragments.filter((fragment) =>
    wordBoundaryRegExp([fragment]).test(name),
  );
}

/**
 * Whether an asset name is compatible with the target architecture: either it
 * names the architecture (or a universal build) or it does not name one at all.
 */
function architectureMatches(name: string, aliases: string[]): boolean {
  const architectureMentions = mentions(name, allArchitectureAliases);
  return (
    !architectureMentions.length ||
    aliases.some((alias) => architectureMentions.includes(alias)) ||
    universalPattern.test(name)
  );
}

export function normalizeAssetPatternMode(input: unknown): AssetPatternMode {
  return input === "exact" ? "exact" : "regex";
}

export function isValidAssetPattern(pattern: string, mode: AssetPatternMode): boolean {
  if(!["exact","regex"].includes(mode)||!boundedPatternText(pattern,mode==="exact"?1024:256))return false;
  return mode==="exact"||validSafePattern(pattern);
}

export function buildAssetPattern(pattern: string, mode: AssetPatternMode): { test(value: string): boolean } | undefined {
  if (!isValidAssetPattern(pattern,mode)) throw new Error("Invalid or unsupported filename pattern.");
  const value = pattern.trim();
  if (!value) return undefined;
  if (mode === "exact") return {test: candidate => boundedPatternText(candidate,1024) && candidate.toLowerCase() === value.toLowerCase()};
  const expression = compileSafePattern(value);
  return {test: candidate => boundedPatternText(candidate,1024) && expression.test(candidate)};
}

export function assetMatchesPattern(
  name: string,
  pattern: string,
  mode: AssetPatternMode,
): boolean {
  const expression = buildAssetPattern(pattern, mode);
  return expression ? expression.test(name) : true;
}

export function assetMatchesArchitecture(
  name: string,
  architecture: Architecture,
  platform?: Platform | null,
): boolean {
  const selectedArchitecture = architecture === "auto" ? platform?.arch : architecture;
  const aliases = selectedArchitecture
    ? archAliases[selectedArchitecture] ?? [selectedArchitecture]
    : [];
  return architectureMatches(name.toLowerCase(), aliases);
}

/**
 * Picks the release asset whose native installer format matches this platform.
 * When no asset with a known format exists, falls back to extensionless
 * executables whose filename identifies this OS (such as
 * "frankenphp-linux-x86_64"). Assets naming another OS, contradicting the
 * device architecture, or carrying an extension from another platform are
 * never auto-selected.
 */
export function assetForPlatform(assets: ReleaseAsset[], platform: Platform): ReleaseAsset | undefined {
  const extensions = formats[platform.os];
  if (!extensions) return undefined;
  const aliases = archAliases[platform.arch] ?? [platform.arch];
  const foreignKeyword = wordBoundaryRegExp([
    ...Object.entries(osKeywordSets).filter(([os]) => os !== platform.os).flatMap(([, fragments]) => fragments),
    "android", "ios", "freebsd", "openbsd", "netbsd",
  ]);
  const auxiliary = /(?:^|[^a-z0-9])(?:source|sources|src|debug|symbols|pdb|sdk|checksums?|sha(?:256|512)|signature|signatures|readme|license|changelog|notice)(?:$|[^a-z0-9])/i;
  const candidates = assets.filter(({name}) => !foreignKeyword.test(name) && !auxiliary.test(name) &&
    architectureMatches(name.toLowerCase(), aliases));
  const specificity = (name: string) => mentions(name, aliases).length ? 0 : universalPattern.test(name) ? 1 : 2;
  const extensionCandidates = candidates.flatMap(asset => {
    const name = asset.name.toLowerCase();
    const extensionRank = extensions.findIndex(extension => name.endsWith(extension));
    return extensionRank < 0 ? [] : [{asset, extensionRank, specificity: specificity(name)}];
  });
  extensionCandidates.sort((left,right) => left.extensionRank-right.extensionRank || left.specificity-right.specificity);
  if (extensionCandidates.length) {
    const [first, second] = extensionCandidates;
    if (second && first.extensionRank === second.extensionRank && first.specificity === second.specificity) return undefined;
    return first.asset;
  }

  // This fallback is for binaries without an extension, not arbitrary archives,
  // checksums, foreign installers, documents or other OS-labelled downloads.
  const extensionless = candidates.filter(asset => !/\.[^./]+$/.test(asset.name));
  const platformKeyword = wordBoundaryRegExp(osKeywordSets[platform.os] ?? []);
  const keywordCandidates = extensionless.filter(asset => platformKeyword.test(asset.name))
    .map(asset => ({asset, specificity: specificity(asset.name.toLowerCase())}))
    .sort((left,right) => left.specificity-right.specificity);
  if (keywordCandidates.length) {
    const [first, second] = keywordCandidates;
    return second && first.specificity === second.specificity ? undefined : first.asset;
  }

  return assets.length === 1 && extensionless.length === 1 ? extensionless[0] : undefined;
}

/**
 * Picks the release asset matching an explicitly chosen file extension and
 * architecture. Assets naming an incompatible architecture stay rejected;
 * naming another OS is the user's explicit choice and is not filtered here.
 */
export function assetForExtension(
  assets: ReleaseAsset[],
  extension: string,
  architecture: Architecture,
  platform?: Platform | null,
  requireUnique = false,
): ReleaseAsset | undefined {
  const normalizedExtension = extension.toLowerCase();
  const selectedArchitecture = architecture === "auto" ? platform?.arch : architecture;
  const aliases = selectedArchitecture
    ? archAliases[selectedArchitecture] ?? [selectedArchitecture]
    : [];
  const candidates = assets.flatMap((asset) => {
    const name = asset.name.toLowerCase();
    if (!name.endsWith(normalizedExtension)) return [];
    const architectureMentions = mentions(name, allArchitectureAliases);
    const matchesArchitecture = aliases.some((alias) => architectureMentions.includes(alias));
    const universal = universalPattern.test(name);
    if (architectureMentions.length && !matchesArchitecture && !universal) return [];
    return [{ asset, specificity: matchesArchitecture ? 0 : universal ? 1 : 2 }];
  });
  candidates.sort((left, right) => left.specificity - right.specificity);
  if (requireUnique && candidates.length > 1 && candidates[0].specificity === candidates[1].specificity) return undefined;
  return candidates[0]?.asset;
}

export function assetForPattern(
  assets: ReleaseAsset[],
  pattern: string,
  mode: AssetPatternMode,
  architecture: Architecture,
  platform?: Platform | null,
  extension?: string,
): ReleaseAsset | undefined {
  const expression = buildAssetPattern(pattern, mode);
  if (!expression) return undefined;
  const normalizedExtension = extension?.toLowerCase();
  const matches = assets.filter((asset) => {
    const name = asset.name.toLowerCase();
    if (normalizedExtension && !name.endsWith(normalizedExtension)) return false;
    return expression.test(asset.name) && assetMatchesArchitecture(asset.name, architecture, platform);
  });
  return matches.length === 1 ? matches[0] : undefined;
}
