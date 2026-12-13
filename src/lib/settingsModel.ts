import {sourceKey,sameSourceUrl} from "./sourceIdentity.ts";
import { isValidTrackedSource, normalizeSavedSource, type TrackedSource } from "./catalog.ts";
import { t } from "./i18n.ts";
import { enabledManagerIds } from "./packageIdentity.ts";
import { normalizeHistory, type HistoryEntry } from "./operationHistory.ts";
import { normalizeOrganization,libraryPreferences } from "./libraryOrganization.ts";

export type Settings = {
  version: 1;
  sources: TrackedSource[];
  portableRoot?: string;
  portableRollbackRetention?: number;
  portableRollbackBudgetGiB?:number;
  operationHistory?: HistoryEntry[];
  backgroundEnabled: boolean;
  startOnLogin: boolean;
  mainBackups: Record<string, string>;
  plugins: Record<string, unknown>;
};

export function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function createDefaultSettings(): Settings {
  return {
    version: 1,
    sources: [],
    backgroundEnabled: false,
    startOnLogin: false,
    mainBackups: {},
    plugins: {},
  };
}

export function parseSettings(input: unknown): Settings {
  if (!record(input)) throw new Error(t("settings.invalid"));
  if (input.version !== undefined && input.version !== 1) {
    throw new Error(t("settings.unsupportedVersion"));
  }
  if (!Array.isArray(input.sources)||input.sources.length>1000) throw new Error(t("settings.invalid"));
  const sources = input.sources.map(normalizeSavedSource);
  if (!sources.every(isValidTrackedSource)) throw new Error(t("settings.invalid"));
  if (new Set(sources.map((source) => source.id)).size !== sources.length) throw new Error(t("settings.invalid"));
  const mainBackups: Record<string, string> = {};
  if (record(input.mainBackups)) {
    for (const [login, id] of Object.entries(input.mainBackups)) {
      if (/^[a-z0-9-]{1,39}$/i.test(login)&&typeof id === "string" && /^[a-f0-9]{1,64}$/i.test(id)) mainBackups[login.toLowerCase()] = id.toLowerCase();
    }
  }
  return {
    version: 1,
    sources,
    portableRoot: typeof input.portableRoot === "string" && input.portableRoot.trim() ? input.portableRoot.trim() : undefined,
    operationHistory: normalizeHistory(input.operationHistory),
    portableRollbackBudgetGiB: typeof input.portableRollbackBudgetGiB==="number"&&Number.isInteger(input.portableRollbackBudgetGiB)&&input.portableRollbackBudgetGiB>=1&&input.portableRollbackBudgetGiB<=128?input.portableRollbackBudgetGiB:undefined,
    portableRollbackRetention: typeof input.portableRollbackRetention === "number" && Number.isInteger(input.portableRollbackRetention) && input.portableRollbackRetention >= 1 && input.portableRollbackRetention <= 5 ? input.portableRollbackRetention : undefined,
    backgroundEnabled: input.backgroundEnabled === true,
    startOnLogin: input.startOnLogin === true,
    mainBackups,
    plugins: libraryPreferences(record(input.plugins) ? {...input.plugins,...(Object.hasOwn(input.plugins,"nativeManagers")?{nativeManagers:enabledManagerIds(input.plugins.nativeManagers)}:{})} : {},sources),
  };
}


/** Remove tracking and its live preferences in one settings transaction, keeping history. */
export function removeTrackedSource(current:Settings,id:string,expectedUrl:string):Settings{
  const source=current.sources.find(item=>item.id===id);
  if(!source||source.url!==expectedUrl)throw new Error("The tracked source changed; reopen its details and try again.");
  const sources=current.sources.filter(item=>item.id!==id);
  const plugins={...current.plugins};
  for(const key of ["pinned","favorites"]){
    if(Array.isArray(plugins[key]))plugins[key]=(plugins[key] as unknown[]).filter(value=>value!==id);
  }
  plugins.libraryOrganization=normalizeOrganization(plugins.libraryOrganization,sources.map(item=>item.id));
  if(record(plugins.resumeSessions)){const sessions={...plugins.resumeSessions};delete sessions[id];plugins.resumeSessions=sessions;}
  if(record(plugins.detachedSignatures)){const rules={...plugins.detachedSignatures};delete rules[id];plugins.detachedSignatures=rules;}
  if(Array.isArray(plugins.automationJobs))plugins.automationJobs=plugins.automationJobs.filter(job=>!record(job)||job.sourceId!==id);
  if(record(plugins.automaticUpdates)){
    const automatic={...plugins.automaticUpdates};
    for(const key of ["apps","appPolicies"]){if(record(automatic[key])){const values={...automatic[key]};delete values[id];automatic[key]=values;}}
    plugins.automaticUpdates=automatic;
  }
  if(record(plugins.updateChecks)){
    const checks={...plugins.updateChecks};
    for(const key of ["apps","attempts","notified","notificationIntents"]){
      if(record(checks[key])){const values={...checks[key]};delete values[id];checks[key]=values;}
    }
    plugins.updateChecks=checks;
  }
  return {...current,sources,plugins};
}

/** Validate the current catalog at commit time, never silently overwrite an unrelated source. */
export function saveTrackedSource(current:Settings,source:TrackedSource,expectedUrl?:string):Settings{
  if(!isValidTrackedSource(source))throw Error(t("settings.invalid"));
  const previous=current.sources.find(item=>item.id===source.id);
  if(expectedUrl===undefined?!!previous:!previous||previous.url!==expectedUrl||!!previous.packageIdentity)throw new Error("The tracked source changed; reopen its details and try again.");
  if(source.packageIdentity)throw new Error("Use native package import to track a package.");
  if(current.sources.some(item=>item.id!==source.id&&sameSourceUrl(item.url,source.url)))throw new Error("The repository is already tracked.");
  if(!previous&&current.sources.length>=1000)throw new Error("The catalog limit of 1000 applications has been reached.");
  return {...current,sources:previous?current.sources.map(item=>item.id===source.id?source:item):[source,...current.sources]};
}

/** Commit an externally supplied list as one catalog mutation, with no partial writes. */
export function appendRepositorySources(current:Settings,candidates:TrackedSource[]):{settings:Settings;added:TrackedSource[]}{
  const ids=new Set(current.sources.map(source=>source.id));
  const keys=new Set<string>();
  for(const source of current.sources){try{keys.add(sourceKey(source.url));}catch{/* Legacy invalid entries do not identify a repository. */}}
  const added:TrackedSource[]=[];
  for(const source of candidates){
    if(!isValidTrackedSource(source)||source.packageIdentity)throw new Error("Invalid repository source.");
    const url=new URL(source.url);
    if(url.protocol!=="https:"||url.username||url.password||url.search||url.hash)throw new Error("Invalid repository URL.");
    const key=sourceKey(source.url);
    if(keys.has(key))continue;
    if(ids.has(source.id))throw new Error("The source ID is already in use.");
    keys.add(key);ids.add(source.id);added.push(source);
  }
  if(current.sources.length+added.length>1000)throw new Error("The catalog limit of 1000 applications has been reached.");
  return {settings:added.length?{...current,sources:[...added,...current.sources]}:current,added};
}
