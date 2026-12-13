import { invoke } from "@tauri-apps/api/core";
import {guiShutdown} from "./guiShutdown.ts";
import { t } from "./i18n.ts";
import type {PortableAppearance} from "./appearanceModel.ts";
import {revokeChangedBindings} from "./sourceAuthorization.ts";
import {accessAfterFailedWrite,recoveryAllowed,validSettingsSnapshot,type CatalogAccess,type SettingsSnapshot} from "./catalogRevision.ts";

import { createDefaultSettings, parseSettings, record, type Settings } from "./settingsModel.ts";
export { createDefaultSettings, type Settings } from "./settingsModel.ts";

const legacySourcesKey = "updainium.sources.v1";
const legacyBackgroundKey = "updainium.background.v1";
const legacyMainBackupPrefix = "updainium.main-gist.v1.";

function migrateSettings(): Settings {
  const result = createDefaultSettings();
  const raw = localStorage.getItem(legacySourcesKey);
  if (raw !== null) {
    const parsed: unknown = JSON.parse(raw);
    const migrated=parseSettings({ sources: parsed });
    result.sources = migrated.sources;
    result.plugins = migrated.plugins;
  }
  result.backgroundEnabled = localStorage.getItem(legacyBackgroundKey) === "true";
  const keys: string[] = [];
  for (let index = 0; index < localStorage.length; index += 1) {
    const key = localStorage.key(index);
    if (key?.startsWith(legacyMainBackupPrefix)) keys.push(key);
  }
  for (const key of keys) {
    const login = key.slice(legacyMainBackupPrefix.length).toLowerCase();
    const id = localStorage.getItem(key);
    if (login && id) result.mainBackups[login] = id;
  }
  return result;
}

function removeLegacyKeys(): void {
  const keys: string[] = [];
  for (let index = 0; index < localStorage.length; index += 1) {
    const key = localStorage.key(index);
    if (
      key === legacySourcesKey ||
      key === legacyBackgroundKey ||
      key?.startsWith(legacyMainBackupPrefix)
    ) {
      keys.push(key);
    }
  }
  for (const key of keys) localStorage.removeItem(key);
}

function getByPath(value: unknown, path: string): unknown {
  return path.split(".").filter(Boolean).reduce<unknown>((current, key) => {
    if (!record(current)) return undefined;
    return current[key];
  }, value);
}

function setByPath(settings: Settings, path: string, value: unknown): Settings {
  const parts = path.split(".").filter(Boolean);
  if (parts.length < 2 || parts[0] !== "plugins" || parts.some((key) => ["__proto__", "constructor", "prototype"].includes(key))) {
    throw new Error(t("settings.pluginsOnly"));
  }
  const next: Settings = { ...settings, plugins: JSON.parse(JSON.stringify(settings.plugins)) as Record<string, unknown> };
  let target = next.plugins as Record<string, unknown>;
  for (let index = 1; index < parts.length - 1; index += 1) {
    const key = parts[index];
    const child = target[key];
    if (!record(child)) target[key] = {};
    target = target[key] as Record<string, unknown>;
  }
  target[parts[parts.length - 1]] = value;
  return next;
}

let settings = $state<Settings>(createDefaultSettings());
let loaded = false;
let catalogAccess = $state<CatalogAccess>("unloaded");
let loadPromise: Promise<void> | undefined;
let saveQueue: Promise<void> = Promise.resolve();
let writeFailures=0;
let diskRevision:string|undefined;


export function isSettingsLoaded(): boolean {
  return loaded;
}

export function getSettings(): Settings {
  return settings;
}

export function isSettingsFileValid(): boolean {
  return catalogAccess==="ready";
}
export function isSettingsRecoveryAllowed():boolean{
  return recoveryAllowed(catalogAccess,diskRevision);
}
export function isSettingsRestartRequired():boolean{
  return catalogAccess==="blocked";
}
async function readSnapshot():Promise<SettingsSnapshot>{
  const snapshot=await invoke<unknown>("read_settings_snapshot");
  if(!validSettingsSnapshot(snapshot))throw Error("Invalid native settings snapshot.");
  return snapshot;
}
async function afterFailedWrite(previous:CatalogAccess,expected:string|undefined):Promise<void>{
  let observed:unknown;
  try{observed=await readSnapshot();}catch{/* Unknown disk state is not recoverable in this session. */}
  catalogAccess=accessAfterFailedWrite(previous,expected,observed);
}
export type CatalogCommitReview={requestId:string;baseline:boolean};
async function writeRevision(content:string,appearance?:PortableAppearance,restoringBackup=false,catalogReview?:CatalogCommitReview):Promise<string>{
  const expected=diskRevision;
  if(expected===undefined)throw Error(t("settings.restartRequired"));
  const previous=catalogAccess;
  try{
    const revision=await invoke<string>("write_settings_atomic",{content,expectedRevision:expected,appearance,restoringBackup,catalogReview});
    if(typeof revision!=="string"||!/^[a-f0-9]{64}$/.test(revision))throw Error("Invalid native write revision.");
    return revision;
  }catch(error){await afterFailedWrite(previous,expected);throw error;}
}

export function loadSettings(): Promise<void> {
  if (loaded) return Promise.resolve();
  if (loadPromise) return loadPromise;
  loadPromise = (async () => {
    try {
      const snapshot=await readSnapshot();
      diskRevision=snapshot.revision;
      // Only a successfully read, exact revision may be explicitly recovered.
      catalogAccess="invalid";
      if(snapshot.invalidUtf8)throw Error(t("settings.invalid"));
      if(snapshot.content!==null){
        settings=parseSettings(JSON.parse(snapshot.content));
        catalogAccess="ready";
      }else{
        const migrated=migrateSettings();
        diskRevision=await writeRevision(JSON.stringify(migrated,null,2));
        settings=migrated;
        catalogAccess="ready";
        // Legacy cleanup failure must not misclassify the committed catalog.
        try{removeLegacyKeys();}catch{/* Legacy keys are ignored on later starts. */}
      }
    } catch {
      if(catalogAccess==="unloaded")catalogAccess="blocked";
      settings=createDefaultSettings();
    } finally {
      loaded = true;
    }
  })();
  return loadPromise;
}

function enqueueSettingsWrite(operation: () => Promise<void>): Promise<void> {
  const next = saveQueue.then(operation);
  saveQueue = next.catch(() => {writeFailures++;});
  return next;
}
/** Wait for the acknowledged queue, including writes admitted during the drain. */
export async function drainSettingsWrites():Promise<void>{
  const failures=writeFailures;
  for(let turn=0;turn<16;turn++){
    const snapshot=saveQueue;
    await snapshot;
    if(writeFailures!==failures)throw Error(t("shutdown.settings"));
    if(snapshot===saveQueue)return;
  }
  throw Error(t("shutdown.settings"));
}

export function saveSettings(): Promise<void> {
  return updateSettings((current) => current);
}

export async function updateSettings(updater: (current: Settings) => Settings, appearance?:PortableAppearance,restoringBackup=false,catalogReview?:CatalogCommitReview): Promise<void> {
  return enqueueSettingsWrite(async () => {
    await loadSettings();
    if (!isSettingsFileValid()||diskRevision===undefined) throw new Error(t(isSettingsRestartRequired()?"settings.restartRequired":"external.invalidCatalog"));
    const previous = settings;
    const draft=JSON.parse(JSON.stringify(previous)) as Settings;
    const proposed = parseSettings(JSON.parse(JSON.stringify(updater(draft))));
    const next = revokeChangedBindings(previous,proposed);
    diskRevision=await writeRevision(JSON.stringify(next,null,2),appearance,restoringBackup,catalogReview);
    settings = next;
  });
}

export async function restoreInvalidSettings(next: Settings,appearance?:PortableAppearance,reviewed?:Settings): Promise<string | null> {
  let recovery: string | null = null;
  await enqueueSettingsWrite(async () => {
    await loadSettings();
    const expected=diskRevision;
    if(!isSettingsRecoveryAllowed()||expected===undefined)throw Error(t(isSettingsRestartRequired()?"settings.restartRequired":"settings.invalid"));
    if(reviewed!==undefined&&settings!==reviewed)throw Error(t("settingsPage.backupReviewChanged"));
    const validated=parseSettings(JSON.parse(JSON.stringify(next)));
    const content=JSON.stringify(validated,null,2);
    try{
      recovery=await invoke<string|null>("recover_settings",{content,expectedRevision:expected,appearance});
    }catch(error){await afterFailedWrite("invalid",expected);throw error;}
    // A recovery command may have committed even if read-back fails.
    // Never allow another destructive recovery until its result is known.
    catalogAccess="blocked";
    const snapshot=await readSnapshot();
    if(snapshot.invalidUtf8||snapshot.content!==content||snapshot.revision==="missing")throw Error(t("settings.restartRequired"));
    diskRevision=snapshot.revision;
    settings=validated;
    catalogAccess="ready";
  });
  return recovery;
}

export function getSetting(path: string): unknown {
  return getByPath(settings, path);
}

export async function setSetting(path: string, value: unknown): Promise<void> {
  await updateSettings((current) => setByPath(current, path, value));
}

declare global {
  interface Window {
    updainium?: {
      config: {
        get(path: string): unknown;
        set(path: string, value: unknown): Promise<void>;
      };
    };
  }
}

function installConfigApi(): void {
  if (typeof window === "undefined") return;
  window.updainium = {
    ...window.updainium,
    config: {
      get: getSetting,
      set: (path,value)=>guiShutdown.track(()=>setSetting(path,value)),
    },
  };
}

installConfigApi();