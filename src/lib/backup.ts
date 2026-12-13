import {ignoreTimestamp} from "./ignorePolicy.ts";
import {backupRepositoryUrl,mergeBackupProvenance} from "./backupInput.ts";
import {sharedGistReference} from "./gistReference.ts";
import {portableSubscriptions,localSubscriptions} from "./sharedCatalog.ts";
import {reviewOnlyEntry} from "./automaticConsent.ts";
import {validSourceId} from "./sourceId.ts";
import {validAuthority,validOrigin,type Authority,type Origin} from "./localInventory.ts";
import {sourceKey} from "./sourceIdentity.ts";
import { t } from "./i18n.ts";
import {normalizeAppearance,type PortableAppearance} from "./appearanceModel.ts";
import { normalizeOrganization } from "./libraryOrganization.ts";
import { packageIdentity, validPackageSource, validNativeOptions, type PackageIdentity } from "./packageIdentity.ts";
import { isPrivateProvider,privateRepositoryUrl, type PrivateProvider } from "./privateAccess.ts";
import { validVersionIdentity, validSkippedVersions } from "./versionComparison.ts";
import { comparableVersion,isUpdateChannel, validReleasePreferences, type UpdateChannel, type VersionExtractionSource } from "./releasePolicy.ts";
import { isValidAssetPattern, normalizeAssetPatternMode } from "./assets.ts";
import {updateCheckIntervals} from "./updateSchedule.ts";
import releaseNotesLanguages from "./releaseNotesLanguages.json" with {type:"json"};

export const backupFileName = "updainium-settings.json";
export const maxBackupBytes = 5 * 1024 * 1024;
export const maxBackupSources = 1000;

export function parseGistId(input: string): string {
  const result=sharedGistReference(input);
  if("id" in result)return result.id;
  if(result.error==="revision")throw new Error(t("backup.gistRevisionRequiresReview"));
  throw new Error(t(result.error==="url"?"backup.enterGistUrlOrId":"backup.enterValidGistUrlOrId"));
}

export type BackupSource = {
  id: string;
  repo: string;
  url: string;
  privateProvider?: PrivateProvider;
  privateCatalogOrigin?: true;
  packageIdentity?: PackageIdentity;
  trackingOnly?: boolean;
  installationOrigin?: Origin;
  updateAuthority?: Authority;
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
  appearance?: PortableAppearance;
  backgroundEnabled: boolean;
  startOnLogin: boolean;
  portableRollbackRetention?: number;
  portableRollbackBudgetGiB?: number;
  plugins?: Record<string, unknown>;
};
export type BackupConfig = {
  appearance?: PortableAppearance;
  sources: unknown;
  backgroundEnabled: boolean;
  mainBackups?: Record<string, string>;
  portableRollbackRetention?: number;
  portableRollbackBudgetGiB?: number;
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

function safePreferences(input: unknown, ids: string[]): Record<string, unknown> {
  if (!record(input)) return {};
  const output: Record<string, unknown> = {};
  const known = new Set(ids);
  if(Array.isArray(input.sharedCatalogs))output.sharedCatalogs=portableSubscriptions(input.sharedCatalogs);
  for (const key of ["favorites", "pinned"]) {
    if (Array.isArray(input[key])) output[key] = [...new Set(input[key].filter((id): id is string => typeof id === "string" && known.has(id)))];
  }
  if (record(input.libraryOrganization)) output.libraryOrganization = normalizeOrganization(input.libraryOrganization, ids);
  if (input.applicationView === "all" || input.applicationView === "ignored") output.applicationView = input.applicationView;
  if (record(input.sort) && typeof input.sort.sortBy==="string" && ["name","author","lastUpdated","updateStatus","pinned","favorites","provider"].includes(input.sort.sortBy) &&
      (input.sort.sortDirection === "asc" || input.sort.sortDirection === "desc")) {
    output.sort = { sortBy: input.sort.sortBy, sortDirection: input.sort.sortDirection };
  }
  if(record(input.releaseNotes)&&typeof input.releaseNotes.language==="string"&&releaseNotesLanguages.includes(input.releaseNotes.language)){
    output.releaseNotes={language:input.releaseNotes.language};
  }
  if(record(input.updateChecks)){
    const checks:Record<string,unknown>={};
    if(updateCheckIntervals.includes(input.updateChecks.interval as typeof updateCheckIntervals[number]))checks.interval=input.updateChecks.interval;
    if(record(input.updateChecks.apps)){
      const apps=Object.fromEntries(Object.entries(input.updateChecks.apps).filter(([id,value])=>known.has(id)&&record(value)&&updateCheckIntervals.includes(value.interval as typeof updateCheckIntervals[number])).map(([id,value])=>[id,{interval:(value as Record<string,unknown>).interval}]));
      if(Object.keys(apps).length)checks.apps=apps;
    }
    if(Object.keys(checks).length)output.updateChecks=checks;
  }
  return output;
}

export {sourceKey} from "./sourceIdentity.ts";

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
  const ids = new Set<string>();
  const urls = new Set<string>();
  const sources = value.sources.map((source: unknown): BackupSource => {
    if (!record(source) || !validSourceId(source.id) ||
        typeof source.repo !== "string" || !source.repo.trim() || typeof source.url !== "string") {
      throw new Error(t("backup.invalidApp"));
    }
    const native = source.packageIdentity !== undefined;
    let url:URL;
    try{
      if(native&&!validPackageSource(source))throw Error("Invalid native package identity.");
      url=native?new URL(source.url):backupRepositoryUrl(source.url);
    }catch{throw new Error(t("backup.sourcesMustBeHttps"));}
    const key = sourceKey(url.href);
    if (ids.has(source.id) || urls.has(key)) throw new Error(t("backup.duplicateApps"));
    ids.add(source.id);
    urls.add(key);
    const result: BackupSource = { id: source.id, repo: source.repo, url: source.url };
    if (native) result.packageIdentity=packageIdentity(source.packageIdentity)!;
    if(source.installationOrigin!==undefined){if(!validOrigin(source.installationOrigin))throw Error(t("backup.invalidApp"));result.installationOrigin=source.installationOrigin;}
    if(source.updateAuthority!==undefined){if(!validAuthority(source.updateAuthority))throw Error(t("backup.invalidApp"));result.updateAuthority=source.updateAuthority;}
    if(source.trackingOnly!==undefined){if(typeof source.trackingOnly!=="boolean"||native&&source.trackingOnly)throw new Error(t("backup.invalidApp"));if(source.trackingOnly)result.trackingOnly=true;}
    if(source.privateCatalogOrigin!==undefined){if(source.privateCatalogOrigin!==true)throw Error(t("backup.invalidApp"));result.privateCatalogOrigin=true;}
    if (source.privateProvider !== undefined) {
      if (native||!isPrivateProvider(source.privateProvider)||!privateRepositoryUrl(source.url,source.privateProvider)) throw new Error(t("backup.invalidField", {field:"privateProvider"}));
      result.privateProvider=source.privateProvider;
    }
    // Older backups may contain a device-local native identifier. Accept
    // the legacy schema but never restore that identifier as a live binding.
    if(!native&&["portableDirectory","installerDirectory"].some(key=>typeof source[key]==="string"&&!!(source[key] as string).trim()))result.trackingOnly=true;
    if(source.appIdentifier!==undefined){
      if(typeof source.appIdentifier!=="string")throw new Error(t("backup.invalidField",{field:"appIdentifier"}));
      if(!native&&source.appIdentifier.trim())result.trackingOnly=true;
    }
    for (const key of ["assetExtension", "assetPattern"] as const) {
      if (source[key] !== undefined) {
        if (typeof source[key] !== "string") throw new Error(t("backup.invalidField", { field: key }));
        result[key] = source[key];
      }
    }
    if (source.assetArchitecture !== undefined) {
      if (typeof source.assetArchitecture!=="string"||!["auto", "x86_64", "aarch64", "x86", "arm"].includes(source.assetArchitecture)) {
        throw new Error(t("backup.invalidArchitecture"));
      }
      result.assetArchitecture = source.assetArchitecture as BackupSource["assetArchitecture"];
    }
    if (source.assetPatternMode !== undefined) {
      if (typeof source.assetPatternMode!=="string"||!["exact", "regex"].includes(source.assetPatternMode)) {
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
    if (result.assetPattern && !isValidAssetPattern(result.assetPattern, normalizeAssetPatternMode(result.assetPatternMode))) {
      throw new Error(t("backup.invalidField", { field: "assetPattern" }));
    }
    if (!validReleasePreferences(result)) {
      throw new Error(t("backup.invalidField", { field: "release preferences" }));
    }
    // Older backups may contain an empty string for a cleared policy.
    if (source.skippedVersion !== undefined && source.skippedVersion !== "") {
      if (!validVersionIdentity(source.skippedVersion)) throw new Error(t("backup.invalidField", { field: "skippedVersion" }));
      result.skippedVersion = source.skippedVersion;
    }
    if (source.ignoredUntil !== undefined && source.ignoredUntil !== "") {
      if (typeof source.ignoredUntil !== "string" || ignoreTimestamp(source.ignoredUntil)===undefined) {
        throw new Error(t("backup.invalidField", { field: "ignoredUntil" }));
      }
      result.ignoredUntil = source.ignoredUntil;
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
  const plugins = safePreferences(value.settings.plugins, [...ids]);
  const budget=value.settings.portableRollbackBudgetGiB;
  if(budget!==undefined&&(typeof budget!=="number"||!Number.isInteger(budget)||budget<1||budget>128))throw Error(t("backup.invalidField",{field:"portableRollbackBudgetGiB"}));
  const retention = value.settings.portableRollbackRetention;
  if (retention !== undefined && (typeof retention !== "number" || !Number.isInteger(retention) || retention < 1 || retention > 5)) {
    throw new Error(t("backup.invalidField", {field: "portableRollbackRetention"}));
  }
  return { format: "updainium-backup", version: value.version, exportedAt: value.exportedAt,
    settings: {
      backgroundEnabled: false, startOnLogin: false,
      ...(typeof retention === "number" ? { portableRollbackRetention: retention } : {}),
      ...(typeof budget==="number"?{portableRollbackBudgetGiB:budget}:{}),
      ...(value.settings.appearance !== undefined ? {appearance:normalizeAppearance(value.settings.appearance)} : {}),
      ...(Object.keys(plugins).length ? { plugins } : {}),
    }, sources };
}

export function createBackup(config: BackupConfig, _startOnLogin?: boolean): Backup {
  if(!Array.isArray(config.sources))throw new Error(t("backup.invalidCatalogExport"));
  const fields=["id","repo","url","privateProvider","privateCatalogOrigin","packageIdentity","trackingOnly","installationOrigin","updateAuthority","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource","skippedVersion","skippedVersions","pinnedVersion","ignoredUntil","ignoreIndefinitely"];
  const sources=config.sources.map(source=>{
    if(!record(source))throw new Error(t("backup.invalidApp"));
    if(source.packageIdentity!==undefined&&!validPackageSource(source))throw new Error(t("backup.invalidApp"));
    const portable=Object.fromEntries(fields.filter(key=>Object.hasOwn(source,key)).map(key=>[key,source[key]]));
    // A local executable, managed folder or installer destination is not a
    // portable operation binding. Keep the release source for review only on
    // another device, preserving the original local route on a matching restore.
    if(source.packageIdentity===undefined&&["appIdentifier","portableDirectory","installerDirectory"].some(key=>typeof source[key]==="string"&&!!(source[key] as string).trim()))portable.trackingOnly=true;
    return portable;
  });
  return parseBackup(JSON.stringify({ format: "updainium-backup", version: 2,
    exportedAt: new Date().toISOString(),
    settings: { backgroundEnabled: false, startOnLogin: false,
      portableRollbackRetention: config.portableRollbackRetention, portableRollbackBudgetGiB:config.portableRollbackBudgetGiB, plugins: safePreferences(config.plugins,sources.map(source=>String(source.id))),appearance:config.appearance },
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
  if (!current.every((source) => record(source) && validSourceId(source.id) && typeof source.url === "string")) {
    throw new Error(t("backup.invalidCatalogExport"));
  }
  const byUrl = new Map<string, Record<string,unknown>[]>();
  for (const local of current) {
    // Invalid legacy URLs may be removed by replace, but must never match another installation.
    let key:string;
    try{key=sourceKey(local.url);}catch{continue;}
    const entries=byUrl.get(key)??[];
    entries.push(local);byUrl.set(key,entries);
  }
  const used = new Set(current.map(source => source.id));
  if(used.size!==current.length)throw Error("Duplicate local application IDs; repair the catalog before restoring.");
  const result = mode === "merge" ? [...current] : [];
  for (const source of backup.sources) {
    const matches=byUrl.get(sourceKey(source.url))??[];
    if(matches.length>1)throw new Error("Multiple local entries match this backup source. Resolve duplicates before restoring.");
    const local=matches[0];
    if(local&&source.packageIdentity&&!validPackageSource(local))throw Error("Existing local native package binding is invalid; repair the catalog before restoring.");
    if(local&&local.privateProvider!==undefined&&!privateRepositoryUrl(String(local.url),local.privateProvider))throw Error("Existing local private provider binding is invalid; repair the catalog before restoring.");
    if (mode === "merge" && local) {
      const protectedLocal=mergeBackupProvenance(local,source);
      if(protectedLocal!==local)result[result.indexOf(local)]=protectedLocal;
      continue;
    }
    let id = local ? String(local.id) : source.id;
    if (!local && used.has(id)) {
      do { id = crypto.randomUUID(); } while (used.has(id));
    }
    used.add(id);
    const localOnly = local && !source.packageIdentity ? Object.fromEntries(
      ["portableDirectory","portableExecutable","installerDirectory","trackingOnly","launchArguments","launchEnvironment","lastKnownInstalledVersion","installedVersionSource"]
        .filter(key => Object.hasOwn(local,key)).map(key => [key,local[key]])
    ) : local&&source.packageIdentity&&validNativeOptions(local.nativeOptions,source.packageIdentity)?{nativeOptions:local.nativeOptions}:{};
    // Canonically equivalent repository URLs can still be distinct exact local
    // manifest/credential bindings. Keep the existing route, including public access.
    const identity=local?{url:local.url,repo:typeof local.repo==="string"&&local.repo.trim()?local.repo:source.repo,...(source.packageIdentity?{packageIdentity:local.packageIdentity??source.packageIdentity}:{privateProvider:isPrivateProvider(local.privateProvider)?local.privateProvider:undefined})}:{};
    // A replacement may change tracking preferences, not rebind an existing local installation.
    const binding=local&&!source.packageIdentity?{appIdentifier:local.appIdentifier,trackingOnly:local.trackingOnly===true?true:undefined}:{};
    // Package format and filename/architecture selection are part of the existing managed
    // installation binding. A cross-device restore must not switch its storage lifecycle.
    const managedSelection=local&&!source.packageIdentity&&typeof local.portableDirectory==="string"&&local.portableDirectory.trim()
      ? {assetExtension:local.assetExtension,assetArchitecture:local.assetArchitecture,assetPattern:local.assetPattern,assetPatternMode:local.assetPatternMode,
        ...(local.versionExtractionSource==="asset"||source.versionExtractionSource==="asset"
          ? {versionExtractionSource:local.versionExtractionSource,versionExtractionPattern:local.versionExtractionPattern}: {})}
      : {};
    const classification={
      ...(local?.privateCatalogOrigin===true||source.privateCatalogOrigin===true?{privateCatalogOrigin:true as const}:{}),
      ...(local&&validAuthority(local.updateAuthority)?{updateAuthority:local.updateAuthority}:{}),
      ...(local&&validOrigin(local.installationOrigin)?{installationOrigin:local.installationOrigin}:{})
    };
    const restored={ ...source, ...localOnly, ...identity, ...binding, ...managedSelection,...classification, id, version: "", assetName: "", assetUrl: "", checkedAt: "", error: "" };
    const known=local?.installedNormalization;
    const policy={...source,...managedSelection};
    if(local&&!source.packageIdentity&&(local.appIdentifier||local.portableDirectory)&&record(known)&&
       validVersionIdentity(known.tag)&&known.tag===local.lastKnownInstalledVersion&&
       typeof known.version==="string"&&comparableVersion(known.version)&&
       typeof known.pattern==="string"&&known.pattern===local.versionExtractionPattern&&known.pattern===policy.versionExtractionPattern&&
       (known.source==="tag"||known.source==="asset")&&known.source===(local.versionExtractionSource??"tag")&&known.source===(policy.versionExtractionSource??"tag")){
      result.push({...restored,installedNormalization:{tag:known.tag,version:known.version,pattern:known.pattern,source:known.source}});
    }else result.push(restored);
  }
  if(result.length>maxBackupSources)throw new Error(t("backup.tooManyApps",{max:maxBackupSources}));
  return result;
}

/** Map portable library preferences to the IDs of the actual restored catalog. */
export function restoreLibraryPreferences(backup: Backup, sources: { id: string; url: string }[], current: Record<string, unknown>, mode: "merge" | "replace",restoreSchedule=false,applyPortable=true): Record<string, unknown> {
  const ids = sources.map(source => source.id);
  const idSet=new Set(ids);
  const byUrl = new Map<string,string|null>();
  for(const source of sources){try{const key=sourceKey(source.url);byUrl.set(key,byUrl.has(key)?null:source.id);}catch{/* Unmatched legacy URL; no imported preferences target it. */}}
  const remap = new Map(backup.sources.map(source => [source.id, byUrl.get(sourceKey(source.url))]));
  const incoming = applyPortable?safePreferences(backup.settings.plugins, backup.sources.map(source => source.id)):{};
  const result = { ...current };
  // Replacing a catalog must not resurrect device-local unattended consent.
  if(mode==="replace"){
    const reviewEntries=Object.fromEntries(ids.flatMap(id=>{
      const entry=reviewOnlyEntry(current.automaticUpdates,id);
      return entry?[[id,entry] as const]:[];
    }));
    delete result.automaticUpdates;delete result.automationJobs;delete result.resumeSessions;
    if(Object.keys(reviewEntries).length)result.automaticUpdates={enabled:false,apps:reviewEntries};
  }
  // Local restrictions may survive a matched ID, but never an orphaned entry.
  if(record(result.detachedSignatures))result.detachedSignatures=Object.fromEntries(Object.entries(result.detachedSignatures).filter(([id])=>idSet.has(id)));
  if(record(result.updateChecks)){
    const checks={...result.updateChecks};
    for(const key of ["apps","attempts","notified","notificationIntents"]){if(record(checks[key]))checks[key]=Object.fromEntries(Object.entries(checks[key]).filter(([id])=>idSet.has(id)));}
    result.updateChecks=checks;
  }
  for (const key of ["favorites", "pinned"]) {
    if (!Array.isArray(incoming[key])) {
      if(Array.isArray(current[key]))result[key]=current[key].filter(id=>typeof id==="string"&&idSet.has(id));
      continue;
    }
    const existing = mode === "merge" && Array.isArray(current[key]) ? current[key] : [];
    result[key] = [...new Set([...existing, ...incoming[key].map(id => remap.get(id))].filter(id => typeof id === "string" && idSet.has(id)))];
  }
  if (!incoming.libraryOrganization&&current.libraryOrganization)result.libraryOrganization=normalizeOrganization(current.libraryOrganization,ids);
  if (incoming.libraryOrganization) {
    const org = normalizeOrganization(incoming.libraryOrganization, backup.sources.map(source => source.id));
    const local = normalizeOrganization(mode === "merge" ? current.libraryOrganization : undefined, ids);
    const categories = [...local.categories];
    const assignments = new Map(Object.entries(local.assignments));
    const tags = new Map(Object.entries(local.tags));
    for (const category of org.categories) if (!categories.some(name => name.toLowerCase() === category.toLowerCase())) categories.push(category);
    for (const [id, names] of Object.entries(org.assignments)) {
      const target = remap.get(id);
      if (target) assignments.set(target, [...new Set([...(assignments.get(target) ?? []), ...names.map(name => categories.find(category => category.toLowerCase() === name.toLowerCase()) ?? name)])]);
    }
    for (const [id, names] of Object.entries(org.tags)) {
      const target = remap.get(id);
      if (target) tags.set(target, [...new Set([...(tags.get(target) ?? []), ...names])]);
    }
    result.libraryOrganization = normalizeOrganization({ categories, assignments: Object.fromEntries(assignments), tags: Object.fromEntries(tags) }, ids);
  }
  if(Array.isArray(incoming.sharedCatalogs)){
    const existing=localSubscriptions(current.sharedCatalogs);
    const restored=portableSubscriptions(incoming.sharedCatalogs);
    const byLocation=new Map(existing.map(row=>[JSON.stringify(row.location),row]));
    for(const row of restored)if(!byLocation.has(JSON.stringify(row.location)))byLocation.set(JSON.stringify(row.location),row);
    result.sharedCatalogs=[...byLocation.values()].slice(0,16);
  }
  for (const key of ["sort", "applicationView"]) if (Object.hasOwn(incoming,key)) result[key] = incoming[key];
  if(record(incoming.releaseNotes)){
    const old=record(result.releaseNotes)?result.releaseNotes:{};
    const language=incoming.releaseNotes.language;
    result.releaseNotes={...old,language,enabled:old.enabled===true&&old.language===language};
  }
  if(restoreSchedule&&record(incoming.updateChecks)){
    const old=record(result.updateChecks)?result.updateChecks:{};
    const checks={...old};
    if(Object.hasOwn(incoming.updateChecks,"interval"))checks.interval=incoming.updateChecks.interval;
    if(record(incoming.updateChecks.apps)){
      const apps=record(old.apps)?Object.fromEntries(Object.entries(old.apps).filter(([id])=>idSet.has(id))):{};
      for(const [id,value] of Object.entries(incoming.updateChecks.apps)){
        const target=remap.get(id);if(!target||!record(value))continue;
        const previous=apps[target];
        apps[target]={...(record(previous)?previous:{}),interval:value.interval};
      }
      checks.apps=apps;
    }
    result.updateChecks=checks;
  }
  return result;
}
