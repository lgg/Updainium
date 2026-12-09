import { t } from "./i18n.ts";
import { validVersionIdentity, validSkippedVersions } from "./versionComparison.ts";
import { isUpdateChannel, type UpdateChannel, type VersionExtractionSource } from "./releasePolicy.ts";

export const backupFileName = "updainium-settings.json";
export const maxBackupBytes = 5 * 1024 * 1024;
export const maxBackupSources = 1000;

export function parseGistId(input: string): string {
  let id = input.trim();
  if (id.startsWith("https://")) {
    const url = new URL(id);
    if (url.hostname !== "gist.github.com" || url.username || url.password || url.port) {
      throw new Error(t("backup.enterGistUrlOrId"));
    }
    const parts = url.pathname.split("/").filter(Boolean);
    id = parts.length === 1 ? parts[0] : parts[1];
    if (parts.length > 3) throw new Error(t("backup.invalidGistUrl"));
  }
  if (!/^[a-f0-9]{1,64}$/i.test(id)) throw new Error(t("backup.enterValidGistUrlOrId"));
  return id;
}

export type BackupSource = {
  id: string;
  repo: string;
  url: string;
  appIdentifier?: string;
  portableDirectory?: string;
  portableExecutable?: string;
  launchArguments?: string;
  launchEnvironment?: string;
  assetExtension?: string;
  assetArchitecture?: "auto" | "x86_64" | "aarch64" | "x86" | "arm";
  assetPattern?: string;
  assetPatternMode?: "exact" | "regex";
  updateChannel?: UpdateChannel;
  releaseTagPattern?: string;
  versionExtractionPattern?: string;
  versionExtractionSource?: VersionExtractionSource;
  skippedVersion?: string;
  skippedVersions?: string[];
  pinnedVersion?: string;
  ignoredUntil?: string;
  ignoreIndefinitely?: boolean;
};
export type BackupSettings = {
  backgroundEnabled: boolean;
  startOnLogin: boolean;
  mainBackups?: Record<string, string>;
  plugins?: Record<string, unknown>;
};
export type BackupConfig = {
  sources: unknown;
  backgroundEnabled: boolean;
  mainBackups?: Record<string, string>;
  plugins?: Record<string, unknown>;
};
export type Backup = {
  format: "updainium-backup";
  version: 1;
  exportedAt: string;
  settings: BackupSettings;
  sources: BackupSource[];
};

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function parseBackup(text: string): Backup {
  if (new TextEncoder().encode(text).length > maxBackupBytes) throw new Error(t("backup.exceedsLimit"));
  const value: unknown = JSON.parse(text);
  if (!record(value) || value.format !== "updainium-backup" || value.version !== 1 ||
      typeof value.exportedAt !== "string" || !record(value.settings) ||
      typeof value.settings.backgroundEnabled !== "boolean" || typeof value.settings.startOnLogin !== "boolean" ||
      !Array.isArray(value.sources)) throw new Error(t("backup.notSupportedBackup"));
  if (value.sources.length > maxBackupSources) {
    throw new Error(t("backup.tooManyApps", { max: maxBackupSources }));
  }
  let mainBackups: Record<string, string> | undefined;
  if (value.settings.mainBackups !== undefined) {
    if (!record(value.settings.mainBackups)) throw new Error(t("backup.invalidMainBackups"));
    mainBackups = {};
    for (const [login, id] of Object.entries(value.settings.mainBackups)) {
      if (typeof id !== "string") throw new Error(t("backup.invalidMainBackupId"));
      mainBackups[login.toLowerCase()] = id;
    }
  }
  const plugins = record(value.settings.plugins) ? value.settings.plugins : undefined;
  const ids = new Set<string>();
  const urls = new Set<string>();
  const sources = value.sources.map((source: unknown): BackupSource => {
    if (!record(source) || typeof source.id !== "string" || !source.id.trim() ||
        typeof source.repo !== "string" || !source.repo.trim() || typeof source.url !== "string") {
      throw new Error(t("backup.invalidApp"));
    }
    const url = new URL(source.url);
    if (url.protocol !== "https:" || url.username || url.password || url.search || url.hash || url.pathname.split("/").filter(Boolean).length < 2) {
      throw new Error(t("backup.sourcesMustBeHttps"));
    }
    const key = url.hostname === "github.com" ? url.href.toLowerCase().replace(/\/$/, "") : url.href.replace(/\/$/, "");
    if (ids.has(source.id) || urls.has(key)) throw new Error(t("backup.duplicateApps"));
    ids.add(source.id);
    urls.add(key);
    const result: BackupSource = { id: source.id, repo: source.repo, url: source.url };
    for (const key of ["appIdentifier", "portableDirectory", "portableExecutable", "launchArguments", "launchEnvironment", "assetExtension", "assetPattern"] as const) {
      if (source[key] !== undefined) {
        if (typeof source[key] !== "string") throw new Error(t("backup.invalidField", { field: key }));
        result[key] = source[key];
      }
    }
    if (result.portableDirectory !== undefined && !result.portableDirectory.trim()) throw new Error(t("backup.invalidField", { field: "portableDirectory" }));
    if (source.assetArchitecture !== undefined) {
      if (!["auto", "x86_64", "aarch64", "x86", "arm"].includes(String(source.assetArchitecture))) {
        throw new Error(t("backup.invalidArchitecture"));
      }
      result.assetArchitecture = source.assetArchitecture as BackupSource["assetArchitecture"];
    }
    if (source.assetPatternMode !== undefined) {
      if (!["exact", "regex"].includes(String(source.assetPatternMode))) {
        throw new Error(t("backup.invalidField", { field: "assetPatternMode" }));
      }
      result.assetPatternMode = source.assetPatternMode as BackupSource["assetPatternMode"];
    }
    if (source.updateChannel !== undefined) {
      if (!isUpdateChannel(source.updateChannel)) throw new Error(t("backup.invalidField", { field: "updateChannel" }));
      result.updateChannel = source.updateChannel;
    }
    for (const key of ["releaseTagPattern", "versionExtractionPattern"] as const) {
      if (source[key] !== undefined) {
        if (typeof source[key] !== "string" || source[key].length > 1024) throw new Error(t("backup.invalidField", {field:key}));
        result[key] = source[key];
      }
    }
    if (source.versionExtractionSource !== undefined) {
      if (source.versionExtractionSource !== "tag" && source.versionExtractionSource !== "asset") throw new Error(t("backup.invalidField",{field:"versionExtractionSource"}));
      result.versionExtractionSource = source.versionExtractionSource;
    }
    for (const key of ["skippedVersion", "ignoredUntil"] as const) {
      if (source[key] !== undefined) {
        if (typeof source[key] !== "string") throw new Error(t("backup.invalidField", { field: key }));
        result[key] = source[key];
      }
    }
    if (source.pinnedVersion !== undefined) {
      if (!validVersionIdentity(source.pinnedVersion)) throw new Error(t("backup.invalidField", { field: "pinnedVersion" }));
      result.pinnedVersion = source.pinnedVersion;
    }
    if (source.skippedVersions !== undefined) {
      if (!validSkippedVersions(source.skippedVersions)) throw new Error(t("backup.invalidField", { field: "skippedVersions" }));
      result.skippedVersions = [...source.skippedVersions];
    }
    if (source.ignoreIndefinitely !== undefined) {
      if (typeof source.ignoreIndefinitely !== "boolean") throw new Error(t("backup.invalidField", { field: "ignoreIndefinitely" }));
      result.ignoreIndefinitely = source.ignoreIndefinitely;
    }
    return result;
  });
  return { format: "updainium-backup", version: 1, exportedAt: value.exportedAt,
    settings: {
      backgroundEnabled: value.settings.backgroundEnabled, startOnLogin: value.settings.startOnLogin,
      ...(mainBackups ? { mainBackups } : {}),
      ...(plugins ? { plugins } : {}),
    }, sources };
}

export function createBackup(config: BackupConfig, startOnLogin: boolean): Backup {
  return parseBackup(JSON.stringify({ format: "updainium-backup", version: 1,
    exportedAt: new Date().toISOString(),
    settings: { backgroundEnabled: config.backgroundEnabled, startOnLogin,
      mainBackups: config.mainBackups, plugins: config.plugins },
    sources: config.sources }));
}

export function removeSourceFromCatalog(
  sources: { id: string }[],
  sourceOrId: { id: string } | string,
): { id: string }[] {
  const id = typeof sourceOrId === "string" ? sourceOrId : sourceOrId?.id;
  return sources.filter((source) => source.id !== id);
}

export const removeSource = removeSourceFromCatalog;
export const removeTrackedSource = removeSourceFromCatalog;
export const removeApp = removeSourceFromCatalog;
export const removeAppFromCatalog = removeSourceFromCatalog;
export const removeFromCatalog = removeSourceFromCatalog;
export const removeSourceFromSources = removeSourceFromCatalog;

export function restoreSources(backup: Backup, current: unknown, mode: "merge" | "replace") {
  if (!Array.isArray(current)) throw new Error(t("backup.invalidCatalog"));
  const restored = backup.sources.map((source) => ({ ...source, version: "", assetName: "", assetUrl: "", checkedAt: "", error: "" }));
  if (mode === "replace") return restored;
  if (!current.every((source) => record(source) && typeof source.id === "string" && typeof source.url === "string")) {
    throw new Error(t("backup.invalidCatalogExport"));
  }
  const result = [...current];
  for (const source of restored) {
    if (result.some((existing) => existing.url === source.url)) continue;
    if (result.some((existing) => existing.id === source.id)) source.id = crypto.randomUUID();
    result.push(source);
  }
  return result;
}
