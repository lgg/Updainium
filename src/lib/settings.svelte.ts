import { invoke } from "@tauri-apps/api/core";
import { t } from "./i18n.ts";
import type {PortableAppearance} from "./appearanceModel.ts";
import {revokeChangedBindings} from "./sourceAuthorization.ts";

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
    result.sources = parseSettings({ sources: parsed }).sources;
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
let settingsFileValid = true;
let loadPromise: Promise<void> | undefined;
let saveQueue: Promise<void> = Promise.resolve();
let diskRevision:string|undefined;
type SettingsSnapshot={content:string|null;revision:string;invalidUtf8:boolean};

export function isSettingsLoaded(): boolean {
  return loaded;
}

export function getSettings(): Settings {
  return settings;
}

export function isSettingsFileValid(): boolean {
  return settingsFileValid;
}

export function loadSettings(): Promise<void> {
  if (loaded) return Promise.resolve();
  if (loadPromise) return loadPromise;
  loadPromise = (async () => {
    try {
      const snapshot=await invoke<SettingsSnapshot>("read_settings_snapshot");
      diskRevision=snapshot.revision;
      if(snapshot.invalidUtf8)throw Error(t("settings.invalid"));
      if (snapshot.content !== null) {
        settings = parseSettings(JSON.parse(snapshot.content));
      } else {
        const migrated = migrateSettings();
        diskRevision=await invoke<string>("write_settings_atomic", { content: JSON.stringify(migrated, null, 2),expectedRevision:diskRevision });
        settings = migrated;
        removeLegacyKeys();
      }
    } catch {
      settingsFileValid = false;
      settings = createDefaultSettings();
    } finally {
      loaded = true;
    }
  })();
  return loadPromise;
}

function enqueueSettingsWrite(operation: () => Promise<void>): Promise<void> {
  const next = saveQueue.then(operation);
  saveQueue = next.catch(() => {});
  return next;
}

export function saveSettings(): Promise<void> {
  return updateSettings((current) => current);
}

export async function updateSettings(updater: (current: Settings) => Settings, appearance?:PortableAppearance): Promise<void> {
  await loadSettings();
  return enqueueSettingsWrite(async () => {
    if (!settingsFileValid||diskRevision===undefined) throw new Error(t("external.invalidCatalog"));
    const previous = JSON.parse(JSON.stringify(settings)) as Settings;
    const proposed = parseSettings(JSON.parse(JSON.stringify(updater(JSON.parse(JSON.stringify(previous)) as Settings))));
    const next = revokeChangedBindings(previous,proposed);
    diskRevision=await invoke<string>("write_settings_atomic", { content: JSON.stringify(next, null, 2),expectedRevision:diskRevision,appearance });
    settings = next;
  });
}

export async function restoreInvalidSettings(next: Settings,appearance?:PortableAppearance): Promise<string | null> {
  await loadSettings();
  let recovery: string | null = null;
  await enqueueSettingsWrite(async () => {
    if (settingsFileValid||diskRevision===undefined) throw new Error(t("settings.invalid"));
    const validated = parseSettings(JSON.parse(JSON.stringify(next)));
    const content=JSON.stringify(validated,null,2);
    recovery = await invoke<string | null>("recover_settings", { content,expectedRevision:diskRevision,appearance });
    const snapshot=await invoke<SettingsSnapshot>("read_settings_snapshot");
    if(snapshot.invalidUtf8||snapshot.content!==content)throw Error("Recovered settings changed on disk. Restart Updainium and review the catalog.");
    diskRevision=snapshot.revision;
    settings = validated;
    settingsFileValid = true;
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
      set: setSetting,
    },
  };
}

installConfigApi();