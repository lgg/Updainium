import {invoke} from "@tauri-apps/api/core";
import {getSettings,isSettingsFileValid} from "./settings.svelte";
import {getLocale} from "./i18n.ts";
import {createBackup} from "./backup.ts";
import {normalizeAppearance,type AppearanceFiles} from "./appearanceModel.ts";
export async function portableBackupContent(includeAppearance=true):Promise<string>{
  if(!isSettingsFileValid())throw new Error("Local catalog is invalid.");
  const settings=getSettings();
  const locale=getLocale();
  const appearance=includeAppearance?normalizeAppearance({...await invoke<AppearanceFiles>("read_appearance_files"),locale}):undefined;
  // Refuse to combine pre-restore appearance with a different committed catalog.
  if(!isSettingsFileValid()||getSettings()!==settings||(includeAppearance&&getLocale()!==locale))throw new Error("Settings changed while preparing the backup. Try again.");
  return JSON.stringify(createBackup({sources:settings.sources,backgroundEnabled:settings.backgroundEnabled,portableRollbackRetention:settings.portableRollbackRetention,portableRollbackBudgetGiB:settings.portableRollbackBudgetGiB,plugins:settings.plugins,appearance}),null,2);
}
