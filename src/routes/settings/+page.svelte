<script lang="ts">
  import {sameOrNestedPortablePath} from "#lib/portablePaths";
  import { onMount, tick } from "svelte";
  import {guiShutdown} from "#lib/guiShutdown";
  import ManagerDiscovery from "#lib/ManagerDiscovery.svelte";
  import ExternalAdapterSettings from "#lib/ExternalAdapterSettings.svelte";
  import AutomationPolicyEditor from "#lib/AutomationPolicyEditor.svelte";
  import {patchAutomationPolicy,type AutomationOverride} from "#lib/automationPolicy";
  import PrivateProviderSettings from "#lib/PrivateProviderSettings.svelte";
  import { getSyncConfig, configureSync, disableSync, runSync, syncBusy, acknowledgeManualUploadLocked, withManualSync } from "#lib/gistSync.svelte";
  import { syncIntervals, syncAfterRestore, syncForSelection, type SyncInterval } from "#lib/gistSync";
  import { beforeNavigate, goto } from "$app/navigation";
  import { enable, disable, isEnabled } from "@tauri-apps/plugin-autostart";
  import {isPermissionGranted,requestPermission} from "@tauri-apps/plugin-notification";
  import { invoke } from "@tauri-apps/api/core";
  import { open as openFolderDialog, confirm as confirmDialog } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { parseBackup, parseGistId, restoreSources, restoreLibraryPreferences, sourceKey, type Backup } from "#lib/backup";
  import {backupReplacementRemovals,backupReviewMatches,captureBackupRestoreChoices,type BackupRestoreChoices} from "#lib/backupRestoreReview";
  import { portableBackupContent } from "#lib/portableBackup.svelte";
  import { loadActiveTheme,loadCustomStyles } from "#lib/themes";
  import ThemeManager from "#lib/ThemeManager.svelte";
  import { initKeymap } from "#lib/keymap";
  import KeymapReview from "#lib/KeymapReview.svelte";
  import { registerCommand } from "#lib/commands";
  import { cacheGists, clearCachedGists, readCachedGists, chooseMainBackup, type Gist, type GistRevision } from "#lib/gists";
  import { getSetting, getSettings, loadSettings, setSetting, updateSettings, isSettingsFileValid, isSettingsRestartRequired, isSettingsRecoveryAllowed, restoreInvalidSettings, type Settings } from "#lib/settings.svelte";
  import { normalizeUpdateCheckInterval, updateCheckIntervals, type UpdateCheckInterval } from "#lib/updateSchedule";
  import { showSnackbar } from "#lib/snackbar.svelte";
  import { clearReleaseNotesTranslationCache, preloadTranslationModel } from "#lib/releaseNotes";
import { locale, locales, t } from "#lib/i18n";

  let portableRoot = $state("");
  let portableRetention = $state(1);
  let portableBudget=$state(16);
  async function changePortableBudget(value:number){try{await updateSettings(current=>({...current,portableRollbackBudgetGiB:value}));portableBudget=value;}catch(error){showSnackbar(messageOf(error),6000,"error");}}
  async function changePortableRetention(value: number) {
    try { await updateSettings(current => ({...current,portableRollbackRetention:value})); portableRetention = value; }
    catch (error) { showSnackbar(messageOf(error),6000,"error"); }
  }
  let portableRootBusy = $state(false);
  let defaultPortableRoot = $state("");
  let portableSupported = $state(false);

  async function choosePortableRoot(): Promise<void> {
    if (portableRootBusy || !ready || busy) return;
    portableRootBusy = true;
    try {
      const path = await openFolderDialog({ directory: true, multiple: false, title: t("portable.chooseFolder") });
      if (typeof path !== "string") return;
      const validated = await invoke<string>("portable_validate_root", {directory:path});
      const {os}=await invoke<{os:string}>("get_platform");
      if(!["windows","linux","macos"].includes(os))throw Error(t("portable.folderConflict"));
      await updateSettings(current=>{
        if(current.sources.some(source=>source.portableDirectory&&sameOrNestedPortablePath(validated,source.portableDirectory,os)))throw Error(t("portable.folderConflict"));
        return {...current,portableRoot:validated};
      });
      portableRoot = validated;
    } catch (error) { showSnackbar(messageOf(error), 6000, "error"); }
    finally { portableRootBusy = false; }
  }

  async function resetPortableRoot(): Promise<void> {
    if (portableRootBusy || !ready || busy) return;
    portableRootBusy = true;
    try {
      await updateSettings((current) => ({ ...current, portableRoot: undefined }));
      portableRoot = "";
    } catch (error) { showSnackbar(messageOf(error), 6000, "error"); }
    finally { portableRootBusy = false; }
  }

  let backgroundEnabled = $state(false);
  let backgroundKnown=$state(false);
  let backgroundChanging = $state(false);
  let startOnLogin = $state(false);
  let startOnLoginKnown=$state(false);
  let startOnLoginChecking=$state(false);
  async function refreshStartOnLogin(){
    if(startOnLoginChecking)return;
    startOnLoginChecking=true;
    try{startOnLogin=await isEnabled();startOnLoginKnown=true;}
    catch(cause){startOnLoginKnown=false;showSnackbar(messageOf(cause),6000,"error");}
    finally{startOnLoginChecking=false;}
  }
  let startOnLoginChanging = $state(false);
  let updateCheckInterval = $state<UpdateCheckInterval>("disabled");
  const notifyUpdates=$derived(getSetting("plugins.updateChecks.notifications")===true);
  let notifyPermission=$state<"unknown"|"granted"|"not-granted"|"unavailable">("unknown");
  let notifyPermissionBusy=$state(false);
  async function refreshNotifyPermission(){try{notifyPermission=await isPermissionGranted()?"granted":"not-granted";}catch{notifyPermission="unavailable";}}
  async function enableNotifyPermission(){if(notifyPermissionBusy)return;notifyPermissionBusy=true;try{notifyPermission=await isPermissionGranted()||await requestPermission()==="granted"?"granted":"not-granted";}catch{notifyPermission="unavailable";}finally{notifyPermissionBusy=false;}}
  onMount(()=>{void refreshNotifyPermission();const refresh=()=>{if(!document.hidden&&!notifyPermissionBusy)void refreshNotifyPermission();};window.addEventListener("focus",refresh);document.addEventListener("visibilitychange",refresh);return()=>{window.removeEventListener("focus",refresh);document.removeEventListener("visibilitychange",refresh);};});
  const automaticUpdatesEnabled=$derived(getSetting("plugins.automaticUpdates.enabled")===true);
  async function saveGlobalAutomationPolicy(patch:AutomationOverride){
    if(!ready||busy)throw Error(t("operations.notCompleted"));
    busy=true;
    try{await updateSettings(current=>({...current,plugins:{...current.plugins,automaticUpdates:patchAutomationPolicy(current.plugins.automaticUpdates,undefined,patch)}}));}
    finally{busy=false;}
  }
  type SchedulerStatus={backend:string;state:string;enabled:boolean;available:boolean;hasBinding:boolean;detail:string};
  let osScheduler=$state<SchedulerStatus|null>(null);
  let osSchedulerBusy=$state(false);
  async function refreshOsScheduler(){
    try{osScheduler=await invoke<SchedulerStatus>("os_scheduler_status");}
    catch(error){osScheduler={backend:"unknown",state:"unavailable",enabled:false,available:false,hasBinding:false,detail:messageOf(error)};}
  }
  async function changeOsScheduler(enabled:boolean){
    if(osSchedulerBusy||busy||(enabled&&(!ready||!isSettingsFileValid())))return;
    if(!await confirmDialog(t(enabled?"jobs.osEnableConfirm":"jobs.osDisableConfirm")))return;
    osSchedulerBusy=true;
    try{osScheduler=await invoke<SchedulerStatus>("os_scheduler_set",{enabled});}
    catch(error){showSnackbar(messageOf(error),6000,"error");await refreshOsScheduler();}
    finally{osSchedulerBusy=false;}
  }
  const prefetchUpdates=$derived(getSetting("plugins.updateChecks.prefetch")===true);
  function transferMinutes(key:string,choices:number[],fallback:number):number{
    const value=getSetting("plugins.downloadBudget."+key);
    return typeof value==="number"&&choices.includes(value)?value:fallback;
  }
  const foregroundMinutes=$derived(transferMinutes("foregroundMinutes",[15,30,60,120],120));
  const prefetchMinutes=$derived(transferMinutes("prefetchMinutes",[1,3,5,10,15],3));
  let releaseNotesTranslationEnabled = $state(false);
  let releaseNotesTranslationLanguage = $state("en");
  let translationCacheStatus = $state("");
  type InstallerCacheInfo = {
    directory: string;
    installers: { fileName: string; path: string; size: number }[];
    totalSize: number;
  };
  let installerCacheDirectory = $state("");
  let installerCacheSize = $state(0);
  let installerCacheCount = $state(0);
  let installerCacheState=$state<"loading"|"known"|"unavailable">("loading");
  let installerCacheBusy=$state(false);

  function clearTranslationCache(): void {
    try{
      const removed = clearReleaseNotesTranslationCache();
      translationCacheStatus = removed === 1 ? t("settingsPage.translationCacheCleared") : t("settingsPage.translationCacheClearedPlural", { count: removed });
    }catch(error){translationCacheStatus="";showSnackbar(messageOf(error),6000,"error");}
  }

  function formatBytes(value: number): string {
    if (value >= 1024 ** 3) return `${(value / 1024 ** 3).toFixed(1)} GB`;
    if (value >= 1024 ** 2) return `${(value / 1024 ** 2).toFixed(1)} MB`;
    if (value >= 1024) return `${(value / 1024).toFixed(1)} kB`;
    return `${value} B`;
  }

  async function refreshInstallerCache(): Promise<void> {
    if(installerCacheBusy)return;
    installerCacheBusy=true;installerCacheState="loading";
    try {
      const info = await invoke<InstallerCacheInfo>("get_installer_cache_info");
      if(!info||typeof info.directory!=="string"||!Array.isArray(info.installers)||!Number.isSafeInteger(info.totalSize)||info.totalSize<0)throw Error(t("settingsPage.cacheUnavailable"));
      installerCacheDirectory=info.directory;installerCacheSize=info.totalSize;installerCacheCount=info.installers.length;installerCacheState="known";
    }catch(cause){installerCacheState="unavailable";showSnackbar(messageOf(cause),6000,"error");}
    finally{installerCacheBusy=false;}
  }


  let releaseNotesTranslationConfirmOpen = $state(false);
  let releaseNotesTranslationPending = $state(false);
  let translationAbort=$state.raw<AbortController|null>(null);
  let translationCommitting=$state(false);
  let releaseNotesTranslationDownloadProgress = $state<string | null>(null);
  let releaseNotesTranslationDownloadPct = $state(0);
  let releaseNotesTranslationDialog = $state<HTMLDialogElement>();

  $effect(() => {
    if (!releaseNotesTranslationDialog) return;
    if (releaseNotesTranslationConfirmOpen && !releaseNotesTranslationDialog.open) {
      releaseNotesTranslationDialog.showModal();
    } else if (!releaseNotesTranslationConfirmOpen && releaseNotesTranslationDialog.open) {
      releaseNotesTranslationDialog.close();
    }
  });
  const updateCheckLabels: Record<UpdateCheckInterval, string> = {
    disabled: t("settingsPage.updateChecksDisabled"),
    hourly: t("settingsPage.updateChecksHourly"),
    daily: t("settingsPage.updateChecksDaily"),
    weekly: t("settingsPage.updateChecksWeekly"),
    monthly: t("settingsPage.updateChecksMonthly"),
  };
  const updateCheckDescriptions: Record<UpdateCheckInterval, string> = {
    disabled: t("settingsPage.updateChecksDisabledDesc"),
    hourly: t("settingsPage.updateChecksHourlyDesc"),
    daily: t("settingsPage.updateChecksDailyDesc"),
    weekly: t("settingsPage.updateChecksWeeklyDesc"),
    monthly: t("settingsPage.updateChecksMonthlyDesc"),
  };
  const updateCheckIndex = $derived(updateCheckIntervals.indexOf(updateCheckInterval));
  let ready = $state(false);
  let busy = $state(false);
  let githubBusy = $state(false);
  let connectionStatus = $state("");
  let githubDialog = $state<HTMLDialogElement>();
  let githubAttempt = 0;
  let cancellingGithub = $state(false);

  $effect(() => {
    if (!githubDialog) return;
    if (githubBusy && !githubDialog.open) githubDialog.showModal();
    else if (!githubBusy && githubDialog.open) githubDialog.close();
  });
  let pendingBackup = $state<Backup | null>(null);
  let reviewedSettings = $state.raw<Settings | null>(null);
  const backupReviewStale = $derived(!!pendingBackup && reviewedSettings !== getSettings());
  const removedByBackup = $derived.by(() => {
    if (!pendingBackup || !reviewedSettings || importMode !== "replace") return [];
    return backupReplacementRemovals(reviewedSettings.sources,pendingBackup.sources,sourceKey);
  });
  let importMode = $state<"merge" | "replace">("merge");
  let applyPreferences = $state(true);
  let applySchedule=$state(false);
  let login = $state("");
  let accessToken = $state("");
  let apiToken = $state("");
  let apiTokenSaved = $state(false);
  let apiTokenKnown = $state(false);
  let apiTokenStatusLoading = $state(false);
  let apiTokenViewDisposed=false;
  let apiTokenBusy = $state(false);
  let gists = $state<Gist[]>([]);
  let backupsLoaded = $state(false);
  let selectedGist = $state("");
  const mainBackup = $derived(gists.find((gist) => gist.id === selectedGist));
  let confirmUpload = $state(false);
  let expectedRevision = $state("");
  let showRestore = $state(false);
  let revisions = $state<GistRevision[]>([]);
  let selectedRevision = $state("");
  let gistVisibility = $state<"secret" | "public">("secret");
  let sharedGist = $state("");
  let syncInterval=$state<SyncInterval>("daily");
  let syncPrivateConsent=$state(false);
  let uploadPrivateConsent=$state(false);
  const hasPrivateSources=$derived(getSettings().sources.some(source=>!!source.privateProvider||source.privateCatalogOrigin===true));
  let atomicGit=$state(false);
  const syncConfig=$derived(getSyncConfig());
  const matchingSync=$derived(syncConfig?.login===login.toLowerCase()&&syncConfig?.gistId===selectedGist.toLowerCase());
  async function checkAtomicGit(){atomicGit=await invoke<boolean>("github_atomic_backup_available");}
  async function changeSync(){if(matchingSync)await disableSync();else await configureSync(login,selectedGist,syncInterval,syncPrivateConsent);}
  async function changeSyncInterval(value:SyncInterval){syncInterval=value;if(matchingSync)await configureSync(login,selectedGist,value,syncConfig?.allowPrivateSources===true);}

  async function changePrivateSyncConsent(value:boolean){
    syncPrivateConsent=value;
    if(matchingSync&&syncConfig)await configureSync(login,selectedGist,syncConfig.interval,value);
  }

  onMount(()=>guiShutdown.register({check:()=>pendingBackup?"draft":busy||githubBusy||apiTokenBusy||portableRootBusy||osSchedulerBusy||notifyPermissionBusy||releaseNotesTranslationPending?"busy":undefined}));
  beforeNavigate((navigation) => {
    if (busy||releaseNotesTranslationPending) {navigation.cancel();if(!navigation.willUnload)showSnackbar(t("operations.finishBeforeNavigation"),4000);}
  });

  onMount(() => {
    const disposers = [
      registerCommand({
        id: "settings.home",
        title: t("settingsPage.backToApps"),
        category: t("settingsPage.settingsCategory"),
        keywords: ["library", "home"],
        when: () => !busy,
        run: () => goto("/"),
      }),
      registerCommand({
        id: "settings.export",
        title: t("settingsPage.exportSettings"),
        category: t("settingsPage.settingsCategory"),
        keywords: ["backup", "json"],
        when: () => !busy,
        run: () => run(exportJson),
      }),
      registerCommand({
        id: "settings.import",
        title: t("settingsPage.importSettings"),
        category: t("settingsPage.settingsCategory"),
        keywords: ["backup", "json"],
        when: () => !busy,
        run: () => run(importJson),
      }),
      registerCommand({
        id: "settings.loadBackups",
        title: t("settingsPage.loadGithubBackups"),
        category: t("settingsPage.githubCategory"),
        keywords: ["gists", "backup"],
        when: () => !busy,
        run: () => runGithub(loadGists),
      }),
    ];
    return () => disposers.forEach((dispose) => dispose());
  });

  onMount(() => {
    let disposed = false;
    void loadSettings().then(() => invoke<{ login: string } | null>("github_status")).then((account) => {
      if (disposed || !account) return;
      login = account.login;
      const cached = readCachedGists(login);
      if (cached !== undefined) {
        gists = cached;
        backupsLoaded = true;
        return selectMainBackup(chooseMainBackup(gists, getSettings().mainBackups[login.toLowerCase()] ?? ""));
      }
    }).catch((cause) => {
      if (!disposed) showSnackbar(messageOf(cause), 6000, "error");
    });
    void readApiTokenStatus();
    return () => {
      disposed = true;
      apiTokenViewDisposed=true;
    };
  });

  function messageOf(cause: unknown): string {
    return cause instanceof Error ? cause.message : String(cause);
  }

  async function run(action: () => Promise<void>): Promise<void> {
    if (busy) return;
    busy = true;
    try { await action(); }
    catch (cause) { showSnackbar(messageOf(cause), 6000, "error"); }
    finally { busy = false; }
  }

  async function setUpdateCheckInterval(interval: UpdateCheckInterval): Promise<void> {
    try{await setSetting("plugins.updateChecks.interval", interval);}
    finally{updateCheckInterval=normalizeUpdateCheckInterval(getSetting("plugins.updateChecks.interval"));}
  }

  async function runGithub(action: () => Promise<void>): Promise<void> {
    if (busy) return;
    const attempt = ++githubAttempt;
    busy = true;
    githubBusy = true;
    connectionStatus = t("settingsPage.connectingToGithub");
    try {
      await action();
    } catch (cause) {
      if (attempt === githubAttempt) {
        showSnackbar(messageOf(cause), 6000, "error");
      }
    } finally {
      if (attempt === githubAttempt) {
        connectionStatus = "";
        githubBusy = false;
        busy = false;
      }
    }
  }

  async function cancelGithub(): Promise<void> {
    if (cancellingGithub) return;
    cancellingGithub = true;
    githubAttempt++;
    try {
      await invoke("github_cancel_request");
      showSnackbar(connectionStatus === t("settingsPage.uploadingBackup")
        ? t("settingsPage.cancelledUpload")
        : t("settingsPage.cancelled"));
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    } finally {
      connectionStatus = "";
      githubBusy = false;
      busy = false;
      cancellingGithub = false;
    }
  }

  let exportAppearance=$state(true);
  let applyAppearance=$state(false);
  async function backupContent(): Promise<string> {
    return portableBackupContent(exportAppearance);
  }

  async function exportJson(): Promise<void> {
    const saved = await invoke<boolean>("export_settings_file", { content: await backupContent() });
    if (saved) showSnackbar(t("settingsPage.jsonBackupSaved"));
  }

  function previewImport(content: string, preferences = true): void {
    if(isSettingsRestartRequired())throw Error(t("settings.restartRequired"));
    pendingBackup = parseBackup(content);
    reviewedSettings = getSettings();
    importMode = isSettingsFileValid() ? "merge" : "replace";
    applyPreferences = preferences;
    applyAppearance = false;
    applySchedule = false;
    void tick().then(() => document.getElementById("preview-heading")?.scrollIntoView({ behavior: "smooth", block: "start" }));
  }

  async function importJson(): Promise<void> {
    const content = await invoke<string | null>("import_settings_file");
    if (content !== null) previewImport(content);
  }

  async function applyImport(): Promise<void> {
    const backup = pendingBackup;
    const reviewed = reviewedSettings;
    const choices=captureBackupRestoreChoices(importMode,applyPreferences,applySchedule,applyAppearance);
    if (!backup || !reviewed) return;
    await withManualSync(()=>applyImportLocked(backup,reviewed,choices));
  }
  async function applyImportLocked(backup: Backup, reviewed: Settings, choices: BackupRestoreChoices): Promise<void> {
    const {mode,preferences,schedule,appearance:restoreAppearance}=choices;
    const requireReview = () => {if (!backupReviewMatches(backup,reviewed,pendingBackup,reviewedSettings,getSettings())) throw Error(t("settingsPage.backupReviewChanged"));};
    requireReview();
    const recovering = !isSettingsFileValid();
    if(recovering&&!isSettingsRecoveryAllowed())throw Error(t("settings.restartRequired"));
    if (recovering && mode !== "replace") throw new Error(t("settings.recoveryRequiresReplace"));
    const oldSettings = JSON.parse(JSON.stringify(getSettings())) as Settings;
    const apply = (current: Settings): Settings => {
      requireReview();
      const sources = restoreSources(backup, current.sources, mode);
      const plugins=restoreLibraryPreferences(backup,sources,current.plugins,mode,schedule,preferences);
      return {
        ...current,
        sources,
        portableRollbackRetention: preferences ? backup.settings.portableRollbackRetention ?? current.portableRollbackRetention : current.portableRollbackRetention,
        portableRollbackBudgetGiB:preferences?backup.settings.portableRollbackBudgetGiB??current.portableRollbackBudgetGiB:current.portableRollbackBudgetGiB,
        plugins: Object.hasOwn(plugins,"gistSync")?{...plugins,gistSync:syncAfterRestore(plugins.gistSync)}:plugins,
      };
    };
    const appearance=restoreAppearance?backup.settings.appearance:undefined;
    let recovery:string|null=null;
    if (recovering) recovery = await restoreInvalidSettings(apply(oldSettings),appearance,reviewed);
    else await updateSettings(apply,appearance,true);
    // The catalog has committed. Do not leave an already-applied destructive review actionable if appearance reload fails.
    pendingBackup = null;
    reviewedSettings = null;
    let appearanceFailed=false;
    if(appearance){
      try{
        if(appearance.locale && locales.some(item=>item.value===appearance.locale))locale.set(appearance.locale);
        await Promise.all([loadActiveTheme(),loadCustomStyles(),initKeymap()]);
      }catch(error){appearanceFailed=true;console.error("Restored appearance reload failed",error);}
    }
    const nextSources = getSettings().sources;
    portableRetention = getSettings().portableRollbackRetention ?? 1;
    portableBudget=getSettings().portableRollbackBudgetGiB??16;
    updateCheckInterval=normalizeUpdateCheckInterval(getSetting("plugins.updateChecks.interval"));
    releaseNotesTranslationEnabled=getSetting("plugins.releaseNotes.enabled")===true;
    releaseNotesTranslationLanguage=(getSetting("plugins.releaseNotes.language") as string)||"en";
    const notice=recovery?t("settings.recoveredOriginal",{file:recovery}):t("settingsPage.importComplete",{count:nextSources.length});
    if(appearanceFailed)showSnackbar(`${notice} ${t("settingsPage.backupAppearanceReloadFailed")}`,10000,"error");
    else showSnackbar(notice,recovery?10000:undefined);
  }

  async function loadGists(): Promise<void> {
    const attempt=githubAttempt;
    await withManualSync(async()=>{if(attempt===githubAttempt)await loadGistsLocked();});
  }

  async function loadGistsLocked(): Promise<void> {
    connectionStatus = t("settingsPage.connectingAndLoading");
    const attempt = githubAttempt;
    const loaded = await invoke<Gist[]>("github_list_backups");
    if (attempt !== githubAttempt) return;
    gists = loaded;
    cacheGists(login, loaded);
    backupsLoaded = true;
    const remembered = getSettings().mainBackups[login.toLowerCase()] ?? "";
    await selectMainBackupLocked(chooseMainBackup(gists, remembered));
  }

  async function selectMainBackup(id: string): Promise<void> {
    const account=login.toLowerCase(),attempt=githubAttempt;
    await withManualSync(async()=>{if(account===login.toLowerCase()&&attempt===githubAttempt)await selectMainBackupLocked(id);});
  }

  async function selectMainBackupLocked(id: string): Promise<void> {
    const account=login.toLowerCase();
    if(!account)return;
    await updateSettings((current) => {
      const mainBackups = { ...current.mainBackups };
      if (id) mainBackups[account] = id;
      else delete mainBackups[account];
      const plugins=Object.hasOwn(current.plugins,"gistSync")?{...current.plugins,gistSync:syncForSelection(current.plugins.gistSync,account,mainBackups)}:current.plugins;
      return { ...current, mainBackups, plugins };
    });
    if(selectedGist!==id){syncPrivateConsent=false;uploadPrivateConsent=false;}
    selectedGist = id;
    confirmUpload = false;
    expectedRevision = "";
    showRestore = false;
    revisions = [];
    selectedRevision = "";
  }

  async function prepareUpdate(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.checkingLatestBackup");
    const info = await invoke<{ gist: Gist; revision: string }>("github_backup_info", { id: selectedGist });
    if (attempt !== githubAttempt) return;
    gists = gists.map((gist) => gist.id === info.gist.id ? info.gist : gist);
    cacheGists(login, gists);
    expectedRevision = info.revision;
    uploadPrivateConsent=false;
    confirmUpload = true;
  }

  async function prepareRestore(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.loadingRevisionHistory");
    const history = await invoke<GistRevision[]>("github_backup_history", { id: selectedGist });
    if (attempt !== githubAttempt) return;
    revisions = history;
    selectedRevision = "";
    showRestore = true;
  }

  async function connectToken(): Promise<void> {
    const attempt = githubAttempt;
    const token = accessToken.trim();
    connectionStatus = t("settingsPage.validatingToken");
    const account = await invoke<{ login: string }>("github_connect_token", { accessToken: token });
    if (attempt !== githubAttempt) return;
    accessToken = "";
    login = account.login;
    if(getSyncConfig()&&getSyncConfig()?.login!==login.toLowerCase())await disableSync();
    connectionStatus = t("settingsPage.connectedAsSnackbar", { login });
    await loadGists();
    showSnackbar(t("settingsPage.connectedAsSnackbar", { login }));
  }

  async function disconnect(): Promise<void> {
    await disableSync();
    await invoke("github_disconnect");
    clearCachedGists(login);
    login = "";
    accessToken = "";
    gists = [];
    backupsLoaded = false;
    selectedGist = "";
    confirmUpload = false;
    showRestore = false;
    revisions = [];
    expectedRevision = "";
    showSnackbar(t("settingsPage.disconnectedGithub"));
  }

  async function readApiTokenStatus():Promise<void>{
    if(apiTokenStatusLoading||apiTokenBusy)return;
    apiTokenStatusLoading=true;
    try{const saved=await invoke<boolean>("github_api_token_status");if(!apiTokenViewDisposed){apiTokenSaved=saved;apiTokenKnown=true;}}
    catch{if(!apiTokenViewDisposed)apiTokenKnown=false;}
    finally{if(!apiTokenViewDisposed)apiTokenStatusLoading=false;}
  }
  async function verifyApiToken():Promise<void>{
    if(!apiTokenKnown||!apiTokenSaved)return;
    await runApiToken(async()=>{
      try{const valid=await invoke<boolean>("github_api_token_validate");
        if(!apiTokenViewDisposed)showSnackbar(t(valid?"settingsPage.apiTokenCheckValid":"settingsPage.tokenValidationFailed"),valid?4000:10000,valid?"info":"error");}
      catch{if(!apiTokenViewDisposed)showSnackbar(t("settingsPage.apiTokenCheckUnknown"),6000,"error");}
    });
  }
  async function runApiToken(action: () => Promise<void>): Promise<void> {
    if (busy) return;
    busy = true;
    apiTokenBusy = true;
    try {
      await action();
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    } finally {
      busy = false;
      apiTokenBusy = false;
    }
  }

  async function saveApiToken(): Promise<void> {
    if(!apiTokenKnown||apiTokenStatusLoading)return;
    await runApiToken(async () => {
      const token = apiToken.trim();
      await invoke("github_api_token_save", { accessToken: token });
      apiToken = "";
      apiTokenSaved = true;
      showSnackbar(t("settingsPage.tokenSaved"));
    });
  }

  async function clearApiToken(): Promise<void> {
    if(!apiTokenKnown||apiTokenStatusLoading)return;
    await runApiToken(async () => {
      await invoke("github_api_token_clear");
      apiTokenSaved = false;
      showSnackbar(t("settingsPage.tokenRemoved"));
    });
  }

  async function openGist(input: string): Promise<void> {
    await openUrl(`https://gist.github.com/${parseGistId(input)}`);
  }

  async function uploadGist(id: string | null): Promise<void> {
    const attempt=githubAttempt,account=login;
    await withManualSync(async()=>{if(attempt===githubAttempt&&account===login)await uploadGistLocked(id);});
  }
  async function uploadGistLocked(id: string | null): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.uploadingBackup");
    const content = await backupContent();
    if (attempt !== githubAttempt) return;
    const allowPrivateSources=uploadPrivateConsent;
    uploadPrivateConsent=false;
    const gist = await invoke<Gist & {revision?:string|null}>("github_write_backup", { id, content, isPublic: gistVisibility === "public", expectedRevision: id ? expectedRevision : null,allowPrivateSources });
    if (attempt !== githubAttempt) return;
    try{await acknowledgeManualUploadLocked(login,gist.id,content,gist.revision);}catch(error){showSnackbar(t("gistSync.baselineFailed",{error:messageOf(error)}),8000,"error");}
    if (attempt !== githubAttempt) return;
    confirmUpload = false;
    await selectMainBackupLocked(gist.id);
    await loadGistsLocked();
    showSnackbar(t("settingsPage.backupSavedToGist", { visibility: gist.public ? "public" : "secret", url: `https://gist.github.com/${gist.id}` }));
  }

  async function downloadGist(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.downloadingBackup");
    const content = await invoke<string>("github_read_backup", { id: parseGistId(selectedGist), revision: selectedRevision || null, authenticated: true });
    if (attempt === githubAttempt) previewImport(content);
  }

  async function importSharedGist(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.downloadingSharedGist");
    const content = await invoke<string>("github_read_backup", { id: parseGistId(sharedGist) });
    if (attempt === githubAttempt) previewImport(content, false);
  }

  onMount(async () => {
    await loadSettings();
    syncInterval=getSyncConfig()?.interval??"daily";
    void checkAtomicGit().catch(cause=>showSnackbar(messageOf(cause),6000,"error"));
    void refreshInstallerCache();
    void refreshOsScheduler();
    try {
      await invoke("set_background_mode",{enabled:isSettingsFileValid()&&getSettings().backgroundEnabled});
      backgroundEnabled=await invoke<boolean>("get_background_mode");backgroundKnown=true;
    } catch (cause) { backgroundKnown=false;showSnackbar(messageOf(cause),6000,"error"); }
    portableRoot = getSettings().portableRoot ?? "";
    portableRetention = getSettings().portableRollbackRetention ?? 1;
    portableBudget=getSettings().portableRollbackBudgetGiB??16;
    try { defaultPortableRoot = await invoke<string>("portable_default_root"); portableSupported = true; } catch { portableSupported = false; }
    updateCheckInterval = normalizeUpdateCheckInterval(getSetting("plugins.updateChecks.interval"));
    releaseNotesTranslationEnabled = getSetting("plugins.releaseNotes.enabled") === true;
    releaseNotesTranslationLanguage = (getSetting("plugins.releaseNotes.language") as string) || "en";
    await refreshStartOnLogin();
    ready=true;
  });

  async function setBackgroundEnabled(enabled: boolean): Promise<void> {
    if(backgroundChanging)return;
    backgroundChanging=true;
    const previous=backgroundEnabled;
    try {
      await invoke("set_background_mode", { enabled });
      try{await updateSettings((current) => ({ ...current, backgroundEnabled: enabled }));}
      catch(error){
        // A failed catalog write cannot leave a hidden-on-close preference
        // enabled only in the native process.
        try{await invoke("set_background_mode",{enabled:previous});}catch(rollback){throw Error(messageOf(error)+"\n"+t("settingsPage.backgroundRollbackFailed",{error:messageOf(rollback)}));}
        throw error;
      }
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    } finally {
      try{backgroundEnabled=await invoke<boolean>("get_background_mode");backgroundKnown=true;}catch(cause){backgroundKnown=false;showSnackbar(messageOf(cause),6000,"error");}
      backgroundChanging=false;
    }
  }

  async function setStartOnLogin(enabled: boolean): Promise<void> {
    if(startOnLoginChanging||startOnLoginChecking||!startOnLoginKnown)return;
    startOnLoginChanging=true;
    try {
      if (enabled) await enable();
      else await disable();
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    } finally {
      await refreshStartOnLogin();
      startOnLoginChanging=false;
    }
  }

  async function requestReleaseNotesTranslationEnabled(enabled: boolean): Promise<void> {
    if (!enabled) {
      void setReleaseNotesTranslationEnabled(false);
      return;
    }
    releaseNotesTranslationConfirmOpen = true;
  }

  async function setReleaseNotesTranslationEnabled(enabled: boolean): Promise<void> {
    try {
      await setSetting("plugins.releaseNotes.enabled", enabled);
      releaseNotesTranslationEnabled = enabled;
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }

  async function confirmReleaseNotesTranslation(): Promise<void> {
    if(releaseNotesTranslationPending)return;
    const controller=new AbortController();translationAbort=controller;translationCommitting=false;
    releaseNotesTranslationPending = true;
    releaseNotesTranslationDownloadProgress = t("settingsPage.downloadingTranslationModel");
    releaseNotesTranslationDownloadPct = 0;
    try {
      await preloadTranslationModel("en", releaseNotesTranslationLanguage, (status) => {
        releaseNotesTranslationDownloadProgress = status;
        const match = status.match(/(\d+)%/);
        if (match) releaseNotesTranslationDownloadPct = Number(match[1]);
      },controller.signal);
      if(controller.signal.aborted)return;
      translationCommitting=true;
      await setSetting("plugins.releaseNotes.enabled",true);
      releaseNotesTranslationEnabled=getSetting("plugins.releaseNotes.enabled")===true;
      if(!releaseNotesTranslationEnabled)throw Error(t("operations.notCompleted"));
      releaseNotesTranslationConfirmOpen = false;
      releaseNotesTranslationDownloadProgress = null;
      releaseNotesTranslationDownloadPct = 0;
      showSnackbar(t("settingsPage.localTranslationEnabled"), 4000, "info");
    } catch (cause) {
      if(controller.signal.aborted){releaseNotesTranslationConfirmOpen=false;releaseNotesTranslationDownloadProgress=null;releaseNotesTranslationDownloadPct=0;return;}
      releaseNotesTranslationDownloadProgress = `${t("settingsPage.modelDownloadFailed", { error: cause instanceof Error ? cause.message : String(cause) })}`;
      showSnackbar(t("settingsPage.modelDownloadFailed", { error: cause instanceof Error ? cause.message : String(cause) }), 6000, "error");
    } finally {
      translationAbort=null;translationCommitting=false;releaseNotesTranslationPending = false;
    }
  }

  function cancelReleaseNotesTranslation(): void {
    if(translationCommitting)return;
    if(releaseNotesTranslationPending){translationAbort?.abort();return;}
    releaseNotesTranslationConfirmOpen = false;
  }

  async function setReleaseNotesTranslationLanguage(language: string): Promise<void> {
    try {
      await setSetting("plugins.releaseNotes.language", language);
      releaseNotesTranslationLanguage = language;
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }
</script>

<svelte:head>
  <title>{t("settingsPage.title")} \u2014 {t("app.name")}</title>
  <meta name="description" content={t("settingsPage.subtitle")} />
</svelte:head>

{#snippet privateGistConsent()}
  {#if hasPrivateSources}<label class="check-field"><input type="checkbox" bind:checked={uploadPrivateConsent} disabled={busy}/>{t("gistSync.privateUploadConsent")}</label><p class="warning">{t("gistSync.privateWarning")}</p>{/if}
{/snippet}

{#snippet backupVisibility()}
  <label class="field">{t("settingsPage.backupVisibility")}
    <select bind:value={gistVisibility} disabled={busy}>
      <option value="secret">{t("settingsPage.secretOption")}</option>
      <option value="public">{t("settingsPage.publicOption")}</option>
    </select>
  </label>
  {#if gistVisibility === "public"}<p class="warning">{t("settingsPage.publicWarning")}</p>{/if}
  {@render privateGistConsent()}
{/snippet}

<main class="settings-page">
  <section class="content">
      <div class="page-heading">
      <a class="back-button" href="/" aria-label={t("settingsPage.backToApps")} data-tooltip={t("settingsPage.backToApps")}>
        <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M640-80 240-480l400-400 71 71-329 329 329 329-71 71Z"/></svg>
      </a>
      <div>
        <h1>{t("settingsPage.title")}</h1>
        <p>{t("settingsPage.subtitle")}</p>
        </div>
      </div>

      <nav class="settings-jump" aria-label={t("settingsPage.sections")} inert={!!pendingBackup}>
        {#each [["themes-heading","themes.managerTitle"],["keymap-heading","keymapReview.title"],["language-heading","settingsPage.language"],["startup-heading","settingsPage.appBehavior"],["update-checks-heading","settingsPage.updateChecks"],["release-notes-translation-heading","settingsPage.releaseNotesTranslation"],...(portableSupported?[["portable-root-heading","portable.defaultRoot"]]:[]),["installer-cache-heading","settingsPage.installerCache"],["backup-heading","settingsPage.backups"],["github-heading","settingsPage.githubBackups"],["native-managers-heading","nativeManagers.title"],["external-adapters-heading","externalAdapters.title"],["private-provider-heading","privateProvider.settingsTitle"],["api-token-heading","settingsPage.apiToken"]] as item}
          <button type="button" class="secondary" onclick={()=>{const target=document.getElementById(item[0]);if(target){target.tabIndex=-1;target.focus({preventScroll:true});target.scrollIntoView({block:"start"});}else showSnackbar(t("operations.notCompleted"));}}>{t(item[1])}</button>
        {/each}
      </nav>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="themes-heading"><h2 id="themes-heading">{t("themes.managerTitle")}</h2><div class="group-body"><ThemeManager/></div></section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="keymap-heading"><h2 id="keymap-heading">{t("keymapReview.title")}</h2><div class="group-body"><KeymapReview/></div></section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="language-heading">
        <h2 id="language-heading">{t("settingsPage.language")}</h2>
        <div class="group-body">
          <label class="field">{t("settingsPage.interfaceLanguage")}
            <select bind:value={$locale}>
              {#each locales as item (item.value)}
                <option value={item.value}>{item.label}</option>
              {/each}
            </select>
          </label>
        </div>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="startup-heading">
        <h2 id="startup-heading">{t("settingsPage.appBehavior")}</h2>
        <label class="setting-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.background")}</strong>
            <span>{t("settingsPage.backgroundDesc")}</span>
            {#if ready&&!backgroundKnown}<span role="status">{t("settingsPage.backgroundUnknown")}</span>{/if}
          </span>
          <span class="material-switch">
            <input
              type="checkbox"
              checked={backgroundEnabled}
              disabled={!ready || busy || backgroundChanging || !backgroundKnown}
              onchange={(event) => {const enabled=event.currentTarget.checked;void run(()=>setBackgroundEnabled(enabled));}}
            />
            <span class="switch-track"></span>
          </span>
        </label>
        <label class="setting-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.startOnLogin")}</strong>
            <span>{t("settingsPage.startOnLoginDesc")}</span>
            {#if !startOnLoginKnown}<span role="status">{t(startOnLoginChecking?"settingsPage.observationLoading":"settingsPage.startOnLoginUnknown")}</span>{/if}
          </span>
          <span class="material-switch">
            <input
              type="checkbox"
              checked={startOnLogin}
              disabled={!ready || busy || startOnLoginChanging||startOnLoginChecking||!startOnLoginKnown}
              onchange={(event) => {const input=event.currentTarget,enabled=input.checked;void run(()=>setStartOnLogin(enabled)).finally(()=>{input.checked=startOnLogin;});}}
            />
            <span class="switch-track"></span>
          </span>
        </label>
        {#if !startOnLoginKnown}<div class="group-body"><button type="button" class="secondary" disabled={busy||startOnLoginChecking||startOnLoginChanging} onclick={refreshStartOnLogin}>{t("settingsPage.refresh")}</button></div>{/if}
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="update-checks-heading">
        <h2 id="update-checks-heading">{t("settingsPage.updateChecks")}</h2>
        <label class="setting-row"><span class="setting-copy"><strong>{t("automation.notify")}</strong><span>{t("automation.notifyHint")}</span></span><input type="checkbox" checked={notifyUpdates} disabled={!ready || busy||notifyPermissionBusy} onchange={e=>{const input=e.currentTarget,value=input.checked;void run(async()=>{if(value)await enableNotifyPermission();await setSetting("plugins.updateChecks.notifications",value);}).finally(()=>{input.checked=notifyUpdates;});}} /></label>
        <p role="status">{t("automation.permission."+notifyPermission)}</p>{#if notifyPermission!=="granted"}<button type="button" class="secondary" disabled={busy||notifyPermissionBusy} onclick={enableNotifyPermission}>{t("automation.requestPermission")}</button>{/if}
        <label class="setting-row"><span class="setting-copy"><strong>{t("automation.prefetch")}</strong><span>{t("automation.prefetchHint")}</span></span><input type="checkbox" checked={prefetchUpdates} disabled={!ready || busy} onchange={e=>{const input=e.currentTarget,value=input.checked;void run(()=>setSetting("plugins.updateChecks.prefetch",value)).finally(()=>{input.checked=prefetchUpdates;});}} /></label>
        <label class="setting-row"><span class="setting-copy"><strong>{t("automation.foregroundDeadline")}</strong><span>{t("automation.foregroundDeadlineHint")}</span></span><select value={foregroundMinutes} disabled={!ready||busy} onchange={e=>{const input=e.currentTarget,value=Number(input.value);void run(()=>setSetting("plugins.downloadBudget.foregroundMinutes",value)).finally(()=>{input.value=String(foregroundMinutes);});}}>{#each [15,30,60,120] as minutes}<option value={minutes}>{minutes} {t("automation.minutesUnit")}</option>{/each}</select></label>
        <label class="setting-row"><span class="setting-copy"><strong>{t("automation.prefetchDeadline")}</strong><span>{t("automation.prefetchDeadlineHint")}</span></span><select value={prefetchMinutes} disabled={!ready||busy} onchange={e=>{const input=e.currentTarget,value=Number(input.value);void run(()=>setSetting("plugins.downloadBudget.prefetchMinutes",value)).finally(()=>{input.value=String(prefetchMinutes);});}}>{#each [1,3,5,10,15] as minutes}<option value={minutes}>{minutes} {t("automation.minutesUnit")}</option>{/each}</select></label>
        <label class="setting-row"><span class="setting-copy"><strong>{t("automatic.title")}</strong><span>{t("automatic.globalHint")}</span></span><input type="checkbox" checked={automaticUpdatesEnabled} disabled={!ready||busy} onchange={e=>{const input=e.currentTarget,value=input.checked;void run(()=>setSetting("plugins.automaticUpdates.enabled",value)).finally(()=>{input.checked=automaticUpdatesEnabled;});}} /></label>
        <div class="group-body"><AutomationPolicyEditor config={getSettings().plugins.automaticUpdates} disabled={!ready||busy} onSave={saveGlobalAutomationPolicy}/></div>
        <div class="setting-row">
          <span class="setting-copy"><strong>{t("jobs.osMode")}</strong><span>{t("jobs.osModeHint")}</span>
            {#if osScheduler}<span>{osScheduler.backend} · {osScheduler.state}</span>{#if osScheduler.detail}<span role="status">{osScheduler.detail}</span>{/if}{/if}
          </span>
          <div class="action-row">
            {#if osScheduler?.hasBinding}<button type="button" disabled={osSchedulerBusy||busy} onclick={()=>changeOsScheduler(false)}>{t("jobs.osDisable")}</button>
            {:else}<button type="button" disabled={osSchedulerBusy||busy||!ready||!osScheduler?.available||osScheduler?.state!=="missing"} onclick={()=>changeOsScheduler(true)}>{t("jobs.osEnable")}</button>{/if}
            <button type="button" disabled={osSchedulerBusy||busy} onclick={refreshOsScheduler}>{t("jobs.osRefresh")}</button>
          </div>
        </div>
        <div class="setting-row interval-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.frequency")}: {updateCheckLabels[updateCheckInterval]}</strong>
            <span>{updateCheckDescriptions[updateCheckInterval]}</span>
          </span>
          <div class="interval-slider" style="--fill: calc(16px + (100% - 32px) * {updateCheckIndex / (updateCheckIntervals.length - 1)});">
            <div class="interval-control">
              <div class="interval-track" aria-hidden="true">
                {#each updateCheckIntervals as interval, index (interval)}
                  <span class="interval-stop" class:reached={index <= updateCheckIndex} style="left: calc(16px + (100% - 32px) * {index / (updateCheckIntervals.length - 1)});"></span>
                {/each}
              </div>
              <input
                class="interval-input"
                type="range"
                min="0"
                max={updateCheckIntervals.length - 1}
                step="1"
                value={updateCheckIndex}
                disabled={!ready || busy}
                aria-label={t("settingsPage.updateChecksFrequency")}
                aria-valuetext={updateCheckLabels[updateCheckInterval]}
                oninput={(event) => (updateCheckInterval = updateCheckIntervals[Number(event.currentTarget.value)])}
                onchange={(event) => run(() => setUpdateCheckInterval(updateCheckIntervals[Number(event.currentTarget.value)]))}
              />
            </div>
            <div class="interval-stops" aria-hidden="true">
              {#each updateCheckIntervals as interval, index (interval)}
                <span
                  class:active={interval === updateCheckInterval}


                  style="left: calc(16px + (100% - 32px) * {index / (updateCheckIntervals.length - 1)});"
                >{updateCheckLabels[interval]}</span>
              {/each}
            </div>
          </div>
        </div>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="release-notes-translation-heading">
        <h2 id="release-notes-translation-heading">{t("settingsPage.releaseNotesTranslation")}</h2>
        <div class="group-body">
          <label class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.translateReleaseNotes")}</strong>
              <span>{t("settingsPage.translateReleaseNotesDesc")}</span>
            </span>
            <span class="material-switch">
              <input
                type="checkbox"
                checked={releaseNotesTranslationEnabled}
                disabled={!ready || busy}
                onchange={(event) => {
                  const checked = event.currentTarget.checked;
                  event.currentTarget.checked = releaseNotesTranslationEnabled;
                  if (checked) run(() => requestReleaseNotesTranslationEnabled(true));
                  else run(() => requestReleaseNotesTranslationEnabled(false));
                }}
              />
              <span class="switch-track"></span>
            </span>
          </label>
          <label class="field">{t("settingsPage.preferredLanguage")}
            <select
              bind:value={releaseNotesTranslationLanguage}
              disabled={!ready || busy || !releaseNotesTranslationEnabled}
              onchange={() => run(() => setReleaseNotesTranslationLanguage(releaseNotesTranslationLanguage))}
            >
              <option value="sq">Shqip (Albanian)</option>
              <option value="ar">العربية (Arabic)</option>
              <option value="az">Azərbaycan (Azerbaijani)</option>
              <option value="bn">বাংলা (Bengali)</option>
              <option value="eu">Euskara (Basque)</option>
              <option value="bs">Bosanski (Bosnian)</option>
              <option value="bg">Български (Bulgarian)</option>
              <option value="ca">Català (Catalan)</option>
              <option value="zh-CN">简体中文 (Chinese Simplified)</option>
              <option value="zh-TW">繁體中文 (Chinese Traditional)</option>
              <option value="hr">Hrvatski (Croatian)</option>
              <option value="cs">Čeština (Czech)</option>
              <option value="da">Dansk (Danish)</option>
              <option value="nl">Nederlands (Dutch)</option>
              <option value="en">English</option>
              <option value="et">Eesti (Estonian)</option>
              <option value="fi">Suomi (Finnish)</option>
              <option value="fr">Français (French)</option>
              <option value="gl">Galego (Galician)</option>
              <option value="de">Deutsch (German)</option>
              <option value="el">Ελληνικά (Greek)</option>
              <option value="gu">ગુજરાતી (Gujarati)</option>
              <option value="he">עברית (Hebrew)</option>
              <option value="hi">हिन्दी (Hindi)</option>
              <option value="hu">Magyar (Hungarian)</option>
              <option value="is">Íslenska (Icelandic)</option>
              <option value="id">Bahasa Indonesia (Indonesian)</option>
              <option value="it">Italiano (Italian)</option>
              <option value="ja">日本語 (Japanese)</option>
              <option value="kn">ಕನ್ನಡ (Kannada)</option>
              <option value="ko">한국어 (Korean)</option>
              <option value="lv">Latviešu (Latvian)</option>
              <option value="lt">Lietuvių (Lithuanian)</option>
              <option value="ms">Bahasa Melayu (Malay)</option>
              <option value="ml">മലയാളം (Malayalam)</option>
              <option value="nb">Norsk bokmål (Norwegian Bokmål)</option>
              <option value="fa">فارسی (Persian)</option>
              <option value="pl">Polski (Polish)</option>
              <option value="pt">Português (Portuguese)</option>
              <option value="ro">Română (Romanian)</option>
              <option value="ru">Русский (Russian)</option>
              <option value="sr">Српски (Serbian)</option>
              <option value="sk">Slovenčina (Slovak)</option>
              <option value="sl">Slovenščina (Slovenian)</option>
              <option value="es">Español (Spanish)</option>
              <option value="sv">Svenska (Swedish)</option>
              <option value="ta">தமிழ் (Tamil)</option>
              <option value="te">తెలుగు (Telugu)</option>
              <option value="th">ไทย (Thai)</option>
              <option value="tr">Türkçe (Turkish)</option>
              <option value="uk">Українська (Ukrainian)</option>
              <option value="vi">Tiếng Việt (Vietnamese)</option>
            </select>
          </label>
          <div class="actions">
            <button class="secondary" type="button" disabled={busy} onclick={clearTranslationCache}>{t("settingsPage.clearTranslationCacheBtn")}</button>
          </div>
          {#if translationCacheStatus}
            <p style="margin: 0 26px 18px; font-size: 13px;">{translationCacheStatus}</p>
          {/if}
        </div>
      </section>
      {#if portableSupported}
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="portable-root-heading">
        <h2 id="portable-root-heading">{t("portable.defaultRoot")}</h2>
        <div class="group-body">
          <p>{t("portable.defaultRootHint")}</p>
          <div class="portable-root-path" title={portableRoot || defaultPortableRoot}>{portableRoot || defaultPortableRoot}</div>
          <label>{t("portable.retention")} <select value={portableRetention} onchange={(e) => void changePortableRetention(Number(e.currentTarget.value))} disabled={!ready || busy}>{#each [1,2,3,4,5] as count}<option value={count}>{count}</option>{/each}</select></label>
          <p>{t("portable.retentionHint")}</p>
          <label>{t("portable.retentionBudget")} <select value={portableBudget} onchange={e=>void changePortableBudget(Number(e.currentTarget.value))} disabled={!ready||busy}>{#each [...new Set([1,2,4,8,16,32,64,128,portableBudget])].sort((a,b)=>a-b) as value}<option value={value}>{value} GiB</option>{/each}</select></label><p>{t("portable.retentionBudgetHint")}</p>
          <div class="actions">
            <button type="button" onclick={choosePortableRoot} disabled={!ready || busy || portableRootBusy}>{t("portable.chooseFolder")}</button>
            <button class="secondary" type="button" onclick={resetPortableRoot} disabled={!ready || busy || portableRootBusy || !portableRoot}>{t("portable.resetDefault")}</button>
          </div>
        </div>
      </section>
      {/if}
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="installer-cache-heading">
        <h2 id="installer-cache-heading">{t("settingsPage.installerCache")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.installerCacheDesc")}</p>
          <p class="installer-cache-summary">
            {installerCacheState!=="known"?t(installerCacheState==="loading"?"settingsPage.observationLoading":"settingsPage.cacheUnavailable"):installerCacheCount === 0
              ? t("settingsPage.installerCacheEmpty")
              : installerCacheCount === 1
                ? t("settingsPage.installerCacheUsageOne", { size: formatBytes(installerCacheSize) })
                : t("settingsPage.installerCacheUsageMany", { size: formatBytes(installerCacheSize), count: installerCacheCount })}
          </p>
          {#if installerCacheState==="known"&&installerCacheDirectory}
            <p class="installer-cache-path">{installerCacheDirectory}</p>
          {/if}
          <div class="actions">
            <a href="/storage">{t("storage.preview")}</a>
            <button type="button" class="secondary" disabled={installerCacheBusy} onclick={refreshInstallerCache}>{t("settingsPage.refresh")}</button>
          </div>
        </div>
      </section>
      <section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="backup-heading">
        <h2 id="backup-heading">{t("settingsPage.backups")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.backupDesc")}</p>
          <label class="check-field"><input type="checkbox" bind:checked={exportAppearance} disabled={busy}/>{t("settingsPage.exportAppearance")}</label>
          <div class="actions">
            <button disabled={!ready || busy} onclick={() => run(exportJson)}>{t("settingsPage.export")}</button>
            <button disabled={!ready || busy} onclick={() => run(importJson)}>{t("settingsPage.import")}</button>
          </div>
          <label class="field">{t("settingsPage.importFromSharedGist")}
            <input bind:value={sharedGist} disabled={busy} placeholder={t("settingsPage.sharedGistPlaceholder")} />
          </label>
          <p>{t("settingsPage.importSharedDesc")}</p>
          <div class="actions"><button class="secondary" disabled={!ready || busy || !sharedGist.trim()} onclick={() => runGithub(importSharedGist)}>{t("settingsPage.previewGistImport")}</button></div>
        </div>
      </section>

{#if pendingBackup}
      <section class="settings-group backup-group review-panel" aria-labelledby="preview-heading">
        <h2 id="preview-heading">{t("settingsPage.reviewBackup")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.appsExported", { count: pendingBackup.sources.length, date: pendingBackup.exportedAt })}</p>
          {#if pendingBackup.sources.length}
            <ul>{#each pendingBackup.sources.slice(0, 8) as source}<li>{source.repo}</li>{/each}</ul>
            {#if pendingBackup.sources.length > 8}<p>{t("settingsPage.andMoreApps", { count: pendingBackup.sources.length - 8 })}</p>{/if}
          {/if}
          <label class="field">{t("settingsPage.importBehavior")}
            <select bind:value={importMode} disabled={busy}>
              <option value="merge" disabled={!isSettingsFileValid()}>{t("settingsPage.mergeOption")}</option>
              <option value="replace">{t("settingsPage.replaceOption")}</option>
            </select>
          </label>
          {#if importMode === "replace"}
            <p class="warning">{t("settingsPage.replaceWarning")}</p>
            <details><summary>{t("settingsPage.backupRemovedApps", {count:removedByBackup.length})}</summary>
              <ul>{#each removedByBackup as source (source.id)}<li>{source.repo} — {source.id}</li>{/each}</ul>
            </details>
          {/if}
          {#if backupReviewStale}<p class="warning" role="status">{t("settingsPage.backupReviewChanged")}</p><button class="secondary" disabled={busy} onclick={()=>reviewedSettings=getSettings()}>{t("settingsPage.backupReviewAgain")}</button>{/if}
          <label class="check-field"><input type="checkbox" bind:checked={applyPreferences} disabled={busy} />{t("settingsPage.applyPreferences")}</label>
          <p>{t("settingsPage.backupPrefs")}</p>
          {#if pendingBackup.settings.plugins?.updateChecks}<label class="check-field"><input type="checkbox" bind:checked={applySchedule} disabled={busy||!applyPreferences}/>{t("settingsPage.restoreSchedule")}</label><p>{t("settingsPage.scheduleWarning")}</p>{/if}
          {#if pendingBackup.settings.appearance}<label class="check-field"><input type="checkbox" bind:checked={applyAppearance} disabled={busy}/>{t("settingsPage.restoreAppearance")}</label><p>{t("settingsPage.appearanceWarning")}</p>{/if}
          <p>{t("settingsPage.identifiersPreserved")}</p>
          <div class="actions">
            <button disabled={busy||backupReviewStale||isSettingsRestartRequired()} onclick={() => run(applyImport)}>{t("settingsPage.confirmImport")}</button>
            <button class="secondary" disabled={busy} onclick={() => {pendingBackup = null;reviewedSettings = null;}}>{t("settingsPage.cancel")}</button>
          </div>
        </div>
      </section>
    {/if}

<section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="github-heading">
        <h2 id="github-heading">{t("settingsPage.githubBackups")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.githubDesc")}</p>
          {#if githubBusy}<p role="status" aria-live="polite">{connectionStatus || t("settingsPage.working")}</p>{/if}
          {#if login}
            <div class="account-row"><strong>{t("settingsPage.connectedAs", { login })}</strong><button class="secondary" disabled={busy} onclick={() => runGithub(disconnect)}>{t("settingsPage.disconnect")}</button></div>
            <p>{t("settingsPage.signInStored")}</p>
            {#if !backupsLoaded}
              <p>{t("settingsPage.loadBackupsDesc")}</p>
              <div class="actions"><button disabled={busy} onclick={() => runGithub(loadGists)}>{t("settingsPage.loadBackups")}</button></div>
            {:else if !gists.length}
              <p>{t("settingsPage.createBackupDesc")}</p>
              {@render backupVisibility()}
              <div class="actions">
                <button disabled={!ready || busy || (hasPrivateSources&&!uploadPrivateConsent)} onclick={() => runGithub(() => uploadGist(null))}>{t("settingsPage.createBackup")}</button>
                <button class="secondary" disabled={busy} onclick={() => runGithub(loadGists)}>{t("settingsPage.refresh")}</button>
              </div>
            {:else}
              {#if gists.length > 1}
                <label class="field">{t("settingsPage.mainBackup")}
                  <select value={selectedGist} disabled={busy} onchange={(event) => {const id=event.currentTarget.value;void run(()=>selectMainBackup(id));}}>
                    <option value="">{t("settingsPage.chooseMainBackup")}</option>
                    {#each gists as gist}<option value={gist.id}>{t("settingsPage.backupDescription", { description: gist.description || t("settingsPage.updainiumBackup"), date: new Date(gist.updated_at).toLocaleString(), id: gist.id.slice(0, 8), visibility: gist.public ? t("settingsPage.public") : t("settingsPage.secret") })}</option>{/each}
                  </select>
                </label>
                <p>{t("settingsPage.backupChoiceRemembered")}</p>
              {/if}
              {#if mainBackup}
                <p><strong>{t("settingsPage.mainBackupUpdated", { visibility: mainBackup.public ? t("settingsPage.public") : t("settingsPage.secret") })}</strong><br />{t("settingsPage.lastUpdated", { date: new Date(mainBackup.updated_at).toLocaleString() })}</p>
                <p>{t("settingsPage.updatesReuseGist")}</p>
                {#if !atomicGit}<p class="warning">{t("gistSync.gitRequired")}</p><button class="secondary" disabled={busy} onclick={()=>run(checkAtomicGit)}>{t("gistSync.checkGit")}</button>{/if}
              {:else}
                <p>{t("settingsPage.selectGistToUpdate")}</p>
              {/if}
              <div class="actions">
                <button disabled={!ready || busy || !mainBackup || !atomicGit || syncBusy()} onclick={() => runGithub(prepareUpdate)}>{t("settingsPage.updateBackup")}</button>
                <button class="secondary" disabled={!ready || busy || !mainBackup} onclick={() => runGithub(prepareRestore)}>{t("settingsPage.restoreBackup")}</button>
                <button class="secondary" disabled={busy || !mainBackup} onclick={() => runGithub(() => openGist(selectedGist))}>{t("settingsPage.openGist")}</button>
                <button class="secondary" disabled={busy} onclick={() => runGithub(loadGists)}>{t("settingsPage.refresh")}</button>
              </div>
              {#if mainBackup}
                <div class="upload-confirm">
                  <strong>{t("gistSync.title")}</strong><p>{t("gistSync.description")}</p>
                  {#if syncConfig && !matchingSync}<p>{t("gistSync.otherGist")}</p><button class="secondary" disabled={busy} onclick={()=>run(disableSync)}>{t("gistSync.disable")}</button>{/if}
                  <label class="field">{t("gistSync.interval")}<select value={matchingSync?syncConfig?.interval:syncInterval} disabled={busy} onchange={event=>run(()=>changeSyncInterval(event.currentTarget.value as SyncInterval))}>{#each syncIntervals as interval}<option value={interval}>{t("gistSync."+interval)}</option>{/each}</select></label>
                  <label class="check-field"><input type="checkbox" checked={matchingSync?syncConfig?.allowPrivateSources===true:syncPrivateConsent} disabled={busy||!!(syncConfig&&!matchingSync)} onchange={event=>{const checked=event.currentTarget.checked;void run(()=>changePrivateSyncConsent(checked));}}/>{t("gistSync.privateSyncConsent")}</label><p class="warning">{t("gistSync.privateWarning")}</p>
                  <div class="actions"><button disabled={busy||(!matchingSync&&!atomicGit)||!!(syncConfig&&!matchingSync)} onclick={()=>run(changeSync)}>{t(matchingSync?"gistSync.disable":"gistSync.enable")}</button>{#if matchingSync}<button class="secondary" disabled={busy||syncBusy()} onclick={()=>run(()=>runSync(true))}>{t("gistSync.checkNow")}</button>{/if}</div>
                  {#if matchingSync && syncConfig}<p role="status">{t("gistSync."+(syncBusy()?"checking":syncConfig.status??"idle"))}</p>{#if syncConfig.lastSync}<p>{t("gistSync.lastSync",{date:new Date(syncConfig.lastSync).toLocaleString()})}</p>{/if}{#if syncConfig.error}<p role="alert">{syncConfig.error}</p>{/if}{/if}
                </div>
              {/if}
              {#if confirmUpload && mainBackup}
                <div class="upload-confirm">
                  <p>{t("settingsPage.latestBackupUpdated", { date: new Date(mainBackup.updated_at).toLocaleString() })}</p>
                  <p>{t("settingsPage.uploadCurrentAsRevision")}</p>
                  {@render privateGistConsent()}
                  <div class="actions">
                    <button disabled={busy||(hasPrivateSources&&!uploadPrivateConsent)} onclick={() => runGithub(() => uploadGist(selectedGist))}>{t("settingsPage.confirmUpdate")}</button>
                    <button class="secondary" disabled={busy} onclick={() => confirmUpload = false}>{t("settingsPage.cancel")}</button>
                  </div>
                </div>
              {/if}
              {#if showRestore}
                <div class="upload-confirm">
                  <label class="field">{t("settingsPage.versionToRestore")}
                    <select bind:value={selectedRevision} disabled={busy}>
                      <option value="">{t("settingsPage.latestVersion")}</option>
                      {#each revisions.slice(1) as revision}<option value={revision.version}>{t("settingsPage.revisionOption", { date: new Date(revision.committed_at).toLocaleString(), id: revision.version.slice(0, 8) })}</option>{/each}
                    </select>
                  </label>
                  <p>{t("settingsPage.chooseLatestOrOlder")}</p>
                  <div class="actions">
                    <button disabled={busy} onclick={() => runGithub(downloadGist)}>{t("settingsPage.previewRestore")}</button>
                    <button class="secondary" disabled={busy} onclick={() => showRestore = false}>{t("settingsPage.cancel")}</button>
                  </div>
                </div>
              {/if}
              <details class="additional-backup">
                <summary>{t("settingsPage.createSeparateBackup")}</summary>
                <p>{t("settingsPage.separateBackupDesc")}</p>
                {@render backupVisibility()}
                <div class="actions"><button class="secondary" disabled={!ready || busy || (hasPrivateSources&&!uploadPrivateConsent)} onclick={() => runGithub(() => uploadGist(null))}>{t("settingsPage.createSeparateBackupBtn")}</button></div>
              </details>
            {/if}
          {:else}
            <p>{t("settingsPage.createTokenDesc")}</p>
            <div class="actions">
              <button type="button" class="secondary" disabled={busy} onclick={() => runGithub(() => openUrl("https://github.com/settings/tokens/new?scopes=gist&description=Updainium"))}>{t("settingsPage.createGithubToken")}</button>
            </div>
            <form onsubmit={(event) => { event.preventDefault(); if (accessToken.trim()) void runGithub(connectToken); }}>
              <label class="field">{t("settingsPage.githubTokenLabel")}<input type="password" bind:value={accessToken} disabled={busy} autocomplete="off" spellcheck="false" /></label>
              <div class="actions"><button type="submit" disabled={busy || !accessToken.trim()}>{githubBusy ? t("settingsPage.connecting") : t("settingsPage.connectToken")}</button></div>
            </form>
          {/if}
        </div>
      </section>

<section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="distribution-notices-heading">
  <h2 id="distribution-notices-heading">{t("settingsPage.licenseNotices")}</h2>
  <div class="group-body"><p>{t("settingsPage.licenseNoticesDescription")}</p><button disabled={busy} onclick={async()=>{try{if(await invoke<boolean>("export_distribution_notices"))showSnackbar(t("settingsPage.licenseNoticesSaved"));}catch(error){showSnackbar(messageOf(error),6000,"error");}}}>{t("settingsPage.licenseNoticesExport")}</button></div>
</section>
<section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="native-managers-heading">
  <h2 id="native-managers-heading">{t("nativeManagers.title")}</h2><div class="group-body"><ManagerDiscovery configure /></div>
</section>
<section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="external-adapters-heading">
  <h2 id="external-adapters-heading">{t("externalAdapters.title")}</h2><div class="group-body"><ExternalAdapterSettings /></div>
</section>

<section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="private-provider-heading">
  <h2 id="private-provider-heading">{t("privateProvider.settingsTitle")}</h2><div class="group-body"><PrivateProviderSettings /></div>
</section>

<section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="api-token-heading">
        <h2 id="api-token-heading">{t("settingsPage.apiToken")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.apiTokenDesc")}</p>
          {#if apiTokenStatusLoading}
            <p role="status">{t("status.checking")}</p>
          {:else if !apiTokenKnown}
            <p role="status">{t("settingsPage.apiTokenStatusUnknown")}</p>
            <button disabled={busy} onclick={readApiTokenStatus}>{t("actions.refresh")}</button>
          {:else if apiTokenSaved}
            <div class="account-row">
              <strong>{t("settingsPage.apiTokenSaved")}</strong>
              <button class="secondary" disabled={busy} onclick={verifyApiToken}>{t("settingsPage.apiTokenCheck")}</button>
              <button class="secondary" disabled={busy} onclick={clearApiToken}>{apiTokenBusy ? t("settingsPage.removing") : t("settingsPage.removeToken")}</button>
            </div>
            <p>{t("settingsPage.apiTokenStored")}</p>
          {:else}
            <p>{t("settingsPage.createTokenNoScopes")}</p>
            <div class="actions">
              <button type="button" class="secondary" disabled={busy} onclick={() => void openUrl("https://github.com/settings/tokens/new?description=Updainium")}>{t("settingsPage.createGithubTokenAlt")}</button>
            </div>
            <form onsubmit={(event) => { event.preventDefault(); if (apiToken.trim()) void saveApiToken(); }}>
              <label class="field">{t("settingsPage.githubTokenLabel2")}<input type="password" bind:value={apiToken} disabled={busy} autocomplete="off" spellcheck="false" /></label>
              <div class="actions"><button type="submit" disabled={busy || !apiToken.trim()}>{apiTokenBusy ? t("settingsPage.verifying") : t("settingsPage.saveToken")}</button></div>
            </form>
          {/if}
        </div>
      </section>
      {#if busy}<p role="status" class="busy-status">{t("settingsPage.working")}</p>{/if}
  </section>
</main>

<dialog bind:this={githubDialog} class="github-progress" aria-labelledby="github-progress-title" oncancel={(event) => { event.preventDefault(); void cancelGithub(); }}>
  <h2 id="github-progress-title">{t("settingsPage.connectingToGithub")}</h2>
  <div class="group-body">
    <div class="progress-track" aria-hidden="true"><span></span></div>
    <p role="status" aria-live="polite">{connectionStatus || t("settingsPage.waitingForGithub")}</p>
    <div class="actions"><button class="secondary" disabled={cancellingGithub} onclick={cancelGithub}>{cancellingGithub ? t("settingsPage.cancelling") : t("settingsPage.cancel")}</button></div>
  </div>
</dialog>
{#if releaseNotesTranslationConfirmOpen}
  <dialog bind:this={releaseNotesTranslationDialog} class="release-notes-translation-dialog" aria-labelledby="rnt-dialog-title" oncancel={(event) => { event.preventDefault(); cancelReleaseNotesTranslation(); }}>
    <h2 id="rnt-dialog-title">{t("settingsPage.enableLocalTranslation")}</h2>
    <div class="group-body">
      <p>{t("settingsPage.localTranslationDesc1")}</p>
      <p>{t("settingsPage.localTranslationDesc2")}</p>
      {#if releaseNotesTranslationDownloadProgress}
        <p class="release-notes-translation-legend">{releaseNotesTranslationDownloadProgress}</p>
        <div class="progress-track" aria-hidden="true">
          <span style="width: {releaseNotesTranslationDownloadPct}%"></span>
        </div>
      {/if}
      <div class="actions">
        <button class="secondary" type="button" disabled={translationCommitting||translationAbort?.signal.aborted===true} onclick={cancelReleaseNotesTranslation}>{t("settingsPage.cancel")}</button>
        <button type="button" disabled={releaseNotesTranslationPending} onclick={confirmReleaseNotesTranslation}>
          {releaseNotesTranslationPending ? t("settingsPage.downloading") : t("settingsPage.downloadAndEnable")}
        </button>
      </div>
    </div>
  </dialog>
{/if}

<style>
  :global(*) { box-sizing: border-box; }
  :global(:root) { --page: #fff8ff; --surface: #f7f0f8; --surface-raised: #fffaff; --surface-muted: #eee7f0; --text: #24212a; --muted: #56515d; --subtle: #817b87; --border: #e9e0ec; --accent: #705394; }
  :global(body) { margin: 0; color: var(--text); background: var(--page); font-family: "Roboto", "Segoe UI", sans-serif; font-size: 14px; -webkit-font-smoothing: antialiased; }
  .settings-page { min-height: 0; height:var(--workspace-height,100dvh); overflow:auto; scrollbar-gutter:stable; }
  .github-progress { width: min(440px, calc(100vw - 40px)); padding: 0; border: 1px solid var(--border); border-radius: 24px; color: var(--text); background: var(--surface-raised); box-shadow: 0 16px 64px #0004; }
  .github-progress::backdrop { background: #0006; }
  .progress-track { height: 4px; overflow: hidden; border-radius: 4px; background: var(--surface-muted); margin-top: 12px; }
  .progress-track span { display: block; height: 100%; background: var(--accent); animation: github-progress 1.2s ease-in-out infinite alternate; }
  .progress-track span[style] { animation: none; transition: width 0.2s ease; }
  @keyframes github-progress { from { transform: translateX(-100%); } to { transform: translateX(250%); } }
  @media (prefers-reduced-motion: reduce) { .progress-track span { animation: none; width: 100%; } }
  .backup-group { margin-top: 24px; }
  .group-body { padding: 0 26px 24px; }
  .portable-root-path { padding: 12px 16px; border: 1px solid var(--border); border-radius: 12px; background: var(--surface-raised); color: var(--text); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; line-height: 1.5; overflow-wrap: anywhere; user-select: text; }
  .group-body p { color: var(--muted); line-height: 1.55; }
  .group-body .installer-cache-summary { margin: 12px 0 0; color: var(--text); font-weight: 500; }
  .group-body .installer-cache-path { margin: 6px 0 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; overflow-wrap: anywhere; }
  .group-body ul { padding-left: 22px; line-height: 1.7; overflow-wrap: anywhere; }
  .actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 16px; }
  button { border: 1px solid transparent; border-radius: 22px; padding: 11px 18px; background: var(--accent); color: var(--page); font: inherit; font-weight: 500; cursor: pointer; }
  button.secondary { color: var(--text); border-color: var(--border); background: var(--surface-raised); }
  button:disabled { opacity: .5; cursor: default; }
  button:focus-visible, input:focus-visible, select:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; }
  .field { display: grid; gap: 8px; margin: 16px 0; font-weight: 500; }
  .field input, .field select { width: 100%; min-width: 0; padding: 12px 16px; border: 1px solid var(--border); border-radius: 12px; color: var(--text); background: var(--surface-raised); font: inherit; transition: border-color .16s ease, box-shadow .16s ease; }
  .field select { appearance: none; -webkit-appearance: none; -moz-appearance: none; background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='20' height='20' viewBox='0 0 24 24' fill='none' stroke='%2356515d' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpolyline points='6 9 12 15 18 9'%3E%3C/polyline%3E%3C/svg%3E"); background-repeat: no-repeat; background-position: right 12px center; background-size: 20px; padding-right: 40px; cursor: pointer; }
  .field select:hover:not(:disabled) { border-color: var(--accent); }
  .field select:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 15%, transparent); }
  .field select:disabled { opacity: .5; cursor: default; }
  .check-field { display: flex; align-items: center; gap: 10px; margin: 20px 0 0; }
  .check-field input { accent-color: var(--accent); }
  .account-row { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; margin-top: 12px; }
  .additional-backup { margin-top: 24px; }
  .additional-backup summary { cursor: pointer; color: var(--muted); }
  .upload-confirm { margin-top: 18px; padding: 4px 16px 16px; border: 1px solid var(--border); border-radius: 16px; overflow-wrap: anywhere; }
  .group-body .warning { color: #b45309; }
  .busy-status { color: var(--muted); }
  .content { width: min(880px, 100%); margin: 0 auto; padding: 72px 52px 60px; }
  .page-heading { position:sticky; top:0; z-index:2; background:var(--page); display:flex; align-items:center; gap:15px; padding:12px 0; margin-bottom:22px; }
  .settings-jump{display:flex;flex-wrap:wrap;gap:6px;margin-bottom:18px}.settings-jump button{font-size:12px;padding:6px 10px;border-radius:8px}.settings-group h2{scroll-margin-top:128px}.settings-jump button:focus-visible,.back-button:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  .back-button { display: grid; width: 38px; height: 38px; flex: 0 0 auto; place-items: center; border-radius: 50%; color: var(--text); text-decoration: none; transition: background .16s ease, transform .16s ease; }
  .back-button:hover { background: var(--surface-muted); }
  .back-button:active { transform: translateX(-2px); }
  .back-button svg { width: 23px; height: 23px; fill: currentColor; stroke: none; }
  h1 { margin: 0; color: var(--text); font-size: 36px; font-weight: 500; letter-spacing: -.8px; }
  .page-heading p { margin: 9px 0 0; color: var(--muted); font-size: 14px; }
  .settings-group { max-width: 760px; overflow: hidden; border: 1px solid transparent; border-radius: 24px; background: var(--surface); }
  .settings-group { transition: opacity .2s ease; min-width: 0; }
  .settings-group + .settings-group { margin-top: 24px; }
  .setting-row > input[type="checkbox"], .check-field input[type="checkbox"] { width:18px; height:18px; flex:none; margin:0; accent-color:var(--accent); }
  .group-body select:not(.field select) { max-width:100%; min-width:0; padding:8px 12px; border:1px solid var(--border); border-radius:10px; background:var(--surface-raised); color:var(--text); font:inherit; }
  .release-notes-translation-legend { margin: 12px 0 0; padding: 0; color: var(--muted, #56515d); font-size: 13px; line-height: 1.5; }
  .settings-group .field { margin-top: 12px; }
  .release-notes-translation-dialog { width: min(480px, calc(100vw - 40px)); padding: 0; border: 1px solid var(--border); border-radius: 24px; color: var(--text); background: var(--surface-raised); box-shadow: 0 16px 64px #0004; }
  .release-notes-translation-dialog::backdrop { background: #0006; }
  .release-notes-translation-dialog h2 { margin: 0; padding: 22px 26px 12px; color: var(--text); font-size: 20px; font-weight: 500; }
  .release-notes-translation-dialog .group-body { padding: 0 26px 24px; }
  .release-notes-translation-dialog .group-body p { color: var(--muted); line-height: 1.55; margin: 0 0 12px; }
  .settings-group.review-dimmed { opacity: .3; }
  .review-panel { border-color: var(--accent); box-shadow: 0 4px 24px color-mix(in srgb, var(--accent) 12%, transparent); scroll-margin-top: 24px; }
  @media (prefers-reduced-motion: reduce) {
    .settings-group { transition: none; }
  }
  h2 { margin: 0; padding: 22px 26px 12px; color: var(--text); font-size: 20px; font-weight: 500; }
  .setting-row { display: flex; min-height: 86px; align-items: center; justify-content: space-between; gap: 24px; padding: 17px 26px; cursor: pointer; }
  .setting-row + .setting-row { border-top: 1px solid color-mix(in srgb, var(--border) 70%, transparent); }
  .interval-row { align-items: flex-start; }
  .interval-slider { display: grid; flex: 0 1 320px; gap: 6px; min-width: min(220px,100%); max-width:100%; padding-top: 4px; }
  .interval-control { position: relative; height: 44px; }
  .interval-track { position: absolute; top: 50%; right: 0; left: 0; height: 16px; transform: translateY(-50%); border-radius: 999px; background: linear-gradient(to right, var(--accent, #705394) var(--fill), #e2ddf6 var(--fill)); }
  .interval-stop { position: absolute; top: 50%; width: 4px; height: 4px; margin: -2px 0 0 -2px; border-radius: 50%; background: var(--accent, #705394); }
  .interval-stop.reached { background: #fff; }
  .interval-input { position: absolute; inset: 0 14px; height: 100%; margin: 0; background: transparent; appearance: none; -webkit-appearance: none; cursor: pointer; }
  .interval-input::-webkit-slider-runnable-track { height: 100%; background: transparent; }
  .interval-input::-webkit-slider-thumb { -webkit-appearance: none; width: 4px; height: 28px; margin-top: 8px; border: 0; border-radius: 2px; background: var(--accent, #705394); }
  .interval-input::-moz-range-track { height: 100%; background: transparent; }
  .interval-input::-moz-range-thumb { width: 4px; height: 28px; margin-top: 8px; border: 0; border-radius: 2px; background: var(--accent, #705394); }
  .interval-input:focus-visible { outline: none; }
  .interval-input:focus-visible::-webkit-slider-thumb { box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent, #705394) 25%, transparent); }
  .interval-input:disabled { cursor: default; opacity: .5; }
  .interval-stops { position: relative; height: 40px; font-size: 12px; color: var(--muted); }
  .interval-stops span { position: absolute; top: 8px; transform: translateX(-50%); white-space: nowrap; width: 64px; text-align: center; letter-spacing: 0.3px; font-weight: 500; }


  .interval-stops .active { color: var(--accent); font-weight: 600; }
  .setting-copy { display: grid; gap: 6px; min-width:0; overflow-wrap:anywhere; }
  .setting-copy strong { color: var(--text); font-size: 15px; font-weight: 500; }
  .setting-copy span { color: var(--muted); font-size: 13px; line-height: 1.45; }
  .material-switch { position: relative; display: grid; width: 52px; height: 32px; flex: 0 0 auto; place-items: center; }
  .material-switch input { position: absolute; z-index: 1; inset: 0; width: 100%; height: 100%; margin: 0; opacity: 0; cursor: pointer; }
  .switch-track { display: flex; width: 52px; height: 32px; align-items: center; padding: 0 4px; border: 2px solid var(--muted); border-radius: 16px; background: transparent; transition: background .16s ease, border-color .16s ease; }
  .switch-track::before { width: 16px; height: 16px; border-radius: 50%; background: var(--muted); content: ""; transition: width .16s ease, height .16s ease, transform .16s ease, background .16s ease; }
  .material-switch input:checked + .switch-track { border-color: var(--accent); background: var(--accent); }
  .material-switch input:checked + .switch-track::before { width: 24px; height: 24px; transform: translateX(18px); background: var(--surface-raised); }
  .material-switch input:focus-visible + .switch-track { outline: 3px solid color-mix(in srgb, var(--accent) 35%, transparent); outline-offset: 3px; }
  .material-switch input:disabled { cursor: wait; }
  .material-switch input:disabled + .switch-track { opacity: .55; }
  @media (max-width: 760px) {
    .content { padding: 48px 20px 40px; }
    .page-heading { margin-bottom: 24px; }
    .back-button { width: 34px; height: 34px; }
    h1 { font-size: 30px; }
    .settings-group { border-radius: 22px; }
    h2 { padding: 19px 20px 10px; }
    .group-body { padding: 0 20px 20px; }
    .setting-row { min-height: 78px; gap: 14px; padding: 15px 20px; }
  }
  @media (max-width: 420px) {
    .content { padding: 32px 16px; }
    .setting-row { align-items: flex-start; }
    .setting-copy span { max-width: 250px; }
  }
  @media (prefers-color-scheme: dark) {
    :global(:root) { --page: #151217; --surface: #201d23; --surface-raised: #252128; --surface-muted: #302b34; --text: #f0eaf3; --muted: #c4bbc9; --subtle: #a29aa8; --border: #39333d; --accent: #d2b7ff; }
  }
</style>
