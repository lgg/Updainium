import { isValidTrackedSource, normalizeSavedSource, type TrackedSource } from "./catalog.ts";
import { t } from "./i18n.ts";
import { enabledManagerIds } from "./packageIdentity.ts";
import { normalizeHistory, type HistoryEntry } from "./operationHistory.ts";

export type Settings = {
  version: 1;
  sources: TrackedSource[];
  portableRoot?: string;
  portableRollbackRetention?: number;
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
  if (!Array.isArray(input.sources)) throw new Error(t("settings.invalid"));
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
    portableRollbackRetention: typeof input.portableRollbackRetention === "number" && Number.isInteger(input.portableRollbackRetention) && input.portableRollbackRetention >= 1 && input.portableRollbackRetention <= 5 ? input.portableRollbackRetention : undefined,
    backgroundEnabled: input.backgroundEnabled === true,
    startOnLogin: input.startOnLogin === true,
    mainBackups,
    plugins: record(input.plugins) ? {...input.plugins,...(Object.hasOwn(input.plugins,"nativeManagers")?{nativeManagers:enabledManagerIds(input.plugins.nativeManagers)}:{})} : {},
  };
}

