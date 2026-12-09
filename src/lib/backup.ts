import { t } from "./i18n.ts";
import { validVersionIdentity, validSkippedVersions } from "./versionComparison.ts";
import { isUpdateChannel, validReleasePreferences, type UpdateChannel, type VersionExtractionSource } from "./releasePolicy.ts";
import {isValidAssetPattern,normalizeAssetPatternMode} from "./assets.ts";
import {normalizeAppearance,portablePluginPreferences,remapBackupPreferences,type AppearanceBackup} from "./backupPreferences.ts";

import {validPackageIdentity,packageUrl,packageUrlKey,validPackageOptions,type PackageOptions,type PackageIdentity} from "./packageIdentity.ts";
import {validPrivateProvider,validPrivateRepository,type PrivateProvider} from "./privateRepositories.ts";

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
  managedPortable?: boolean;
  package?: PackageIdentity;
  packageOptions?: Omit<PackageOptions,"location">;
  privateProvider?: PrivateProvider;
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
  portableRollbackRetention?: number;
  appearance?: AppearanceBackup;
  plugins?: Record<string, unknown>;
};
export type BackupConfig = {
  sources: unknown;
  backgroundEnabled: boolean;
  mainBackups?: Record<string, string>;
  portableRollbackRetention?: number;
  appearance?: AppearanceBackup;
  plugins?: Record<string, unknown>;
};
export type Backup = {
  format: "updainium-backup";
  version: 1 | 2;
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
  if (!record(value) || value.format !== "updainium-backup" || (value.version !== 1 && value.version !== 2) ||
      typeof value.exportedAt !== "string" || !record(value.settings) ||
      typeof value.settings.backgroundEnabled !== "boolean" || typeof value.settings.startOnLogin !== "boolean" ||
      !Array.isArray(value.sources)) throw new Error(t("backup.notSupportedBackup"));
  if (value.sources.length > maxBackupSources) {
    throw new Error(t("backup.tooManyApps", { max: maxBackupSources }));
  }
  const appearance=normalizeAppearance(value.settings.appearance);
  const retention=value.settings.portableRollbackRetention;
  if(retention!==undefined&&(typeof retention!=="number"||!Number.isInteger(retention)||retention<1||retention>5))throw new Error(t("backup.invalidField",{field:"portableRollbackRetention"}));
  const ids = new Set<string>();
  const urls = new Set<string>();
  const sources = value.sources.map((source: unknown): BackupSource => {
    if (!record(source) || typeof source.id !== "string" || !/^[a-z0-9][a-z0-9._-]{0,127}$/i.test(source.id) || ["constructor","prototype","__proto__"].includes(source.id) ||
        typeof source.repo !== "string" || !source.repo.trim() || typeof source.url !== "string") {
      throw new Error(t("backup.invalidApp"));
    }
    const url = new URL(source.url);
    const pkg=source.package;
    if(pkg!==undefined && (!validPackageIdentity(pkg)||packageUrl(pkg)!==source.url||source.managedPortable===true))throw new Error(t("backup.invalidApp"));
    if (pkg===undefined && (url.protocol !== "https:" || url.username || url.password || url.search || url.hash || url.pathname.split("/").filter(Boolean).length < 2)) {
      throw new Error(t("backup.sourcesMustBeHttps"));
    }
    const key = canonicalBackupUrl(source.url);
    if (ids.has(source.id) || urls.has(key)) throw new Error(t("backup.duplicateApps"));
    ids.add(source.id);
    urls.add(key);
    const result: BackupSource = { id: source.id, repo: source.repo, url: source.url };
    if(validPackageIdentity(pkg)){result.package=pkg;}
    if(source.packageOptions!==undefined){
      if(!record(source.packageOptions))throw new Error(t("backup.invalidApp"));
      const {architecture,version}=source.packageOptions;
      const portable={...(architecture!==undefined?{architecture}:{}),...(version!==undefined?{version}:{})};
      if(!validPackageOptions(portable,pkg))throw new Error(t("backup.invalidApp"));
      if(Object.keys(portable).length)result.packageOptions=portable;
    }
    if(source.privateProvider!==undefined){
      if(result.package||!validPrivateProvider(source.privateProvider)||!validPrivateRepository(source.privateProvider,source.url))throw new Error(t("backup.invalidApp"));
      result.privateProvider=source.privateProvider;
    }
    for (const key of ["appIdentifier", "assetExtension", "assetPattern"] as const) {
      if(result.package)continue;
      if (source[key] !== undefined) {
        if (typeof source[key] !== "string") throw new Error(t("backup.invalidField", { field: key }));
        result[key] = source[key];
      }
    }
    if (source.managedPortable!==undefined && typeof source.managedPortable!=="boolean") throw new Error(t("backup.invalidField",{field:"managedPortable"}));
    if(!result.package&&(source.managedPortable===true || (value.version===1 && typeof source.portableDirectory==="string" && source.portableDirectory.trim())))result.managedPortable=true;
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
    if(!validReleasePreferences(result) || (result.assetPattern && !isValidAssetPattern(result.assetPattern,normalizeAssetPatternMode(result.assetPatternMode))))throw new Error(t("backup.invalidField",{field:"release pattern"}));
    return result;
  });
  const plugins=portablePluginPreferences(value.settings.plugins,sources.map(source=>source.id));
  return { format: "updainium-backup", version: value.version, exportedAt: value.exportedAt,
    settings: {
      backgroundEnabled: value.settings.backgroundEnabled, startOnLogin: value.settings.startOnLogin,
      ...(retention!==undefined ? {portableRollbackRetention:retention} : {}),
      ...(appearance ? {appearance} : {}),
      ...(Object.keys(plugins).length ? { plugins } : {}),
    }, sources };
}

export function createBackup(config: BackupConfig, startOnLogin: boolean): Backup {
  const sources=Array.isArray(config.sources)?config.sources.map(source=>record(source)?{...source,managedPortable:source.managedPortable===true||Boolean(source.portableDirectory)}:source):config.sources;
  return parseBackup(JSON.stringify({ format: "updainium-backup", version: 2,
    exportedAt: new Date().toISOString(),
    settings: { backgroundEnabled: config.backgroundEnabled, startOnLogin,
      portableRollbackRetention:config.portableRollbackRetention,appearance:config.appearance,plugins: config.plugins },
    sources }));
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
  const restored = backup.sources.map(source => ({ ...source, version: "", assetName: "", assetUrl: "", checkedAt: "", error: "", ...(source.managedPortable?{assetExtension:".zip"}:{}) }));
  if (!current.every((source) => record(source) && typeof source.id === "string" && typeof source.url === "string")) {
    throw new Error(t("backup.invalidCatalogExport"));
  }
  const reserved = new Set([...current.map(source=>source.id),...restored.map(source=>source.id)]);
  function freshId():string {
    let id=crypto.randomUUID();
    while(reserved.has(id))id=crypto.randomUUID();
    reserved.add(id);return id;
  }
  if(mode==="replace"){
    return restored.map(source=>current.some(existing=>existing.id===source.id&&canonicalBackupUrl(existing.url)!==canonicalBackupUrl(source.url))?{...source,id:freshId()}:source);
  }
  const result = [...current];
  for (const source of restored) {
    if (result.some((existing) => canonicalBackupUrl(existing.url) === canonicalBackupUrl(source.url))) continue;
    if (result.some((existing) => existing.id === source.id)) source.id = freshId();
    result.push(source);
  }
  if(result.length>maxBackupSources)throw new Error(t("backup.tooManyApps",{max:maxBackupSources}));
  return result;
}

function canonicalBackupUrl(raw:string):string{
  if(raw.startsWith("updainium-package:"))return packageUrlKey(raw);
  try{const u=new URL(raw);return (u.hostname==="github.com"?u.href.toLowerCase():u.href).replace(/\/$/,"");}catch{return raw;}
}
export function restorePortablePreferences(backup:Backup,restored:unknown[]):Record<string,unknown>|undefined{
  if(!backup.settings.plugins)return undefined;
  const mapping=new Map<string,string>();
  for(const source of backup.sources){
    const target=restored.find(item=>record(item)&&typeof item.id==="string"&&typeof item.url==="string"&&canonicalBackupUrl(item.url)===canonicalBackupUrl(source.url));
    if(record(target)&&typeof target.id==="string")mapping.set(source.id,target.id);
  }
  return remapBackupPreferences(backup.settings.plugins,mapping);
}

export function restoredBackupIds(backup:Backup,restored:{id:string;url:string}[]):string[]{
  const urls=new Set(backup.sources.map(source=>canonicalBackupUrl(source.url)));
  return restored.filter(source=>urls.has(canonicalBackupUrl(source.url))).map(source=>source.id);
}
