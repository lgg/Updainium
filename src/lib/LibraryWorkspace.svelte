<script lang="ts">
  import {retainVisibleSelection} from "#lib/visibleSelection";
  import {publishCenter,clearCenter,type CenterControl} from "#lib/operationCenter.svelte.ts";
  import {transferPercent,transferFor} from "#lib/transferPresentation";
  import type {DownloadProgress} from "#lib/downloadFlow";
  import {editorReviewKey,reviewIsCurrent,editedIgnoreDeadline,editorCapabilities,type EditorMode} from "#lib/editorIntegrity";
  import { privateArgs, type PrivateProvider } from "#lib/privateAccess";
  import {automaticCandidate,automaticConsent,setAutomaticConsent,automaticReviewRequired, automaticReviewToken,beginAutomaticAttempt,finishAutomaticAttempt} from "#lib/automaticUpdates";
  import {patchAutomationPolicy,windowRetryDue,deferredRetryDue,type AutomationOverride} from "#lib/automationPolicy";
  import AutomationPolicyEditor from "#lib/AutomationPolicyEditor.svelte";
  import {normalizeJobs,editJob,deleteJob,nextJobRun,nextDueJob,finishJob,recoverJobClaims,acquireJobExecution,type WeeklyJob,type JobOutcome} from "#lib/automationJobs";
  import { onMount,tick,untrack } from "svelte";
  import {guiShutdown} from "#lib/guiShutdown";
  import {mayNavigateOwnedTransfer} from "#lib/workspaceNavigation";
  import {startupReadiness} from "#lib/startupReadiness";
  import {createLibraryScrollState,libraryScreen,libraryViewCache} from "#lib/libraryView";
  import {libraryObservations} from "#lib/libraryObservations";
  import {publicRepositoryIcons} from "#lib/optionalIconQueue";
  import {scheduleLibraryFilters,flushLibraryFilters,reviewedLibraryFilters,onLibraryFilterWriteFailure} from "#lib/libraryFilterPersistence";
  import {portablePathKey,sameOrNestedPortablePath} from "#lib/portablePaths";
  import { beforeNavigate,goto,replaceState } from "$app/navigation";
  import { page as routePage } from "$app/state";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { marked } from "marked";
  import DOMPurify from "dompurify";
  import {githubReleaseImageBase,privateReleaseNotesHtml} from "#lib/releaseNotesPresentation";
  import "github-markdown-css";
  import { assetMatchesArchitecture, assetMatchesPattern, formats, isValidAssetPattern, type AssetPatternMode, type Platform } from "#lib/assets";
  import { type TrackedSource } from "#lib/catalog";
  import {advanceCatalogBaseline,mergeCatalogSnapshot,snapshotCatalog,rebaseCatalogWorkspace,catalogSnapshotMatches} from "#lib/catalogSnapshot";
  import { comparableInstalledVersion, compareVersions, hasTrackedVersionUpdate, isInstalledVersionCurrent, isReleaseBlocked, releaseIdentity, skippedReleaseIdentities, validVersionIdentity, isVersionSkipped, maxSkippedVersions, versionsEqual } from "#lib/versionComparison";
import { translateReleaseNotes } from "#lib/releaseNotes";
  import { isIgnored, getUpdateChannel, skipVersion, unskipVersion } from "#lib/updateChannels";
  import { collectReleaseObservation, selectCompatibleRelease, mergeReleaseObservation, sameReleaseAsset, safeReleaseAssets, selectReleaseAsset } from "#lib/releaseCheck";
  import { NativeInventoryBatch } from "#lib/nativeInventoryBatch";
  import LibraryFilterSheet from "#lib/LibraryFilterSheet.svelte";
  import LibraryActionsSheet from "#lib/LibraryActionsSheet.svelte";
  import TrackedClassification from "#lib/TrackedClassification.svelte";
  import {classifyTracked,lifecycleAllowed,type ClassificationPatch} from "#lib/trackedAuthority";
  import {manualLaunchAllowed} from "#lib/lifecycleAuthority";
  import {originName,parseLocalInventory,type LocalEntry} from "#lib/localInventory";
  import {eligibleInventoryTarget,verifyObservationPreview,sameObservationReview,nativeBindingConflict} from "#lib/inventoryLink";
  import {executionBinding} from "#lib/sourceAuthorization";
  import DetachedSignaturePanel from "#lib/DetachedSignaturePanel.svelte";
  import {detachedRule,withDetachedRule,detachedRuleMatches,type DetachedSignatureRule} from "#lib/detachedSignaturePolicy";
  import NativePackagePanel from "#lib/NativePackagePanel.svelte";
  import {BatchGate} from "#lib/batchGate";
  import {runBatchOperation, type BatchOutcome, type BatchOperationResult, type BatchOperationSummary} from "#lib/batchOperations";
  import {parseResumeSessions,resumeMatches, type ResumeSession} from "#lib/resumeSessions";
  import {observeNativePackage} from "#lib/nativeObservation";
  import {reviewNativeAction,reviewNativeInstallOrUpdate,type NativeActionReview,type NativeObservationState} from "#lib/nativeActionReview";
  import {SourceChecks} from "#lib/sourceChecks";
  import { historicalSource, canRepairHistorical } from "#lib/releaseHistory";
  import { comparableVersion, updateChannels, legacyProviderChannel, validReleasePreferences, extractionTemplates, type UpdateChannel, type VersionExtractionSource } from "#lib/releasePolicy";
  import RepositorySearch from "#lib/RepositorySearch.svelte";
  import ManagerDiscovery from "#lib/ManagerDiscovery.svelte";
  import {previewNativeMigration,migrationSourceSignature} from "#lib/nativeMigration";
  import { packageIdentity, packageUrl, packageIdentityKey, packageDuplicateMatches, managerEnabled, installedPackageVersion, nativeUpdateManagers, nativeActionSupported, validNativeOptions, nativeVersionState, type NativeOptions, type NativeActionKind, type PackageIdentity, type NativeQueryResult } from "#lib/packageIdentity";
  import ReleaseHistory from "#lib/ReleaseHistory.svelte";
  import ExistingLink from "#lib/ExistingLink.svelte";
  import PortableAdoption from "#lib/PortableAdoption.svelte";
  import PortableImport from "#lib/PortableImport.svelte";
  import PortableMove from "#lib/PortableMove.svelte";
  import {releaseReviewKey,verifiedImportFormat,type AdoptionPreview,type ImportPreview} from "#lib/portableAdoption";
  import ShortcutManager from "#lib/ShortcutManager.svelte";
  import {startupSourceUrl} from "#lib/startupContract";
  import LeftoverManager from "#lib/LeftoverManager.svelte";
  import {sameInstallationReview,reviewedInstalledVersion,type ExistingInstallation} from "#lib/installationLink";
  import type { Release } from "#lib/providers/types";
  import type { ReleaseAsset } from "#lib/assets";
  import { repositoryPageUrl, storedReleasePageUrl } from "#lib/providers/releaseLinks";
  import {startOrdinaryInstallWatch,cancelOrdinaryInstallWatch,onOrdinaryInstallVerified} from "#lib/ordinaryInstallWatch";
  import { directStatus, confirmedAbsent, versionEvidenceLabel, primaryAction, reviewedPrimaryAction, observedOperationVersion } from "#lib/libraryStatus";
  import { isIntelOnly as isIntelOnlySource, isDiscontinued as isDiscontinuedSource, hasCheckFailure, isRecent as isRecentSource } from "#lib/applicationFilters";
  import { registerCommand } from "#lib/commands";
  import { loadUserPlugins, resolveProvider, isBuiltInProvider } from "#lib/registry";
  import { t } from "#lib/i18n";
  import {formatReleaseDate,releaseTimestamp} from "./releaseDate.ts";
  import {readLibrarySort,patchLibrarySort,type LibrarySort} from "./librarySort.ts";
  import { appendRepositorySources, removeTrackedSource, saveTrackedSource } from "#lib/settingsModel";
  import {sameSourceUrl,sourceKey} from "#lib/sourceIdentity";
  import { getSettings, getSetting, loadSettings, setSetting, updateSettings, isSettingsFileValid } from "#lib/settings.svelte";
  import { registerExternalHandler, notifyExternalReady, externalImportUrls, externalReleaseReview,externalVersionPolicy,applyExactVersionPolicy,versionPolicySignature, type ExternalAction } from "#lib/externalActions";
  import { externalStatusFor } from "#lib/externalStatus";
  import { showSnackbar } from "#lib/snackbar.svelte";
  import { createDownloadManager, type DownloadResult, type DownloadStatus } from "#lib/downloadFlow";
  import {mergeDownloadCache,downloadedCache,recheckedCache,uncheckedCache,downloadVerificationFailure,cacheFields,type CacheFields} from "#lib/downloadCache";
  import { operationCoordinator, type OperationKind } from "#lib/operationCoordinator";
  import { historyEntry, appendHistory, normalizeHistory, reconcileHistory, historyError, historySource, directInstallationBinding, pendingInstaller, type OperationOutcome } from "#lib/operationHistory";
  import {finishHistoryAttempt} from "#lib/historyJournal";
  import {applyVerifiedNativeCompletion,type NativeCompletionRecord} from "#lib/nativeCompletionHistory";
  import {managedObservationComplete,managedReadbackMatches} from "#lib/managedObservation";
  import { normalizeOrganization, changeCategory, setAppLabels, normalizePreferenceIds, matchesLabel, tagOptions, parseTagDraft, type Organization } from "#lib/libraryOrganization";
  import { configuredGroups, systemCategories, validSystemCategory, localObservationGroups } from "#lib/systemCategories";
  import {reconcileInventory} from "#lib/inventoryReconciliation";
  import { filterLocalLibrary } from "#lib/localLibraryView";
  import LocalLibraryObservations from "#lib/LocalLibraryObservations.svelte";
  import { appUpdatePreference, patchAppUpdatePreference, scheduledSourceDue, newNotificationOffers, needsVerifiedPrefetch, mergeScheduleRecords, freshScheduledObservation, freshScheduledComparison, sameNotificationOffer,notificationOfferIdentity, updateCheckIntervals, type AppUpdatePreference } from "#lib/updateSchedule";
  import { normalizeLaunchArguments, normalizeLaunchEnvironment } from "#lib/sourceValidation";
import { createUpdateAllManager, getEligibleUpdates, type UpdateAllProgress } from "#lib/updateAll";
  import { normalizeUpdateCheckInterval } from "#lib/updateSchedule";
  import { handoffNotification } from "#lib/catalogNotifications";
  import { claimUpdateNotifications, acknowledgeUpdateNotifications, updateNotificationIntent } from "#lib/scheduleRecords";
  import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
  import Button from "@smui/button";
  import Card from "@smui/card";
  import Dialog, { Title as DialogTitle, Content as DialogContent, Actions as DialogActions } from "@smui/dialog";

  let {visible}: {visible:boolean}=$props();
  type Architecture = "auto" | "x86_64" | "aarch64" | "x86" | "arm";
  type DownloadPhase = "closing" | "downloading" | "verifying" | "opening" | "installing";
  type DownloadProgressEvent = {
    downloadId: string;
    phase: DownloadPhase;
    received: number;
    total: number | null;
  };
  const architectures: { value: Architecture; label: string }[] = [
    { value: "auto", label: t("addApp.architectureAuto") },
    { value: "x86_64", label: t("addApp.architectureX86_64") },
    { value: "aarch64", label: t("addApp.architectureAarch64") },
    { value: "x86", label: t("addApp.architectureX86") },
    { value: "arm", label: t("addApp.architectureArm") },
  ];
  let sources = $state<TrackedSource[]>([]);
  let committedSources:TrackedSource[]=[];
  let sourceSaveQueue:Promise<void>=Promise.resolve();
  let sourceSavePending=$state(0);
  let sourceSaveFailures=0;
  let catalogMutationInProgress = $state(false);
  let platform = $state<Platform | null>(null);
  let ready = $state(false);
  let pageDisposed = false;
  let installedObservedAt = $state<Record<string, number | undefined>>({});
  let statusSaveTimer: ReturnType<typeof setTimeout> | undefined;
  const installedChecks = new SourceChecks();
  const releaseChecks = new SourceChecks();
  let checkingInstalledIds=$state<string[]>([]);
  const cachedLibraryView=libraryViewCache.read();
  let filter = $state(cachedLibraryView?.filter??"");
  let showAddSection = $state(false);
  let selectedSourceId = $state<string | null>(null);
  let historyRequest=$state<{id:string;tag?:string;nonce:number;binding:string}|null>(null);
  let historyNonce=0;
  $effect(()=>{if(historyRequest&&selectedSourceId!==historyRequest.id)historyRequest=null;});
  function requestedHistory(source:TrackedSource){return historyRequest?.id===source.id&&historyRequest.binding===executionBinding(source)?historyRequest:undefined;}
  let inventoryReview=$state<{sourceId:string;observation:LocalEntry}|null>(null);
  let editingSourceId = $state<string | null>(null);
  let sourceUrl = $state("");
  let sourcePrivateProvider=$state<PrivateProvider|"">("");
  let sourceAppIdentifier = $state("");
  let sourceInstallerDirectory=$state("");
  let sourceTrackingOnly=$state(false);
  let sourceLinkRequired=$state(false);
  let sourcePortable = $state(false);
  const editorMode=$derived<EditorMode>(sourcePortable?"managed":sourceTrackingOnly?"tracking":sourceLinkRequired?"link":"installer");
  const editorFeatures=$derived(editorCapabilities(editorMode,platform?.os));
  let sourcePortableDirectory = $state("");
  let sourcePortableExecutable = $state("");
  type PortableState = { version: string | null; executable: string | null; rollback: boolean; snapshots?: {id:string;version:string}[]; isSelf?: boolean; cleanupPending?:number };
  type SelfPortableInfo = { directory: string; sourceUrl: string; version: string; executable: string; supportsSelfUpdate?:boolean };
  let selfPortable = $state<SelfPortableInfo | null>(null);
  let portableStates = $state<Record<string, PortableState>>({});
  let sourceLaunchArguments = $state("");
  let sourceLaunchEnvironment = $state("");
  let sourceExtension = $state("");
  let sourceArchitecture = $state<Architecture>("auto");
  let sourceAssetPattern = $state("");
  let sourceAssetPatternMode = $state<AssetPatternMode>("regex");
  let patternPreviewAssets = $state<string[] | null>(null);
  let patternPreviewError = $state("");
  let patternPreviewLoading = $state(false);
  let editUpdateChannel = $state<UpdateChannel>("stable");
  let releaseTagPattern = $state("");
  let versionExtractionPattern = $state("");
  let versionExtractionSource = $state<VersionExtractionSource>("tag");
  let policyPreview = $state("");
  let previewGeneration=0;
  let previewRequestId:string|undefined;
  function cancelPreviewMetadata(){const id=previewRequestId;previewRequestId=undefined;if(id)void invoke("cancel_metadata_request",{requestId:id}).catch(console.error);}
  let editorInstance=0;
  let editorBaseline=$state("");
  let initialIgnoreDays="";
  let identificationRequest=0;
  function editorFields(){
    return [editingSourceId,sourceUrl,sourcePrivateProvider,sourceAppIdentifier,sourcePortable,sourcePortableDirectory,sourcePortableExecutable,sourceInstallerDirectory,sourceTrackingOnly,sourceLinkRequired,sourceLaunchArguments,sourceLaunchEnvironment,sourceExtension,sourceArchitecture,sourceAssetPattern,sourceAssetPatternMode,editUpdateChannel,releaseTagPattern,versionExtractionPattern,versionExtractionSource,editIgnoreDays,editIgnoreIndefinitely,editIgnoredUntil];
  }
  function editorKey(){return editorReviewKey(editorInstance,[...editorFields(),platform?.os,platform?.arch]);}
  function editorDirty(){return showAddSection&&JSON.stringify(editorFields())!==editorBaseline;}
  function markEditorClean(){editorBaseline=JSON.stringify(editorFields());}
  function editorCurrent(key:string){return reviewIsCurrent(key,editorKey(),showAddSection,pageDisposed);}
  function resetEditorRequests(){editorInstance++;identificationRequest++;identifyingAppIdentifier=false;}
  function clearEditor(){resetEditorRequests();showAddSection=false;editingSourceId=null;editorBaseline="";}
  function navigationBlocked(){return adding||anyOperationInFlight()||updateAllInProgress||batchBusy||!!weeklyRunning;}
  function transferNavigationAllowed(){
    return mayNavigateOwnedTransfer({
      ownedTransfer:downloading!==null,
      reviewOpen:!!removeConfirmResolver||showAddSection||editorDirty(),
      conflictingMutation:adding||batchBusy||catalogMutationInProgress||organizationBusy||nativeRecoveryBusy||jobSaving||resumeLaunching||nativeActionId!==null||checkingInstalledSignature!==null||uninstalling!==null||verifying!==null||launchingApp!==null||guiShutdown.pending(),
    });
  }
  function routeNavigationBlocked(){return !!removeConfirmResolver||(navigationBlocked()&&!transferNavigationAllowed());}
  async function mayLeaveEditor(){
    if(pageDisposed||navigationBlocked())return false;
    if(!editorDirty())return true;
    const key=editorKey();
    return await requestConfirm(t("external.discardDraft"),{actionLabel:t("external.continue")})&&editorCurrent(key)&&!navigationBlocked();
  }
  async function closeEditor(){if(await mayLeaveEditor())clearEditor();}
  async function navigateLibraryRoute(path:string){
    if(routeNavigationBlocked()){showSnackbar(t("operations.finishBeforeNavigation"),4000);return;}
    // The operation owner remains mounted. Its own persistence and exact
    // persisted-source revalidation must complete at the mutation boundary.
    if(transferNavigationAllowed()){await goto(path);return;}
    if(!await mayLeaveEditor())return;
    const key=showAddSection?editorKey():null;
    try{
      await persistSources(true);
      if(pageDisposed||navigationBlocked()||(key!==null?!editorCurrent(key):showAddSection))return;
      if(showAddSection)clearEditor();
      await goto(path);
    }catch(error){showSnackbar(messageOf(error),6000,"error");}
  }
  function previewBinding(){
    return JSON.stringify([showAddSection,editingSourceId,sourceUrl,sourcePrivateProvider,sourcePortable,sourcePortableDirectory,sourcePortableExecutable,sourceExtension,sourceArchitecture,sourceAssetPattern,sourceAssetPatternMode,editUpdateChannel,releaseTagPattern,versionExtractionPattern,versionExtractionSource,platform?.os,platform?.arch]);
  }
  $effect(()=>{
    previewBinding();
    cancelPreviewMetadata();
    previewGeneration++;
    patternPreviewAssets=null;
    patternPreviewError="";
    policyPreview="";
    patternPreviewLoading=false;
  });
  let editIgnoredUntil = $state("");
  let editIgnoreDays = $state("");
  let editIgnoreIndefinitely = $state(false);
  let adding = $state(false);
  let identifyingAppIdentifier = $state(false);
  let appFileDragOver = $state(false);
  let checking = $state<string[]>([]);
  let downloading = $state<string | null>(null);
  let updateAllInProgress = $state(false);
  let updateAllProgress = $state<UpdateAllProgress|null>(null);
  let updateAllCancelling=$state(false);
  let activeUpdateAll:ReturnType<typeof createUpdateAllManager>|null=null;
  let batchTransfer=$state<DownloadProgress|null>(null);
  let batchTransferStatus=$state<DownloadStatus>("idle");
  const centerOwner=Symbol("library-downloads");
  function cancelUpdateAll(){if(!activeUpdateAll||updateAllCancelling)return;updateAllCancelling=true;activeUpdateAll.cancel();}
  let queueExpanded=$state(false);
  let migrationReviewId=$state<string|null>(null);
  let migrationRoot:HTMLDetailsElement|undefined=$state();
  let queueRoot:HTMLElement|undefined=$state();
  function revealQueue(){showLibrary("",true);queueExpanded=true;void tick().then(()=>queueRoot?.scrollIntoView({block:"start"}));}
  let verifying = $state<string | null>(null);
  type SignatureReport={status:"trusted"|"untrusted"|"trust-unknown"|"unsigned"|"unsupported"|"unavailable"|"invalid";method:string;signer?:string|null;detail:string};
  let signatureReports=$state<Record<string,{source:TrackedSource;path:string;digest:string;report:SignatureReport;policy:string}>>({});
  const signaturePolicy=(source:TrackedSource)=>JSON.stringify(detachedRule(getSettings().plugins,source.id))??"";
  type InstalledSignatureReport={version:string;scope:"bundle"|"executable"|"registered-executable";report:SignatureReport};
  let installedSignatureReports=$state<Record<string,{binding:string;observed:string|null;result:InstalledSignatureReport}>>({});
  let checkingInstalledSignature=$state<string|null>(null);
  function currentInstalledSignature(source:TrackedSource):InstalledSignatureReport|undefined{
    const evidence=installedSignatureReports[source.id];
    return evidence&&evidence.binding===installedSignature(source)&&evidence.observed===installedVersionForComparison(source)?evidence.result:undefined;
  }
  async function verifyInstalledSignature(source:TrackedSource):Promise<void>{
    if(anyOperationInFlight()||scheduledCheckRunning||checkingInstalledSignature||!installedSourceIsCurrent(source))return;
    const binding=installedSignature(source),observed=installedVersionForComparison(source);
    if(!observed)return;
    checkingInstalledSignature=source.id;
    delete installedSignatureReports[source.id];
    try{
      await persistSources(true);
      if(!installedSourceIsCurrent(source))return;
      const result=await invoke<InstalledSignatureReport>("verify_installed_signature",{sourceId:source.id});
      if(!installedSourceIsCurrent(source)||installedVersionForComparison(source)!==observed)return;
      installedSignatureReports[source.id]={binding,observed,result};
    }catch(error){showSnackbar(messageOf(error),6000,"error");}
    finally{checkingInstalledSignature=null;}
  }
  async function saveDetachedSignature(source:TrackedSource,rule:DetachedSignatureRule|undefined):Promise<void>{
    if(platform?.os!=="linux"||!ready||pageDisposed||anyOperationInFlight()||updateAllInProgress||weeklyRunning||scheduledCheckRunning)return;
    const binding=executionBinding(source);
    if(rule&&!detachedRuleMatches(rule,source))throw Error(t("operations.notCompleted"));
    const existing=JSON.stringify(detachedRule(getSettings().plugins,source.id));
    if(!await requestConfirm(rule?t("signature.detached.confirm",{fingerprint:rule.fingerprint,asset:source.assetName,version:source.version}):t("signature.detached.removeConfirm"),{title:t("signature.detached.title"),actionLabel:rule?t("signature.detached.save"):t("actions.remove")}))return;
    await withCatalogMutation(()=>updateSettings(current=>{
      const row=current.sources.find(item=>item.id===source.id);
      if(!row||executionBinding(row)!==binding||JSON.stringify(detachedRule(current.plugins,source.id))!==existing||rule&&(!sameReleaseAsset(row,source)||!detachedRuleMatches(rule,row)||row.releaseCheckSucceeded!==true))throw Error(t("operations.notCompleted"));
      return {...current,plugins:withDetachedRule(current.plugins,source.id,rule)};
    }));
    delete signatureReports[source.id];
  }
  function currentSignature(source:TrackedSource):SignatureReport|undefined{
    const evidence=signatureReports[source.id];
    return evidence&&sameReleaseAsset(evidence.source,source)&&evidence.path===source.downloadPath&&evidence.digest===source.downloadedSha256&&evidence.policy===signaturePolicy(source)?evidence.report:undefined;
  }
  let uninstalling = $state<string | null>(null);
  let downloadProgress = $state<DownloadProgressEvent | null>(null);
  let downloadStatus = $state<DownloadStatus>("idle");
  async function validateDownloadMutation(source:TrackedSource,historical=false):Promise<void>{
    const matches=(row:TrackedSource|undefined)=>!!row&&lifecycleAllowed(row)&&executionBinding(row)===executionBinding(source)&&releaseSignature(row)===releaseSignature(source)&&(!historical?sameReleaseAsset(row,source)&&row.releaseCheckSucceeded===true&&!isReleaseBlocked(row):!isReleaseBlocked(source));
    if(pageDisposed||!matches(sources.find(item=>item.id===source.id)))throw Error(t("operations.notCompleted"));
    await persistSources(true);
    if(pageDisposed||!matches(sources.find(item=>item.id===source.id))||!matches(getSettings().sources.find(item=>item.id===source.id)))throw Error(t("operations.notCompleted"));
    if(historical){
      await invoke("review_historical_release",{sourceId:source.id,sourceUrl:source.url,version:source.version,assetUrl:source.assetUrl,fileName:source.assetName,expectedSha256:source.sha256??null});
      if(pageDisposed||!matches(sources.find(item=>item.id===source.id))||!matches(getSettings().sources.find(item=>item.id===source.id)))throw Error(t("operations.notCompleted"));
    }
  }
  async function openInstaller(path:string,sha256:string,source?:TrackedSource,historical=false):Promise<void>{
    if(!source||source.portableDirectory||source.packageIdentity||source.trackingOnly||!lifecycleAllowed(source))throw Error(t("trackedAuthority.blocked"));
    await validateDownloadMutation(source,historical);
    const binding={sourceId:source.id,sourceUrl:source.url,version:source.version,assetUrl:source.assetUrl,fileName:source.assetName,expectedSha256:source.sha256??null,historical};
    if(source?.installerDirectory&&!source.portableDirectory&&platform?.os==="windows"){
      const location=source.installerDirectory;
      const confirmedAbsent=Boolean(source.appIdentifier)&&installedSourceIsCurrent(source)&&installedVersions[source.id]===null&&!installedCheckErrors.includes(source.id)&&!checkingInstalledIds.includes(source.id);
      let reason="";
      if(confirmedAbsent){
        let capability:{kind:string;properties:string[];reason?:string}|undefined;
        try{capability=await invoke<{kind:string;properties:string[];reason?:string}>("inspect_installer_location",{path,sha256});}
        catch(error){reason=messageOf(error);}
        if(capability?.properties.length===1){
          const property=capability.properties[0];
          if(!await requestConfirm(t("installerLocation.confirm",{kind:capability.kind.toUpperCase(),property,location}),{title:t("installerLocation.title"),actionLabel:t("actions.install")}))throw new Error(t("download.cancelled"));
          await validateDownloadMutation(source,historical);
          await invoke("open_installer_with_location",{path,sha256,...binding,property,location});
          return;
        }
        reason=reason||capability?.reason||"";
      }
      if(!await requestConfirm(reason?t("installerLocation.launchFailed",{location,detail:reason}):t("installerLocation.fallback",{location}),{title:t("installerLocation.title"),actionLabel:t("installerLocation.interactive")}))throw new Error(t("download.cancelled"));
    }
    await validateDownloadMutation(source,historical);
    await invoke("open_cached_installer",{path,sha256,...binding});
  }
  async function recordOperation(source:TrackedSource,kind:OperationKind,outcome:OperationOutcome,from?:string|null,to?:string|null,error?:unknown) {
    try { const entry=historyEntry(source,kind,outcome,from,to,error);await updateSettings(current=>({...current,operationHistory:appendHistory(normalizeHistory(current.operationHistory),entry)})); }
    catch(error){showSnackbar(t("operations.historyError"),6000,"error");}
  }
  async function beginOperationAttempt(source:TrackedSource,kind:OperationKind,from?:string|null,to?:string|null,automaticFrom?:string):Promise<string>{
    const entry=historyEntry(source,kind,"reconciliation-required",from,to);
    await updateSettings(current=>{
      const row=current.sources.find(item=>item.id===source.id);
      if(!row||executionBinding(row)!==executionBinding(source))throw Error(t("operations.notCompleted"));
      if(automaticFrom&&(kind!=="update"||from!==automaticFrom||!sameReleaseAsset(row,source)||!automaticCandidate(current.plugins.automaticUpdates,row,automaticFrom,platform?.os)))throw Error(t("operations.notCompleted"));
      const plugins=automaticFrom?{...current.plugins,automaticUpdates:beginAutomaticAttempt(current.plugins.automaticUpdates,row,entry.id,automaticFrom)}:current.plugins;
      return {...current,plugins,operationHistory:appendHistory(normalizeHistory(current.operationHistory),entry)};
    });
    return entry.id;
  }
  async function finalizeOperationAttempt(attemptId:string|undefined,source:TrackedSource,kind:OperationKind,outcome:OperationOutcome,from?:string|null,to?:string|null,error?:unknown){
    if(!attemptId){await recordOperation(source,kind,outcome,from,to,error);return;}
    try{
      const entry=historyEntry(source,kind,outcome,from,to,error);
      await updateSettings(current=>{
        const history=finishHistoryAttempt(normalizeHistory(current.operationHistory),attemptId,entry);
        const automaticUpdates=finishAutomaticAttempt(current.plugins.automaticUpdates,source,attemptId,from,outcome==="completed");
        return {...current,operationHistory:history,plugins:{...current.plugins,automaticUpdates}};
      });
    }catch{showSnackbar(t("operations.historyError"),6000,"error");}
  }
  function beginDownloadMutation(source:TrackedSource,kind:OperationKind,from?:string|null,automaticFrom?:string):Promise<string>{
    return beginOperationAttempt(source,kind,from,source.portableDirectory?source.version:source.normalizedVersion??source.version,automaticFrom);
  }
  async function verifyManagedInstallOutcome(source:TrackedSource):Promise<boolean>{
    const began=Date.now();
    // Query the managed installation after the worker returned, rather than
    // reporting completion solely from its response or an old observation.
    await checkInstalled(source,true);
    return installedSourceIsCurrent(source)&&managedReadbackMatches(portableStates[source.id],installedVersions[source.id],source.version)&&
      !installedCheckErrors.includes(source.id)&&(installedObservedAt[source.id]??0)>=began;
  }
  async function recordDownloadOutcome(source:TrackedSource,kind:OperationKind,from:string|null|undefined,result:DownloadResult,attemptId?:string) {
    const outcome:OperationOutcome=result.reconciliationRequired?"reconciliation-required":result.ok ? source.trackingOnly||kind==="self-update"?"downloaded":source.portableDirectory?"completed":"installer-opened":historyError(result.error)==="cancelled"?"cancelled":"failed";
    if(result.ok && !result.reconciliationRequired && source.portableDirectory && kind!=="self-update" && installedSourceIsCurrent(source)){
      sources=sources.map(item=>item.id===source.id&&executionBinding(item)===executionBinding(source)?{...item,installedNormalization:source.normalizedVersion&&source.versionExtractionPattern?{tag:source.version,version:source.normalizedVersion,pattern:source.versionExtractionPattern,source:source.versionExtractionSource??"tag"}:undefined}:item);
    }
    await finalizeOperationAttempt(attemptId,source,kind,outcome,from,source.portableDirectory?source.version:source.normalizedVersion??source.version,result.error);
  }
  async function reconcileDetected(source:TrackedSource,detected:string) {
    const reference=historySource(source);
    if(!reference||!installedSourceIsCurrent(source))return;
    const before=normalizeHistory(getSettings().operationHistory);
    if(reconcileHistory(before,source.id,detected,reference,Boolean(source.packageIdentity||source.portableDirectory),directInstallationBinding(source))===before)return;
    try{await updateSettings(current=>{
      const row=current.sources.find(item=>item.id===source.id);
      if(!row||executionBinding(row)!==executionBinding(source)||!installedSourceIsCurrent(source))return current;
      return {...current,operationHistory:reconcileHistory(normalizeHistory(current.operationHistory),source.id,detected,reference,Boolean(source.packageIdentity||source.portableDirectory),directInstallationBinding(source))};
    });}
    catch{showSnackbar(t("operations.historyError"),6000,"error");}
  }
  async function verifyDownloadArtifact(source:TrackedSource,path:string,digest:string,historical:boolean):Promise<void>{
      const policy=signaturePolicy(source);
      const report=await invoke<SignatureReport>("verify_cached_release_signature",{path,url:source.assetUrl,fileName:source.assetName,sourceId:source.id,sourceUrl:source.url,reviewedVersion:source.version,expectedSha256:source.sha256??null,sha256:digest});
      if(policy!==signaturePolicy(source))throw Error(t("operations.notCompleted"));
      const current=sources.find(item=>item.id===source.id);
      if(!current||pageDisposed||installedSignature(current)!==installedSignature(source)||releaseSignature(current)!==releaseSignature(source)||(!historical&&!sameReleaseAsset(current,source)))throw new Error("Release or installation changed during verification. Review it again.");
      if(!historical)signatureReports[source.id]={source:{...source},path,digest,report,policy};
      if(report.status==="invalid"||report.method==="openpgp-pinned"&&report.status!=="trusted")throw new Error(report.detail);
      }
  const downloadManager = createDownloadManager({
    installedVersion:operationVersion,
    beginMutation:beginDownloadMutation,
    verifyManagedOutcome:verifyManagedInstallOutcome,
    onOutcome:recordDownloadOutcome,
    portableRetention: () => getSettings().portableRollbackRetention ?? 1,
    portableRetentionBudget:()=>getSettings().portableRollbackBudgetGiB??16,
    invoke,
    openPath: openInstaller,
    verifyArtifact:verifyDownloadArtifact,
    validateBeforeMutation:validateDownloadMutation,
    confirmManualClose:(source,reason)=>requestConfirm(t("download.manualClose",{app:appNameFor(source),reason}),{title:t("download.manualCloseTitle"),actionLabel:t("download.manualCloseAction")}),
    onStatusChange:(id,status)=>{if(!pageDisposed&&downloading===id)downloadStatus=status;},
    onProgress: (progress) => {
      if(pageDisposed||downloading!==progress.downloadId)return;
      downloadProgress = {
        downloadId: progress.downloadId,
        phase: progress.phase as DownloadProgressEvent["phase"],
        received: progress.received,
        total: progress.total ?? null,
      };
    },
    saveResumeSession: (source, session) => saveResumeSession(source, session as ResumeSession),
    deleteResumeSession:revokeResumeSession,
  });
  let installedVersions = $state<Record<string, string | null | undefined>>({});
  let nativeInstalledComplete=$state<Record<string,boolean>>({});
  let nativeUpdatesComplete=$state<Record<string,boolean>>({});

  const eligibleUpdateCount = $derived(getEligibleUpdates(sources.filter(batchUpdateCandidate), installedVersions).length);
  let installedCheckErrors = $state<string[]>([]);
  let installedVersionEditorOpenFor = $state<string | null>(null);
  let installedVersionDraft = $state("");
  const resumeSessions = $derived(parseResumeSessions(JSON.stringify(getSettings().plugins.resumeSessions??{})));
  let resumeLaunching = $state(false);
  let launchingApp = $state<string | null>(null);
  let scheduledCheckRunning = $state(false);
  let weeklyRunning=$state<string|null>(null);
  let weeklyCancelled=false;
  let jobTime=$state("23:00"),jobWeekday=$state(1),jobMissed=$state<"skip"|"within-day">("skip"),jobInstall=$state(false),jobEnabled=$state(true);
  let jobEditorSource=$state("");
  let jobSaving=$state(false);
  let jobReview="";
  let jobClock=$state(Date.now());
  function weeklyJob(source:TrackedSource):WeeklyJob|undefined{return normalizeJobs(getSettings().plugins.automationJobs).find(j=>j.sourceId===source.id&&j.url===source.url);}
  function hasScheduledInstall(source:TrackedSource):boolean{const job=weeklyJob(source);return job?.enabled===true&&job.install===true;}
  function openJobEditor(source:TrackedSource){
    if(jobSaving)return;
    const job=weeklyJob(source);
    jobReview=JSON.stringify(job??null);
    jobEditorSource=source.id;jobWeekday=job?.weekday??1;jobTime=[job?.hour??23,job?.minute??0].map(n=>String(n).padStart(2,"0")).join(":");
    jobMissed=job?.missed??"skip";jobInstall=job?.install??false;jobEnabled=job?.enabled??true;
  }
  async function saveWeeklyJob(source:TrackedSource){
    if(jobSaving||jobEditorSource!==source.id||weeklyRunning||scheduledCheckRunning||anyOperationInFlight()||!/^\d{2}:\d{2}$/.test(jobTime))return;
    const [hour,minute]=jobTime.split(":").map(Number);
    const draft={enabled:jobEnabled,weekday:jobWeekday,hour,minute,missed:jobMissed,install:jobInstall};
    const reviewed=jobReview;
    jobSaving=true;
    try{
      await updateSettings(current=>{
        const item=current.sources.find(item=>item.id===source.id&&item.url===source.url);
        if(!item)throw Error(t("operations.notCompleted"));
        if(JSON.stringify(normalizeJobs(current.plugins.automationJobs).find(j=>j.sourceId===source.id&&j.url===source.url)??null)!==reviewed)throw Error(t("operations.notCompleted"));
        if(draft.install&&!automaticConsent(current.plugins.automaticUpdates,item))throw Error(t("jobs.needsConsent"));
        return {...current,plugins:{...current.plugins,automationJobs:editJob(current.plugins.automationJobs,item,draft,Date.now(),crypto.randomUUID())}};
      });
      if(jobEditorSource===source.id)jobEditorSource="";jobClock=Date.now();
    }catch(error){showSnackbar(messageOf(error),6000,"error");}finally{jobSaving=false;}
  }
  async function removeWeeklyJob(id:string){
    if(weeklyRunning||scheduledCheckRunning||anyOperationInFlight())return;
    if(!await requestConfirm(t("jobs.deleteConfirm")))return;
    try{await updateSettings(current=>({...current,plugins:{...current.plugins,automationJobs:deleteJob(current.plugins.automationJobs,id)}}));}
    catch(error){showSnackbar(messageOf(error),6000,"error");}
  }
  async function runWeeklyJob(id:string,manual=false){
    if(!ready||pageDisposed||weeklyRunning||scheduledCheckRunning||batchBusy||anyOperationInFlight()||checking.length||checkingInstalledIds.length||removeConfirmResolver)return;
    const runId=crypto.randomUUID(),release=acquireJobExecution(runId);
    if(!release)return;
    weeklyRunning=id;weeklyCancelled=false;
    const claimHolder:{job?:WeeklyJob}={};
    let outcome:Exclude<JobOutcome,"running">="interrupted";
    try{
      const rawJobs=JSON.parse(JSON.stringify(getSettings().plugins.automationJobs??[]));
      const claim=await invoke<{jobs:WeeklyJob[];job:WeeklyJob|null}>("plan_weekly_job",{raw:rawJobs,id,runId,now:Date.now(),manual});
      await updateSettings(current=>{
        if(JSON.stringify(current.plugins.automationJobs??[])!==JSON.stringify(rawJobs))throw Error("Weekly schedule changed; retry.");
        const planned=claim.job;
        if(!planned)return current;
        if(!current.sources.some(s=>s.id===planned.sourceId&&s.url===planned.url))return current;
        claimHolder.job=planned;
        return {...current,plugins:{...current.plugins,automationJobs:claim.jobs}};
      });
      const job=claimHolder.job;
      if(!job)return;
      const source=sources.find(s=>s.id===job.sourceId&&s.url===job.url);
      if(!source||pageDisposed||weeklyCancelled){outcome="cancelled";return;}
      outcome=await runUpdateCheck({notify:false,ids:[source.id],allowAutomatic:job.install,jobId:job.id,cancelled:()=>weeklyCancelled});
    }catch(error){showSnackbar(messageOf(error),6000,"error");}
    finally{
      try{if(claimHolder.job)await updateSettings(current=>({...current,plugins:{...current.plugins,automationJobs:finishJob(current.plugins.automationJobs,id,runId,outcome)}}));}
      catch(error){showSnackbar(messageOf(error),6000,"error");}
      finally{release();weeklyRunning=null;jobClock=Date.now();}
    }
  }
  async function schedulerTick(){
    if(guiShutdown.pending()||!ready||pageDisposed||schedulerTickActive||workspaceBusy()||guiShutdown.blocker())return;
    schedulerTickActive=true;
    try{
    reconcileWorkspace();
    jobClock=Date.now();
    const raw=getSettings().plugins.automationJobs;
    let jobs:WeeklyJob[];
    try{jobs=recoverJobClaims(raw);}catch{return;}
    if(jobs.some(job=>job.lastRun?.outcome==="interrupted")&&JSON.stringify(jobs)!==JSON.stringify(raw)){
      try{await updateSettings(current=>({...current,plugins:{...current.plugins,automationJobs:recoverJobClaims(current.plugins.automationJobs)}}));}
      catch(error){showSnackbar(messageOf(error),6000,"error");return;}
    }
    if(guiShutdown.pending()||workspaceBusy()||guiShutdown.blocker())return;
    reconcileWorkspace();
    const due=nextDueJob(jobs.filter(job=>sources.some(source=>source.id===job.sourceId&&source.url===job.url)),jobClock);
    if(due)await runWeeklyJob(due.id);
    else if(dueSources().length)await runUpdateCheck({notify:false});
    }finally{schedulerTickActive=false;}
  }
  let schedulerTickActive=$state(false);
  let prefetching = $state(false);
  function automaticPreference(source:TrackedSource){return automaticConsent(getSettings().plugins.automaticUpdates,source);}
  async function changeAutomaticConsent(source:TrackedSource,enabled:boolean,allowUnsigned=false){
    if(anyOperationInFlight()||scheduledCheckRunning||weeklyRunning||!installedSourceIsCurrent(source))return;
    const binding=executionBinding(source);
    const reviewToken=enabled?automaticReviewToken(getSettings().plugins.automaticUpdates,source.id):undefined;
    const interrupted=reviewToken!==undefined;
    let reviewedInstalled:string|undefined;
    let reviewedAt:number|undefined;
    if(interrupted){
      const began=Date.now();
      await checkInstalled(source,true);
      const detected=installedVersions[source.id];
      if(typeof detected!=="string"||!installedSourceIsCurrent(source)||installedCheckErrors.includes(source.id)||(installedObservedAt[source.id]??0)<began||!managedReadbackMatches(portableStates[source.id],detected,detected)){
        showSnackbar(t("automatic.reviewUnavailable"),6000,"error");return;
      }
      reviewedInstalled=detected;
      reviewedAt=installedObservedAt[source.id];
    }
    const confirmation=interrupted?t("automatic.reviewConfirm",{version:reviewedInstalled??""}):t(allowUnsigned?"automatic.unsignedConfirm":"automatic.confirm");
    if(enabled&&!await requestConfirm(confirmation,{title:t("automatic.title"),actionLabel:t("automation.enabled")}))return;
    if(anyOperationInFlight()||scheduledCheckRunning||weeklyRunning||!installedSourceIsCurrent(source))return;
    try{
      await updateSettings(current=>{
        const item=current.sources.find(item=>item.id===source.id);
        if(!item||executionBinding(item)!==binding||releaseSignature(item)!==releaseSignature(source))throw Error(t("operations.notCompleted"));
        if(enabled&&(automaticReviewToken(current.plugins.automaticUpdates,item.id)!==reviewToken||
          interrupted&&(!reviewedInstalled||reviewedAt===undefined||installedObservedAt[item.id]!==reviewedAt||Date.now()<reviewedAt||Date.now()-reviewedAt>300_000||installedCheckErrors.includes(item.id)||installedVersions[item.id]!==reviewedInstalled||!managedReadbackMatches(portableStates[item.id],reviewedInstalled,reviewedInstalled))))throw Error(t("automatic.reviewUnavailable"));
        return {...current,plugins:{...current.plugins,automaticUpdates:setAutomaticConsent(current.plugins.automaticUpdates,item,enabled,interrupted?false:allowUnsigned)}};
      });
    }catch(error){showSnackbar(messageOf(error),6000,"error");}
  }
  async function changeAutomaticPolicy(source:TrackedSource,patch:AutomationOverride){
    if(anyOperationInFlight()||scheduledCheckRunning||weeklyRunning||!installedSourceIsCurrent(source))throw Error(t("operations.notCompleted"));
    const binding=executionBinding(source);
    await updateSettings(current=>{
      const item=current.sources.find(item=>item.id===source.id);
      if(!item||executionBinding(item)!==binding||!item.portableDirectory||!lifecycleAllowed(item))throw Error(t("operations.notCompleted"));
      return {...current,plugins:{...current.plugins,automaticUpdates:patchAutomationPolicy(current.plugins.automaticUpdates,item.id,patch)}};
    });
  }
  function appPreference(id:string): AppUpdatePreference {
    const apps=getSetting("plugins.updateChecks.apps");
    if(apps!=null&&(typeof apps!=="object"||Array.isArray(apps)))return appUpdatePreference("invalid");
    return apps&&typeof apps==="object"&&Object.hasOwn(apps,id)?appUpdatePreference((apps as Record<string,unknown>)[id]):{};
  }
  async function saveAppPreference(id:string,patch:AppUpdatePreference) {
    try{await updateSettings(current=>{
      if(!current.sources.some(source=>source.id===id))return current;
      return {...current,plugins:{...current.plugins,updateChecks:patchAppUpdatePreference(current.plugins.updateChecks,id,patch)}};
    });}catch(error){showSnackbar(messageOf(error),6000,"error");}
  }
  // Only a positively observed running application earns an extra discovery retry.
  // Unknown process/signature/consent errors stay on the ordinary check cadence.
  const deferredAutomatic=new Map<string,{binding:string;offer:string;at:number}>();
  function automaticOffer(source:TrackedSource){return JSON.stringify([source.version,source.releaseTag,source.assetUrl,source.assetName,source.sha256]);}
  function dueSources(): TrackedSource[] {
    const global=normalizeUpdateCheckInterval(getSetting("plugins.updateChecks.interval"));
    const attempts=getSetting("plugins.updateChecks.attempts") as Record<string,number> | undefined;
    const now=Date.now(),automatic=getSettings().plugins.automaticUpdates;
    const ids=new Set(sources.map(source=>source.id));
    for(const id of deferredAutomatic.keys())if(!ids.has(id))deferredAutomatic.delete(id);
    return sources.filter(source=>{
      if(source.packageIdentity&&!managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager)||isIgnored(source))return false;
      const pref=appPreference(source.id),last=attempts?.[source.id];
      const deferred=deferredAutomatic.get(source.id);
      if(deferred&&(deferred.binding!==executionBinding(source)||deferred.offer!==automaticOffer(source)))deferredAutomatic.delete(source.id);
      const retry=deferred&&deferred.binding===executionBinding(source)&&deferred.offer===automaticOffer(source)&&deferredRetryDue(deferred.at,last,now);
      return scheduledSourceDue(source,pref,global,last,now)||
        (pref.interval??global)!=="disabled"&&!hasScheduledInstall(source)&&!isSelfPortable(source)&&
        (windowRetryDue(automatic,source.id,last,now)||retry===true)&&automaticCandidate(automatic,source,installedVersions[source.id],platform?.os,now);
    });
  }
  async function checkInBatches(targets:TrackedSource[], action:(source:TrackedSource)=>Promise<void>) {
    await nativeInventoryBatch.withBatch(async()=>{
      for(let i=0;i<targets.length;i+=3){if(pageDisposed)break;await Promise.allSettled(targets.slice(i,i+3).map(action));}
    });
  }

  let showFilterSheet = $state(false);
  let filterName = $state(cachedLibraryView?.filterName??"");
  let filterAuthor = $state(cachedLibraryView?.filterAuthor??"");
  let filterAppId = $state(cachedLibraryView?.filterAppId??"");
  let filterUpdatedOnly = $state(cachedLibraryView?.filterUpdatedOnly??false);
  let filterNotInstalledOnly = $state(cachedLibraryView?.filterNotInstalledOnly??false);
  let filterSource = $state(cachedLibraryView?.filterSource??"");
  let filterCategory = $state(cachedLibraryView?.filterCategory??"");
  let filterSystemCategory = $state(cachedLibraryView?.filterSystemCategory??"");
  const localLibrary=$derived.by(()=>{try{return {entries:parseLocalInventory(getSetting("plugins.localInventory")).entries,error:""};}catch(error){return {entries:[] as LocalEntry[],error:messageOf(error)};}});
  let observationReviewTime=$state(Date.now());
  onMount(()=>{const refresh=()=>{if(!document.hidden)observationReviewTime=Date.now();};const timer=setInterval(refresh,30_000);window.addEventListener("focus",refresh);document.addEventListener("visibilitychange",refresh);return()=>{clearInterval(timer);window.removeEventListener("focus",refresh);document.removeEventListener("visibilitychange",refresh);};});
  const localReviews=$derived(reconcileInventory(localLibrary.entries,observationReviewTime).byId);
  const systemCategoryOptions = $derived(systemCategories(sources,localLibrary.entries,localReviews));
  let transientPrimaryView=$state<"all"|"ignored"|undefined>(undefined);
  let primaryViewRequest=0;
  const primaryView=$derived(transientPrimaryView??(getSetting("plugins.applicationView")==="ignored"?"ignored":"all"));
  let showViewsMenu = $state(false);
  let showSortMenu = $state(false);
  let filterIntelOnly = $state(cachedLibraryView?.filterIntelOnly??false);
  let filterDiscontinued = $state(cachedLibraryView?.filterDiscontinued??false);
  let filterCheckFailures = $state(cachedLibraryView?.filterCheckFailures??false);
  let filterFavorites = $state(cachedLibraryView?.filterFavorites??false);
  let filterRecent = $state(cachedLibraryView?.filterRecent??false);
  let favoriteIds = $state<Set<string>>(new Set());
  const sortBy=$derived(readLibrarySort(getSetting("plugins.sort")).sortBy);
  const sortDirection=$derived(readLibrarySort(getSetting("plugins.sort")).sortDirection);
  let selectionMode = $state(false);
  let selectedAppIds = $state<Set<string>>(new Set());
  let showActionsSheet = $state(false);
  let batchBusy=$state(false);
  let selectedGate:BatchGate|undefined;
  let selectedQueueActive=$state(false),selectedQueuePaused=$state(false),selectedQueueStopping=$state(false);
  let lastBatch=$state<BatchOperationSummary|null>(null);
  let batchNames=$state<Record<string,string>>({});
  const selectedControl=()=>selectedGate?{gate:selectedGate,cancelled:()=>t("updateAll.cancelled"),skipped:()=>t("updateAll.queueSkipped")}:undefined;
  async function runSelectedBatch(action:()=>Promise<void>,controlled=false):Promise<void>{
    if(batchBusy||weeklyRunning||anyOperationInFlight()||scheduledCheckRunning)return;
    showActionsSheet=false;
    batchBusy=true;
    batchNames=Object.fromEntries(sources.filter(row=>selectedAppIds.has(row.id)).map(row=>[row.id,row.repo]));lastBatch=null;
    selectedGate=controlled?new BatchGate():undefined;selectedQueueActive=controlled;selectedQueuePaused=false;selectedQueueStopping=false;
    try{await action();}
    catch(error){showSnackbar(messageOf(error),6000,"error");}
    finally{selectedGate?.cancel();selectedGate=undefined;selectedQueueActive=false;batchBusy=false;}
  }

  let removeConfirmOpen = $state(false);
  let removeConfirmTitle = $state(t("dialogs.confirm"));
  let removeConfirmMessage = $state("");
  let removeConfirmActionLabel = $state(t("actions.remove"));
  let removeConfirmResolver = $state<((value: boolean) => void) | null>(null);
  let removeConfirmDecision = false;

  function requestConfirm(message: string, options?: { title?: string; actionLabel?: string }): Promise<boolean> {
    if (pageDisposed || removeConfirmResolver) return Promise.resolve(false);
    showActionsSheet=false;
    removeConfirmDecision = false;
    removeConfirmTitle = options?.title ?? t("dialogs.confirm");
    removeConfirmMessage = message;
    removeConfirmActionLabel = options?.actionLabel ?? t("actions.remove");
    return new Promise<boolean>((resolve) => {
      removeConfirmResolver = resolve;
      removeConfirmOpen = true;
    });
  }

  function resolveConfirm(result: boolean): void {
    if (!removeConfirmResolver || !removeConfirmOpen) return;
    removeConfirmDecision = result;
    removeConfirmOpen = false;
  }

  // Do not wait forever for a transition event on a hidden/minimized
  // window. The resolver is bound to this exact closed dialog instance.
  $effect(()=>{
    const resolver=removeConfirmResolver;
    if(!resolver||removeConfirmOpen)return;
    const timer=setTimeout(()=>{if(removeConfirmResolver===resolver&&!removeConfirmOpen)finishConfirm();},1000);
    return()=>clearTimeout(timer);
  });

  function finishConfirm(force=false): void {
    if(!force&&removeConfirmOpen)return;
    const resolve = removeConfirmResolver;
    const decision = removeConfirmDecision;
    removeConfirmResolver = null;
    removeConfirmDecision = false;
    removeConfirmOpen = false;
    resolve?.(decision);
    notifyExternalReady();
  }

  let organization = $state<Organization>({categories:[],assignments:{},tags:{}});
  const appCategories = $derived(organization.assignments);
  let filterTag = $state(cachedLibraryView?.filterTag??"");
  let categoryDraft = $state("");
  let categoryEditing = $state("");
  let tagDraft = $state("");
  let tagDraftSource = $state("");
  let organizationBusy = $state(false);
  $effect(() => {
    const id = selectedSourceId ?? "";
    if (id !== tagDraftSource) { tagDraftSource = id; tagDraft = (organization.tags[id] ?? []).join(", "); }
  });
  async function saveOrganization(next: Organization) {
    if (catalogMutationInProgress || organizationBusy || !ready) throw new Error(t("operations.notCompleted"));
    organizationBusy = true;
    const expected=JSON.stringify(organization);
    try {
      await updateSettings(current=>{
        const ids=current.sources.map(source=>source.id);
        const actual=normalizeOrganization(current.plugins.libraryOrganization,ids);
        if(JSON.stringify(actual)!==expected)throw Error(t("operations.notCompleted"));
        return {...current,plugins:{...current.plugins,libraryOrganization:normalizeOrganization(next,ids)}};
      });
      organization=normalizeOrganization(getSetting("plugins.libraryOrganization"),getSettings().sources.map(source=>source.id));
      if(filterTag&&!matchesLabel(tagOptions(organization),filterTag))filterTag="";
      if(filterCategory&&!organization.categories.includes(filterCategory))filterCategory="";
    } finally { organizationBusy = false; }
  }
  async function editCategory(remove = false) {
    const old = categoryEditing || null;
    if (remove && (!old || !(await requestConfirm(t("organization.deleteConfirm",{name:old}))))) return;
    try {
      const previousFilter=filterCategory;
      const next = changeCategory(organization,old,remove ? null : categoryDraft);
      await saveOrganization(next);
      if (old!==null && previousFilter===old) filterCategory = remove ? "" : categoryDraft.trim();
      categoryDraft = ""; categoryEditing = "";
    } catch (error) { showSnackbar(messageOf(error),6000,"error"); }
  }
  async function classifyTrackedSources(ids:string[],patch:ClassificationPatch):Promise<void>{
    if(!ids.length||ids.length>100||anyOperationInFlight()||scheduledCheckRunning)throw Error(t("operations.notCompleted"));
    const selected=new Set(ids);
    const reviewed=sources.filter(row=>selected.has(row.id));
    if(reviewed.length!==selected.size)throw Error(t("operations.notCompleted"));
    const binding=new Map(reviewed.map(row=>[row.id,JSON.stringify([executionBinding(row),row.installationOrigin])]));
    if(!await requestConfirm(t("trackedAuthority.confirm",{count:ids.length}),{actionLabel:t("actions.save")}))return;
    await withCatalogMutation(async()=>{
      await updateSettings(current=>{
        if(reviewed.some(row=>!current.sources.some(item=>item.id===row.id&&JSON.stringify([executionBinding(item),item.installationOrigin])===binding.get(row.id))))throw Error(t("operations.notCompleted"));
        return {...current,sources:current.sources.map(row=>selected.has(row.id)?classifyTracked(row,patch):row)};
      });
      sources=getSettings().sources.slice();
      for(const row of reviewed){deleteResumeSession(row.id);cancelOrdinaryInstallWatch(row.id);}
    });
    showSnackbar(t("trackedAuthority.saved"));
  }
  function toggleCategory(id: string,name: string) {
    const current = organization.assignments[id] ?? [];
    try {
      void saveOrganization(setAppLabels(organization,id,current.includes(name) ? current.filter(item=>item!==name) : [...current,name],organization.tags[id] ?? [])).catch(error=>showSnackbar(messageOf(error),6000,"error"));
    } catch (error) { showSnackbar(messageOf(error),6000,"error"); }
  }
  function saveTags(id: string) {
    try {
      void saveOrganization(setAppLabels(organization,id,organization.assignments[id] ?? [],parseTagDraft(tagDraft))).catch(error=>showSnackbar(messageOf(error),6000,"error"));
    } catch (error) { showSnackbar(messageOf(error),6000,"error"); }
  }
  let appPinned = $state<Set<string>>(new Set());

  const visibleLocalObservations=$derived(filterLocalLibrary(localLibrary.entries,{
    search:filter,name:filterName,appId:filterAppId,systemCategory:filterSystemCategory,
    trackedOnly:primaryView!=="all"||!!(filterAuthor||filterSource||filterCategory||filterTag||filterUpdatedOnly||filterNotInstalledOnly||filterIntelOnly||filterDiscontinued||filterCheckFailures||filterFavorites||filterRecent),
    descending:sortBy==="name"&&sortDirection==="desc"
  },row=>localObservationGroups(row,localReviews.get(row.id))));
  async function openLocalInventory(){
    if(anyOperationInFlight()||updateAllInProgress||batchBusy||weeklyRunning)return;
    try{await persistSources(true);await goto("/inventory");}catch(error){showSnackbar(messageOf(error),6000,"error");}
  }
  const visibleSources = $derived.by(()=>{
    const updateKeys=new Map<string,boolean>();
    const updateKey=(source:TrackedSource)=>{if(!updateKeys.has(source.id))updateKeys.set(source.id,hasUpdate(source));return updateKeys.get(source.id)!;};
    return sources
      .filter((source) => {
        if (filter.trim() && !source.repo.toLowerCase().includes(filter.trim().toLowerCase())) {
          return false;
        }
        if (filterName && !appNameFor(source).toLowerCase().includes(filterName.trim().toLowerCase())) {
          return false;
        }
        const author = source.repo.split("/").slice(0, -1).join("/");
        if (filterAuthor && !author.toLowerCase().includes(filterAuthor.toLowerCase())) {
          return false;
        }
        if (filterAppId && !(source.packageIdentity?.id ?? source.appIdentifier ?? "").toLowerCase().includes(filterAppId.trim().toLowerCase())) {
          return false;
        }
        if (filterUpdatedOnly && !updateKey(source)) {
          return false;
        }
        if (filterNotInstalledOnly && !confirmedAbsent({
          installed:installedVersions[source.id],
          bound:!!(source.packageIdentity||source.portableDirectory||source.appIdentifier),
          checking:checkingInstalledIds.includes(source.id),
          failed:installedCheckErrors.includes(source.id),
          manual:!source.packageIdentity&&!source.portableDirectory&&source.installedVersionSource==="manual"&&!!source.lastKnownInstalledVersion,
          complete:source.packageIdentity ? managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager)&&nativeInstalledComplete[source.id]===true : source.portableDirectory ? managedObservationComplete(portableStates[source.id]) : true,
        })) {
          return false;
        }
        if (filterSource && (()=>{try{return new URL(source.url).hostname!==filterSource;}catch{return true;}})()) {
          return false;
        }
        if (filterSystemCategory && !configuredGroups(source).includes(filterSystemCategory)) return false;
        if (filterCategory && (!appCategories[source.id] || !appCategories[source.id].includes(filterCategory))) {
          return false;
        }
        if (filterTag && !matchesLabel(organization.tags[source.id] ?? [],filterTag)) return false;
        const ignored = isIgnored(source,new Date(observationReviewTime));
        if (primaryView === "ignored" && !ignored) return false;
        if (filterIntelOnly && !isIntelOnlySource(source)) return false;
        if (filterDiscontinued && !isDiscontinuedSource(source)) return false;
        if (filterCheckFailures && !hasCheckFailure(source)) return false;
        if (filterFavorites && !favoriteIds.has(source.id)) return false;
        if (filterRecent && !isRecentSource(source, { now: new Date(observationReviewTime) })) return false;
        return true;
      })
      .sort((a, b) => {
        const aPinned = appPinned.has(a.id);
        const bPinned = appPinned.has(b.id);
        if (aPinned && !bPinned) return -1;
        if (!aPinned && bPinned) return 1;

        if (sortBy === "favorites" && isFavorite(a.id) !== isFavorite(b.id)) return (isFavorite(a.id) ? -1 : 1) * (sortDirection === "asc" ? 1 : -1);
        if (sortBy === "provider") {
          const provider = (source:TrackedSource) => {try{return new URL(source.url).hostname;}catch{return "";}};
          const order = provider(a).localeCompare(provider(b));
          if (order) return sortDirection === "asc" ? order : -order;
        }
        if (sortBy === "updateStatus") {
          const aHasUpdate=updateKey(a),bHasUpdate=updateKey(b);
          if (aHasUpdate && !bHasUpdate) return sortDirection === "asc" ? -1 : 1;
          if (!aHasUpdate && bHasUpdate) return sortDirection === "asc" ? 1 : -1;
        }

        if (sortBy === "lastUpdated") {
          const aDate=releaseTimestamp(a.releaseDate),bDate=releaseTimestamp(b.releaseDate);
          if((aDate!==undefined)!==(bDate!==undefined))return aDate!==undefined?-1:1;
          if(aDate!==undefined&&bDate!==undefined&&aDate!==bDate)return sortDirection==="asc"?aDate-bDate:bDate-aDate;
        }

        if (sortBy === "name") {
          const aName = a.repo.split("/").at(-1) ?? a.repo;
          const bName = b.repo.split("/").at(-1) ?? b.repo;
          return sortDirection === "asc" ? aName.localeCompare(bName) : bName.localeCompare(aName);
        }

        if (sortBy === "author") {
          const aAuthor = a.repo.split("/").slice(0, -1).join("/");
          const bAuthor = b.repo.split("/").slice(0, -1).join("/");
          if (aAuthor !== bAuthor) return sortDirection === "asc" ? aAuthor.localeCompare(bAuthor) : bAuthor.localeCompare(aAuthor);
        }

        return a.repo.localeCompare(b.repo);
      });
  });
  function workspaceBusy(allowDraft=false){
    return !ready||navigationBlocked()||scheduledCheckRunning||organizationBusy||nativeRecoveryBusy||checking.length>0||checkingInstalledIds.length>0||!!removeConfirmResolver||sourceSavePending>0||(!allowDraft&&editorDirty());
  }
  function reconcileWorkspace(){
    if(!isSettingsFileValid()||workspaceBusy())return;
    const saved=getSettings().sources;
    if(!catalogSnapshotMatches(committedSources,saved)){
      const rebased=rebaseCatalogWorkspace(committedSources,sources,saved);
      const invalidated=new Set(rebased.invalidated);
      for(const id of invalidated){
        delete installedVersions[id];delete installedObservedAt[id];delete portableStates[id];
        delete nativeInstalledComplete[id];delete nativeUpdatesComplete[id];
        delete signatureReports[id];delete installedSignatureReports[id];
        libraryObservations.invalidate(id);
        const manager=sources.find(row=>row.id===id)?.packageIdentity?.manager;
        if(manager)nativeInventoryBatch.invalidate(manager);
      }
      installedCheckErrors=installedCheckErrors.filter(id=>!invalidated.has(id));
      committedSources=rebased.baseline;sources=rebased.rows;
      libraryObservations.retain(new Set(sources.map(row=>row.id)));
      if(editingSourceId&&invalidated.has(editingSourceId))clearEditor();
      if(selectedSourceId&&invalidated.has(selectedSourceId)){inventoryReview=null;historyRequest=null;}
      if(selectedSourceId&&!sources.some(row=>row.id===selectedSourceId))selectedSourceId=null;
      organization=normalizeOrganization(getSetting("plugins.libraryOrganization"),sources.map(row=>row.id));
      appPinned=new Set(normalizePreferenceIds(getSetting("plugins.pinned"),sources.map(row=>row.id)));
      favoriteIds=new Set(normalizePreferenceIds(getSetting("plugins.favorites"),sources.map(row=>row.id)));
      if(rebased.conflicts.length)showSnackbar(t("errors.couldNotSaveCatalog",{error:"Concurrent catalog change; conflicting local observations were discarded."}),6000,"error");
    }
  }
  // Other routes can restore/import the catalog without unmounting its owner.
  $effect(()=>{
    getSettings().sources;
    if(workspaceBusy()||!isSettingsFileValid())return;
    untrack(reconcileWorkspace);
  });
  let reviewLinkSeen="";
  $effect(()=>{
    const url=routePage.url;
    if(!visible){reviewLinkSeen="";return;}
    if(workspaceBusy()||!isSettingsFileValid())return;
    const reviewApp=url.searchParams.get("reviewApp"),reviewObservation=url.searchParams.get("reviewObservation");
    if(!reviewApp){reviewLinkSeen="";return;}
    const key=JSON.stringify([reviewApp,reviewObservation]);
    if(reviewLinkSeen===key)return;
    reviewLinkSeen=key;
    untrack(()=>{
      reconcileWorkspace();
      const source=sources.find(item=>item.id===reviewApp);
      if(source){
        selectedSourceId=source.id;inventoryReview=null;
        if(reviewObservation){
          try{
            const observation=parseLocalInventory(getSetting("plugins.localInventory")).entries.find(item=>item.id===reviewObservation);
            if(!observation||!eligibleInventoryTarget(observation,source,platform?.os))throw Error(t("installationLink.changed"));
            inventoryReview={sourceId:source.id,observation};
          }catch(error){showSnackbar(messageOf(error),6000,"error");}
        }
      }
      const next=new URL(url.href);next.searchParams.delete("reviewApp");next.searchParams.delete("reviewObservation");
      replaceState(next,routePage.state);
    });
  });
  // Refresh preference views on return, but never overwrite an in-flight filter edit.
  $effect(()=>{
    if(!visible||!ready)return;
    untrack(()=>{
      organization=normalizeOrganization(getSetting("plugins.libraryOrganization"),sources.map(row=>row.id));
      appPinned=new Set(normalizePreferenceIds(getSetting("plugins.pinned"),sources.map(row=>row.id)));
      favoriteIds=new Set(normalizePreferenceIds(getSetting("plugins.favorites"),sources.map(row=>row.id)));
    });
  });
  const selectedSource = $derived(sources.find((source) => source.id === selectedSourceId));
  let contentScroll=$state<HTMLElement>();
  const scrollState=createLibraryScrollState(cachedLibraryView?.scrollTop);
  const screen=$derived(libraryScreen(showAddSection,editingSourceId,selectedSourceId));
  let scrollGeneration=0,previousScrollArea:HTMLElement|undefined;
  $effect(()=>{const area=contentScroll,current=screen;if(!area){previousScrollArea=undefined;return;}const replaced=area!==previousScrollArea;previousScrollArea=area;const next=scrollState.change(current)??(replaced?scrollState.offset(current):undefined);if(next===undefined)return;const generation=++scrollGeneration;void tick().then(()=>{if(!pageDisposed&&generation===scrollGeneration&&screen===current&&contentScroll===area)area.scrollTop=next;});});

  function formatSha256(value: string): string {
    return value.toUpperCase().replace(/(..)/g, "$1:").replace(/:$/, "");
  }

  let translatedNotes = $state<Record<string, string>>({});
  let translatedNotesShown = $state<string | null>(null);
  let translationBusyKey = $state<string | null>(null);
  let translationAbort=$state.raw<AbortController|null>(null);
  let translationProgress = $state<string | null>(null);
  let translationError = $state<{ key: string; message: string } | null>(null);
  const releaseNotesTranslationEnabled = $derived(getSetting("plugins.releaseNotes.enabled")===true);
  const translationLanguage=$derived(String(getSetting("plugins.releaseNotes.language")||"en"));

  const translationKey = $derived(selectedSource ? JSON.stringify([selectedSource.id,selectedSource.releaseTag??selectedSource.version,selectedSource.releaseNotes??"",translationLanguage]) : "");
  const translationIsShown = $derived(releaseNotesTranslationEnabled && translatedNotesShown !== null && translatedNotesShown === translationKey);

  $effect(()=>{if(translationAbort&&(!visible||!releaseNotesTranslationEnabled||translationKey!==translationBusyKey))translationAbort.abort();});
  async function toggleLatestReleaseNotesTranslation(): Promise<void> {
    const source = selectedSource;
    const key = translationKey;
    if(translationBusyKey===key){translationAbort?.abort();return;}
    if (!source || !key || !releaseNotesTranslationEnabled || translationBusyKey!==null) return;
    if (translationIsShown) {
      translatedNotesShown = null;
      return;
    }
    if (translatedNotes[key]) {
      translatedNotesShown = key;
      return;
    }
    const notes = source.releaseNotes?.trim();
    if (!notes) return;
    const target = translationLanguage;
    if (target === "en") {
      translationError = { key, message: t("errors.nothingToTranslate") };
      return;
    }
    translationError = null;
    const controller=new AbortController();translationAbort=controller;
    translationBusyKey = key;
    translationProgress = t("snackbar.translating");
    try {
      const result = await translateReleaseNotes(notes, target, source.id, source.version ?? "", "en", (status) => {
        if(!controller.signal.aborted)translationProgress = status;
      },controller.signal);
      if(controller.signal.aborted)return;
      if (result.error) {
        translationError = { key, message: t("errors.translationFailed", { error: result.error }) };
        return;
      }
      translatedNotes = Object.fromEntries([...Object.entries(translatedNotes).filter(([id])=>id!==key),[key,result.translated]].slice(-8));
      if(translationKey===key&&releaseNotesTranslationEnabled)translatedNotesShown = key;
    } catch (e) {
      if(controller.signal.aborted)return;
      console.error("Translation failed:", e);
      translationError = { key, message: t("errors.translationFailedGeneric") };
    } finally {
      translationAbort=null;translationBusyKey = null;
      translationProgress = null;
    }
  }

  function renderReleaseMarkdown(notes: string): string {
    if(selectedSource?.privateProvider)return privateReleaseNotesHtml(notes);
    const html = marked.parse(notes, { async: false }) as string;
    const base=githubReleaseImageBase(selectedSource);
    const rewritten = base
      ? html.replace(/src=(["'])\.\/([^"']+)\1/g, (_match, quote, path) => `src=${quote}${base}${path}${quote}`)
      : html.replace(/<img\b[^>]*src=(["'])\.\/[^"']*\1[^>]*>/gi, "");
    return DOMPurify.sanitize(rewritten);
  }

  const renderedReleaseNotes = $derived.by(() => {
    if (translationIsShown && translatedNotes[translationKey]) {
      return renderReleaseMarkdown(translatedNotes[translationKey]);
    }
    const notes = selectedSource?.releaseNotes;
    if (!notes?.trim()) return "";
    return renderReleaseMarkdown(notes);
  });

  function releaseNoteLinkOpener(node: HTMLElement): { destroy(): void } {
    function handleClick(event: MouseEvent): void {
      const anchor = event.target instanceof Element ? event.target.closest("a") : null;
      if (!anchor) return;
      event.preventDefault();
      event.stopPropagation();
      const href = anchor.getAttribute("href") ?? "";
      if (/^https?:\/\//i.test(href)) {
        void openDetailLink(href);
      } else {
        showSnackbar(t("status.unsupportedReleaseLink"), 6000, "error");
      }
    }
    node.addEventListener("click", handleClick, true);
    return { destroy() { node.removeEventListener("click", handleClick, true); } };
  }
  const platformName = $derived(
    platform
      ? `${t(`os.${platform.os}`)} · ${platform.arch}`
      : t("status.detectingSystem"),
  );
  $effect(()=>{
    const batch=updateAllProgress;
    if(updateAllInProgress){
      const manager=activeUpdateAll,id=batch?.currentId??null;
      const progress=transferFor(id,batchTransfer),status=batchTransferStatus;
      const controls:CenterControl[]=[];
      const attempt=id?manager?.downloadManager.activeAttempt(id):undefined;
      const canTransfer=!!attempt?.transferring;
      if(canTransfer&&status==="downloading")controls.push("pause","cancel");
      if(canTransfer&&status==="paused")controls.push("resume","cancel");
      const canPause=!!batch&&Object.entries(batch.statuses??{}).some(([key,value])=>key!==id&&value==="pending");
      if(!updateAllCancelling&&manager){if(batch?.paused)controls.push("resume-queue");else if(canPause)controls.push("pause-queue");controls.push("cancel-queue");}
      publishCenter(centerOwner,{id,name:sources.find(s=>s.id===id)?.repo??"",progress,status,queue:batch?{done:batch.completed+batch.failed+batch.skipped+batch.cancelled,total:batch.total,paused:!!batch.paused}:undefined,controls,control:async action=>{
        if(pageDisposed||manager!==activeUpdateAll||!manager||updateAllCancelling)return;
        if(action==="pause-queue"){manager.pause();return;}if(action==="resume-queue"){manager.resume();return;}if(action==="cancel-queue"){cancelUpdateAll();return;}
        if(!id||updateAllProgress?.currentId!==id||!attempt||manager.downloadManager.activeAttempt(id)!==attempt)return;
        await manager.downloadManager[action](id);
      }});
    }else if(downloading){
      const id=downloading,source=sources.find(s=>s.id===id),status=downloadStatus,attempt=downloadManager.activeAttempt(id);
      const controls:CenterControl[]=attempt?.transferring&&status==="downloading"?["pause","cancel"]:attempt?.transferring&&status==="paused"?["resume","cancel"]:attempt?.transferring&&status==="control-unknown"?["pause","resume","cancel"]:[];
      publishCenter(centerOwner,{id,name:source?.repo??id,progress:downloadProgress,status,controls,control:async action=>{
        if(!source||pageDisposed||downloading!==id||downloadManager.activeAttempt(id)!==attempt||!(action==="pause"||action==="resume"||action==="cancel"))return;
        await requestDownloadControl(source,action);
      }});
    }else publishCenter(centerOwner,null);
  });
  onMount(()=>()=>clearCenter(centerOwner));
  const downloadPercent = $derived(transferPercent(downloadProgress));
  const batchPercent=$derived(transferPercent(transferFor(updateAllProgress?.currentId,batchTransfer)));
const downloadStatusLabel = $derived(
    downloadStatus==="control-unknown"?t("download.controlUnknown"):
    downloadStatus==="cancelling"?t("download.cancelling"):
    downloadStatus==="paused"?t("download.paused"):
    downloadProgress?.phase === "closing"
      ? t("detail.downloadStatusClosing")
      : downloadProgress?.phase === "verifying"
        ? t("detail.downloadStatusVerifying")
        : downloadProgress?.phase === "installing"
          ? t("portable.installing")
          : downloadProgress?.phase === "opening"
          ? t("detail.downloadStatusOpening")
          : downloadPercent !== null
            ? t("detail.downloadStatusDownloading")
            : t("detail.downloadStatusDownloadingIndefinite"),
  );
  const downloadDetailLabel = $derived.by(() => {
    if (!downloadProgress) return "";
    if (downloadProgress.phase === "verifying") {
      return t("detail.downloadDetailVerifying");
    }
    if (downloadProgress.phase === "installing") return t("portable.installingHint");
    if (downloadProgress.phase === "opening") {
      return t("detail.downloadDetailOpening");
    }
    if (downloadProgress.phase === "closing") {
      return t("detail.downloadDetailClosing");
    }
    const received = formatBytes(downloadProgress.received);
    return downloadProgress.total && downloadProgress.total > 0
      ? t("detail.downloadDetailProgress", { received, total: formatBytes(downloadProgress.total) })
      : t("detail.downloadDetailProgressUnknown", { received });
  });

  function formatRelativeTime(value?: string): string {
    if (!value) return t("status.neverChecked");
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return t("status.dateUnavailable");
    const now = Date.now();
    const diffMs = now - date.getTime();
    const diffSec = Math.floor(diffMs / 1000);
    if (diffSec < 60) return t("status.justNow");
    const diffMin = Math.floor(diffSec / 60);
    if (diffMin < 60) return t("status.minutesAgo", { minutes: diffMin });
    const diffHour = Math.floor(diffMin / 60);
    if (diffHour < 24) return t("status.hoursAgo", { hours: diffHour });
    const diffDay = Math.floor(diffHour / 24);
    return t("status.daysAgo", { days: diffDay });
  }

  const lastSyncAt = $derived(
    sources.reduce((latest, source) => {
      const time = source.checkedAt ? new Date(source.checkedAt).getTime() : 0;
      return time > latest ? time : latest;
    }, 0 as number),
  );

  const syncLabel = $derived.by(() => {
    if (checking.length > 0) return t("status.checkingApps", { count: checking.length });
    if (lastSyncAt) return t("status.lastChecked", { time: formatRelativeTime(new Date(lastSyncAt).toISOString()) });
    return t("status.neverChecked");
  });

  onMount(async () => {
    try {
      await loadUserPlugins();
    } catch (error) {
      showSnackbar(t("errors.couldNotLoadPlugins", { error: messageOf(error) }), 6000, "error");
    }
    try {
      await loadSettings();
      sources = [...getSettings().sources];
      committedSources=snapshotCatalog(getSettings().sources);
      await refreshNativeRecovery();
      organization = normalizeOrganization(getSetting("plugins.libraryOrganization"),sources.map(source=>source.id));
      applyReviewedLibraryFilters(reviewedLibraryFilters());
      if (!isSettingsFileValid()) showSnackbar(t("external.invalidCatalog"), 10000, "error");
      const savedPinned = getSetting("plugins.pinned");
      appPinned = new Set(normalizePreferenceIds(savedPinned,sources.map(source=>source.id)));
      const savedFavorites = getSetting("plugins.favorites");
      favoriteIds = new Set(normalizePreferenceIds(savedFavorites,sources.map(source=>source.id)));
      // Legacy localStorage records were not bound to a source route; never execute them.
      try{localStorage.removeItem("updainium.resume.v1");}catch{/* No legacy migration needed. */}
    } catch (error) {
      showSnackbar(t("errors.couldNotLoadCatalog", { error: messageOf(error) }), 6000, "error");
    }

    try {
      platform = await invoke<Platform>("get_platform");
      if (platform.os === "windows") {
        try { selfPortable = await invoke<SelfPortableInfo | null>("portable_self_info"); }
        catch (error) { showSnackbar(messageOf(error), 6000, "error"); }
      }
    } catch (error) {
      showSnackbar(t("errors.couldNotDetectSystem", { error: messageOf(error) }), 6000, "error");
    }
    if (pageDisposed) return;
    ready = true;
    void tick().then(()=>{
      if(pageDisposed)return;
      if(screen==="library"&&contentScroll)contentScroll.scrollTop=cachedLibraryView?.scrollTop??scrollState.libraryOffset();
      if(platform&&isSettingsFileValid())startupReadiness.mark("library");
    });
    if (platform && isSettingsFileValid()) {
      libraryObservations.retain(new Set(sources.map(source=>source.id)));
      const pending=sources.filter(source=>{
        if(source.packageIdentity)return false;
        // Pending direct installer evidence must always get a fresh observation.
        if(pendingInstaller(normalizeHistory(getSettings().operationHistory),source))return true;
        const entry=libraryObservations.get(source.id,installedSignature(source));
        if(!entry)return true;
        installedVersions[source.id]=entry.value.version;
        installedObservedAt[source.id]=entry.at;
        if(entry.value.portable)portableStates[source.id]=entry.value.portable as PortableState;
        return false;
      });
      await checkInBatches(pending,source=>checkInstalled(source));
      if(!pageDisposed)await persistSources();
    }
  });

  async function migrateToNative(source:TrackedSource,items:PackageIdentity[]):Promise<void>{
    if(!lifecycleAllowed(source)||items.length!==1||anyOperationInFlight()||checking.includes(source.id)||!isSettingsFileValid())throw new Error(t("nativeManagers.migrationBlocked"));
    const identity=packageIdentity(items[0]);
    if(!identity||!managerEnabled(getSettings().plugins.nativeManagers,identity.manager)||!source.appIdentifier||source.trackingOnly===true||source.installedVersionSource==="manual"||source.privateProvider!==undefined||source.portableDirectory||source.packageIdentity)throw new Error(t("nativeManagers.migrationBlocked"));
    const signature=migrationSourceSignature(source);
    const observe=async()=>{
      const [oldVersion,inventory]=await Promise.all([invoke<string|null>("get_installed_app_version",{identifier:source.appIdentifier,expectedScope:identity.scope,...(identity.manager==="dnf"?{expectedManager:"dnf"}:{})}),invoke<NativeQueryResult>("query_package_manager",{manager:identity.manager,request:{kind:"installed"}})]);
      return previewNativeMigration(source,identity,oldVersion,installedPackageVersion(inventory,identity),sources,inventory);
    };
    const preview=await observe();
    if(!await requestConfirm(t("nativeManagers.migrationConfirm",{from:preview.from,to:preview.to,version:preview.installed}),{actionLabel:t("nativeManagers.migrationTitle")}))return;
    if(pageDisposed||anyOperationInFlight()||checking.includes(source.id)||!installedSourceIsCurrent(source))throw new Error(t("nativeManagers.migrationBlocked"));
    await withCatalogMutation(async()=>{
      const verified=await observe();
      if(verified.installed!==preview.installed||verified.to!==preview.to||!installedSourceIsCurrent(source))throw new Error(t("nativeManagers.migrationBlocked"));
      await updateSettings(current=>{
      const original=current.sources.find(item=>item.id===source.id);
      if(!original||migrationSourceSignature(original)!==signature||!managerEnabled(current.plugins.nativeManagers,identity.manager)||current.sources.some(item=>item.id!==source.id&&item.packageIdentity&&packageIdentityKey(item.packageIdentity)===packageIdentityKey(identity)))throw new Error(t("nativeManagers.migrationBlocked"));
      const replacement={...verified.replacement,ignoredUntil:original.ignoredUntil,ignoreIndefinitely:original.ignoreIndefinitely};
      return {...current,sources:current.sources.map(item=>item.id===source.id?replacement:item)};
    });
      const replacement=getSettings().sources.find(item=>item.id===source.id);
      if(!replacement)throw new Error(t("nativeManagers.migrationBlocked"));
      sources=sources.map(item=>item.id===source.id?replacement:item);
      delete installedVersions[source.id];delete installedObservedAt[source.id];delete portableStates[source.id];cancelOrdinaryInstallWatch(source.id);deleteResumeSession(source.id);
    });
    await checkSource(source.id);
    showSnackbar(t("nativeManagers.migrationDone"));
  }

  async function importNativePackages(items:PackageIdentity[],options?:NativeOptions):Promise<void>{
    if(!ready||adding||anyOperationInFlight()||!isSettingsFileValid())throw new Error(t("external.invalidCatalog"));
    const existing=new Set(sources.flatMap(source=>source.packageIdentity?[packageIdentityKey(source.packageIdentity)]:[]));
    const additions:TrackedSource[]=[];
    const possible:string[]=[];
    for(const input of items){
      const identity=packageIdentity(input);
      if(!identity)throw new Error(t("nativeManagers.invalidIdentity"));
      if(!managerEnabled(getSettings().plugins.nativeManagers,identity.manager))throw new Error(t("nativeManagers.disabled"));
      const url=packageUrl(identity);
      const key=packageIdentityKey(identity);
      if(existing.has(key))continue;
      existing.add(key);
      possible.push(...packageDuplicateMatches([...sources,...additions],identity).map(match=>match.repo+" ("+t("nativeManagers.duplicate."+match.kind)+")"));
      if(options&&(!validNativeOptions(options,identity)||items.length!==1))throw Error(t("nativeManagers.invalidOptions"));
      additions.push({id:crypto.randomUUID(),repo:identity.manager+"/"+identity.id,url,packageIdentity:identity,...(options?{nativeOptions:options}:{}),version:"",assetName:"",assetUrl:"",checkedAt:"",error:"",addedAt:new Date().toISOString()});
    }
    if(!additions.length)return;
    if(sources.length+additions.length>1000)throw new Error(t("backup.tooManyApps",{max:1000}));
    if(!await requestConfirm(t("nativeManagers.confirmImport",{count:additions.length,duplicates:[...new Set(possible)].join(", ")||"—"}),{actionLabel:t("nativeManagers.importSelected",{count:additions.length})}))return;
    if(pageDisposed||anyOperationInFlight())return;
    let committed:TrackedSource[]=[];
    await withCatalogMutation(async()=>{
      await updateSettings(current=>{
      const urls=new Set(current.sources.flatMap(source=>source.packageIdentity?[packageIdentityKey(source.packageIdentity)]:[]));
      if(additions.some(source=>source.packageIdentity&&!managerEnabled(current.plugins.nativeManagers,source.packageIdentity.manager)))throw new Error(t("nativeManagers.disabled"));
      const next=additions.filter(source=>source.packageIdentity&&!urls.has(packageIdentityKey(source.packageIdentity)));
      committed=next;
      if(current.sources.length+next.length>1000)throw new Error(t("backup.tooManyApps",{max:1000}));
      return {...current,sources:[...current.sources,...next]};
    });
      sources=[...sources,...committed];
    });
    if(!committed.length)return;
    if(!editorDirty())clearEditor();
    showSnackbar(t("nativeManagers.imported"));
  }

  const nativeInventoryBatch=new NativeInventoryBatch<NativeQueryResult>();
  function queryNative(manager:string,kind:"installed"|"updates"):Promise<NativeQueryResult>{
    return nativeInventoryBatch.read(manager,kind,async()=>{
      if(!managerEnabled(getSettings().plugins.nativeManagers,manager))throw new Error(t("nativeManagers.disabled"));
      const result=await invoke<NativeQueryResult>("query_package_manager",{manager,request:{kind}});
      if(!managerEnabled(getSettings().plugins.nativeManagers,manager))throw new Error(t("nativeManagers.disabled"));
      return result;
    });
  }
  function observeNative(identity:PackageIdentity,kind:"installed"|"updates",active:()=>boolean,rpmRepository?:string){
    return observeNativePackage(identity,kind,{
      query:queryNative,
      exact:({manager,id,scope},updates)=>invoke<NativeQueryResult>("query_package_manager",{manager,request:{kind:"exact",id,scope,updates}}),
      active,rpmRepository,
      enabled:()=>managerEnabled(getSettings().plugins.nativeManagers,identity.manager),
    });
  }
  let nativeActionId=$state<string|null>(null);
  type NativePendingReview={token:string;processStatus?:"running"|"exited"|"unknown";supervised?:boolean;elapsedMs?:number|null;record:NativeCompletionRecord};
  let nativePending=$state<NativePendingReview|null>(null);
  let nativeRecoveryError=$state("");
  let nativeRecoveryBusy=$state(false),nativeRecoveryChecking=$state(false);
  let nativeRecoveryRead:Promise<void>|undefined;
  async function refreshNativeRecovery(force=false){
    if(nativeRecoveryRead){await nativeRecoveryRead;if(!force)return;}
    if(pageDisposed)return;
    if(nativeRecoveryRead)return nativeRecoveryRead;
    nativeRecoveryChecking=true;
    const work=(async()=>{
      try{const review=await invoke<NativePendingReview|null>("pending_package_action");if(!pageDisposed){nativePending=review;nativeRecoveryError="";}}
      catch(error){if(!pageDisposed)nativeRecoveryError=messageOf(error);}
    })();
    nativeRecoveryRead=work;
    try{await work;}finally{if(nativeRecoveryRead===work){nativeRecoveryRead=undefined;nativeRecoveryChecking=false;}}
  }
  onMount(()=>{
    const timer=setInterval(()=>{
      if(!pageDisposed&&!guiShutdown.pending()&&!nativeRecoveryBusy&&(nativeActionId!==null||nativePending?.supervised||nativePending?.processStatus==="running"))void refreshNativeRecovery();
    },2000);
    return ()=>clearInterval(timer);
  });
  async function commitVerifiedNativeHistory(review:NativePendingReview){
    if(!review.record.verifiedCompletion||review.supervised||review.processStatus!=="exited")throw Error(t("nativeManagers.completionChanged"));
    // The native guard verifies the same source, attempt, versions and revision
    // pair under the settings transaction. Never synthesize a fresh observation.
    const history=normalizeHistory(getSettings().operationHistory);
    const proposed=applyVerifiedNativeCompletion(history,review.record);
    if(JSON.stringify(proposed)!==JSON.stringify(history)){
      await updateSettings(current=>({...current,operationHistory:applyVerifiedNativeCompletion(normalizeHistory(current.operationHistory),review.record)}));
    }
    await invoke("finish_verified_package_action",{token:review.token});
  }
  async function acknowledgeNativeRecovery(){
    if(guiShutdown.pending()||nativeRecoveryBusy||nativeRecoveryChecking||anyOperationInFlight()||scheduledCheckRunning||weeklyRunning||batchBusy||updateAllInProgress||!nativePending||nativePending.supervised||nativePending.processStatus==="running")return;
    const review=nativePending;
    nativeRecoveryBusy=true;
    try{
      const verified=!!review.record.verifiedCompletion;
      if(!await requestConfirm(t(verified?"nativeManagers.completionConfirm":"nativeManagers.recoveryConfirm",{manager:review.record.identity.manager,package:review.record.identity.id}),{actionLabel:t(verified?"nativeManagers.completionCommit":"nativeManagers.recoveryAcknowledge")}))return;
      if(guiShutdown.pending()||anyOperationInFlight()||scheduledCheckRunning||weeklyRunning||batchBusy||updateAllInProgress)return;
      if(verified)await commitVerifiedNativeHistory(review);
      else await invoke("acknowledge_package_action",{token:review.token});
      nativeInventoryBatch.invalidate(review.record.identity.manager);
      for(const row of sources.filter(row=>row.packageIdentity?.manager===review.record.identity.manager)){
        nativeInstalledComplete[row.id]=false;nativeUpdatesComplete[row.id]=false;
      }
      showSnackbar(t(verified?"nativeManagers.completionCommitted":"nativeManagers.recoveryAcknowledged"),6000);
    }catch(error){showSnackbar(messageOf(error),6000,"error");}
    finally{await refreshNativeRecovery(true);nativeRecoveryBusy=false;}
  }
  async function changeNativeOptions(source:TrackedSource,options:NativeOptions){
    if(!source.packageIdentity||operationInFlight(source)||checking.includes(source.id)||checkingInstalledIds.includes(source.id))return;
    if(!validNativeOptions(options,source.packageIdentity)){showSnackbar(t("nativeManagers.invalidOptions"),6000,"error");return;}
    const changedRepository=source.nativeOptions?.rpmRepository!==options.rpmRepository;
    const nextOptions=JSON.parse(JSON.stringify(options)) as NativeOptions;
    const patch=(item:TrackedSource):TrackedSource=>({...item,nativeOptions:nextOptions,...(changedRepository?{releaseCheckSucceeded:false,version:"",lastKnownInstalledVersion:undefined,installedVersionSource:undefined}: {})});
    try{await withCatalogMutation(async()=>{
      await updateSettings(current=>{
        if(!current.sources.some(item=>item.id===source.id&&executionBinding(item)===executionBinding(source)))throw new Error(t("external.unknownApp"));
        return {...current,sources:current.sources.map(item=>item.id===source.id?patch(item):item)};
      });
      sources=sources.map(item=>item.id===source.id?patch(item):item);
      if(changedRepository){
        nativeInstalledComplete[source.id]=false;nativeUpdatesComplete[source.id]=false;
        installedVersions[source.id]=undefined;delete installedObservedAt[source.id];
        nativeInventoryBatch.invalidate(source.packageIdentity!.manager);
      }
    });
    if(changedRepository){const current=sources.find(item=>item.id===source.id);if(current)await checkNativeUpdates(current);}
    }
    catch(error){showSnackbar(messageOf(error),6000,"error");}
  }
  function nativeObservationState(source:TrackedSource):NativeObservationState{
    return {enabled:!!source.packageIdentity&&managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager),
      installed:installedVersions[source.id],installedComplete:nativeInstalledComplete[source.id]===true,updatesComplete:nativeUpdatesComplete[source.id]===true};
  }
  function canReviewNativeAction(source:TrackedSource):boolean{
    return !pageDisposed&&!guiShutdown.pending()&&isSettingsFileValid()&&!nativePending&&!nativeRecoveryError&&!nativeRecoveryBusy&&!anyOperationInFlight()&&!weeklyRunning&&!scheduledCheckRunning&&!checking.includes(source.id)&&!checkingInstalledIds.includes(source.id)&&installedSourceIsCurrent(source);
  }
  function nativeReviewMessage(plan:NativeActionReview):string{
    const {identity,kind,expectedInstalled:installed,target,options,expectedRevision,targetRevision}=plan;
    return t("nativeManagers.confirmAction",{manager:identity.manager,package:identity.id,source:identity.source,scope:identity.scope,variant:identity.variant??"—",operation:t("actions."+kind),version:target??(kind==="install"?options?.installVersion:installed)??"—"})+
      (expectedRevision? "\n"+(targetRevision?t("nativeManagers.revisionTransition",{from:expectedRevision,to:targetRevision}):t("nativeManagers.installedRevision",{revision:expectedRevision})):"")+
      (options&&identity.manager==="winget"?"\n"+t("nativeManagers.optionsReview",{architecture:options.architecture??"auto",mode:options.interactive?"interactive":"noninteractive"}):"")+
      (kind==="install"&&options?.installLocation?"\n"+t("nativeManagers.installLocation")+": "+options.installLocation:"")+
      (kind==="install"&&options?.channel?"\n"+t("nativeManagers.channel")+": "+options.channel:"")+
      (identity.manager==="msstore"?"\n"+t("nativeManagers.storeReview"):"")+
      (identity.manager==="chocolatey"&&kind==="install"?"\n"+t("nativeManagers.chocolateyInstallReview"):"")+
      (identity.manager==="dnf"&&kind==="install"?"\n"+t("nativeManagers.rpmInstallReview"):"")+
      (options?.rpmRepository?"\n"+t("nativeManagers.rpmRepository")+": "+options.rpmRepository:"");
  }
  type NativeActionOutcome="completed"|"cancelled"|"blocked"|"failed"|"reconciliation-required";
  async function performNativeAction(source:TrackedSource,kind:NativeActionKind,reviewed?:NativeActionReview):Promise<NativeActionOutcome>{
    if(!canReviewNativeAction(source))return "blocked";
    const plan=reviewNativeAction(source,nativeObservationState(source),kind);
    if(!plan||reviewed&&reviewed.key!==plan.key)return "blocked";
    if(!reviewed&&!await requestConfirm(nativeReviewMessage(plan),{actionLabel:t("actions."+kind)}))return "cancelled";
    const current=sources.find(item=>item.id===source.id);
    if(!current||!canReviewNativeAction(current)||reviewNativeAction(current,nativeObservationState(current),kind)?.key!==plan.key)return "blocked";
    const {identity,expectedInstalled:installed,target,options,expectedRevision,targetRevision}=plan;
    nativeActionId=current.id;
    let attemptId:string|undefined;
    const plannedTarget=kind==="update"?target:kind==="install"?options?.installVersion:undefined;
    try{
      await persistSources(true);
      const result=await operationCoordinator.run(current.id,kind,async()=>{
        attemptId=await beginOperationAttempt(current,kind,installed,plannedTarget);
        return invoke<{outcome:"completed"|"reconciliation-required";installedVersion:string|null;message:string;completionToken?:string|null}>("execute_package_action",{attemptId,request:{sourceId:current.id,identity,kind,expectedInstalled:installed,target,options,expectedRevision,targetRevision}});
      });
      if(result.outcome==="completed"){
        try{
          const review=await invoke<NativePendingReview|null>("pending_package_action");
          if(!review||!result.completionToken||review.token!==result.completionToken||review.record.attemptId!==attemptId)throw Error(t("nativeManagers.completionChanged"));
          await commitVerifiedNativeHistory(review);
        }catch(error){
          nativeInventoryBatch.invalidate(identity.manager);
          nativeInstalledComplete[current.id]=false;nativeUpdatesComplete[current.id]=false;
          showSnackbar(t("nativeManagers.completionPending",{error:messageOf(error)}),10000,"error");
          return "reconciliation-required";
        }
      }else await finalizeOperationAttempt(attemptId,current,kind,result.outcome,installed,plannedTarget,result.message);
      nativeInventoryBatch.invalidate(identity.manager);
      await checkNativeUpdates(current);
      showSnackbar(result.message,8000,result.outcome==="completed"?"info":"error");
      return result.outcome;
    }catch(error){
      nativeInstalledComplete[current.id]=false;
      nativeUpdatesComplete[current.id]=false;
      nativeInventoryBatch.invalidate(identity.manager);
      await finalizeOperationAttempt(attemptId,current,kind,attemptId?"reconciliation-required":"failed",installed,plannedTarget,error);
      setSourceError(current.id,messageOf(error));
      if(attemptId){await checkNativeUpdates(current);return "reconciliation-required";}
      return "failed";
    }finally{
      nativeActionId=null;
      await refreshNativeRecovery(true);
      await persistSources();
    }
  }

  function checkNativeUpdates(source:TrackedSource):Promise<void>{
    return runReleaseCheck(source,current=>checkNativeUpdatesImpl(source,current));
  }
  async function checkNativeUpdatesImpl(source:TrackedSource,isCurrent:()=>boolean):Promise<void>{
    const identity=source.packageIdentity;
    if(!identity)return;
    const id=source.id;
    nativeUpdatesComplete[id]=false;
    sources=sources.map(item=>item.id===id?{...item,releaseCheckSucceeded:false,nativeTargetRevision:undefined}:item);
    try{
      await checkInstalled(source);
      if(!isCurrent())return;
      if(!managerEnabled(getSettings().plugins.nativeManagers,identity.manager))throw new Error(t("nativeManagers.disabled"));
      const installed=installedVersions[id];
      if(installed===undefined)throw new Error(t("nativeManagers.unknownInstalled"));
      if(installed===null || !nativeUpdateManagers.has(identity.manager)){
        sources=sources.map(item=>item.id===id?{...item,version:"",releaseTag:undefined,releaseCheckSucceeded:installed===null&&nativeInstalledComplete[id]===true,checkedAt:new Date().toISOString(),error:""}:item);
        return;
      }
      const observation=await observeNative(identity,"updates",isCurrent,source.nativeOptions?.rpmRepository);
      if(!observation){
        if(isCurrent())sources=sources.map(item=>item.id===id?{...item,version:"",releaseTag:undefined,releaseCheckSucceeded:false}:item);
        return;
      }
      const {version,complete,revision}=observation;
      if(version===undefined)throw new Error(t("nativeManagers.incompleteUpdates"));
      const revisionManager=identity.manager==="flatpak"||identity.manager==="snap";
      const installedRevision=sources.find(item=>item.id===id)?.nativeInstalledRevision;
      const contradictoryRevision=revisionManager&&version!==null&&!!revision&&revision===installedRevision&&version!==installed;
      const verified=complete&&!contradictoryRevision&&(!revisionManager||version===null||!!revision&&!!installedRevision);
      nativeUpdatesComplete[id]=verified;
      sources=sources.map(item=>item.id===id?{...item,version:version??installed,nativeTargetRevision:revisionManager?revision:undefined,releaseTag:undefined,releaseCheckSucceeded:verified&&nativeInstalledComplete[id]===true,checkedAt:new Date().toISOString(),error:verified?"":t("nativeManagers.incompleteUpdates")}:item);
    }catch(error){
      if(isCurrent())sources=sources.map(item=>item.id===id?{...item,version:"",releaseTag:undefined,releaseCheckSucceeded:false,checkedAt:new Date().toISOString(),error:messageOf(error)}:item);
    }
  }

  async function startAdd(url = ""): Promise<void> {
    if(!await mayLeaveEditor())return;
    resetEditorRequests();
    initialIgnoreDays="";
    editingSourceId = null;
    sourceAppIdentifier = "";
    sourceInstallerDirectory = "";
    sourceTrackingOnly=false;
    sourceLinkRequired=false;
    sourcePortable = false;
    sourcePortableDirectory = "";
    sourcePortableExecutable = "";
    sourceLaunchArguments = "";
    sourceLaunchEnvironment = "";
    sourceExtension = "";
    sourceArchitecture = "auto";
    sourceAssetPattern = "";
    sourceAssetPatternMode = "regex";
    patternPreviewAssets = null;
    patternPreviewError = "";
    editUpdateChannel = "stable";
    releaseTagPattern = "";
    versionExtractionPattern = "";
    versionExtractionSource = "tag";
    policyPreview = "";
    editIgnoredUntil = "";
    editIgnoreIndefinitely = false;
    editIgnoreDays = "";
    sourceUrl = url;
    sourcePrivateProvider="";
    showAddSection = true;
    markEditorClean();
  }

  function showLibrary(query = "", updatesOnly = false): void {
    clearEditor();
    selectedSourceId = null;
    historyRequest=null;
    migrationReviewId=null;
    clearFilters(false); closeFilterSheet();
    filter = query;
    filterIntelOnly = false;
    filterDiscontinued = false;
    filterCheckFailures = false;
    filterFavorites = false;
    filterRecent = false;
    filterUpdatedOnly = updatesOnly;
    selectionMode = false;
    selectedAppIds = new Set();
  }

  async function applyExternalAction(action: ExternalAction): Promise<boolean> {
    if (!ready || pageDisposed || guiShutdown.pending() || removeConfirmOpen || removeConfirmResolver) return false;
    if(!visible&&!(action.kind==="refresh"&&action.fromTray&&!action.payload)&&!action.kind.startsWith("queue-"))return false;
    if(action.kind==="queue-review"&&updateAllInProgress){revealQueue();return true;}
    if(action.kind==="queue-pause"||action.kind==="queue-resume"||action.kind==="queue-cancel"||action.kind==="queue-skip"){
      const manager=activeUpdateAll,progress=updateAllProgress;
      if(!manager||!progress||updateAllCancelling){showSnackbar(t("updateAll.queueInactive"));return true;}
      const id=action.payload??"";
      const available=()=>manager===activeUpdateAll&&!updateAllCancelling&&!!updateAllProgress&&(
        action.kind==="queue-pause"?!updateAllProgress.paused:
        action.kind==="queue-resume"?!!updateAllProgress.paused:
        action.kind==="queue-skip"?updateAllProgress.statuses?.[id]==="pending"&&!updateAllProgress.skipRequested?.includes(id):
        Object.values(updateAllProgress.statuses??{}).some(status=>status==="pending"||status==="downloading")
      );
      if(!available()){showSnackbar(t("operations.notCompleted"));return true;}
      revealQueue();
      const label=action.kind==="queue-pause"?t("updateAll.queuePause"):action.kind==="queue-resume"?t("updateAll.queueResume"):action.kind==="queue-skip"?t("updateAll.queueSkip"):t("actions.cancel");
      const name=action.kind==="queue-skip"?(sources.find(row=>row.id===id)?.repo??id):t("updateAll.queueDetails");
      if(!await requestConfirm(t("updateAll.externalQueueConfirm",{action:label,name}),{title:t("updateAll.queueDetails"),actionLabel:label}))return true;
      if(!available()){showSnackbar(t("operations.notCompleted"));return true;}
      if(action.kind==="queue-pause")manager.pause();
      else if(action.kind==="queue-resume")manager.resume();
      else if(action.kind==="queue-skip")manager.skipPending(id);
      else cancelUpdateAll();
      return true;
    }
    if (adding || batchBusy || weeklyRunning || scheduledCheckRunning || anyOperationInFlight() || launchingApp) return false;
    if (action.kind === "open") return true;
    if(workspaceBusy(true)||(!visible&&guiShutdown.blocker()))return false;
    if (!isSettingsFileValid()) {
      showSnackbar(t("external.invalidCatalog"), 6000, "error");
      return true;
    }
    try {
      if(!await mayLeaveEditor())return true;
      if(showAddSection)clearEditor();
      reconcileWorkspace();
      const source = action.payload ? sources.find((item) => item.id === action.payload) : undefined;
      switch (action.kind) {
        case "add":
          if (action.payload) {
            const reference = resolveProvider(action.payload).reference;
            const existing = sources.find((item) => sameSourceUrl(item.url,reference.url));
            if (existing) { showLibrary(); selectedSourceId = existing.id; break; }
            await startAdd(reference.url);
          } else await startAdd();
          break;
        case "library": showLibrary(); break;
        case "queue-review": revealQueue();showSnackbar(t("updateAll.queueInactive"));break;
        case "migration-review":{
          if(!source?.appIdentifier||source.installedVersionSource==="manual"||source.privateProvider!==undefined||source.portableDirectory||source.packageIdentity||source.trackingOnly||!lifecycleAllowed(source))throw Error(t("nativeManagers.migrationBlocked"));
          showLibrary();selectedSourceId=source.id;migrationReviewId=source.id;
          await tick();
          if(migrationRoot){migrationRoot.open=true;migrationRoot.scrollIntoView({block:"start"});}
          break;
        }
        case "search": showLibrary(action.payload ?? ""); break;
        case "settings": await persistSources(); await goto("/settings"); break;
        case "refresh":
          if (action.payload && !source) throw Error(t("external.unknownApp"));
          if (source) { showLibrary(); selectedSourceId = source.id; await refreshSource(source); }
          else if(action.fromTray) { await runUpdateCheck({notify:true}); }
          else { showLibrary(); await refreshAll(); }
          break;
        case "review":
          if (action.payload && !source) throw Error(t("external.unknownApp"));
          showLibrary("", !source);
          if (source) selectedSourceId = source.id;
          else if (!sources.some(hasUpdate)) showSnackbar(t("external.noConfirmedUpdates"), 5000);
          break;
        case "version-policy":{
          const request=externalVersionPolicy(action.payload);
          const target=sources.find(item=>item.id===request.id);
          if(!target||operationInFlight(target)||checking.includes(target.id)||checkingInstalledIds.includes(target.id))throw Error(t("external.rejected"));
          const binding=executionBinding(target),policy=versionPolicySignature(target);
          showLibrary();selectedSourceId=target.id;
          const prompt=t("external.policyConfirm",{name:appNameFor(target),operation:t("external.policy."+request.operation),version:request.version??target.pinnedVersion??"—"});
          if(!await requestConfirm(prompt))break;
          await withCatalogMutation(async()=>{
            await updateSettings(current=>{
              const latest=current.sources.find(item=>item.id===request.id);
              if(!latest||executionBinding(latest)!==binding||versionPolicySignature(latest)!==policy)throw Error(t("operations.notCompleted"));
              return {...current,sources:current.sources.map(item=>item.id===request.id?applyExactVersionPolicy(item,request):item)};
            });
          });
          break;
        }
        case "release-history":
        case "release-review": {
          const requested=action.kind==="release-review"?externalReleaseReview(action.payload):{id:action.payload??"",tag:undefined};
          const target=sources.find(item=>item.id===requested.id);
          if(!target||target.packageIdentity||!platform||!lifecycleAllowed(target)||target.trackingOnly||isSelfPortable(target))throw Error(t("external.rejected"));
          showLibrary();selectedSourceId=target.id;
          historyRequest={id:target.id,tag:requested.tag,nonce:++historyNonce,binding:executionBinding(target)};
          break;
        }
        case "launch":
          if (!source) throw Error(t("external.unknownApp"));
          showLibrary(); selectedSourceId = source.id;
          if (!isInstalled(source)) throw Error(t("external.notInstalled"));
          if (await requestConfirm(t("external.launchConfirm", { name: appNameFor(source) }), { actionLabel: t("external.launch") })) {
            if (sources.some((item) => item.id === source.id)) await launchInstalledApp(source);
          }
          break;
        case "update":
        case "rollback":
        case "open-folder": {
          if(!source)throw Error(t("external.unknownApp"));
          showLibrary();selectedSourceId=source.id;
          const binding=installedSignature(source);
          if(action.kind==="open-folder"){
            if(!source.portableDirectory)throw Error(t("external.rejected"));
            if(await requestConfirm(t("external.folderConfirm",{name:appNameFor(source)}))){
              const current=sources.find(item=>item.id===source.id&&installedSignature(item)===binding);
              if(current)await openPortableFolder(current);
            }
            break;
          }
          await refreshSource(source);
          const current=sources.find(item=>item.id===source.id&&installedSignature(item)===binding);
          if(!current||anyOperationInFlight())throw Error(t("external.rejected"));
          if(action.kind==="rollback"){
            const snapshot=portableStates[current.id]?.snapshots?.[0];
            if(!snapshot||!current.portableDirectory)throw Error(t("external.rejected"));
            await rollbackPortable(current,snapshot.id);
            break;
          }
          if(current.packageIdentity){
            if(!canReviewNativeAction(current)||!reviewNativeAction(current,nativeObservationState(current),"update"))throw Error(t("external.rejected"));
            await performNativeAction(current,"update");
          }else{
            if(!hasUpdate(current)||!canInstallOrUpdate(current))throw Error(t("external.rejected"));
            if(await requestConfirm(t("external.updateConfirm",{name:appNameFor(current),version:current.version}))){
              await downloadAndOpen(current);
            }
          }
          break;
        }
        case "install-tracked":
        case "uninstall":
        case "repair": {
          if(!source)throw Error(t("external.unknownApp"));
          if(source.trackingOnly||!lifecycleAllowed(source)||isSelfPortable(source))throw Error(t("external.rejected"));
          showLibrary();selectedSourceId=source.id;
          const binding=executionBinding(source),began=Date.now();
          if(action.kind==="install-tracked"||action.kind==="repair"||source.packageIdentity)await refreshSource(source);
          else await checkInstalled(source);
          const current=sources.find(item=>item.id===source.id&&executionBinding(item)===binding);
          if(!current||anyOperationInFlight()||scheduledCheckRunning||installedCheckErrors.includes(current.id)||(installedObservedAt[current.id]??0)<began)throw Error(t("external.rejected"));
          if(current.packageIdentity){
            if(action.kind==="repair")throw Error(t("external.rejected"));
            const kind=action.kind==="install-tracked"?"install":"uninstall";
            if(!canReviewNativeAction(current)||!reviewNativeAction(current,nativeObservationState(current),kind))throw Error(t("external.rejected"));
            await performNativeAction(current,kind);
          }else if(action.kind==="repair"){
            if(!canRepairPortable(current)||!freshScheduledObservation(source,current,began))throw Error(t("external.rejected"));
            await repairPortable(current);
          }else if(action.kind==="uninstall"){
            if(!canUninstall(current))throw Error(t("external.rejected"));
            await uninstallApp(current);
          }else{
            // A missing installation identity is not evidence that an app is absent.
            if(!current.portableDirectory&&!current.appIdentifier||installedVersions[current.id]!==null||!canInstallOrUpdate(current)||!freshScheduledObservation(source,current,began))throw Error(t("external.rejected"));
            if(await requestConfirm(t("external.installConfirm",{name:appNameFor(current),version:current.version}))){
              const latest=sources.find(item=>item.id===current.id&&executionBinding(item)===binding);
              if(!latest||installedVersions[latest.id]!==null||!sameReleaseAsset(latest,current)||!canInstallOrUpdate(latest))throw Error(t("external.rejected"));
              await downloadAndOpen(latest);
            }
          }
          break;
        }
        case "remove":
          if (!source) throw Error(t("external.unknownApp"));
          showLibrary(); selectedSourceId = source.id;
          await removeSource(source);
          break;
        case "native-track": {
          const identity=packageIdentity(JSON.parse(action.payload??"null"));
          if(!identity)throw Error(t("nativeManagers.invalidIdentity"));
          if(!managerEnabled(getSettings().plugins.nativeManagers,identity.manager))throw Error(t("nativeManagers.disabled"));
          const existing=sources.find(item=>item.packageIdentity&&packageIdentityKey(item.packageIdentity)===packageIdentityKey(identity));
          showLibrary();
          if(existing){selectedSourceId=existing.id;break;}
          await importNativePackages([identity]);
          const tracked=sources.find(item=>item.packageIdentity&&packageIdentityKey(item.packageIdentity)===packageIdentityKey(identity));
          if(tracked)selectedSourceId=tracked.id;
          break;
        }
        case "native-install":
        case "native-update":
        case "native-uninstall": {
          if(!source?.packageIdentity)throw Error(t("nativeManagers.invalidIdentity"));
          const kind=action.kind==="native-install"?"install":action.kind==="native-update"?"update":"uninstall";
          if(!managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager))throw Error(t("nativeManagers.disabled"));
          if(!nativeActionSupported(source.packageIdentity,kind))throw Error(t("nativeManagers.unsupportedAction"));
          showLibrary();selectedSourceId=source.id;
          if(checking.includes(source.id))throw Error(t("nativeManagers.operationUnavailable"));
          await installedChecks.pending(source.id);
          await checkNativeUpdates(source);
          const current=sources.find(item=>item.id===source.id&&item.url===source.url);
          if(!current||!canReviewNativeAction(current)||!reviewNativeAction(current,nativeObservationState(current),kind))throw Error(t("nativeManagers.operationUnavailable"));
          const outcome=await performNativeAction(current,kind);
          if(outcome==="blocked")showSnackbar(t("nativeManagers.operationUnavailable"),6000,"error");
          break;
        }
        case "app":
        case "apps": {
          const references = externalImportUrls(action).map((url) => resolveProvider(url).reference);
          const unique = [...new Map(references.map((ref) => [sourceKey(ref.url), ref])).values()]
            .filter((ref) => !sources.some((item) => sameSourceUrl(item.url,ref.url)));
          if (!unique.length) { showSnackbar(t("external.noNewApps")); break; }
          if (!(await requestConfirm(t("external.importConfirm", { count: unique.length }), { actionLabel: t("external.import") }))) break;
          const candidates:TrackedSource[]=unique.map(ref=>({id:crypto.randomUUID(),repo:ref.repo,url:ref.url,version:"",assetName:"",assetUrl:"",checkedAt:"",error:""}));
          let imported:TrackedSource[]=[];
          await withCatalogMutation(async()=>{
            await updateSettings(current=>{
              const result=appendRepositorySources(current,candidates);
              imported=result.added;
              return result.settings;
            });
            sources=[...imported,...sources];
          });
          showLibrary();
          await checkInBatches(imported,refreshSource);
          break;
        }
      }
    } catch (error) {
      // Do not display untrusted URL/JSON contents in error notifications.
      showSnackbar(error instanceof Error && [t("external.unknownApp"), t("external.notInstalled")].includes(error.message)
        ? error.message : t("external.rejected"), 6000, "error");
    }
    return true;
  }

  beforeNavigate(navigation=>{
    // A read-only release/inventory sweep can be abandoned on navigation.
    // Actual catalog mutations, transfers and weekly claims still protect
    // their durable operation state until the current step settles.
    if((navigation.willUnload?navigationBlocked():visible&&routeNavigationBlocked())||removeConfirmResolver){
      navigation.cancel();
      if(!navigation.willUnload)showSnackbar(t("operations.finishBeforeNavigation"),4000);
      return;
    }
    if(!visible||!editorDirty())return;
    navigation.cancel();
    if(!navigation.willUnload&&navigation.to?.url){
      const target=navigation.to.url.href;
      void navigateLibraryRoute(target);
    }
  });
  onMount(() => {
    const unregister = registerExternalHandler(applyExternalAction);
    const stopShutdown=guiShutdown.register({
      check:()=>editorDirty()?"draft":!ready||guiShutdown.pending()&&schedulerTickActive||navigationBlocked()||scheduledCheckRunning||organizationBusy||nativeRecoveryBusy||checking.length||checkingInstalledIds.length||removeConfirmResolver?"busy":undefined,
      flush:async()=>{
        const failures=sourceSaveFailures;
        if(statusSaveTimer)await persistSources(true);
        await sourceSaveQueue;
        if(sourceSaveFailures!==failures)throw Error(t("shutdown.settings"));
      },
    });
    const stopInstallVerified=onOrdinaryInstallVerified(reviewed=>{
      const current=sources.find(item=>item.id===reviewed.id&&installedSignature(item)===installedSignature(reviewed));
      if(!ready||pageDisposed||guiShutdown.pending()||!current)return;
      void checkInstalled(current,true).then(()=>{if(!pageDisposed)return persistSources();}).catch(error=>showSnackbar(messageOf(error),6000,"error"));
    });
    const stopFilterFailure=onLibraryFilterWriteFailure(committed=>{if(!pageDisposed)applyReviewedLibraryFilters(committed);});
    return () => {
      stopShutdown();
      stopFilterFailure();
      stopInstallVerified();
      cancelPreviewMetadata();
      void flushLibraryFilters();
      libraryViewCache.save({filter,filterName,filterAuthor,filterAppId,filterSource,filterCategory,filterSystemCategory,filterTag,filterUpdatedOnly,filterNotInstalledOnly,filterIntelOnly,filterDiscontinued,filterCheckFailures,filterFavorites,filterRecent,primaryView,scrollTop:scrollState.libraryOffset()});
      unregister();
      activeUpdateAll?.cancel();
      // Flush the currently observed rows before disposal, never the late
      // results of a cancelled background observation.
      if (statusSaveTimer) {
        clearTimeout(statusSaveTimer);
        statusSaveTimer = undefined;
        void persistSources();
      }
      pageDisposed = true;
      if (removeConfirmResolver) {removeConfirmDecision=false;finishConfirm(true);}
    };
  });

  $effect(() => {
    if (ready && !removeConfirmOpen && (updateAllInProgress&&updateAllProgress || !adding && !batchBusy && !weeklyRunning && !scheduledCheckRunning && !anyOperationInFlight() && !launchingApp)) notifyExternalReady();
  });

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (!visible||!showAddSection) return;
        if (event.payload.type === "over" || event.payload.type === "enter") {
          appFileDragOver = true;
        } else if (event.payload.type === "leave") {
          appFileDragOver = false;
        } else if (event.payload.type === "drop") {
          appFileDragOver = false;
          const path = event.payload.paths[0];
          if (path) void identifyAppFromPath(path);
        }
      })
      .then((stopListening) => {
        if (disposed) stopListening();
        else unlisten = stopListening;
      }).catch(error=>{
        if(!disposed&&!pageDisposed){appFileDragOver=false;showSnackbar(t("errors.dragDropUnavailable",{error:messageOf(error)}),6000,"error");}
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen("download-progress", (event) => {
      const progress = event.payload as DownloadProgressEvent;
      if(disposed||pageDisposed)return;
      if(updateAllInProgress){activeUpdateAll?.downloadManager.acceptNativeProgress(progress);return;}
      downloadManager.acceptNativeProgress(progress);
    }).then((stopListening) => {
      if (disposed) stopListening();
      else unlisten = stopListening;
    }).catch(error=>{
      if(!disposed&&!pageDisposed)showSnackbar(t("errors.downloadProgressUnavailable",{error:messageOf(error)}),6000,"error");
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  });



  onMount(() => {
    const run=()=>{void schedulerTick().catch(error=>showSnackbar(messageOf(error),6000,"error"));};
    const timer=setInterval(run,60_000);
    const resume=()=>{if(!document.hidden)run();};
    window.addEventListener("focus",resume);document.addEventListener("visibilitychange",resume);
    return ()=>{clearInterval(timer);window.removeEventListener("focus",resume);document.removeEventListener("visibilitychange",resume);};
  });

  onMount(() => {
    const disposers = [
      registerCommand({
        id: "app.add",
        title: t("tray.addApp"),
        category: t("tray.categoryApp"),
        keywords: ["new", "repository"],
        when:()=>visible&&!guiShutdown.pending(),
        run: () => startAdd(),
      }),
      registerCommand({
        id: "app.checkAll",
        title: t("tray.checkAllUpdates"),
        category: t("tray.categoryApp"),
        keywords: ["refresh", "sync"],
        when:()=>visible&&!guiShutdown.pending(),
        run: () => refreshAll(),
      }),
      registerCommand({
        id: "settings.open",
        title: t("tray.openSettings"),
        category: t("tray.categorySettings"),
        keywords: ["preferences"],
        run: () => goto("/settings"),
      }),
    ];
    return () => disposers.forEach((dispose) => dispose());
  });

  $effect(() => {
    const source = selectedSource;
    if (!visible||!source) return;
    const disposers = [
      registerCommand({
        id: "source.check",
        title: t("tray.checkUpdates", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["refresh", "release"],
        run: () => checkSource(source.id),
      }),
      registerCommand({
        id: "source.checkInstalled",
        title: t("tray.checkInstalledVersion", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["installed", "version"],
        run: () => checkInstalled(source),
      }),
      registerCommand({
        id: "source.primary",
        title: t("tray.primaryAction", { action: installActionLabel(source), repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["install", "update"],
        when: () => canInstallOrUpdate(source),
        run: () => runPrimaryAction(source),
      }),
      registerCommand({
        id: "source.openDownloaded",
        title: t("tray.openDownloadedInstaller", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["open", "installer"],
        when: () => Boolean(source.downloadPath) && !source.portableDirectory,
        run: () => reopenDownloaded(source),
      }),
      registerCommand({
        id: "source.edit",
        title: t("tray.editApp", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["configure", "extension"],
        run: () => editSource(source),
      }),
      registerCommand({
        id: "source.remove",
        title: t("tray.removeFromLibrary", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["delete"],
        run: async () => {
          await removeSource(source);
        },
      }),
    ];
    return () => disposers.forEach((dispose) => dispose());
  });

  function messageOf(error: unknown): string {
    return error instanceof Error ? error.message : String(error);
  }

  function scheduleStatusSave(): void {
    if (!ready || pageDisposed || catalogMutationInProgress || !isSettingsFileValid()) return;
    if (statusSaveTimer) clearTimeout(statusSaveTimer);
    statusSaveTimer = setTimeout(() => {
      statusSaveTimer = undefined;
      void persistSources();
    }, 250);
  }

  async function persistSources(required=false): Promise<void> {
    if(catalogMutationInProgress&&!required)return;
    if (pageDisposed || !isSettingsFileValid()) {
      if(required)throw new Error(t("external.invalidCatalog"));
      return;
    }
    if (statusSaveTimer) { clearTimeout(statusSaveTimer); statusSaveTimer = undefined; }
    try {
      const proposed=snapshotCatalog(sources.map((source)=>({
        ...source,externalStatus:externalStatusFor(source,installedObservedAt[source.id],installedVersions[source.id]),
      })));
      sourceSavePending++;
      const save=sourceSaveQueue.then(async()=>{
        await updateSettings(current=>({...current,sources:mergeCatalogSnapshot(committedSources,proposed,current.sources)}));
        committedSources=advanceCatalogBaseline(committedSources,proposed);
      });
      sourceSaveQueue=save.catch(()=>{sourceSaveFailures++;});
      try{await save;}finally{sourceSavePending--;}
    } catch (error) {
      if(required)throw error;
      showSnackbar(t("errors.couldNotSaveCatalog", { error: messageOf(error) }), 6000, "error");
    }
  }

  async function withCatalogMutation<T>(mutate:()=>Promise<T>,savingForm=false):Promise<T>{
    if(pageDisposed||catalogMutationInProgress||(adding&&!savingForm)||organizationBusy||anyOperationInFlight()||updateAllInProgress||weeklyRunning||scheduledCheckRunning)throw new Error(t("operations.notCompleted"));
    catalogMutationInProgress=true;
    libraryObservations.clear();
    try{await persistSources(true);if(pageDisposed)throw Error(t("operations.notCompleted"));const result=await mutate();
      // Structural commits are authoritative. Rehydrate the visible catalog
      // before advancing its baseline; in-flight observations must revalidate.
      committedSources=snapshotCatalog(getSettings().sources);sources=snapshotCatalog(committedSources);return result;
    }
    finally{catalogMutationInProgress=false;scheduleStatusSave();}
  }

  function setSourceError(sourceId: string, error: string): void {
    sources = sources.map((item) => (item.id === sourceId ? { ...item, error } : item));
    showSnackbar(error, 6000, "error");
  }

  function appNameFor(source: TrackedSource): string {
    return source.repo.split("/").at(-1) ?? source.repo;
  }

  const resumeSuppressed=new Set<string>();
  async function saveResumeSession(source: TrackedSource, session: ResumeSession): Promise<void> {
    await updateSettings(current=>{
      const saved=current.sources.find(item=>item.id===source.id);
      if(!saved||!resumeMatches(session,saved)||!lifecycleAllowed(saved)||executionBinding(saved)!==executionBinding(source))throw Error(t("operations.notCompleted"));
      const sessions=parseResumeSessions(JSON.stringify(current.plugins.resumeSessions??{}));
      return {...current,plugins:{...current.plugins,resumeSessions:{...sessions,[source.id]:session}}};
    });
    resumeSuppressed.delete(source.id);
  }

  async function revokeResumeSession(sourceId:string):Promise<void>{
    resumeSuppressed.add(sourceId);
    await updateSettings(current=>{
      const raw=current.plugins.resumeSessions;
      if(!raw||typeof raw!=="object"||!Object.hasOwn(raw,sourceId))return current;
      const sessions=parseResumeSessions(JSON.stringify(raw));
      delete sessions[sourceId];
      return {...current,plugins:{...current.plugins,resumeSessions:sessions}};
    });
  }
  async function deleteResumeSession(sourceId:string):Promise<void>{
    try{if(Object.hasOwn(getSettings().plugins.resumeSessions??{},sourceId))await revokeResumeSession(sourceId);}
    catch(error){showSnackbar(t("errors.couldNotSaveResume",{error:messageOf(error)}),6000,"error");}
  }

  async function maybeResumeApp(source: TrackedSource): Promise<void> {
    const session = resumeSessions[source.id];
    if (!session?.wasRunning||resumeSuppressed.has(source.id)||resumeLaunching||anyOperationInFlight()||pageDisposed)return;
    if(!resumeMatches(session,source)||!lifecycleAllowed(source)){await deleteResumeSession(source.id);return;}
    if(installedCheckErrors.includes(source.id)||!installedSourceIsCurrent(source))return;
    const installedVersion = installedVersions[source.id];
    if (Date.now()-session.savedAt > 24*60*60*1000||session.savedAt>Date.now()) { await deleteResumeSession(source.id); return; }
    if (!installedVersion?.trim() || !versionsEqual(comparableInstalledVersion(source, installedVersion) ?? installedVersion, session.targetVersion)) return;
    resumeLaunching = true;
    try {
      const observed=await invoke<string|null>("get_installed_app_version",{identifier:source.appIdentifier});
      if(!observed||!versionsEqual(comparableInstalledVersion(source,observed)??observed,session.targetVersion)||pageDisposed||!installedSourceIsCurrent(source)||resumeSuppressed.has(source.id))return;
      // Consume durable consent before launching; a crash cannot replay it.
      await updateSettings(current=>{
        const saved=current.sources.find(item=>item.id===source.id);
        const sessions=parseResumeSessions(JSON.stringify(current.plugins.resumeSessions??{}));
        if(!saved||executionBinding(saved)!==executionBinding(source)||!lifecycleAllowed(saved)||JSON.stringify(sessions[source.id])!==JSON.stringify(session))throw Error(t("operations.notCompleted"));
        delete sessions[source.id];
        return {...current,plugins:{...current.plugins,resumeSessions:sessions}};
      });
      if(pageDisposed||!installedSourceIsCurrent(source))return;
      const launched = await invoke<boolean>("open_installed_app", {
        sourceId:source.id,
        appName: appNameFor(source),
        appIdentifier: source.appIdentifier,
        launchPath: session.launchPath ?? null,
        launchArguments: source.launchArguments ?? null,
        launchEnvironment: source.launchEnvironment ?? null,
      });
      if (launched) showSnackbar(t("snackbar.appReopened", { appName: appNameFor(source) }), 6000);
    } catch (error) {
      const detail = t("snackbar.couldNotReopen", { appName: appNameFor(source), error: messageOf(error) });
      setSourceError(source.id, detail);
    } finally {
      resumeLaunching = false;
    }
  }

  function canOpenInstalled(source: TrackedSource): boolean {
    return manualLaunchAllowed(source)&&!batchBusy && !source.packageIdentity && !source.trackingOnly && !checkingInstalledIds.includes(source.id) && !installedCheckErrors.includes(source.id)
      && typeof installedVersions[source.id]==="string" && !!installedVersions[source.id]?.trim() && (source.portableDirectory ? Boolean(portableStates[source.id]?.executable) : Boolean(source.appIdentifier))
      && !updateAllInProgress && !anyOperationInFlight();
  }

  async function launchInstalledApp(source: TrackedSource): Promise<void> {
    const current=sources.find(item=>item.id===source.id);
    if(!current||!installedSourceIsCurrent(source)||!canOpenInstalled(current))return;
    source=current;
    launchingApp = source.id;
    try {
      if (source.portableDirectory) {
        const result = await invoke<"launched" | "focused" | "running">("portable_launch", { directory: source.portableDirectory, sourceId: source.id, sourceUrl: source.url, launchArguments: source.launchArguments ?? null, launchEnvironment: source.launchEnvironment ?? null });
        showSnackbar(t(result === "launched" ? "snackbar.appLaunched" : result === "focused" ? "snackbar.appFocused" : "snackbar.appRunningNoFocus", { appName: appNameFor(source) }), 4000);
        return;
      }
      const launched = await invoke<boolean>("open_installed_app", {
        sourceId:source.id,
        appName: appNameFor(source),
        appIdentifier: source.appIdentifier ?? null,
        launchPath: null,
        explicitLaunch:true,
        launchArguments: source.launchArguments ?? null,
        launchEnvironment: source.launchEnvironment ?? null,
      });
      if (launched) {
        showSnackbar(t("snackbar.appLaunched", { appName: appNameFor(source) }), 4000);
      } else {
        showSnackbar(t("snackbar.appAlreadyRunning", { appName: appNameFor(source) }), 4000);
      }
    } catch (error) {
      showSnackbar(t("errors.couldNotOpenApp", { appName: appNameFor(source), error: messageOf(error) }), 6000, "error");
    } finally {
      launchingApp = null;
    }
  }

  function formatBytes(value: number): string {
    if (value >= 1024 ** 3) return `${(value / 1024 ** 3).toFixed(1)} GB`;
    if (value >= 1024 ** 2) return `${(value / 1024 ** 2).toFixed(1)} MB`;
    if (value >= 1024) return `${(value / 1024).toFixed(1)} kB`;
    return `${value} B`;
  }

  function releaseSignature(source: TrackedSource): string {
    return JSON.stringify([source.url, source.privateProvider, source.packageIdentity,source.nativeOptions?.rpmRepository,source.updateAuthority, source.portableDirectory, source.portableExecutable, source.assetExtension,
      source.assetArchitecture, source.assetPattern, source.assetPatternMode, getUpdateChannel(source),
      source.releaseTagPattern,source.versionExtractionPattern,source.versionExtractionSource,source.pinnedVersion,source.skippedVersion,source.skippedVersions]);
  }

  function runReleaseCheck(source:TrackedSource,execute:(current:()=>boolean)=>Promise<void>):Promise<void>{
    const id=source.id,signature=releaseSignature(source);
    return releaseChecks.run(id,signature,{
      current:()=>!pageDisposed&&isSettingsFileValid()&&sources.some(item=>item.id===id&&releaseSignature(item)===signature)&&getSettings().sources.some(item=>item.id===id&&releaseSignature(item)===signature),
      execute,
      start:()=>{if(!checking.includes(id))checking=[...checking,id];},
      finish:()=>{checking=checking.filter(item=>item!==id);scheduleStatusSave();},
    });
  }

  function checkSource(id: string): Promise<void> {
    const source = sources.find((item) => item.id === id);
    const device = platform;
    if (pageDisposed || !source || !device || operationInFlight(source)) return Promise.resolve();
    if(source.packageIdentity)return checkNativeUpdates(source);
    return runReleaseCheck(source,current=>checkSourceImpl(source,device,current));
  }

  async function checkSourceImpl(source:TrackedSource,device:Platform,isCurrent:()=>boolean):Promise<void>{
    try{
      const observation=await collectReleaseObservation(source,device,{
        active:isCurrent,
        trustedSelfRepository:isSelfPortable(source)?selfPortable?.sourceUrl:undefined,
        fetchReleaseMetadata:(apiUrls,privateAccess,completeReleaseList)=>invoke("fetch_release_metadata",{apiUrls,privateAccess,completeReleaseList}),
        selectBuiltinRelease:(payload,source,platform)=>invoke("select_builtin_release",{payload,source,os:platform.os,arch:platform.arch}),
        fetchRepositoryIcon:async(apiUrl,privateAccess)=>{
          if(privateAccess||source.privateProvider)return null;
          void publicRepositoryIcons.request(apiUrl,()=>invoke<string|null>("fetch_repository_icon",{apiUrl})).then(icon=>{
            if(!icon||pageDisposed)return;
            let changed=false;
            sources=sources.map(item=>{
              if(item.id!==source.id||item.url!==source.url||item.privateProvider||item.iconUrl)return item;
              changed=true;return {...item,iconUrl:icon};
            });
            if(changed)scheduleStatusSave();
          });
          return null;
        },
      });
      if(!observation||!isCurrent())return;
      const {release,asset,normalizedVersion,downloadUrl,releasePageUrl,iconUrl,checkedAt}=observation;
      sources=sources.map(item=>item.id===source.id?mergeReleaseObservation(item,release,asset,normalizedVersion,downloadUrl,releasePageUrl,iconUrl,checkedAt):item);
    }catch(error){
      if(!isCurrent())return;
      const detail=messageOf(error);
      sources=sources.map(item=>item.id===source.id?{...item,checkedAt:new Date().toISOString(),releaseCheckSucceeded:false,error:detail}:item);
      showSnackbar(t("errors.couldNotCheckRepo",{repo:source.repo,detail}),6000,"error");
    }
  }

  async function editSource(source: TrackedSource): Promise<void> {
    if(source.packageIdentity||operationInFlight(source)||!await mayLeaveEditor())return;
    const latest=sources.find(item=>item.id===source.id);
    if(!latest||latest.packageIdentity||operationInFlight(latest))return;
    source=latest;
    resetEditorRequests();
    editingSourceId = source.id;
    sourceUrl = source.url;
    sourcePrivateProvider=source.privateProvider??"";
    sourceAppIdentifier = source.appIdentifier ?? "";
    sourceInstallerDirectory=source.installerDirectory??"";
    sourceTrackingOnly=source.trackingOnly===true;
    sourceLinkRequired=!sourceTrackingOnly&&!!source.appIdentifier&&!source.portableDirectory;
    sourcePortable = Boolean(source.portableDirectory);
    sourcePortableDirectory = source.portableDirectory ?? "";
    sourcePortableExecutable = source.portableExecutable ?? "";
    sourceLaunchArguments = source.launchArguments ?? "";
    sourceLaunchEnvironment = source.launchEnvironment ?? "";
    sourceExtension = source.assetExtension ?? "";
    sourceArchitecture = source.assetArchitecture ?? "auto";
    sourceAssetPattern = source.assetPattern ?? "";
    sourceAssetPatternMode = source.assetPatternMode ?? "regex";
    patternPreviewAssets = null;
    patternPreviewError = "";
    editUpdateChannel = source.updateChannel ?? "stable";
    releaseTagPattern = source.releaseTagPattern ?? "";
    versionExtractionPattern = source.versionExtractionPattern ?? "";
    versionExtractionSource = source.versionExtractionSource ?? "tag";
    policyPreview = "";
    editIgnoredUntil = source.ignoredUntil ?? "";
    if (source.ignoredUntil) {
      const ms = new Date(source.ignoredUntil).getTime() - Date.now();
      editIgnoreDays = ms > 0 ? String(Math.ceil(ms / (24 * 60 * 60 * 1000))) : "";
    } else {
      editIgnoreDays = "";
    }
    editIgnoreIndefinitely = source.ignoreIndefinitely ?? false;
    initialIgnoreDays=editIgnoreDays;
    showAddSection = true;
    markEditorClean();
  }

  async function identifyAppIdentifier(): Promise<void> {
    if (identifyingAppIdentifier||!editorFeatures.identify||adding) return;
    const binding = editorKey(), request=++identificationRequest;
    const current = () => request===identificationRequest&&editorCurrent(binding)&&!adding;
    identifyingAppIdentifier = true;
    try {
      const repo = resolveProvider(sourceUrl.trim(),sourcePrivateProvider||undefined).reference;
      const appName = repo.repositoryPath.split("/").at(-1) ?? "";
      const identifier = await invoke<string | null>("identify_installed_app_identifier", { appName });
      if (!current()) return;
      if (!identifier) throw new Error(t("errors.noUniqueAppMatched"));
      sourceAppIdentifier = identifier;
    } catch (error) {
      if (current()) showSnackbar(t("errors.couldNotIdentifyAppId", { error: messageOf(error) }), 6000, "error");
    } finally {
      if(request===identificationRequest)identifyingAppIdentifier = false;
    }
  }

  async function choosePortableDirectory(): Promise<void> {
    try {
      const binding=editorKey();
      const path = await openFileDialog({ directory: true, multiple: false, title: t("portable.chooseFolder") });
      if (typeof path === "string"&&editorCurrent(binding)&&!adding&&sourcePortable) sourcePortableDirectory = path;
    } catch (error) { showSnackbar(messageOf(error), 6000, "error"); }
  }

  async function useDefaultPortableDirectory(): Promise<void> {
    try {
      const binding=editorKey();
      const url = sourceUrl.trim();
      const previousDirectory = sourcePortableDirectory;
      const repo = resolveProvider(url,sourcePrivateProvider||undefined).reference;
      const root = getSettings().portableRoot || await invoke<string>("portable_default_root");
      if (!editorCurrent(binding)||adding||!sourcePortable || sourceUrl.trim() !== url || sourcePortableDirectory !== previousDirectory) return;
      const name = repo.repositoryPath.replace(/[^a-zA-Z0-9._-]+/g, "-");
      sourcePortableDirectory = root.replace(/[\\/]+$/, "") + (platform?.os==="windows"?"\\":"/") + name;
    } catch (error) { showSnackbar(messageOf(error), 6000, "error"); }
  }

  async function chooseInstallerDirectory():Promise<void>{
    if(adding||sourcePortable||sourceTrackingOnly||platform?.os!=="windows")return;
    const binding=editorKey();
    try{
      const path=await openFileDialog({directory:true,multiple:false,title:t("portable.chooseFolder")});
      if(typeof path==="string"&&editorCurrent(binding)&&!adding)sourceInstallerDirectory=path;
    }catch(error){if(editorCurrent(binding))showSnackbar(messageOf(error),6000,"error");}
  }

  async function useDefaultInstallerDirectory():Promise<void>{
    try{
      const current=editorKey;
      const binding=current();
      const repo=resolveProvider(sourceUrl.trim(),sourcePrivateProvider||undefined).reference;
      const root=getSettings().portableRoot||await invoke<string>("portable_default_root");
      if(!editorCurrent(binding)||adding||sourcePortable||sourceTrackingOnly||platform?.os!=="windows")return;
      const name="installer-"+repo.repositoryPath.replace(/[^a-zA-Z0-9._-]+/g,"-").slice(0,160).replace(/[. ]+$/,"");
      const path=root.replace(/[\\/]+$/,"")+"\\"+name;
      if(portablePathConflicts(path,editingSourceId??""))throw Error(t("portable.folderConflict"));
      sourceInstallerDirectory=path;
    }catch(error){showSnackbar(messageOf(error),6000,"error");}
  }

  function normalizedPortablePath(path:string):string{return portablePathKey(path,platform?.os??"");}

  function portablePathConflicts(path:string,id:string):boolean{
    const os=platform?.os??"";
    return sources.some(source=>source.id!==id&&!!source.portableDirectory&&
      (sameOrNestedPortablePath(path,source.portableDirectory,os)||sameOrNestedPortablePath(source.portableDirectory,path,os)));
  }

  function isSelfPortable(source: TrackedSource): boolean {
    return Boolean(portableStates[source.id]?.isSelf || (selfPortable && source.portableDirectory &&
      normalizedPortablePath(source.portableDirectory) === normalizedPortablePath(selfPortable.directory)));
  }

  function trackCurrentPortable(): void {
    if (!selfPortable) return;
    sourceUrl = selfPortable.sourceUrl;
    sourcePrivateProvider="";
    sourcePortable = true;
    sourceAppIdentifier = "";
    sourceInstallerDirectory = "";
    sourceTrackingOnly=false;
    sourcePortableDirectory = selfPortable.directory;
    sourcePortableExecutable = "updainium.exe";
    sourceExtension = ".zip";
    sourceArchitecture = "auto";
    sourceAssetPattern = "^Updainium_.*_portable\\.zip$";
    sourceAssetPatternMode = "regex";
    patternPreviewAssets = null;
    patternPreviewError = "";
  }

  function portableSupported():boolean{return platform?.os==="windows"||platform?.os==="linux"||platform?.os==="macos";}
  function changeEditorMode(mode:EditorMode):void{
    if(adding||!editorCapabilities(mode,platform?.os).supported)return;
    const wasManaged=sourcePortable;
    resetEditorRequests();
    sourcePortable=mode==="managed";
    sourceTrackingOnly=mode==="tracking";
    sourceLinkRequired=mode==="link";
    if(sourcePortable&&!wasManaged){
      if(platform?.os==="linux"&&![".appimage",".zip",".tar.gz"].includes(sourceExtension))sourceExtension=".appimage";
      else if(platform?.os==="macos"&&![".zip",".dmg"].includes(sourceExtension))sourceExtension=".zip";
      else if(platform?.os==="windows"&&![".zip",".exe"].includes(sourceExtension))sourceExtension=".zip";
      if(!sourcePortableDirectory&&sourceUrl.trim())void useDefaultPortableDirectory();
    }
  }

  async function rollbackPortable(source: TrackedSource, snapshotId: string): Promise<void> {
    if (!lifecycleAllowed(source)||!source.portableDirectory || isSelfPortable(source) || anyOperationInFlight()||weeklyRunning||scheduledCheckRunning||checkingInstalledIds.includes(source.id)||installedCheckErrors.includes(source.id)) return;
    const from=installedVersions[source.id],target=portableStates[source.id]?.snapshots?.find(item=>item.id===snapshotId)?.version;
    if(from===undefined||!target)return;
    const binding=executionBinding(source);
    if (!(await requestConfirm(t("portable.rollbackExactConfirm",{from:from??"—",to:target}), { title: t("portable.rollback"), actionLabel: t("portable.rollback") }))) return;
    const current=sources.find(item=>item.id===source.id);
    if(anyOperationInFlight()||weeklyRunning||scheduledCheckRunning||!current||!lifecycleAllowed(current)||executionBinding(current)!==binding||installedVersions[source.id]!==from||
      installedCheckErrors.includes(source.id)||checkingInstalledIds.includes(source.id)||portableStates[source.id]?.snapshots?.find(item=>item.id===snapshotId)?.version!==target)return;
    downloading = source.id;
    let attemptId:string|undefined;
    try {
      const result=await operationCoordinator.run(source.id,"rollback",async()=>{
        attemptId=await beginOperationAttempt(source,"rollback",from,target);
        return invoke<PortableState>("portable_rollback", { directory: source.portableDirectory, sourceId: source.id, sourceUrl: source.url, snapshotId,expectedCurrent:{version:from},expectedTarget:target, retention:getSettings().portableRollbackRetention ?? 1,retentionBudgetGib:getSettings().portableRollbackBudgetGiB??16 });
      });
      const began=Date.now();
      await checkInstalled(source,true);
      const confirmed=result.version===target&&!!result.executable&&installedSourceIsCurrent(source)&&managedReadbackMatches(portableStates[source.id],installedVersions[source.id],target)&&!installedCheckErrors.includes(source.id)&&(installedObservedAt[source.id]??0)>=began;
      await finalizeOperationAttempt(attemptId,source,"rollback",confirmed?"completed":"reconciliation-required",from,target);
      if(!confirmed)showSnackbar(t("operations.reconcile"),6000,"error");
      await persistSources();
    } catch (error) { setSourceError(source.id, messageOf(error)); if(attemptId)await checkInstalled(source,true);await finalizeOperationAttempt(attemptId,source,"rollback",attemptId?"reconciliation-required":"failed",from,target,error); }
    finally { downloading = null; }
  }

  async function chooseAppFile(): Promise<void> {
    if(adding||identifyingAppIdentifier||!editorFeatures.identify)return;
    const binding=editorKey();
    try {
      const path = await openFileDialog({
        multiple: false,
        directory: platform?.os === "macos",
        title: t("addApp.selectInstalledApp"),
      });
      if (typeof path === "string"&&editorCurrent(binding)&&!adding) await identifyAppFromPath(path);
    } catch (error) {
      showSnackbar(t("errors.couldNotSelectAppFile", { error: messageOf(error) }), 6000, "error");
    }
  }

  async function identifyAppFromPath(path: string): Promise<void> {
    if(!showAddSection||adding||!editorFeatures.identify)return;
    const binding=editorKey(),request=++identificationRequest;
    const current=()=>request===identificationRequest&&editorCurrent(binding)&&!adding;
    identifyingAppIdentifier = true;
    try {
      const identifier=await invoke<string>("identify_app_identifier_from_path",{path});
      if(current())sourceAppIdentifier=identifier;
    } catch (error) {
      if(current())showSnackbar(t("errors.couldNotIdentifyAppId", { error: messageOf(error) }), 6000, "error");
    } finally {
      if(request===identificationRequest)identifyingAppIdentifier = false;
    }
  }

  async function saveSource(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (adding || anyOperationInFlight()) return;
    if (!isSettingsFileValid()) { showSnackbar(t("external.invalidCatalog"), 6000, "error"); return; }
    const review=editorKey();
    const requireReview=()=>{if(!editorCurrent(review))throw Error(t("operations.notCompleted"));};
    adding = true;
    try {
      requireReview();
      const currentSource = sources.find((source) => source.id === editingSourceId);
      const repo = resolveProvider(sourceUrl.trim(),sourcePrivateProvider||undefined).reference;
      const features=editorCapabilities(editorMode,platform?.os);
      if(!features.supported)throw Error(t("addApp.modeUnsupported"));
      const appIdentifier=features.identify?sourceAppIdentifier.trim():sourceTrackingOnly&&currentSource?.url===repo.url?currentSource.appIdentifier??"":"";
      if(features.identifierRequired&&!appIdentifier)throw Error(t("addApp.linkIdentifierRequired"));
      if(currentSource&&((!!currentSource.portableDirectory!==sourcePortable)||(!!currentSource.trackingOnly!==sourceTrackingOnly)||(!features.installerDirectory&&!!currentSource.installerDirectory)||(!features.launchEnvironment&&!!currentSource.launchEnvironment)||(!features.launchArguments&&!!currentSource.launchArguments))){
        if(!await requestConfirm(t("addApp.modeChangeReview"),{actionLabel:t("actions.saveChanges")}))return;
        requireReview();
      }
      const sourceIdForSave = editingSourceId ?? crypto.randomUUID();
      if(editingSourceId&&!currentSource)throw new Error(t("external.unknownApp"));
      if (currentSource?.portableDirectory && currentSource.url !== repo.url) {
        const oldState = await invoke<PortableState>("portable_state", { directory: currentSource.portableDirectory, sourceId: currentSource.id, sourceUrl: currentSource.url });
        requireReview();
        if (oldState.version || oldState.rollback) throw new Error(t("portable.moveNotSupported"));
      }
      if (sourcePortable) {
        if (!portableSupported() || !sourcePortableDirectory.trim()) throw new Error(t("portable.folderRequired"));
        if (portablePathConflicts(sourcePortableDirectory, sourceIdForSave)) throw new Error(t("portable.folderConflict"));
        if (currentSource?.portableDirectory && normalizedPortablePath(currentSource.portableDirectory) !== normalizedPortablePath(sourcePortableDirectory)) {
          const oldState = await invoke<PortableState>("portable_state", { directory: currentSource.portableDirectory, sourceId: currentSource.id, sourceUrl: currentSource.url });
        requireReview();
          if (oldState.version || oldState.rollback) throw new Error(t("portable.moveNotSupported"));
        }
        await invoke<PortableState>("portable_state", { directory: sourcePortableDirectory.trim(), sourceId: sourceIdForSave, sourceUrl: repo.url });
        requireReview();
      } else if (currentSource?.portableDirectory) {
        const oldState = await invoke<PortableState>("portable_state", { directory: currentSource.portableDirectory, sourceId: currentSource.id, sourceUrl: currentSource.url });
        requireReview();
        if (oldState.version || oldState.rollback) throw new Error(t("portable.moveNotSupported"));
      }
      const extensionInput = sourcePortable ? (platform?.os==="linux"&&[".appimage",".zip",".tar.gz"].includes(sourceExtension)?sourceExtension:platform?.os==="linux"?".appimage":platform?.os==="macos"&&sourceExtension===".dmg"?".dmg":platform?.os==="windows"&&sourceExtension===".exe"?".exe":".zip") : sourceExtension.trim();
      if(sourcePortable&&platform?.os==="windows"&&extensionInput===".exe"&&!/^[^<>:"/\\|?*\x00-\x1f]+\.exe$/i.test(sourcePortableExecutable.trim()))throw Error(t("portable.standaloneNameRequired"));
      if(sourcePortable&&platform?.os==="windows"&&currentSource?.portableDirectory&&normalizedPortablePath(currentSource.portableDirectory)===normalizedPortablePath(sourcePortableDirectory)&&((currentSource.assetExtension??".zip")===".exe")!==(extensionInput===".exe")){
        const state=await invoke<PortableState>("portable_state",{directory:currentSource.portableDirectory,sourceId:currentSource.id,sourceUrl:currentSource.url});
        requireReview();
        if(state.version||state.rollback)throw Error(t("portable.archiveRootChange"));
      }
      if(sourcePortable&&platform?.os==="windows"&&extensionInput===".exe"&&currentSource?.portableDirectory&&normalizedPortablePath(currentSource.portableDirectory)===normalizedPortablePath(sourcePortableDirectory)&&currentSource.assetExtension===".exe"&&currentSource.portableExecutable!==sourcePortableExecutable.trim()){
        const state=await invoke<PortableState>("portable_state",{directory:currentSource.portableDirectory,sourceId:currentSource.id,sourceUrl:currentSource.url});
        requireReview();
        if(state.version||state.rollback)throw Error(t("portable.standaloneNameLocked"));
      }
      if(sourcePortable&&platform?.os==="linux"&&extensionInput!==".appimage"&&!sourcePortableExecutable.trim())throw Error(t("portable.archiveExecutableRequired"));
      if(sourcePortable&&platform?.os==="macos"&&!sourcePortableExecutable.trim().endsWith(".app"))throw Error(t("portable.bundleRequired"));
      if(sourcePortable&&currentSource?.portableDirectory&&normalizedPortablePath(currentSource.portableDirectory)===normalizedPortablePath(sourcePortableDirectory)&&platform?.os==="linux"&&((currentSource.assetExtension??".appimage")===".appimage")!==(extensionInput===".appimage"))throw Error(t("portable.archiveRootChange"));
      const extension = extensionInput
        ? extensionInput.startsWith(".")
          ? extensionInput
          : `.${extensionInput}`
        : "";
      if (
        extension &&
        !/^\.[a-z0-9]+(?:\.[a-z0-9]+)*$/i.test(extension)
      ) {
        throw new Error(t("errors.invalidExtension"));
      }
      const assetPattern = sourceAssetPattern.trim();
      if (!validReleasePreferences({updateChannel:editUpdateChannel,releaseTagPattern,versionExtractionPattern,versionExtractionSource})) throw new Error(t("releasePolicy.invalid"));
      if (assetPattern && !isValidAssetPattern(assetPattern, sourceAssetPatternMode)) {
        throw new Error(t("errors.invalidAssetPattern"));
      }
      if(features.installerDirectory&&(sourceInstallerDirectory.length>1024||/[\x00-\x1f\x7f]/.test(sourceInstallerDirectory)))throw new Error(t("installerLocation.invalid"));
      const launchArguments = features.launchArguments?normalizeLaunchArguments(sourceLaunchArguments):undefined;
      let launchEnvironment: string | undefined;
      try {
        launchEnvironment = features.launchEnvironment?normalizeLaunchEnvironment(sourceLaunchEnvironment):undefined;
      } catch {
        throw new Error(t("errors.invalidLaunchEnvironment"));
      }
      if (
        sources.some(
          (source) =>
            source.id !== editingSourceId && sameSourceUrl(source.url,repo.url),
        )
      ) {
        throw new Error(t("errors.repoAlreadyInCatalog"));
      }
      const source: TrackedSource = {
        id: sourceIdForSave,
        repo: repo.repo,
        url: repo.url,
        privateProvider:sourcePrivateProvider||undefined,
        privateCatalogOrigin:currentSource?.privateCatalogOrigin,
        appIdentifier: appIdentifier || undefined,
        installerDirectory: features.installerDirectory?sourceInstallerDirectory.trim()||undefined:undefined,
        trackingOnly:!sourcePortable&&sourceTrackingOnly?true:undefined,
        installationOrigin:currentSource?.installationOrigin,
        updateAuthority:currentSource?.updateAuthority,
        portableDirectory: sourcePortable ? sourcePortableDirectory.trim() : undefined,
        portableExecutable: sourcePortable&&(platform?.os==="windows"||extensionInput!==".appimage") ? sourcePortableExecutable.trim() || undefined : undefined,
        launchArguments,
        launchEnvironment,
        assetExtension: extension || undefined,
        assetArchitecture: sourceArchitecture,
        assetPattern: assetPattern || undefined,
        assetPatternMode: assetPattern ? sourceAssetPatternMode : undefined,
        updateChannel: editUpdateChannel,
        releaseTagPattern: releaseTagPattern.trim() || undefined,
        versionExtractionPattern: versionExtractionPattern.trim() || undefined,
        versionExtractionSource: versionExtractionPattern.trim() ? versionExtractionSource : undefined,
        skippedVersion: currentSource?.url === repo.url ? currentSource.skippedVersion : undefined,
        skippedVersions: currentSource?.url === repo.url ? currentSource.skippedVersions : undefined,
        pinnedVersion: currentSource?.url === repo.url ? currentSource.pinnedVersion : undefined,
        ignoredUntil: editedIgnoreDeadline(editIgnoredUntil,initialIgnoreDays,editIgnoreDays,editIgnoreIndefinitely),
        ignoreIndefinitely: editIgnoreIndefinitely || undefined,
        version: "",
        assetName: "",
        assetUrl: "",
        checkedAt: "",
        error: "",
        lastKnownInstalledVersion: !sourcePortable && !currentSource?.portableDirectory && currentSource?.url === repo.url && (currentSource.appIdentifier ?? "") === appIdentifier ? currentSource.lastKnownInstalledVersion : undefined,
        installedVersionSource: !sourcePortable && !currentSource?.portableDirectory && currentSource?.url === repo.url && (currentSource.appIdentifier ?? "") === appIdentifier ? currentSource.installedVersionSource : undefined,
      };
      const expected=currentSource?JSON.stringify([installedSignature(currentSource),releaseSignature(currentSource)]):undefined;
      await withCatalogMutation(async()=>{
        requireReview();
        const latest=sources.find(item=>item.id===source.id);
        if(currentSource&&(!latest||JSON.stringify([installedSignature(latest),releaseSignature(latest)])!==expected))throw new Error(t("operations.notCompleted"));
        source.iconUrl=!source.privateProvider&&latest?.url===repo.url?latest.iconUrl:undefined;
        source.addedAt=latest?.addedAt??new Date().toISOString();
        await updateSettings(current=>{requireReview();return saveTrackedSource(current,source,currentSource?.url);});
        if(currentSource){
          if(!latest||installedSignature(latest)!==installedSignature(source)){
            delete installedVersions[source.id];
            delete installedObservedAt[source.id];
            delete portableStates[source.id];
            cancelOrdinaryInstallWatch(source.id);
            deleteResumeSession(source.id);
          }
          sources=sources.map(item=>item.id===source.id?source:item);
          selectedSourceId=source.id;
        }else sources=[source,...sources];
      },true);
      const sourceId = source.id;
      editingSourceId = null;
      sourceUrl = "";
      sourcePrivateProvider="";
      sourceAppIdentifier = "";
    sourceInstallerDirectory = "";
    sourceTrackingOnly=false;
      sourcePortable = false;
      sourcePortableDirectory = "";
      sourcePortableExecutable = "";
      sourceLaunchArguments = "";
      sourceLaunchEnvironment = "";
      sourceExtension = "";
      sourceArchitecture = "auto";
      sourceAssetPattern = "";
      sourceAssetPatternMode = "regex";
      patternPreviewAssets = null;
      patternPreviewError = "";
      showAddSection = false;
      await Promise.all([checkSource(sourceId), checkInstalled(source)]);
    } catch (error) {
      showSnackbar(messageOf(error), 6000, "error");
    } finally {
      adding = false;
    }
  }

  async function previewAssetPattern(): Promise<void> {
    if(patternPreviewLoading||!showAddSection)return;
    const generation=++previewGeneration,binding=previewBinding();
    const current=()=>!pageDisposed&&showAddSection&&generation===previewGeneration&&binding===previewBinding();
    patternPreviewAssets = null;
    patternPreviewError = "";
    const pattern = sourceAssetPattern.trim();
    policyPreview = "";
    if (!validReleasePreferences({updateChannel:editUpdateChannel,releaseTagPattern,versionExtractionPattern,versionExtractionSource})) { patternPreviewError = t("releasePolicy.invalid"); return; }
    if (!isValidAssetPattern(sourceAssetPattern, sourceAssetPatternMode)) {
      patternPreviewError = t("errors.invalidAssetPattern");
      return;
    }
    const extensionInput = sourceExtension.trim();
    const extension = extensionInput
      ? extensionInput.startsWith(".")
        ? extensionInput
        : `.${extensionInput}`
      : "";
    patternPreviewLoading = true;
    const requestId=crypto.randomUUID();previewRequestId=requestId;
    try {
      const { provider, reference } = resolveProvider(sourceUrl.trim(),sourcePrivateProvider||undefined);
      const apiUrls = provider.releaseApiUrls(reference, legacyProviderChannel(editUpdateChannel));

      const previewSource: TrackedSource = {
        id: "preview", repo: reference.repo, url: reference.url, privateProvider:sourcePrivateProvider||undefined, version: "", assetName: "", assetUrl: "",
        checkedAt: "", error: "", portableDirectory: sourcePortable ? sourcePortableDirectory || "preview" : undefined,
        portableExecutable:sourcePortable?sourcePortableExecutable.trim()||undefined:undefined,
        assetPattern: pattern || undefined, assetPatternMode: sourceAssetPatternMode, assetExtension: extension || undefined,
        releaseTagPattern:releaseTagPattern.trim() || undefined,versionExtractionPattern:versionExtractionPattern.trim() || undefined,versionExtractionSource,
        assetArchitecture: sourceArchitecture,updateChannel:editUpdateChannel,
      };
      const device=platform?{...platform}:null;
      const payload = await invoke<unknown>("fetch_release_metadata", { apiUrls,...privateArgs(previewSource),requestId });
      if(!current())return;
      const { release, asset, normalizedVersion } = selectCompatibleRelease(payload, previewSource.updateChannel??"stable", (candidate) => provider.normalize(candidate), previewSource, device,isBuiltInProvider(provider,previewSource.privateProvider)&&selfPortable&&previewSource.portableDirectory&&normalizedPortablePath(previewSource.portableDirectory)===normalizedPortablePath(selfPortable.directory)?selfPortable.sourceUrl:undefined);
      policyPreview = t("releasePolicy.previewResult",{tag:release.tag_name || release.name || "—",version:normalizedVersion || "—",asset:asset?.name || "—"});
      const matches = safeReleaseAssets(previewSource, release.assets ?? [])
        .filter((asset) => {
          if (previewSource.portableDirectory) return Boolean(selectReleaseAsset(previewSource, [asset], device));
          const name = asset.name.toLowerCase();
          if (extension && !name.endsWith(extension.toLowerCase())) return false;
          return (
            assetMatchesPattern(asset.name, pattern, previewSource.assetPatternMode??"regex") &&
            assetMatchesArchitecture(asset.name, previewSource.assetArchitecture??"auto", device)
          );
        })
        .map((asset) => asset.name);
      patternPreviewAssets = matches;
      if (!matches.length) {
        patternPreviewError = t("errors.noAssetMatchesPattern", { pattern });
      }
    } catch (error) {
      if(current())patternPreviewError = t("errors.couldNotPreviewAssets", { error: messageOf(error) });
    } finally {
      if(previewRequestId===requestId)previewRequestId=undefined;
      if(current())patternPreviewLoading = false;
    }
  }

  async function refreshAll(): Promise<void> {
    if(batchBusy || scheduledCheckRunning || anyOperationInFlight())return;
    scheduledCheckRunning=true;
    const targets=snapshotCatalog(sources.filter(source=>!source.packageIdentity||managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager)));
    const attempted=new Map<string,number>();
    try{await checkInBatches(targets,async source=>{attempted.set(source.id,Date.now());await refreshSource(source);});}finally{scheduledCheckRunning=false;}
    if(pageDisposed)return;
    await persistSources();
    if(pageDisposed)return;
    const comparisonTime=Date.now();
    const confirmed=new Set(targets.filter(source=>{
      const current=sources.find(item=>item.id===source.id);
      if(!current||installedCheckErrors.includes(source.id))return false;
      const installedAt=installedObservedAt[source.id];
      return freshScheduledComparison(source,current,attempted.get(source.id),installedAt,externalStatusFor(current,installedAt,installedVersions[source.id],comparisonTime).updateState,comparisonTime);
    }).map(source=>source.id));
    const status=publishTrayComparison(confirmed);
    showSnackbar(status.count ? t("snackbar.updatesAvailable") : !status.complete ? t("external.noConfirmedUpdates") : t("snackbar.allUpToDate"));
  }

  function publishTrayComparison(confirmed:ReadonlySet<string>):{count:number;complete:boolean}{
    const active=sources.filter(source=>!isIgnored(source));
    const status={count:active.filter(source=>confirmed.has(source.id)&&hasUpdate(source)).length,complete:active.length>0&&active.every(source=>confirmed.has(source.id))};
    if(!pageDisposed)invoke("set_tray_update_status", status).catch((error) => {
      if(!pageDisposed)showSnackbar(t("errors.couldNotUpdateTrayStatus", { error: messageOf(error) }), 6000, "error");
    });
    return status;
  }

  async function acknowledgeUpdateNotification(id:string,identity:string):Promise<void>{
    try{
      await updateSettings(current=>({...current,plugins:{...current.plugins,updateChecks:acknowledgeUpdateNotifications(current.plugins.updateChecks,current.sources,[{id,identity}])}}));
    }catch(error){showSnackbar(messageOf(error),6000,"error");}
  }

  async function notifyUpdatesAvailable(offers:readonly TrackedSource[], explicit = false, cancelled?:()=>boolean): Promise<boolean> {
    try {
      const granted = (await isPermissionGranted()) || (explicit && (await requestPermission()) === "granted");
      if (!granted||pageDisposed||cancelled?.()) return true;
      const eligible=(row:TrackedSource)=>{
        const local=sources.find(item=>item.id===row.id);
        return !pageDisposed&&!cancelled?.()&&!!local&&sameNotificationOffer(row,local)&&!isIgnored(local)&&hasUpdate(local)&&!installedCheckErrors.includes(local.id)&&(appPreference(local.id).notify??getSetting("plugins.updateChecks.notifications")===true);
      };
      await handoffNotification(async()=>{
        let claimed:TrackedSource[]=[];
        await updateSettings(current=>{
          const result=claimUpdateNotifications(current.plugins.updateChecks,current.sources,offers,eligible);
          claimed=result.claimed;
          return {...current,plugins:{...current.plugins,updateChecks:result.checks}};
        });
        return claimed;
      },async(claimed)=>{
        if(!claimed.length)return [];
        const committed=getSettings();
        const ready=claimed.filter(row=>{
          const current=committed.sources.find(item=>item.id===row.id);
          return !!current&&sameNotificationOffer(row,current)&&eligible(current)&&updateNotificationIntent(committed.plugins.updateChecks,row.id)===notificationOfferIdentity(row);
        });
        if(!ready.length)return [];
        await sendNotification({
          title:t("snackbar.updatesAvailable"),
          body:t("snackbar.notificationBody",{count:ready.length}),
        });
        return ready;
      },async(_claimed,ready)=>{
        if(!ready.length)return;
        await updateSettings(current=>({...current,plugins:{...current.plugins,updateChecks:acknowledgeUpdateNotifications(
          current.plugins.updateChecks,current.sources,ready.flatMap(source=>{const identity=notificationOfferIdentity(source);return identity===undefined?[]:[{id:source.id,identity}];})
        )}}));
      });
      return true;
    } catch (error) {
      showSnackbar(t("errors.couldNotSendNotification", { error: messageOf(error) }), 6000, "error");
      return false;
    }
  }

  async function runUpdateCheck(options: { notify: boolean;ids?:string[];allowAutomatic?:boolean;jobId?:string;cancelled?:()=>boolean }): Promise<Exclude<JobOutcome,"running">> {
    if (batchBusy || scheduledCheckRunning || checking.length > 0 || anyOperationInFlight() || !sources.length || weeklyRunning&&options.jobId!==weeklyRunning) return "partial";
    scheduledCheckRunning = true;
    try {
      const selected=options.ids?new Set(options.ids):undefined;
      const targets = snapshotCatalog(selected||options.notify ? sources.filter(source=>(!selected||selected.has(source.id))&&!isIgnored(source)&&(!source.packageIdentity||managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager))) : dueSources());
      if(!targets.length)return "partial";
      let outcome:Exclude<JobOutcome,"running">="completed";
      const attempted=new Map<string,number>();
      await checkInBatches(targets,async source=>{
        if(pageDisposed||options.cancelled?.()||operationInFlight(source)||!installedSourceIsCurrent(source))return;
        if(source.packageIdentity&&!managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager))return;
        attempted.set(source.id,Date.now());
        await refreshSource(source);
      });
      if(pageDisposed||options.cancelled?.())return "cancelled";
      const comparisonTime=Date.now();
      const targetIds=new Set(targets.filter(source=>{
        const current=sources.find(item=>item.id===source.id);
        if(!current||installedCheckErrors.includes(source.id))return false;
        const installedAt=installedObservedAt[source.id];
        const state=externalStatusFor(current,installedAt,installedVersions[source.id],comparisonTime).updateState;
        return freshScheduledComparison(source,current,attempted.get(source.id),installedAt,state,comparisonTime);
      }).map(source=>source.id));
      if(targetIds.size!==targets.length)outcome="partial";
      // Persist the reviewed observation before any native background download.
      await persistSources(true);
      if(pageDisposed||options.cancelled?.())return "cancelled";
      await updateSettings(current=>({...current,plugins:{...current.plugins,updateChecks:mergeScheduleRecords(
        current.plugins.updateChecks,current.sources,"attempts",targets.flatMap(source=>{
          const at=attempted.get(source.id);return at===undefined?[]:[{source,value:at}];
        })
      )}}));
      if(pageDisposed||options.cancelled?.())return "cancelled";
      const updates=sources.filter(source=>!isIgnored(source)&&!installedCheckErrors.includes(source.id)&&source.releaseCheckSucceeded===true&&hasUpdate(source));
      publishTrayComparison(targetIds);
      const notifyGlobal=getSetting("plugins.updateChecks.notifications")===true;
      const previous=(getSetting("plugins.updateChecks.notified") ?? {}) as Record<string,string>;
      const notified=newNotificationOffers(updates.filter(source=>targetIds.has(source.id)&&(appPreference(source.id).notify ?? notifyGlobal)),previous);
      if(notified.length&&!await notifyUpdatesAvailable(snapshotCatalog(notified),options.notify,options.cancelled))outcome="partial";
      if(pageDisposed||options.cancelled?.())return "cancelled";
      const prefetchGlobal=getSetting("plugins.updateChecks.prefetch")===true;
      for(const source of updates.filter(source=>targetIds.has(source.id)&&(appPreference(source.id).prefetch ?? prefetchGlobal)&&needsVerifiedPrefetch(source)&&!isSelfPortable(source)&&!isReleaseBlocked(source))){
        if(pageDisposed || options.cancelled?.() || anyOperationInFlight()){outcome="partial";break;}
        prefetching=true;
        try{
          const asset=await operationCoordinator.run(source.id,"predownload",()=>{
            const current=sources.find(item=>item.id===source.id);
            if(pageDisposed||options.cancelled?.()||!current||executionBinding(current)!==executionBinding(source)||!sameNotificationOffer(source,current)||!sameReleaseAsset(current,source)||!needsVerifiedPrefetch(current)||isIgnored(current)||isReleaseBlocked(current)||!(appPreference(current.id).prefetch??(getSetting("plugins.updateChecks.prefetch")===true)))throw Error(t("operations.notCompleted"));
            return invoke<{path:string;sha256:string;verified:boolean}>("prefetch_release_asset",{url:source.assetUrl,fileName:source.assetName,expectedSha256:source.sha256,sourceId:source.id,...privateArgs(source)});
          });
          if(!asset.verified||asset.sha256.toLowerCase()!==source.sha256?.toLowerCase())throw new Error(t("operations.cachedInstallerInvalid"));
          const evidence=downloadedCache(source,asset);
          if(!evidence.ok)throw Error("Background download returned invalid cache evidence.");
          if(!pageDisposed) sources=sources.map(item=>sameReleaseAsset(item,source)&&executionBinding(item)===executionBinding(source)?mergeDownloadCache(item,source,evidence.fields):item);
          await recordOperation(source,"predownload","downloaded",installedVersionForComparison(source),source.version);
        }catch(error){outcome="partial";showSnackbar(t("automation.prefetchFailed",{name:appNameFor(source),error:messageOf(error)}),6000,"error");await recordOperation(source,"predownload","failed",installedVersionForComparison(source),source.version,error); }
        finally{prefetching=false;}
      }
      if(pageDisposed||options.cancelled?.())return "cancelled";
      await persistSources(true);
      if(pageDisposed||options.cancelled?.())return "cancelled";
      if(!options.notify&&options.allowAutomatic!==false){
        for(const id of targetIds){
          if(pageDisposed||options.cancelled?.())return "cancelled";
          if(anyOperationInFlight()||batchBusy){outcome="partial";break;}
          const source=sources.find(item=>item.id===id);
          const installed=source?installedVersions[id]:undefined;
          if(!source||!hasUpdate(source))continue;
          if(!options.jobId&&hasScheduledInstall(source))continue;
          const began=attempted.get(id)??Infinity;
          if(Date.parse(source.checkedAt)<began||!Number.isFinite(Date.parse(source.checkedAt))||(installedObservedAt[id]??0)<began){outcome="partial";continue;}
          if(!installed||isSelfPortable(source)||!batchUpdateCandidate(source)||!automaticCandidate(getSettings().plugins.automaticUpdates,source,installed,platform?.os)){if(options.jobId&&outcome==="completed")outcome="review-required";continue;}
          if(!await downloadAndOpen(source,false,installed)&&outcome==="completed")outcome="review-required";
        }
      }
      if(options.jobId&&options.allowAutomatic===true&&targets.some(source=>automaticReviewRequired(getSettings().plugins.automaticUpdates,source.id)))outcome="review-required";
      return pageDisposed||options.cancelled?.()?"cancelled":outcome;
    } catch (error) {
      if(pageDisposed||options.cancelled?.())return "cancelled";
      showSnackbar(t("errors.couldNotCompleteUpdateCheck", { error: messageOf(error) }), 6000, "error");
      return "partial";
    } finally {
      scheduledCheckRunning = false;
    }
  }

  function batchUpdateCandidate(source:TrackedSource):boolean{
    return lifecycleAllowed(source)&&!pageDisposed&&!checking.includes(source.id)&&!checkingInstalledIds.includes(source.id)&&!installedCheckErrors.includes(source.id)&&!isSelfPortable(source)&&typeof operationVersion(source)==="string"&&operationVersion(source)===installedVersionForComparison(source);
  }
  async function updateAllApps(): Promise<void> {
    if (batchBusy || scheduledCheckRunning || weeklyRunning || updateAllInProgress || anyOperationInFlight() || removeConfirmResolver) return;
    updateAllInProgress = true;
    downloading = "__update_all__";
    updateAllProgress = null;
    batchTransfer=null;batchTransferStatus="idle";
    updateAllCancelling=false;
    try {
      const manager = createUpdateAllManager({
        stillEligible:(source,reviewedInstalled)=>{
          const current=sources.find(item=>item.id===source.id);
          const persisted=getSettings().sources.find(item=>item.id===source.id);
          return !!current&&!!persisted&&executionBinding(persisted)===executionBinding(source)&&releaseSignature(persisted)===releaseSignature(source)&&sameReleaseAsset(persisted,source)&&operationVersion(current)===reviewedInstalled&&batchUpdateCandidate(current)&&installedSignature(current)===installedSignature(source)&&releaseSignature(current)===releaseSignature(source)&&sameReleaseAsset(current,source)&&getEligibleUpdates([current],installedVersions).length===1;
        },
        installedVersion:operationVersion,
        beginMutation:beginDownloadMutation,
    verifyManagedOutcome:verifyManagedInstallOutcome,
    onOutcome:recordDownloadOutcome,
        portableRetention: () => getSettings().portableRollbackRetention ?? 1,
    portableRetentionBudget:()=>getSettings().portableRollbackBudgetGiB??16,
        invoke,
        openPath: openInstaller,
        verifyArtifact:verifyDownloadArtifact,
        validateBeforeMutation:validateDownloadMutation,
        confirmManualClose:(source,reason)=>requestConfirm(t("download.manualClose",{app:appNameFor(source),reason}),{title:t("download.manualCloseTitle"),actionLabel:t("download.manualCloseAction")}),
        installedVersions,
        saveResumeSession: (source, session) => saveResumeSession(source, session as ResumeSession),
        deleteResumeSession:revokeResumeSession,
        confirmMajor: async majors => {
          const list = majors.map((item) => t("dialogs.majorUpdateItem", { appName: item.appName, from: item.from, to: item.to })).join("\n");
          return requestConfirm(t("dialogs.majorUpdatesConfirm", { list }), {
            title: t("dialogs.majorUpdatesTitle"),
            actionLabel: t("dialogs.majorUpdatesAction"),
          });
        },
        onProgress: progress => {
          if(progress.currentId!==updateAllProgress?.currentId){batchTransfer=null;batchTransferStatus="idle";}
          updateAllProgress = progress;
        },
        onTransferProgress:progress=>{if(updateAllProgress?.currentId===progress.downloadId)batchTransfer=progress;},
        onTransferStatus:(id,status)=>{if(updateAllProgress?.currentId===id)batchTransferStatus=status;},
      });
      activeUpdateAll=manager;
      const targets=sources.filter(batchUpdateCandidate);
      for(const source of getEligibleUpdates(targets,installedVersions))cancelOrdinaryInstallWatch(source.id);
      const result = await manager.run(targets);
      for (const item of result.results.filter((item) => !item.skipped)) {
        const reviewed=targets.find(source=>sameReleaseAsset(source,item.source));
        if(reviewed)sources=sources.map(source=>sameReleaseAsset(source,reviewed)&&executionBinding(source)===executionBinding(reviewed)?{...mergeDownloadCache(source,reviewed,item.source),...(item.cancelled?{}:{error:item.error??""})}:source);
        if(item.cancelled&&!item.reconciliationRequired)continue;
        if(item.ok||item.reconciliationRequired) {
          await checkInstalled(item.source,true);
          if(item.ok&&!item.source.portableDirectory) void watchForInstallCompletion(item.source);
        }
      }
      await persistSources();
      showSnackbar(result.summary, 8000, result.failed > 0 ? "error" : "info");
    } catch (error) {
      showSnackbar(t("errors.couldNotUpdateAllApps", { error: messageOf(error) }), 6000, "error");
    } finally {
      activeUpdateAll=null;
      updateAllCancelling=false;
      updateAllInProgress = false;
      downloading = null;
      updateAllProgress = null;
      batchTransfer=null;batchTransferStatus="idle";
      for(const source of sources)await maybeResumeApp(source);
    }
  }

  async function copySourceError(error: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(error);
      showSnackbar(t("snackbar.errorCopied"));
    } catch (copyError) {
      showSnackbar(t("errors.couldNotCopyError", { error: messageOf(copyError) }), 6000, "error");
    }
  }

  async function refreshSource(source: TrackedSource): Promise<void> {
    if(source.packageIdentity){await checkSource(source.id);return;}
    await Promise.all([checkSource(source.id), checkInstalled(source)]);
    scheduleStatusSave();
  }

  function installedSignature(source: TrackedSource): string {
    return JSON.stringify([source.url, source.portableDirectory, source.portableExecutable, source.appIdentifier,source.installerDirectory,source.trackingOnly,source.packageIdentity,source.nativeOptions?.rpmRepository,source.updateAuthority]);
  }

  function installedSourceIsCurrent(source: TrackedSource): boolean {
    const binding=installedSignature(source);
    return !pageDisposed&&isSettingsFileValid()&&sources.some(item=>item.id===source.id&&installedSignature(item)===binding)&&getSettings().sources.some(item=>item.id===source.id&&installedSignature(item)===binding);
  }

  function checkInstalled(source: TrackedSource,fresh=false): Promise<void> {
    const id=source.id;
    return installedChecks.run(id,installedSignature(source),{
      fresh,
      current:()=>installedSourceIsCurrent(source),
      execute:current=>checkInstalledImpl(source,current),
      start:()=>{
        delete installedObservedAt[id];
        libraryObservations.invalidate(id);
        if(!checkingInstalledIds.includes(id))checkingInstalledIds=[...checkingInstalledIds,id];
      },
      finish:()=>{
        checkingInstalledIds=checkingInstalledIds.filter(item=>item!==id);
        if(installedSourceIsCurrent(source)){
          if(installedVersions[id]!==undefined&&!installedCheckErrors.includes(id)&&(!source.packageIdentity||nativeInstalledComplete[id]===true)&&(!source.portableDirectory||managedObservationComplete(portableStates[id])))
          {
            installedObservedAt[id]=Date.now();
            if(!source.packageIdentity)libraryObservations.put(id,installedSignature(source),{version:installedVersions[id]!,portable:source.portableDirectory?$state.snapshot(portableStates[id]):undefined},installedObservedAt[id]);
          }
          scheduleStatusSave();
        }
      },
    });
  }

  async function checkInstalledImpl(source: TrackedSource, isCurrent: () => boolean): Promise<void> {
    installedCheckErrors = installedCheckErrors.filter((id) => id !== source.id);
    if(source.packageIdentity){
      installedVersions[source.id]=undefined;
      nativeInstalledComplete[source.id]=false;
      sources=sources.map(item=>item.id===source.id?{...item,nativeInstalledRevision:undefined}:item);
      if(!managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager))return;
      try{
        const observation=await observeNative(source.packageIdentity,"installed",isCurrent,source.nativeOptions?.rpmRepository);
        if(!observation)return;
        const {version,complete,revision}=observation;
        installedVersions[source.id]=version;
        if(version===undefined)throw new Error(t("nativeManagers.unknownInstalled"));
        nativeInstalledComplete[source.id]=complete;
        sources=sources.map(item=>item.id===source.id?{...item,nativeInstalledRevision:revision,lastKnownInstalledVersion:version??undefined,installedVersionSource:version?"detected":undefined,error:""}:item);
        if(version&&complete)await reconcileDetected(source,version);
      }catch(error){
        if(!isCurrent())return;
        installedCheckErrors=[...installedCheckErrors,source.id];
        sources=sources.map(item=>item.id===source.id?{...item,error:messageOf(error)}:item);
      }
      return;
    }
    if (source.portableDirectory) {
      if (!portableSupported()) {
        installedVersions[source.id] = undefined;
        delete portableStates[source.id];
        return;
      }
      installedVersions[source.id] = undefined;
      try {
        const state = await invoke<PortableState>("portable_state", { directory: source.portableDirectory, sourceId: source.id, sourceUrl: source.url });
        if (!isCurrent()) return;
        portableStates[source.id] = state;
        installedVersions[source.id] = state.version;
        if(state.isSelf&&state.version&&managedObservationComplete(state))await reconcileDetected(source,state.version);
      } catch (error) {
        if (!isCurrent()) return;
        delete portableStates[source.id];
        installedCheckErrors = [...installedCheckErrors, source.id];
        showSnackbar(messageOf(error), 6000, "error");
      }
      return;
    }
    if (!source.appIdentifier) {
      installedVersions[source.id] = undefined;
      return;
    }
    installedVersions[source.id] = undefined;
    try {
      const installedVersion = await invoke<string | null>("get_installed_app_version", {
        identifier: source.appIdentifier,
      });
      if (!isCurrent()) return;
      if(installedVersion!==null&&!validVersionIdentity(installedVersion))throw Error(t("sourceStatus.versionUnavailable"));
      installedVersions[source.id] = installedVersion;
      if (installedVersion?.trim()) { rememberInstalledVersion(source.id, installedVersion, "detected"); await reconcileDetected(source,installedVersion); }
      await maybeResumeApp(source);
    } catch (error) {
      if (!isCurrent()) return;
      installedCheckErrors = [...installedCheckErrors, source.id];
      showSnackbar(t("errors.couldNotCheckInstalled", { repo: source.repo, error: messageOf(error) }), 6000, "error");
    }
  }

  async function linkExisting(source:TrackedSource,preview:ExistingInstallation,manualVersion:string,review?:LocalEntry):Promise<void>{
    if(source.portableDirectory||source.packageIdentity||!installedSourceIsCurrent(source))throw new Error(t("installationLink.changed"));
    const version=reviewedInstalledVersion(preview,manualVersion);
    const reviewKey=releaseReviewKey(source,"existing-link");
    if(!validVersionIdentity(version))throw new Error(t("installationLink.invalidVersion"));
    await withCatalogMutation(async()=>{
      const latest=sources.find(item=>item.id===source.id);
      if(!latest||installedSignature(latest)!==installedSignature(source)||releaseSignature(latest)!==releaseSignature(source)||releaseReviewKey(latest,"existing-link")!==reviewKey)throw new Error(t("installationLink.changed"));
      const actual=await invoke<ExistingInstallation>("inspect_existing_installation",{path:preview.path});
      if(!sameInstallationReview(preview,actual))throw new Error(t("installationLink.changed"));
      if(review&&(!eligibleInventoryTarget(review,latest,platform?.os)||!verifyObservationPreview(review,actual,platform?.os)))throw new Error(t("installationLink.changed"));
      if(nativeBindingConflict(sources,source.id,actual.identifier,platform?.os))throw new Error(t("installationLink.duplicate"));
      const patch={appIdentifier:actual.identifier??undefined,trackingOnly:true,installerDirectory:undefined,lastKnownInstalledVersion:version,installedVersionSource:(actual.identifier?"detected":"manual") as "detected"|"manual",launchArguments:undefined,launchEnvironment:undefined};
      await updateSettings(current=>{
        const persisted=current.sources.find(item=>item.id===source.id);
        if(!persisted||installedSignature(persisted)!==installedSignature(source)||releaseSignature(persisted)!==releaseSignature(source)||releaseReviewKey(persisted,"existing-link")!==reviewKey)throw new Error(t("installationLink.changed"));
        if(nativeBindingConflict(current.sources,source.id,actual.identifier,platform?.os))throw new Error(t("installationLink.duplicate"));
        if(review&&!sameObservationReview(review,parseLocalInventory(current.plugins.localInventory).entries.find(item=>item.id===review.id)))throw new Error(t("installationLink.changed"));
        return {...current,sources:current.sources.map(item=>item.id===source.id?{...item,...patch}:item)};
      });
      sources=sources.map(item=>item.id===source.id?{...item,...patch}:item);
      deleteResumeSession(source.id);cancelOrdinaryInstallWatch(source.id);delete installedVersions[source.id];delete installedObservedAt[source.id];
    });
    const updated=sources.find(item=>item.id===source.id);if(updated)await checkInstalled(updated);
  }

  async function relocatePortable(source:TrackedSource,destination:string,active:()=>boolean):Promise<void>{
    if(!active()||!lifecycleAllowed(source)||!source.portableDirectory||!platform||!["windows","linux","macos"].includes(platform.os)||isSelfPortable(source)||!installedSourceIsCurrent(source)||portablePathConflicts(destination,source.id))throw Error(t("relocation.changed"));
    const directory=source.portableDirectory, binding=executionBinding(source),os=platform.os;
    if(sameOrNestedPortablePath(destination,directory,os)||sameOrNestedPortablePath(directory,destination,os))throw Error(t("relocation.changed"));
    await withCatalogMutation(async()=>{
      const current=sources.find(item=>item.id===source.id);
      if(!active()||!current||executionBinding(current)!==binding||!lifecycleAllowed(current)||portablePathConflicts(destination,source.id))throw Error(t("relocation.changed"));
      const result=await invoke<PortableState>("portable_relocate",{sourceId:source.id,sourceUrl:source.url,directory,destination});
      if(!result.version||!result.executable)throw Error(t("relocation.changed"));
      try{await updateSettings(current=>{
        if(!current.sources.some(item=>item.id===source.id&&executionBinding(item)===binding))throw Error(t("relocation.changed"));
        return {...current,sources:current.sources.map(item=>item.id===source.id?{...item,portableDirectory:destination,externalStatus:undefined}:item)};
      });}catch(e){throw Error(t("relocation.reconcile",{destination,error:messageOf(e)}));}
      sources=sources.map(item=>item.id===source.id?{...item,portableDirectory:destination,externalStatus:undefined}:item);
      delete installedVersions[source.id];delete installedObservedAt[source.id];delete portableStates[source.id];deleteResumeSession(source.id);cancelOrdinaryInstallWatch(source.id);
      showSnackbar(t("relocation.completed",{directory}),10000);
    });
    const updated=sources.find(item=>item.id===source.id);if(updated)await checkInstalled(updated);
  }

  async function adoptPortable(source:TrackedSource,preview:AdoptionPreview,executable:string,requestId:string):Promise<void>{
    if(!lifecycleAllowed(source)||platform?.os!=="windows"||isReleaseBlocked(source)||![".zip",".exe"].includes(verifiedImportFormat(source,"windows")??"")||!installedSourceIsCurrent(source))throw new Error(t("adoption.changed"));
    await withCatalogMutation(async()=>{
      const latest=sources.find(item=>item.id===source.id);
      if(!latest||isReleaseBlocked(latest)||releaseReviewKey(latest,"adoption")!==releaseReviewKey(source,"adoption")||preview.version!==latest.version)throw Error(t("adoption.changed"));
      if(portablePathConflicts(preview.directory,source.id))throw Error(t("portable.folderConflict"));
      const actual=await invoke<AdoptionPreview>("portable_adoption_commit",{requestId,sourceId:source.id,sourceUrl:source.url,directory:preview.directory,revision:preview.revision,executable});
      const patch={portableDirectory:actual.directory,portableExecutable:executable,trackingOnly:undefined,appIdentifier:undefined,installerDirectory:undefined,assetExtension:verifiedImportFormat(latest,"windows")!,lastKnownInstalledVersion:undefined,installedVersionSource:undefined};
      try{await updateSettings(current=>{
        if(!current.sources.some(item=>item.id===source.id&&releaseReviewKey(item,"adoption")===releaseReviewKey(source,"adoption")&&!isReleaseBlocked(item)))throw Error(t("adoption.changed"));
        return {...current,sources:current.sources.map(item=>item.id===source.id?{...item,...patch}:item)};
      });}catch(e){throw Error(t("adoption.reconcile",{directory:actual.directory,error:messageOf(e)}));}
      sources=sources.map(item=>item.id===source.id?{...item,...patch}:item);
      delete installedVersions[source.id];delete installedObservedAt[source.id];deleteResumeSession(source.id);cancelOrdinaryInstallWatch(source.id);
    });
    const updated=sources.find(item=>item.id===source.id);if(updated)await checkInstalled(updated);
  }

  async function importPortable(source:TrackedSource,preview:ImportPreview,requestId:string):Promise<void>{
    const os=platform?.os??"";
    if(!lifecycleAllowed(source)||!["linux","macos"].includes(os)||isReleaseBlocked(source)||verifiedImportFormat(source,os)!==preview.assetExtension||preview.version!==source.version||!installedSourceIsCurrent(source))throw Error(t("adoption.changed"));
    await withCatalogMutation(async()=>{
      const latest=sources.find(item=>item.id===source.id);
      if(!latest||isReleaseBlocked(latest)||releaseReviewKey(latest,"import")!==releaseReviewKey(source,"import")||portablePathConflicts(preview.directory,source.id))throw Error(t("adoption.changed"));
      const actual=await invoke<ImportPreview>("portable_import_commit",{requestId,sourceId:source.id,sourceUrl:source.url,original:preview.originalPath,destination:preview.directory,executable:preview.executable??null,revision:preview.revision});
      const patch={portableDirectory:actual.directory,portableExecutable:actual.executable??undefined,trackingOnly:undefined,appIdentifier:undefined,installerDirectory:undefined,assetExtension:actual.assetExtension,lastKnownInstalledVersion:undefined,installedVersionSource:undefined};
      try{await updateSettings(current=>{
        if(!current.sources.some(item=>item.id===source.id&&releaseReviewKey(item,"import")===releaseReviewKey(source,"import")&&!isReleaseBlocked(item)))throw Error(t("adoption.changed"));
        return {...current,sources:current.sources.map(item=>item.id===source.id?{...item,...patch}:item)};
      });}catch(e){throw Error(t("portableImport.reconcile",{directory:actual.directory,error:messageOf(e)}));}
      sources=sources.map(item=>item.id===source.id?{...item,...patch}:item);
      delete installedVersions[source.id];delete installedObservedAt[source.id];delete portableStates[source.id];deleteResumeSession(source.id);cancelOrdinaryInstallWatch(source.id);
    });
    const updated=sources.find(item=>item.id===source.id);if(updated)await checkInstalled(updated);
  }

  function rememberInstalledVersion(
    sourceId: string,
    version: string,
    source: "detected" | "manual",
  ): void {
    const normalized = version.trim();
    if (!normalized) return;
    const current = sources.find((item) => item.id === sourceId);
    if (source === "detected" && current?.installedVersionSource === "manual") return;
    sources = sources.map((item) =>
      item.id === sourceId
        ? { ...item, lastKnownInstalledVersion: normalized, installedVersionSource: source }
        : item,
    );
    if (source === "manual") {
      void persistSources();
    }
  }

  function operationVersion(source:TrackedSource):string|null|undefined{
    return observedOperationVersion({bound:!!(source.appIdentifier||source.portableDirectory),observed:installedVersions[source.id],uncertain:!installedSourceIsCurrent(source)||checkingInstalledIds.includes(source.id)||installedCheckErrors.includes(source.id)});
  }

  function installedVersionForComparison(source: TrackedSource): string | null {
    const detected = installedVersions[source.id];
    if (source.portableDirectory || source.packageIdentity) return detected ?? null;
    if (source.installedVersionSource === "manual" && source.lastKnownInstalledVersion) {
      return source.lastKnownInstalledVersion;
    }
    if (validVersionIdentity(detected)) return detected;
    if (detected === null && source.installedVersionSource !== "manual") return null;
    return source.lastKnownInstalledVersion ?? null;
  }

  function openInstalledVersionEditor(source: TrackedSource): void {
    installedVersionEditorOpenFor = source.id;
    installedVersionDraft = installedVersionForComparison(source) ?? "";
  }

  function saveManualInstalledVersion(source: TrackedSource): void {
    if(operationInFlight(source)||!installedSourceIsCurrent(source))return;
    const version = installedVersionDraft.trim();
    if (!validVersionIdentity(version)){showSnackbar(t("installationLink.invalidVersion"),6000,"error");return;}
    rememberInstalledVersion(source.id, version, "manual");
    installedVersionEditorOpenFor = null;
  }

  function clearManualInstalledVersion(source: TrackedSource): void {
    if(operationInFlight(source)||!installedSourceIsCurrent(source))return;
    sources = sources.map((item) =>
      item.id === source.id
        ? { ...item, lastKnownInstalledVersion: undefined, installedVersionSource: undefined }
        : item,
    );
    installedVersionEditorOpenFor = null;
    persistSources();
  }

  async function commitSourcePolicy(source:TrackedSource,change:(current:TrackedSource)=>TrackedSource):Promise<boolean>{
    if(operationInFlight(source)||!installedSourceIsCurrent(source))return false;
    const reviewed=JSON.stringify([executionBinding(source),releaseSignature(source),source.ignoredUntil,source.ignoreIndefinitely]);
    try{
      await withCatalogMutation(async()=>{
        await updateSettings(current=>{
          const item=current.sources.find(item=>item.id===source.id);
          if(!item||JSON.stringify([executionBinding(item),releaseSignature(item),item.ignoredUntil,item.ignoreIndefinitely])!==reviewed)throw Error(t("operations.notCompleted"));
          return {...current,sources:current.sources.map(item=>item.id===source.id?change(item):item)};
        });
      });
      return true;
    }catch(error){showSnackbar(t("errors.couldNotSaveCatalog",{error:messageOf(error)}),6000,"error");return false;}
  }

  function setUpdateChannel(source: TrackedSource, channel: UpdateChannel): void {
    if(operationInFlight(source)||!installedSourceIsCurrent(source))return;
    void commitSourcePolicy(source,item=>({...item,updateChannel:channel}));
  }

  function skipThisVersion(source: TrackedSource): void {
    const identity = releaseIdentity(source);
    if (!validVersionIdentity(identity) || operationInFlight(source) || checking.includes(source.id)) return;
    if (source.version === t("cards.unversionedRelease")) return;
    if (skippedReleaseIdentities(source).length >= maxSkippedVersions) {
      showSnackbar(t("detail.skipLimit"), 6000, "error");
      return;
    }
    void commitSourcePolicy(source,item=>skipVersion(item,identity)).then(ok=>{if(ok)showSnackbar(t("snackbar.versionSkipped",{version:identity,appName:appNameFor(source)}));});
  }

  function reconsiderSkippedVersion(source: TrackedSource, version: string): void {
    if (operationInFlight(source) || checking.includes(source.id)) return;
    void commitSourcePolicy(source,item=>unskipVersion(item,version));
  }

  function setNativePin(source:TrackedSource,pin:boolean):void{
    const version=installedVersions[source.id];
    if(!source.packageIdentity||operationInFlight(source)||checking.includes(source.id)||checkingInstalledIds.includes(source.id)||scheduledCheckRunning||pin&&(!validVersionIdentity(version)||nativeInstalledComplete[source.id]!==true||!managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager)))return;
    void commitSourcePolicy(source,item=>({...item,pinnedVersion:pin?version??undefined:undefined}));
  }

  function setVersionPin(source: TrackedSource, pin: boolean): void {
    if (operationInFlight(source) || checking.includes(source.id)) return;
    const installed = installedVersionForComparison(source);
    const identity = installed && !versionsEqual(installed, source.version) ? installed : releaseIdentity(source);
    if (pin && (!validVersionIdentity(identity) || identity === t("cards.unversionedRelease"))) return;
    void commitSourcePolicy(source,item=>({...item,pinnedVersion:pin?identity:undefined}));
  }

  function ignoreAppTemporarily(source: TrackedSource, days: number): void {
    if(operationInFlight(source)||!installedSourceIsCurrent(source))return;
    const until = new Date(Date.now() + days * 24 * 60 * 60 * 1000).toISOString();
    void commitSourcePolicy(source,item=>({...item,ignoredUntil:until,ignoreIndefinitely:false})).then(ok=>{if(ok)showSnackbar(t("snackbar.appIgnoredUntil",{appName:appNameFor(source),date:new Date(until).toLocaleDateString()}));});
  }

  function ignoreAppIndefinitely(source: TrackedSource): void {
    if(operationInFlight(source)||!installedSourceIsCurrent(source))return;
    void commitSourcePolicy(source,item=>({...item,ignoreIndefinitely:true,ignoredUntil:undefined})).then(ok=>{if(ok)showSnackbar(t("snackbar.appIgnoredIndefinitely",{appName:appNameFor(source)}));});
  }

  function restoreIgnoredApp(source: TrackedSource): void {
    if(operationInFlight(source)||!installedSourceIsCurrent(source))return;
    void commitSourcePolicy(source,item=>({...item,ignoredUntil:undefined,ignoreIndefinitely:false})).then(ok=>{if(ok)showSnackbar(t("snackbar.notificationsRestored",{appName:appNameFor(source)}));});
  }

  function installedVersionIsCurrent(source: TrackedSource): boolean {
    return isInstalledVersionCurrent(comparableInstalledVersion(source,installedVersionForComparison(source)) ?? installedVersionForComparison(source), source.normalizedVersion ?? source.version);
  }

  function markUpToDate(source: TrackedSource): void {
    if(operationInFlight(source)||!installedSourceIsCurrent(source))return;
    if (!validVersionIdentity(source.version) || source.releaseCheckSucceeded!==true || source.version === t("cards.unversionedRelease")) return;
    rememberInstalledVersion(source.id, source.version, "manual");
    persistSources();
  }

  function isInstalled(source: TrackedSource): boolean {
    return Boolean(installedVersionForComparison(source));
  }

  function operationInFlight(source: TrackedSource): boolean {
    return jobSaving || resumeLaunching || catalogMutationInProgress || nativeActionId!==null || prefetching || checkingInstalledSignature!==null || updateAllInProgress || downloading === source.id || uninstalling === source.id || verifying === source.id || launchingApp === source.id;
  }

  function anyOperationInFlight(): boolean {
    return jobSaving || resumeLaunching || catalogMutationInProgress || nativeActionId!==null || prefetching || checkingInstalledSignature!==null || downloading !== null || uninstalling !== null || verifying !== null || launchingApp !== null;
  }

  function needsManualVersionReview(source:TrackedSource):boolean{
    if(!lifecycleAllowed(source)||source.packageIdentity||source.trackingOnly||isSelfPortable(source)||!source.version||source.releaseCheckSucceeded!==true||isReleaseBlocked(source)||checkingInstalledIds.includes(source.id)||installedCheckErrors.includes(source.id))return false;
    const installed=installedVersionForComparison(source);
    if(!installed||versionsEqual(installed,source.version))return false;
    const normalized=comparableInstalledVersion(source,installed);
    return !normalized||Number.isNaN(compareVersions(normalized,source.normalizedVersion??source.version));
  }
  function actionFor(source:TrackedSource){
    return primaryAction({allowed:lifecycleAllowed(source),trackingOnly:source.trackingOnly===true,blocked:isReleaseBlocked(source),bound:!!(source.appIdentifier||source.portableDirectory),observed:installedVersions[source.id],uncertain:checkingInstalledIds.includes(source.id)||installedCheckErrors.includes(source.id),repair:!!source.portableDirectory&&isInstalled(source)&&!portableStates[source.id]?.executable&&!hasUpdate(source),update:hasUpdate(source),review:needsManualVersionReview(source)});
  }
  function canReplaceSelf(source:TrackedSource):boolean{return isSelfPortable(source)&&Boolean(selfPortable?.supportsSelfUpdate&&source.sha256&&/^v?\d+\.\d+\.\d+$/.test(source.releaseTag||source.version));}
  function installActionLabel(source: TrackedSource): string {
    if(!lifecycleAllowed(source))return t("trackedAuthority.delegated");
    if(isSelfPortable(source))return downloading===source.id?t("installAction.updating"):hasUpdate(source)?t(canReplaceSelf(source)?"portable.selfApply":"portable.selfDownload"):t("portable.selfTracked");
    if(downloading===source.id)return t(hasUpdate(source)?"installAction.updating":"installAction.installing");
    const labels={download:"actions.downloadAsset",install:"actions.install",update:"actions.update",repair:"portable.repair",review:"history.reviewUnknown",current:installedVersionIsCurrent(source)&&source.releaseCheckSucceeded===true?"sourceStatus.upToDate":"installAction.noEligibleUpdate",unknown:checkingInstalledIds.includes(source.id)?"installAction.checking":"sourceStatus.installationUnknown",blocked:"detail.releaseBlocked"};
    return t(labels[actionFor(source)]);
  }

  function canInstallOrUpdate(source: TrackedSource): boolean {
    if (!lifecycleAllowed(source) || source.packageIdentity || !isSettingsFileValid() || !source.assetUrl || isReleaseBlocked(source) || source.releaseCheckSucceeded !== true || checking.includes(source.id) || anyOperationInFlight()) return false;
    if (source.portableDirectory && (!portableSupported() || installedVersions[source.id] === undefined || installedCheckErrors.includes(source.id)||checkingInstalledIds.includes(source.id))) return false;
    if(source.portableDirectory&&installedVersions[source.id]===null&&!managedObservationComplete(portableStates[source.id]))return false;
    if(source.trackingOnly)return source.verificationStatus!=="failed"&&!(source.sha256&&source.hashVerified===false);
    if(source.appIdentifier&&(installedVersions[source.id]===undefined||installedCheckErrors.includes(source.id)||checkingInstalledIds.includes(source.id)||(typeof installedVersions[source.id]==="string"&&!installedVersions[source.id]?.trim())))return false;
    if (source.verificationStatus === "failed" || (source.hashVerified === false && (!source.portableDirectory || source.sha256))) return false;
    if (source.portableDirectory && isInstalled(source) && !portableStates[source.id]?.executable) return canRepairPortable(source)||hasUpdate(source);
    return ["install","update","review","repair"].includes(actionFor(source));
  }

  function canUninstall(source: TrackedSource): boolean {
    if (!lifecycleAllowed(source) || source.packageIdentity || source.trackingOnly || (!source.appIdentifier && !source.portableDirectory) || checking.includes(source.id) || checkingInstalledIds.includes(source.id) || installedCheckErrors.includes(source.id) || anyOperationInFlight()) return false;
    if(source.portableDirectory&&(isSelfPortable(source)||portableStates[source.id]?.version!==installedVersions[source.id]))return false;
    return typeof installedVersions[source.id]==="string"&&!!installedVersions[source.id]?.trim();
  }

  async function runPrimaryAction(source: TrackedSource): Promise<void> {
    if(weeklyRunning||scheduledCheckRunning)return;
    const current=sources.find(item=>item.id===source.id);
    if(!current||!installedSourceIsCurrent(source)||!sameReleaseAsset(current,source)||releaseSignature(current)!==releaseSignature(source)||!canInstallOrUpdate(current))return;
    if(actionFor(current)==="repair"){if(canRepairPortable(current))await repairPortable(current);return;}
    await downloadAndOpen(current);
  }

  async function verifySource(source: TrackedSource): Promise<void> {
    if (weeklyRunning||scheduledCheckRunning||!source.assetUrl || source.releaseCheckSucceeded===false || checking.includes(source.id) || anyOperationInFlight() || verifying) return;
    verifying = source.id;
    delete signatureReports[source.id];
    const binding=executionBinding(source),policy=signaturePolicy(source);
    let reviewed=cacheFields(source);
    const matches=(item:TrackedSource)=>!pageDisposed&&sameReleaseAsset(item,source)&&executionBinding(item)===binding&&item.releaseCheckSucceeded!==false;
    const cacheMatches=(item:TrackedSource,fields:CacheFields)=>JSON.stringify(cacheFields(item))===JSON.stringify(cacheFields(fields));
    const current=()=>sources.find(item=>matches(item)&&cacheMatches(item,reviewed));
    const publish=async(fields:CacheFields)=>{
      if(!current())return false;
      sources=sources.map(item=>matches(item)?mergeDownloadCache(item,reviewed,fields):item);
      reviewed=cacheFields(fields);
      await persistSources(true);
      return Boolean(current());
    };
    sources = sources.map(item=>matches(item)?{...item,error:""}:item);
    let checkingCache=false;
    try {
      await persistSources(true);
      if(!current())throw Error(t("operations.notCompleted"));
      let evidence:ReturnType<typeof downloadedCache>;
      if(source.downloadPath){
        checkingCache=true;
        const actual=await invoke<string>("hash_cached_release_asset",{path:source.downloadPath,url:source.assetUrl,fileName:source.assetName,sourceId:source.id,expectedSha256:source.sha256??null});
        evidence=recheckedCache(source,actual);
      }else{
        const downloaded=await invoke<unknown>("download_release_asset",{
          url:source.assetUrl,...privateArgs(source),fileName:source.assetName,expectedSha256:source.sha256??null,downloadId:source.id,sourceId:source.id,previousPath:null
        });
        evidence=downloadedCache(source,downloaded);
      }
      checkingCache=false;
      if(!await publish(evidence.fields))return;
      if(!evidence.ok){
        showSnackbar(t("snackbar.checksumVerificationFailed"),6000,"error");return;
      }
      const path=evidence.fields.downloadPath,actual=evidence.fields.downloadedSha256;
      if(!path||!actual||policy!==signaturePolicy(source))throw Error(t("operations.notCompleted"));
      const report=await invoke<SignatureReport>("verify_cached_release_signature",{path,url:source.assetUrl,fileName:source.assetName,sourceId:source.id,sourceUrl:source.url,reviewedVersion:source.version,expectedSha256:source.sha256??null,sha256:actual});
      if(!current()||policy!==signaturePolicy(source))return;
      signatureReports[source.id]={source:{...source},path,digest:actual,report,policy};
      const blocked=report.status==="invalid"||report.method==="openpgp-pinned"&&report.status!=="trusted";
      showSnackbar(blocked?report.detail:evidence.fields.hashVerified?t("snackbar.checksumVerified"):t("cards.calculatedLocally"),6000,blocked?"error":"info");
    } catch (error) {
      const failure=downloadVerificationFailure(messageOf(error));
      if(current()&&(checkingCache||failure)){
        try{await publish(failure??uncheckedCache(reviewed));}
        catch(saveError){showSnackbar(messageOf(saveError),6000,"error");}
      }
      if(current())setSourceError(source.id,t("errors.couldNotVerifyApp",{error:messageOf(error)}));
    } finally { verifying=null; }
  }

  async function uninstallApp(source: TrackedSource): Promise<void> {
    if (!canUninstall(source)) return;
    const appName = source.repo.split("/").at(-1) ?? source.repo;
    const from=installedVersions[source.id],binding=executionBinding(source);
    if(typeof from!=="string"||!from.trim()||weeklyRunning||scheduledCheckRunning)return;
    let reviewFingerprint:string|undefined;
    if(!source.portableDirectory){
      if(uninstalling||!source.appIdentifier)return;
      uninstalling=source.id;
      try{
        reviewFingerprint=await invoke<string>("review_direct_uninstall",{identifier:source.appIdentifier,sourceId:source.id,sourceUrl:source.url,expectedVersion:from});
      }catch(error){setSourceError(source.id,t("errors.couldNotUninstallApp",{error:messageOf(error)}));return;}
      finally{uninstalling=null;}
    }
    if (!(await requestConfirm(t("dialogs.uninstallExactConfirm", { appName,version:from }), { title: t("dialogs.uninstallApp"), actionLabel: t("actions.uninstall") }))) return;
    const current=sources.find(item=>item.id===source.id);
    if(!current||executionBinding(current)!==binding||installedVersions[source.id]!==from||weeklyRunning||scheduledCheckRunning||!canUninstall(current))return;
    source=current;
    uninstalling = source.id;
    libraryObservations.invalidate(source.id);
    cancelOrdinaryInstallWatch(source.id);
    sources = sources.map((item) => (item.id === source.id ? { ...item, error: "" } : item));
    let attemptId:string|undefined;
    try {
      await revokeResumeSession(source.id);
      await operationCoordinator.run(source.id,"uninstall",async()=>{
        attemptId=await beginOperationAttempt(source,"uninstall",from);
        return source.portableDirectory?invoke("portable_uninstall", { directory: source.portableDirectory, sourceId: source.id, sourceUrl: source.url,expectedVersion:from,retention:getSettings().portableRollbackRetention??1,retentionBudgetGib:getSettings().portableRollbackBudgetGiB??16 }):invoke("uninstall_app", { identifier: source.appIdentifier, sourceId:source.id, sourceUrl:source.url, expectedVersion:from,reviewFingerprint });
      });
      sources = sources.map((item) =>
        item.id === source.id
          ? { ...item, lastKnownInstalledVersion: undefined, installedVersionSource: undefined }
          : item,
      );
      await persistSources();
      installedVersions[source.id] = undefined;
      const began=Date.now();
      await checkInstalled(source,true);
      const removed=installedSourceIsCurrent(source)&&installedVersions[source.id]===null&&!installedCheckErrors.includes(source.id)&&(installedObservedAt[source.id]??0)>=began&&(!source.portableDirectory||managedReadbackMatches(portableStates[source.id],installedVersions[source.id],null));
      await finalizeOperationAttempt(attemptId,source,"uninstall",removed?"completed":"reconciliation-required",from);
      showSnackbar(removed?t("snackbar.appUninstalled",{appName}):t("operations.reconcile"),6000,removed?"info":"error");
    } catch (error) {
      setSourceError(source.id, t("errors.couldNotUninstallApp", { error: messageOf(error) }));
      if(attemptId)await checkInstalled(source,true);
      await finalizeOperationAttempt(attemptId,source,"uninstall",attemptId?"reconciliation-required":"failed",from,undefined,error);
    } finally {
      uninstalling = null;
    }
  }

  function hasUpdate(source: TrackedSource): boolean {
    if(source.packageIdentity)return managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager)&&nativeInstalledComplete[source.id]===true&&nativeUpdatesComplete[source.id]===true&&nativeVersionState(source,installedVersions[source.id])==="update-available";
    if(checkingInstalledIds.includes(source.id)||installedCheckErrors.includes(source.id))return false;
    if((source.appIdentifier||source.portableDirectory)&&typeof installedVersions[source.id]!=="string")return false;
    return hasTrackedVersionUpdate(source, installedVersionForComparison(source));
  }

  async function installHistoricalRelease(source: TrackedSource, release: Release, asset: ReleaseAsset, repair=false): Promise<void> {
    if (weeklyRunning||scheduledCheckRunning||!lifecycleAllowed(source)||!platform || !isSettingsFileValid() || anyOperationInFlight() || checking.includes(source.id) || isSelfPortable(source) || source.trackingOnly) return;
    const candidate = historicalSource(source,release,asset,platform);
    if (!candidate) throw new Error(t("detail.releaseBlockedHint"));
    if(repair&&!canRepairHistorical(source,release,asset,platform,operationVersion(source)))throw Error(t("history.verifyFailed"));
    if (candidate.portableDirectory && (installedVersions[source.id] === undefined || installedCheckErrors.includes(source.id))) return;
    const description = repair?t("portable.repairExactConfirm",{version:candidate.version}):candidate.portableDirectory ? t("history.confirmPortable",{version:candidate.version,asset:candidate.assetName}) :
      t("history.confirmInstaller",{version:candidate.version,asset:candidate.assetName});
    if (!(await requestConfirm(description,{title:t("history.heading"),actionLabel:t("history.install")}))) return;
    const current = sources.find(item => item.id === source.id);
    if (weeklyRunning||scheduledCheckRunning||!current || !platform || anyOperationInFlight() || checking.includes(source.id) ||
        installedSignature(current) !== installedSignature(source) || releaseSignature(current) !== releaseSignature(source) || executionBinding(current)!==executionBinding(source) || !lifecycleAllowed(current) || !isSettingsFileValid()) return;
    const target = historicalSource(current,release,asset,platform);
    if (!target || isSelfPortable(current)||repair&&!canRepairHistorical(current,release,asset,platform,operationVersion(current))) return;
    cancelOrdinaryInstallWatch(target.id);
    downloading = target.id; downloadStatus = "idle"; downloadProgress = null;
    try {
      const result = await downloadManager.downloadAndOpen(target,{historical:true,repair});
      if (!result.ok) {
        if (result.error !== t("download.cancelled")) setSourceError(target.id,result.error ?? t("errors.downloadFailed"));
        if(result.reconciliationRequired)await checkInstalled(current,true);
        return;
      }
      const began=Date.now();
      await checkInstalled(current,true);
      if (target.portableDirectory) {
        if (!installedSourceIsCurrent(current)||!managedReadbackMatches(portableStates[target.id],installedVersions[target.id],target.version)||installedCheckErrors.includes(target.id)||(installedObservedAt[target.id]??0)<began) throw new Error(t("history.verifyFailed"));
        showSnackbar(t("history.installed",{version:target.version}),6000);
      } else {
        showSnackbar(t("history.installerOpened"),8000);
        void watchForInstallCompletion({...target,appIdentifier:current.appIdentifier});
      }
    } finally {
      downloading = null; downloadStatus = "idle"; downloadProgress = null;
      await persistSources();
      const tracked=sources.find(item=>item.id===source.id);
      if(tracked)await maybeResumeApp(tracked);
    }
  }

  function canRepairPortable(source:TrackedSource):boolean{
    return Boolean(lifecycleAllowed(source)&&source.portableDirectory&&!isSelfPortable(source)&&source.sha256&&/^[a-f0-9]{64}$/i.test(source.sha256)&&installedVersions[source.id]===source.version&&portableStates[source.id]?.version===source.version&&!checkingInstalledIds.includes(source.id)&&source.releaseCheckSucceeded===true&&!isReleaseBlocked(source)&&source.assetUrl&&source.verificationStatus!=="failed"&&!installedCheckErrors.includes(source.id)&&!anyOperationInFlight()&&!checking.includes(source.id));
  }
  async function repairPortable(source:TrackedSource):Promise<void>{
    if(!canRepairPortable(source))return;
    if(!await requestConfirm(t("portable.repairExactConfirm",{version:source.version}),{title:t("portable.repair"),actionLabel:t("portable.repair")}))return;
    const current=sources.find(item=>item.id===source.id);
    if(!current||!installedSourceIsCurrent(source)||!sameReleaseAsset(current,source)||releaseSignature(current)!==releaseSignature(source)||!canRepairPortable(current))return;
    await downloadAndOpen(current,true);
  }
  async function downloadAndOpen(source: TrackedSource,repair=false,automaticFrom?:string,report?:(outcome:BatchOutcome,error?:string)=>void): Promise<boolean> {
    if(!automaticFrom&&(weeklyRunning||scheduledCheckRunning))return false;
    if(automaticFrom&&(!automaticCandidate(getSettings().plugins.automaticUpdates,source,automaticFrom,platform?.os)||installedVersions[source.id]!==automaticFrom||isSelfPortable(source)))return false;
    if(repair&&!canRepairPortable(source))return false;
    if(!repair&&!canInstallOrUpdate(source))return false;
    if (!isSettingsFileValid() || !source.assetUrl || isReleaseBlocked(source) || source.releaseCheckSucceeded === false || anyOperationInFlight() || checking.includes(source.id) || source.verificationStatus === "failed" ||
        (source.portableDirectory && (!portableSupported() || installedVersions[source.id] === undefined || installedCheckErrors.includes(source.id) || (source.sha256 && source.hashVerified === false)))) return false;
    if(!repair&&!automaticFrom&&needsManualVersionReview(source)){
      if(!await requestConfirm(t("history.unknownConfirm",{installed:installedVersionForComparison(source)??"",version:source.version}),{title:t("history.reviewUnknown"),actionLabel:t("history.install")})){report?.("cancelled");return false;}
      const current=sources.find(item=>item.id===source.id);
      if(!current||!needsManualVersionReview(current)||!canInstallOrUpdate(current)||!sameReleaseAsset(current,source)||installedSignature(current)!==installedSignature(source))return false;
    }
    const selfUpdate = isSelfPortable(source);
    const replaceSelf = canReplaceSelf(source);
    if (selfUpdate && !(await requestConfirm(t(replaceSelf?"portable.selfApplyConfirm":"portable.selfUpdateConfirm"), { actionLabel: t(replaceSelf?"portable.selfApply":"portable.selfDownload") }))) return false;
    if (anyOperationInFlight() || !sources.some((item) => item.id === source.id &&
        installedSignature(item) === installedSignature(source) && releaseSignature(item)===releaseSignature(source) && sameReleaseAsset(item,source) && item.releaseCheckSucceeded!==false && !isReleaseBlocked(item))) return false;
    cancelOrdinaryInstallWatch(source.id);
    libraryObservations.invalidate(source.id);
    downloading = source.id;
    downloadStatus = "idle";
    downloadProgress = null;
    sources = sources.map((item) =>
      item.id === source.id
        ? { ...item, error: "" }
        : item,
    );
    let successfulTransfer=false;
    try {
      if(automaticFrom){
        deferredAutomatic.delete(source.id);
        await persistSources(true);
        const stopped=await invoke<boolean>("check_automatic_constraints",{sourceId:source.id,installedVersion:automaticFrom,assetUrl:source.assetUrl,assetName:source.assetName,sha256:source.sha256});
        if(stopped!==true){
          if(stopped===false)deferredAutomatic.set(source.id,{binding:executionBinding(source),offer:automaticOffer(source),at:Date.now()});
          return false;
        }
      }
      const result = await downloadManager.downloadAndOpen(source, { downloadOnly: selfUpdate, stageOnly:replaceSelf,repair,automaticFrom });
      successfulTransfer=result.ok;
      sources=sources.map(item=>sameReleaseAsset(item,source)&&executionBinding(item)===executionBinding(source)?mergeDownloadCache(item,source,result.source):item);
      await persistSources();
      if (!result.ok) {
        report?.(result.reconciliationRequired?"reconciliation-required":result.error===t("download.cancelled")?"cancelled":"failed",result.error);
        if (result.error !== t("download.cancelled")) setSourceError(source.id, result.error ?? t("errors.downloadFailed"));
        if (source.portableDirectory) await checkInstalled(source,true);
        return false;
      }
      if(!automaticFrom)await checkInstalled(source,true);
      if (replaceSelf) {
        if(!result.source.hashVerified||!result.source.downloadPath||!source.sha256)throw new Error(t("portable.selfNeedsChecksum"));
        await invoke("start_portable_self_update",{sourceUrl:source.url,tag:source.releaseTag||source.version,assetName:source.assetName,path:result.source.downloadPath,sha256:source.sha256});
      } else if (selfUpdate) showSnackbar(t("portable.selfUpdateDownloaded"), 10000);
      else if(source.trackingOnly)showSnackbar(t("installationLink.downloaded"),6000);
      else if (!source.portableDirectory) void watchForInstallCompletion(source);
      report?.(source.trackingOnly||selfUpdate?"downloaded-only":source.portableDirectory?"verified":"installer-opened");
      return true;
    } catch (error) {
      const message = messageOf(error);
      report?.(successfulTransfer?"reconciliation-required":message===t("download.cancelled")?"cancelled":"failed",message);
      if (message !== t("download.cancelled")) {
        setSourceError(source.id, t("errors.downloadError", { error: message }));
        if(replaceSelf)await recordOperation(source,"self-update","failed",selfPortable?.version,source.version,error);
      }
      return false;
    } finally {
      downloading = null;
      downloadStatus = "idle";
      downloadProgress = null;
      const tracked=sources.find(item=>item.id===source.id);
      if(tracked)await maybeResumeApp(tracked);
      await persistSources();
    }
  }

  function watchForInstallCompletion(source:TrackedSource):void{
    startOrdinaryInstallWatch(source,source.normalizedVersion??source.version);
  }

  async function requestDownloadControl(source:TrackedSource,action:"pause"|"resume"|"cancel"):Promise<void>{
    if(pageDisposed||downloading!==source.id)return;
    const attempt=downloadManager.activeAttempt(source.id);
    if(!attempt)return;
    const before=downloadManager.getState(source.id).status;
    if(before!=="control-unknown"&&(action==="pause"?before!=="downloading":action==="resume"?before!=="paused":before!=="downloading"&&before!=="paused"))return;
    await downloadManager[action](source.id);
    if(pageDisposed||downloading!==source.id||downloadManager.activeAttempt(source.id)!==attempt)return;
    const state=downloadManager.getState(source.id);
    if(state.error&&["downloading","paused","control-unknown"].includes(state.status))showSnackbar(state.error,6000,"error");
  }

  async function reopenDownloaded(source: TrackedSource): Promise<void> {
    if (!lifecycleAllowed(source)||source.trackingOnly||source.portableDirectory || !source.downloadPath || isReleaseBlocked(source) || anyOperationInFlight() || checking.includes(source.id) || source.releaseCheckSucceeded!==true || !installedSourceIsCurrent(source) || !sources.some(item=>sameReleaseAsset(item,source)&&executionBinding(item)===executionBinding(source)&&releaseSignature(item)===releaseSignature(source)&&item.releaseCheckSucceeded===true&&!isReleaseBlocked(item))) return;
    if(source.verificationStatus==="failed" || (source.sha256 && source.hashVerified===false)) {
      showSnackbar(t("operations.cachedInstallerInvalid"),6000,"error");return;
    }
    const digest = source.sha256 ?? source.downloadedSha256;
    if(!digest || !/^[a-f0-9]{64}$/i.test(digest)) {
      showSnackbar(t("operations.cachedInstallerInvalid"),6000,"error");return;
    }
    cancelOrdinaryInstallWatch(source.id);
    downloading=source.id;
    const from=operationVersion(source),kind:OperationKind=from?"update":"install",to=source.normalizedVersion??source.version;
    let attemptId:string|undefined;
    try {
      await operationCoordinator.run(source.id,kind,async()=>{
        await validateDownloadMutation(source);
        attemptId=await beginOperationAttempt(source,kind,from,to);
        await openInstaller(source.downloadPath!,digest,source);
      });
      sources=sources.map(item=>item.id===source.id?{...item,error:""}:item);
      await finalizeOperationAttempt(attemptId,source,kind,"installer-opened",from,to);
      void watchForInstallCompletion(source);
    } catch (error) {
      if(attemptId)await finalizeOperationAttempt(attemptId,source,kind,"reconciliation-required",from,to,error);
      if(historyError(error)==="checksum"){
        sources=sources.map(item=>item.id===source.id?{...item,downloadPath:undefined,downloadedSha256:undefined,hashVerified:undefined,verificationStatus:item.sha256?"pending":"unavailable"}:item);
      }
      setSourceError(source.id,t("errors.couldNotOpenInstaller",{error:messageOf(error)}));
    } finally { downloading=null;await persistSources();const tracked=sources.find(item=>item.id===source.id);if(tracked)await maybeResumeApp(tracked); }
  }

  async function removeSource(source: TrackedSource,confirmed=false): Promise<boolean> {
    if (operationInFlight(source)) return false;
    if (!confirmed&&!(await requestConfirm(t("dialogs.removeConfirm", { repo: source.repo })))) return false;
    if (operationInFlight(source)||!installedSourceIsCurrent(source)) return false;
    try {
      await withCatalogMutation(async()=>{
        await updateSettings(current=>removeTrackedSource(current,source.id,source.url));
        deleteResumeSession(source.id);
        cancelOrdinaryInstallWatch(source.id);
        sources=sources.filter(item=>item.id!==source.id);
        delete portableStates[source.id];
        delete installedVersions[source.id];
        delete installedObservedAt[source.id];
        delete nativeInstalledComplete[source.id];
        delete nativeUpdatesComplete[source.id];
        installedCheckErrors=installedCheckErrors.filter(id=>id!==source.id);
        const nextSelection=new Set(selectedAppIds);
        nextSelection.delete(source.id);
        selectedAppIds=nextSelection;
        selectionMode=nextSelection.size>0;
        appPinned=new Set([...appPinned].filter(id=>id!==source.id));
        favoriteIds=new Set([...favoriteIds].filter(id=>id!==source.id));
        organization=normalizeOrganization(organization,sources.map(item=>item.id));
        if(selectedSourceId===source.id)selectedSourceId=null;
      });
      return true;
    } catch(error) {
      showSnackbar(t("errors.couldNotSaveCatalog",{error:messageOf(error)}),6000,"error");
      return false;
    }
  }

  function detailReleaseLink(source: TrackedSource): string | undefined {
    try {
      const { provider, reference } = resolveProvider(source.url, source.privateProvider);
      return storedReleasePageUrl(provider, reference, source.releaseTag, source.releasePageUrl);
    } catch {
      // An unavailable or malformed provider must not turn a stored URL into an exact-release link.
      return undefined;
    }
  }

  async function openDetailLink(url: string): Promise<void> {
    try { await openUrl(url); }
    catch (error) { showSnackbar(messageOf(error), 6000, "error"); }
  }

  async function openPortableFolder(source: TrackedSource): Promise<void> {
    if (!source.portableDirectory) return;
    try {
      await invoke<void>("portable_open_folder", { directory: source.portableDirectory, sourceId: source.id, sourceUrl: source.url });
    } catch (error) { showSnackbar(messageOf(error), 6000, "error"); }
  }

  function releaseDateLabel(value?: string): string {
    return formatReleaseDate(value,t("status.dateUnavailable"));
  }

  function sourceStatusKey(source: TrackedSource): string {
    if (checking.includes(source.id)||checkingInstalledIds.includes(source.id)) return "sourceStatus.checking";
    if(source.packageIdentity&&!managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager))return "nativeManagers.disabled";
    if (source.error) return "sourceStatus.error";
    if(source.packageIdentity){
      if(installedCheckErrors.includes(source.id)||nativeInstalledComplete[source.id]!==true)return "nativeManagers.unknownInstalled";
      const state=nativeVersionState(source,installedVersions[source.id]);
      if((state==="up-to-date"||state==="update-available")&&nativeUpdatesComplete[source.id]!==true)return "nativeManagers.installedUnconfirmedUpdates";
      const labels={unknown:"nativeManagers.unknownInstalled","not-installed":"sourceStatus.notInstalled",installed:"nativeManagers.installedUnconfirmedUpdates","up-to-date":"nativeManagers.noReportedUpdates","update-available":"sourceStatus.updateAvailable",blocked:"detail.releaseBlocked"};
      return labels[state];
    }
    return directStatus({
      installed:installedVersions[source.id],
      manual:!source.portableDirectory&&source.installedVersionSource==="manual"&&!!source.lastKnownInstalledVersion,
      bound:!!(source.appIdentifier||source.portableDirectory),
      checking:false,failed:installedCheckErrors.includes(source.id)||!!source.portableDirectory&&installedVersions[source.id]===null&&!managedObservationComplete(portableStates[source.id]),
      releaseKnown:source.releaseCheckSucceeded===true,blocked:isReleaseBlocked(source),
      repair:!!source.portableDirectory&&isInstalled(source)&&!portableStates[source.id]?.executable,
      update:hasUpdate(source),current:installedVersionIsCurrent(source)
    });
  }
  function sourceStatusLabel(source: TrackedSource): string {
    return t(sourceStatusKey(source));
  }
  function installedEvidenceLabel(source:TrackedSource):string{
    return t(versionEvidenceLabel({manual:!source.packageIdentity&&!source.portableDirectory&&source.installedVersionSource==="manual",observed:installedVersions[source.id],checking:checkingInstalledIds.includes(source.id),failed:installedCheckErrors.includes(source.id),complete:source.packageIdentity?nativeInstalledComplete[source.id]===true:source.portableDirectory?managedObservationComplete(portableStates[source.id]):true}));
  }

  // Selection follows the currently visible list, never a hidden destructive target.
  $effect(()=>{
    const next=retainVisibleSelection(selectedAppIds,visibleSources.map(source=>source.id));
    if(next.size!==selectedAppIds.size){selectedAppIds=next;selectionMode=next.size>0;if(!next.size)showActionsSheet=false;}
  });

  function toggleSelection(sourceId: string): void {
    if(!visibleSources.some(source=>source.id===sourceId))return;
    const newSelection = new Set(selectedAppIds);
    if (newSelection.has(sourceId)) {
      newSelection.delete(sourceId);
    } else {
      newSelection.add(sourceId);
    }
    selectedAppIds = newSelection;
    selectionMode = newSelection.size > 0;
  }

  function selectAll(): void {
    selectedAppIds = new Set(visibleSources.map((s) => s.id));
    selectionMode = selectedAppIds.size>0;
  }

  function clearSelection(): void {
    selectedAppIds = new Set();
    selectionMode = false;
  }

  function isSelected(sourceId: string): boolean {
    return selectedAppIds.has(sourceId);
  }

  async function toggleLibraryPreference(key:"pinned"|"favorites",sourceId:string):Promise<void>{
    if(!ready||catalogMutationInProgress||organizationBusy)return;
    const source=sources.find(item=>item.id===sourceId);
    if(!source)return;
    try{
      await updateSettings(current=>{
        if(!current.sources.some(item=>item.id===sourceId&&item.url===source.url))throw Error(t("operations.notCompleted"));
        const next=new Set(normalizePreferenceIds(current.plugins[key],current.sources.map(item=>item.id)));
        if(next.has(sourceId))next.delete(sourceId);else next.add(sourceId);
        return {...current,plugins:{...current.plugins,[key]:[...next]}};
      });
      const ids=new Set(normalizePreferenceIds(getSetting("plugins."+key),getSettings().sources.map(item=>item.id)));
      if(key==="pinned")appPinned=ids;else favoriteIds=ids;
    }catch(error){showSnackbar(t(key==="pinned"?"snackbar.savePinnedError":"snackbar.saveFavoritesError",{error:messageOf(error)}),6000,"error");}
  }

  function setPrimaryView(view: "all" | "ignored"): void {
    if(!ready||!isSettingsFileValid())return;
    const request=++primaryViewRequest;
    void setSetting("plugins.applicationView",view).then(()=>{
      if(!pageDisposed&&request===primaryViewRequest)transientPrimaryView=undefined;
    }).catch(error=>{
      if(!pageDisposed)showSnackbar(t("errors.couldNotSaveViewPreference",{error:messageOf(error)}),6000,"error");
    });
  }

  function toggleFavorite(sourceId: string): void {
    void toggleLibraryPreference("favorites",sourceId);
  }

  function isFavorite(sourceId: string): boolean {
    return favoriteIds.has(sourceId);
  }

  function togglePin(sourceId: string): void {
    void toggleLibraryPreference("pinned",sourceId);
  }

  function isPinned(sourceId: string): boolean {
    return appPinned.has(sourceId);
  }

  function hasCategory(sourceId: string, category: string): boolean {
    return appCategories[sourceId]?.includes(category) ?? false;
  }

  function showBatchSummary(summary:BatchOperationSummary):void{
    const {completed,failed,skipped,total}=summary;
    lastBatch=summary;
    const count=(outcome:BatchOutcome)=>summary.results.filter(row=>(row.outcome??(row.skipped?"skipped":row.ok?"verified":"failed"))===outcome).length;
    const message=summary.results.some(row=>row.outcome==="verified"||row.outcome==="installer-opened"||row.outcome==="downloaded-only"||row.outcome==="reconciliation-required")?t("batch.outcomeSummary",{verified:count("verified"),opened:count("installer-opened"),downloaded:count("downloaded-only"),review:count("reconciliation-required"),failed:count("failed"),cancelled:count("cancelled"),skipped:count("skipped")}):t("batch.summary",{completed,failed,skipped,total,itemWord:t(total===1?"batch.app":"batch.apps")});
    showSnackbar(message,6000,failed>0?"error":"info");
    clearSelection();
    showActionsSheet=false;
  }
  async function batchDelete(): Promise<void> {
    const targets=visibleSources.filter(source=>selectedAppIds.has(source.id));
    if (!targets.length) return;
    if (!(await requestConfirm(t("dialogs.batchDeleteConfirm", { count: targets.length })+"\n\n"+targets.map(source=>source.repo).join("\n")))) return;
    if(!targets.every(source=>selectedAppIds.has(source.id)&&visibleSources.some(item=>item.id===source.id))){showSnackbar(t("operations.notCompleted"),6000,"error");return;}
    const reviewed=new Map(targets.map(source=>[source.id,source]));
    const summary = await runBatchOperation(
      reviewed.keys(),
      async (id: string): Promise<BatchOperationResult> => {
        const source = reviewed.get(id);
        if (!source) {
          return { sourceId: id, ok: false, skipped: true, skipReason: t("batch.skipReason.notFound") };
        }
        try {
          if(!installedSourceIsCurrent(source)||!sources.some(item=>item.id===id&&releaseSignature(item)===releaseSignature(source)))return {sourceId:id,ok:false,error:t("operations.notCompleted")};
          const removed=await removeSource(source,true);
          return { sourceId: id, ok: removed, error: removed?undefined:t("operations.notCompleted") };
        } catch (error: unknown) {
          return {
            sourceId: id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          };
        }
      },undefined,selectedControl(),
    );

    showBatchSummary(summary);
  }

  async function batchCheckRelease(): Promise<void> {
    if (!selectedAppIds.size || scheduledCheckRunning || anyOperationInFlight()) return;
    scheduledCheckRunning=true;
    try {

    const summary = await nativeInventoryBatch.withBatch(()=>runBatchOperation(
      selectedAppIds,
      async (id: string): Promise<BatchOperationResult> => {
        const source = sources.find((s) => s.id === id);
        if (!source) {
          return { sourceId: id, ok: false, skipped: true, skipReason: t("batch.skipReason.notFound") };
        }
        try {
          if(source.packageIdentity&&!managerEnabled(getSettings().plugins.nativeManagers,source.packageIdentity.manager))return {sourceId:id,ok:false,skipped:true,skipReason:t("nativeManagers.disabled")};
          if(!platform||operationInFlight(source)||pageDisposed)return {sourceId:id,ok:false,skipped:true,skipReason:t("operations.notCompleted")};
          await checkSource(id);
          const current=sources.find(item=>item.id===id);
          const ok=!!current&&releaseSignature(current)===releaseSignature(source)&&current.releaseCheckSucceeded===true;
          return {sourceId:id,ok,error:ok?undefined:current?.error||t("operations.notCompleted")};
        } catch (error: unknown) {
          return {
            sourceId: id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          };
        }
      },
      (progress) => showSnackbar(
        t("batch.progress", { completed: progress.completed, total: progress.total, status: t("batch."+progress.status) }),
        3000,
        progress.status === "failed" ? "error" : "info",
      ),selectedControl(),
    ));

    showBatchSummary(summary);
    } finally {scheduledCheckRunning=false;await persistSources();}
  }

  function directReviewBinding(source:TrackedSource):string{
    const detected=installedVersions[source.id];
    return JSON.stringify([installedSignature(source),releaseSignature(source),source.launchArguments,source.launchEnvironment,source.installedVersionSource,installedVersionForComparison(source),detected===undefined?"unknown":detected===null?"absent":"present",detected,source.releaseCheckSucceeded,source.verificationStatus,source.sha256,source.hashVerified]);
  }

  async function batchInstallOrUpdate():Promise<void>{
    const selected=[...selectedAppIds];
    if(!selected.length)return;
    const plans=new Map<string,{source:TrackedSource;native?:NativeActionReview;directBinding?:string;directAction?:ReturnType<typeof actionFor>}>();
    for(const id of selected){
      const source=sources.find(item=>item.id===id);
      if(!source)continue;
      if(source.packageIdentity){
        const native=canReviewNativeAction(source)?reviewNativeInstallOrUpdate(source,nativeObservationState(source)):undefined;
        if(native)plans.set(id,{source,native});
      }else if(canInstallOrUpdate(source)&&!isSelfPortable(source))plans.set(id,{source,directBinding:directReviewBinding(source),directAction:actionFor(source)});
    }
    if(!plans.size){showSnackbar(t("batch.skipReason.notInstallable"));return;}
    // Show exact operations rather than authorizing everything in a changing selection.
    // Large selections are split deliberately so the review remains readable.
    if(plans.size>50){showSnackbar(t("batch.reviewLimit",{max:50}),6000,"error");return;}
    const review=[...plans.values()].map(({source,native})=>native?nativeReviewMessage(native):
      t("batch.directReview",{repo:source.repo,version:source.version,asset:source.assetName,operation:installActionLabel(source)}));
    if(!await requestConfirm(t("batch.confirmOperations",{count:plans.size,skipped:selected.length-plans.size,list:review.join("\n\n")}),{actionLabel:t("dialogs.continue")}))return;
    const summary=await runBatchOperation(selected,async id=>{
      const reviewed=plans.get(id),current=sources.find(item=>item.id===id);
      if(!reviewed||!current)return {sourceId:id,ok:false,skipped:true,skipReason:t("batch.skipReason.notInstallable")};
      if(reviewed.native){
        const result=await performNativeAction(current,reviewed.native.kind,reviewed.native);
        return {sourceId:id,ok:result==="completed",skipped:result==="blocked"||result==="cancelled",outcome:result==="completed"?"verified":result==="blocked"?"skipped":result==="cancelled"?"cancelled":result==="reconciliation-required"?"reconciliation-required":"failed",
          error:result==="reconciliation-required"?t("operations.reconcile"):result==="failed"?t("operations.notCompleted"):undefined};
      }
      if(pageDisposed||!canInstallOrUpdate(current)||isSelfPortable(current)||directReviewBinding(current)!==reviewed.directBinding||!sameReleaseAsset(current,reviewed.source)||!reviewedPrimaryAction(reviewed.directAction,actionFor(current),canRepairPortable(current)))
        return {sourceId:id,ok:false,skipped:true,skipReason:t("operations.notCompleted")};
      let outcome:BatchOutcome="failed",detail:string|undefined;
      const ok=await downloadAndOpen(current,reviewed.directAction==="repair",undefined,(status,error)=>{outcome=status;detail=error;});
      return {sourceId:id,ok,outcome,skipped:(outcome as BatchOutcome)==="cancelled",error:ok?undefined:detail??t("operations.notCompleted")};
    },progress=>showSnackbar(t("batch.progress",{completed:progress.completed,total:progress.total,status:t("batch."+progress.status)}),3000,progress.status==="failed"?"error":"info"),selectedControl());
    showBatchSummary(summary);
  }

  async function batchPreference(key:"pinned"|"favorites",enabled:boolean):Promise<void>{
    if(!selectedAppIds.size||!ready||!isSettingsFileValid()||anyOperationInFlight()||scheduledCheckRunning)return;
    const targets=[...selectedAppIds];
    const missing=(id:string)=>({sourceId:id,ok:false,skipped:true,skipReason:t("batch.skipReason.notFound")});
    const unchanged=(id:string)=>({sourceId:id,ok:true,skipped:true});
    const results=new Map<string,BatchOperationResult>();
    try {
      await withCatalogMutation(async()=>{
        await updateSettings(current=>{
          const existing=new Set(current.sources.map(source=>source.id));
          const saved=current.plugins[key];
          const next=new Set(Array.isArray(saved)?saved.filter((id):id is string=>typeof id==="string"&&existing.has(id)):[]);
          results.clear();
          for(const id of targets){
            if(!existing.has(id)){results.set(id,missing(id));continue;}
            if(next.has(id)===enabled){results.set(id,unchanged(id));continue;}
            if(enabled)next.add(id);else next.delete(id);
            results.set(id,{sourceId:id,ok:true});
          }
          return {...current,plugins:{...current.plugins,[key]:[...next]}};
        });
        const saved=getSettings().plugins[key];
        const ids=new Set(Array.isArray(saved)?saved.filter((id):id is string=>typeof id==="string"):[]);
        if(key==="pinned")appPinned=ids;else favoriteIds=ids;
      });
      showBatchSummary(await runBatchOperation(targets,async id=>results.get(id)??missing(id)));
    }catch(error){showSnackbar(messageOf(error),6000,"error");}
  }
  const batchPin=()=>batchPreference("pinned",true);
  const batchUnpin=()=>batchPreference("pinned",false);
  const batchFavorite=()=>batchPreference("favorites",true);
  const batchUnfavorite=()=>batchPreference("favorites",false);

  function openFilterSheet(): void {
    showViewsMenu = false;
    showFilterSheet = true;
  }

  function closeFilterSheet(): void {
    showFilterSheet = false;
  }

  function applyFilters(): void {
    closeFilterSheet();
  }

  function clearFilters(persistView=true): void {
    filterName = "";
    filterAuthor = "";
    filterAppId = "";
    filterUpdatedOnly = false;
    filterNotInstalledOnly = false;
    filterSource = "";
    filterCategory = ""; filterSystemCategory = ""; filterTag = ""; filterIntelOnly=false; filterDiscontinued=false; filterCheckFailures=false; filterFavorites=false; filterRecent=false;
    filter = "";
    if(persistView)setPrimaryView("all");
    else{primaryViewRequest++;transientPrimaryView="all";}
  }

  const hasActiveFilters = $derived(
    Boolean(
      filter.trim() ||
        filterName ||
        filterAuthor ||
        filterAppId ||
        filterUpdatedOnly ||
        filterNotInstalledOnly ||
        filterSource ||
        filterCategory || filterSystemCategory || filterTag ||
        primaryView !== "all" ||
        filterIntelOnly ||
        filterDiscontinued ||
        filterCheckFailures ||
        filterFavorites ||
        filterRecent,
    ),
  );

  function persistSort(patch:Partial<LibrarySort>): void {
    if(!ready||!isSettingsFileValid())return;
    void updateSettings(current=>({...current,plugins:{...current.plugins,sort:patchLibrarySort(current.plugins.sort,patch)}})).catch(error=>{
      if(!pageDisposed)showSnackbar(t("errors.couldNotSaveSortPreferences",{error:messageOf(error)}),6000,"error");
    });
  }

  function setSortBy(newSortBy: LibrarySort["sortBy"]): void {persistSort({sortBy:newSortBy});}
  function setSortDirection(newDirection: LibrarySort["sortDirection"]): void {persistSort({sortDirection:newDirection});}

  const sortOptions: { value: "name" | "author" | "lastUpdated" | "updateStatus" | "pinned" | "favorites" | "provider"; label: string }[] = [
    { value: "name", label: t("menus.sortByName") },
    { value: "author", label: t("menus.sortByAuthor") },
    { value: "lastUpdated", label: t("menus.sortByLastUpdated") },
    { value: "updateStatus", label: t("menus.sortByUpdateStatus") },
    { value: "pinned", label: t("menus.sortByPinned") },
    { value: "favorites", label: t("menus.favorites") },
    { value: "provider", label: t("organization.provider") },
  ];


  const allCategories = $derived(
    [...organization.categories].sort(),
  );

  const allSources = $derived([...new Set(sources.flatMap(s=>{try{return [new URL(s.url).hostname];}catch{return [];}}))].sort());
  const allTags = $derived(tagOptions(organization));
  let lastFilterView:string|undefined;
  function filterPreferences(){
    return { name:filterName,author:filterAuthor,appId:filterAppId,source:filterSource,category:filterCategory,systemCategory:filterSystemCategory,tag:filterTag,updated:filterUpdatedOnly,notInstalled:filterNotInstalledOnly,intel:filterIntelOnly,discontinued:filterDiscontinued,failures:filterCheckFailures,favorites:filterFavorites,recent:filterRecent };
  }
  function applyReviewedLibraryFilters(value:unknown){
      const saved=value as Record<string,unknown>|undefined;
      const str = (key:string) => typeof saved?.[key] === "string" ? String(saved[key]).slice(0,256) : "";
      const bool = (key:string) => saved?.[key] === true;
      filterName=str("name"); filterAuthor=str("author"); filterAppId=str("appId"); filterSource=str("source");
      filterCategory=str("category"); if(!organization.categories.includes(filterCategory))filterCategory="";
      const savedSystemCategory=str("systemCategory"); filterSystemCategory=validSystemCategory(savedSystemCategory)?savedSystemCategory:""; filterTag=str("tag"); filterUpdatedOnly=bool("updated"); filterNotInstalledOnly=bool("notInstalled");
      filterIntelOnly=bool("intel"); filterDiscontinued=bool("discontinued"); filterCheckFailures=bool("failures"); filterFavorites=bool("favorites"); filterRecent=bool("recent");
      lastFilterView=JSON.stringify(filterPreferences());
  }
  $effect(() => {
    if (!ready || !isSettingsFileValid()) return;
    const preferences=filterPreferences(),revision=JSON.stringify(preferences);
    if(revision===lastFilterView)return;
    lastFilterView=revision;
    untrack(()=>scheduleLibraryFilters(preferences));
  });

</script>

{#snippet sharedDetailCards(detailSource: TrackedSource)}
          <details class="detail-card padded-detail detail-disclosure" open={inventoryReview?.sourceId===detailSource.id}>
            <summary>{t("detail.localTools")}</summary>
            <div class="detail-tool-grid">
          {#if detailSource.portableDirectory&&installedVersions[detailSource.id]===null&&!installedCheckErrors.includes(detailSource.id)&&!isSelfPortable(detailSource)}{#key detailSource.id}<LeftoverManager source={detailSource} disabled={anyOperationInFlight()||scheduledCheckRunning||checking.includes(detailSource.id)} withOperation={withCatalogMutation}/>{/key}{/if}
          {#if platform&&["windows","linux","macos"].includes(platform.os)&&detailSource.portableDirectory&&!isSelfPortable(detailSource)&&isInstalled(detailSource)}{#key detailSource.id}<PortableMove source={detailSource} platform={platform.os} disabled={anyOperationInFlight()||scheduledCheckRunning||checking.includes(detailSource.id)} onMove={(destination,active)=>relocatePortable(detailSource,destination,active)} withOperation={withCatalogMutation}/>{/key}{/if}
          {#key detailSource.id}<ShortcutManager source={detailSource} disabled={anyOperationInFlight()||scheduledCheckRunning} withOperation={withCatalogMutation}/>{/key}
          <Button type="button" variant="text" disabled={anyOperationInFlight()||updateAllInProgress||batchBusy||!!weeklyRunning} onclick={async()=>{try{const path=startupSourceUrl(detailSource.id);await persistSources(true);if(!anyOperationInFlight()&&!updateAllInProgress&&!batchBusy&&!weeklyRunning)await goto(path);}catch(error){showSnackbar(messageOf(error),6000,"error");}}}>{t("startup.viewForApp")}</Button>
          {#if platform?.os==="windows"&&detailSource.trackingOnly&&!detailSource.appIdentifier&&!detailSource.portableDirectory}{#key detailSource.id}<PortableAdoption source={detailSource} disabled={anyOperationInFlight()||scheduledCheckRunning||checking.includes(detailSource.id)||isReleaseBlocked(detailSource)} withOperation={withCatalogMutation} onAdopt={(preview,executable,requestId)=>adoptPortable(detailSource,preview,executable,requestId)}/>{/key}{/if}
          {#if platform&&(platform.os==="linux"||platform.os==="macos")&&detailSource.trackingOnly&&!detailSource.appIdentifier&&!detailSource.portableDirectory}{#key detailSource.id}<PortableImport source={detailSource} platform={platform.os} disabled={anyOperationInFlight()||scheduledCheckRunning||checking.includes(detailSource.id)||isReleaseBlocked(detailSource)} withOperation={withCatalogMutation} onImport={(preview,requestId)=>importPortable(detailSource,preview,requestId)}/>{/key}{/if}
          {#if !detailSource.packageIdentity&&!detailSource.portableDirectory}{#key detailSource.id}<ExistingLink source={detailSource} observation={inventoryReview?.sourceId===detailSource.id?inventoryReview.observation:undefined} platform={platform?.os} disabled={anyOperationInFlight()||scheduledCheckRunning||checking.includes(detailSource.id)} onLink={(preview,version,review)=>linkExisting(detailSource,preview,version,review)}/>{/key}{/if}
            </div>
          </details>
          {#if isInstalled(detailSource)&&!detailSource.trackingOnly&&(detailSource.portableDirectory||detailSource.appIdentifier||detailSource.packageIdentity)}
            <details class="detail-card padded-detail detail-disclosure">
              <summary>{t("signature.installedTitle")}</summary>
              {#if currentInstalledSignature(detailSource)}
                {@const evidence=currentInstalledSignature(detailSource)!}
                <div class="detail-extension">{t("signature.inspectedVersion",{version:evidence.version})} · {t("signature.scope."+evidence.scope)}</div>
                <div class="verification-status"><strong>{t("signature."+evidence.report.status)}</strong></div>
                {#if evidence.report.signer}<div class="detail-extension">{t("signature.signer",{name:evidence.report.signer})}</div>{/if}
                <div class="detail-extension">{evidence.report.detail}</div>
              {:else}
                <div class="detail-extension">{t("signature.pending")}</div>
              {/if}
              {#if detailSource.packageIdentity}
                <div class="detail-extension">{t("signature.installedManagerUnsupported")}</div>
              {:else}
                <button class="mark-current-button" type="button" disabled={anyOperationInFlight()||scheduledCheckRunning||checkingInstalledIds.includes(detailSource.id)} onclick={()=>verifyInstalledSignature(detailSource)}>{checkingInstalledSignature===detailSource.id?t("actions.verifying"):t("signature.verifyInstalled")}</button>
              {/if}
            </details>
          {/if}
          <details class="detail-card padded-detail detail-disclosure">
            <summary>{t("operations.title")}</summary>
            <div class="detail-section-label">{t("operations.localOnly")}</div>
            {#each normalizeHistory(getSettings().operationHistory).filter(item=>item.sourceId===detailSource.id).reverse().slice(0,20) as entry}
              <div class="detail-asset"><span>{new Date(entry.at).toLocaleString()} · {t("operations.kind."+entry.operation)} · {t("operations.outcome."+entry.outcome)}</span>{#if entry.sourceRef}<span> · {entry.sourceRef}</span>{/if}{#if entry.from || entry.to}<span> · {entry.from??"—"} → {entry.to??"—"}</span>{/if}{#if entry.errorCode}<span> · {t("operations.error."+entry.errorCode)}</span>{/if}</div>
            {:else}<p>{t("operations.empty")}</p>{/each}
          </details>
          <details class="detail-card padded-detail detail-disclosure">
            <summary>{t("automation.title")}</summary>
            {#if detailSource.portableDirectory&&!detailSource.trackingOnly&&!isSelfPortable(detailSource)}
              <label class="filter-field"><span>{t("automatic.perApp")}</span><input type="checkbox" checked={!!automaticPreference(detailSource)} disabled={anyOperationInFlight()||scheduledCheckRunning} onchange={e=>changeAutomaticConsent(detailSource,e.currentTarget.checked)} /></label>
              {#if automaticPreference(detailSource)}<label class="filter-field"><span>{t("automatic.allowUnsigned")}</span><input type="checkbox" checked={automaticPreference(detailSource)?.allowUnsigned===true} disabled={anyOperationInFlight()||scheduledCheckRunning} onchange={e=>changeAutomaticConsent(detailSource,true,e.currentTarget.checked)} /></label>{/if}
              {#if automaticReviewRequired(getSettings().plugins.automaticUpdates,detailSource.id)}<div class="detail-extension">{t("automatic.interruptedReview")}</div>{/if}
              <div class="detail-extension">{t("automatic.scope")}</div>
              {#key detailSource.id}
                <AutomationPolicyEditor config={getSettings().plugins.automaticUpdates} id={detailSource.id} disabled={anyOperationInFlight()||scheduledCheckRunning||!!weeklyRunning} onSave={patch=>changeAutomaticPolicy(detailSource,patch)}/>
              {/key}
            {/if}
            <label class="filter-field"><span>{t("settingsPage.frequency")}</span><select value={appPreference(detailSource.id).interval ?? "inherit"} onchange={e=>saveAppPreference(detailSource.id,{interval:e.currentTarget.value==="inherit"?undefined:normalizeUpdateCheckInterval(e.currentTarget.value)})}><option value="inherit">{t("automation.inherit")}</option>{#each updateCheckIntervals as interval}<option value={interval}>{t("automation.interval."+interval)}</option>{/each}</select></label>
            <div class="detail-section-label">{t("jobs.title")}</div>
            {#if weeklyJob(detailSource)}
              {@const job=weeklyJob(detailSource)!}
              <div class="detail-extension">{t("jobs.day."+job.weekday)} · {[job.hour,job.minute].map(n=>String(n).padStart(2,"0")).join(":")} · {t(job.enabled?"automation.enabled":"automation.disabled")}</div>
              {#if nextJobRun(job,jobClock)}<div class="detail-extension">{t("jobs.next",{date:new Date(nextJobRun(job,jobClock)!).toLocaleString()})}</div>{/if}
              {#if job.lastRun}<div class="detail-extension">{t("jobs.last",{date:new Date(job.lastRun.at).toLocaleString(),outcome:t("jobs.outcome."+job.lastRun.outcome)})}</div>{/if}
              <button type="button" class="mark-current-button" disabled={!!weeklyRunning||scheduledCheckRunning||anyOperationInFlight()} onclick={()=>openJobEditor(detailSource)}>{t("actions.edit")}</button>
              <button type="button" class="mark-current-button" disabled={!job.enabled||!!weeklyRunning||scheduledCheckRunning||anyOperationInFlight()} onclick={()=>runWeeklyJob(job.id,true)}>{t("jobs.runNow")}</button>
              <button type="button" class="mark-current-button" disabled={!!weeklyRunning||scheduledCheckRunning||anyOperationInFlight()} onclick={()=>removeWeeklyJob(job.id)}>{t("actions.remove")}</button>
              {#if weeklyRunning===job.id}<button type="button" class="mark-current-button" onclick={()=>{weeklyCancelled=true;}}>{t("jobs.cancelRemaining")}</button>{/if}
            {:else}
              <button type="button" class="mark-current-button" disabled={!!weeklyRunning||scheduledCheckRunning||anyOperationInFlight()} onclick={()=>openJobEditor(detailSource)}>{t("jobs.create")}</button>
            {/if}
            {#if jobEditorSource===detailSource.id}
              <fieldset disabled={jobSaving} style="display:contents">
              <label class="filter-field"><span>{t("automation.enabled")}</span><input type="checkbox" bind:checked={jobEnabled}/></label>
              <label class="filter-field"><span>{t("jobs.weekday")}</span><select bind:value={jobWeekday}>{#each [1,2,3,4,5,6,0] as day}<option value={day}>{t("jobs.day."+day)}</option>{/each}</select></label>
              <label class="filter-field"><span>{t("jobs.time")}</span><input type="time" bind:value={jobTime}/></label>
              <label class="filter-field"><span>{t("jobs.missed")}</span><select bind:value={jobMissed}><option value="skip">{t("jobs.skip")}</option><option value="within-day">{t("jobs.catchUp")}</option></select></label>
              {#if automaticPreference(detailSource)}<label class="filter-field"><span>{t("jobs.install")}</span><input type="checkbox" bind:checked={jobInstall}/></label>{/if}
              <button type="button" class="mark-current-button" disabled={!!weeklyRunning||scheduledCheckRunning||anyOperationInFlight()} onclick={()=>saveWeeklyJob(detailSource)}>{t("actions.save")}</button>
              <button type="button" class="mark-current-button" onclick={()=>jobEditorSource=""}>{t("actions.cancel")}</button>
              </fieldset>
            {/if}
            {#if updateNotificationIntent(getSettings().plugins.updateChecks,detailSource.id)}
              {@const intent=updateNotificationIntent(getSettings().plugins.updateChecks,detailSource.id)!}
              <div class="detail-extension" role="status">{t("automation.uncertainNotification")}</div>
              <button type="button" class="mark-current-button" disabled={scheduledCheckRunning||!!weeklyRunning} onclick={()=>acknowledgeUpdateNotification(detailSource.id,intent)}>{t("catalogs.acknowledge")}</button>
            {/if}
            {#each (detailSource.packageIdentity ? ["notify"] : ["notify","prefetch"]) as key}
              <label class="filter-field"><span>{t("automation."+key)}</span><select value={appPreference(detailSource.id)[key as "notify"|"prefetch"]===undefined?"inherit":String(appPreference(detailSource.id)[key as "notify"|"prefetch"])} onchange={e=>saveAppPreference(detailSource.id,{[key]:e.currentTarget.value==="inherit"?undefined:e.currentTarget.value==="true"})}><option value="inherit">{t("automation.inherit")}</option><option value="true">{t("automation.enabled")}</option><option value="false">{t("automation.disabled")}</option></select></label>
            {/each}
          </details>
          <details class="detail-card padded-detail detail-disclosure">
            <summary>{t("organization.title")}</summary>
            <div class="detail-hint">{t("localInventory.origin")}: {originName(detailSource.installationOrigin??"unknown")} · {t("localInventory.authority")}: {detailSource.updateAuthority?t("localInventory.authorities."+detailSource.updateAuthority):t("trackedAuthority.configured")}</div>
            {#if !lifecycleAllowed(detailSource)}<p class="detail-hint">{t("trackedAuthority.blocked")}</p>{/if}
            {#key detailSource.id}<TrackedClassification disabled={anyOperationInFlight()||scheduledCheckRunning} onApply={patch=>classifyTrackedSources([detailSource.id],patch)}/>{/key}
            <button type="button" class="mark-current-button" aria-pressed={isFavorite(detailSource.id)} onclick={()=>toggleFavorite(detailSource.id)}>{isFavorite(detailSource.id) ? t("organization.unfavorite") : t("organization.favorite")}</button>
            <div class="category-chips">{#each allCategories as name}<button type="button" class="category-chip" class:active={hasCategory(detailSource.id,name)} disabled={organizationBusy} onclick={()=>toggleCategory(detailSource.id,name)}>{name}</button>{/each}</div>
            <label class="filter-field"><span>{t("organization.manageCategories")}</span><select bind:value={categoryEditing} onchange={()=>{categoryDraft=categoryEditing;}}><option value="">{t("organization.newCategory")}</option>{#each allCategories as name}<option value={name}>{name}</option>{/each}</select></label>
            <label class="filter-field"><span>{t("organization.categoryName")}</span><input bind:value={categoryDraft} maxlength="64" /></label>
            <button class="mark-current-button" type="button" disabled={organizationBusy || !categoryDraft.trim()} onclick={()=>editCategory()}>{categoryEditing ? t("organization.rename") : t("organization.create")}</button>
            {#if categoryEditing}<button class="mark-current-button" type="button" disabled={organizationBusy} onclick={()=>editCategory(true)}>{t("organization.delete")}</button>{/if}
            <label class="filter-field"><span>{t("organization.tagsHint")}</span><input bind:value={tagDraft} maxlength="1978" /></label>
            <button class="mark-current-button" type="button" disabled={organizationBusy} onclick={()=>saveTags(detailSource.id)}>{t("organization.saveTags")}</button>
          </details>
{/snippet}




{#if visible}
<div class="app-shell">
  <aside class="sidebar">
    <a class="brand" href="/" aria-label={t("app.name") + ", home"}>
      <img class="brand-logo" src={import.meta.env.VITE_RELEASE_CHANNEL === "canary" ? "/logo-canary.svg" : import.meta.env.VITE_RELEASE_CHANNEL === "beta" ? "/logo-beta.svg" : "/logo.svg"} alt="" />
      <span>updainium</span>
    </a>
    <div class="sidebar-label">{t("sidebar.library")}</div>
    <button class="nav-item active" type="button">
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <rect x="4" y="4" width="6" height="6" rx="1.5"></rect>
        <rect x="14" y="4" width="6" height="6" rx="1.5"></rect>
        <rect x="4" y="14" width="6" height="6" rx="1.5"></rect>
        <rect x="14" y="14" width="6" height="6" rx="1.5"></rect>
      </svg>
      <span>{t("navigation.apps")}</span>
      <span class="nav-count">{sources.length}</span>
    </button>
    <div class="sidebar-bottom">
      <div class="system-card">
        <span class="system-dot"></span>
        <div><span class="system-label">{t("sidebar.thisDevice")}</span><strong>{platformName}</strong></div>
      </div>
      <span class="sidebar-version">{t("sidebar.updainiumDesktop")}</span>
    </div>
  </aside>

  <main class="main-content">
    <header class="topbar">
      <nav class="header-nav" aria-label={t("navigation.primary")}>
        <button class="header-link" type="button" disabled={(!selectedSourceId&&!showAddSection)||adding||anyOperationInFlight()||updateAllInProgress||batchBusy||!!weeklyRunning} onclick={async()=>{if(await mayLeaveEditor()){clearEditor();selectedSourceId=null;}}}>{t("navigation.apps")}</button>
          <a class="header-link inventory-entry" href="/inventory" aria-label={t("localInventory.title")} title={t("localInventory.title")} aria-disabled={routeNavigationBlocked()} onclick={event=>{event.preventDefault();void navigateLibraryRoute("/inventory");}}><svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M8 9v11M12 13h5M12 16h5"/></svg><span>{t("localInventory.title")}</span></a>
          <a class="header-link" href="/catalogs" aria-label={t("navigation.catalogs")} title={t("navigation.catalogs")} aria-disabled={routeNavigationBlocked()} onclick={event=>{event.preventDefault();void navigateLibraryRoute("/catalogs");}}><span aria-hidden="true">▦</span><span>{t("navigation.catalogs")}</span></a>
          <a class="header-link" href="/storage" aria-label={t("storage.title")} title={t("storage.title")} aria-disabled={routeNavigationBlocked()} onclick={event=>{event.preventDefault();void navigateLibraryRoute("/storage");}}><span aria-hidden="true">▤</span><span>{t("storage.title")}</span></a>
          <a class="header-link" href="/startup" aria-label={t("startup.title")} title={t("startup.title")} aria-disabled={routeNavigationBlocked()} onclick={event=>{event.preventDefault();void navigateLibraryRoute("/startup");}}><span aria-hidden="true">⏻</span><span>{t("startup.title")}</span></a>
          <a class="header-link" href="/settings" aria-label={t("cards.settings")} data-tooltip={t("cards.settings")} aria-disabled={routeNavigationBlocked()} onclick={event=>{event.preventDefault();void navigateLibraryRoute("/settings");}}>
            <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="m370-80-16-128q-13-5-24.5-12T307-235l-119 50L78-375l103-78q-1-7-1-13.5v-27q0-6.5 1-13.5L78-585l110-190 119 50q11-8 23-15t24-12l16-128h220l16 128q13 5 24.5 12t22.5 15l119-50 110 190-103 78q1 7 1 13.5v27q0 6.5-2 13.5l103 78-110 190-118-50q-11 8-23 15t-24 12L590-80H370Zm70-80h79l14-106q31-8 57.5-23.5T639-327l99 41 39-68-86-65q5-14 7-29.5t2-31.5q0-16-2-31.5t-7-29.5l86-65-39-68-99 42q-22-23-48.5-38.5T533-694l-13-106h-79l-14 106q-31 8-57.5 23.5T321-633l-99-41-39 68 86 64q-5 15-7 30t-2 32q0 16 2 31t7 30l-86 65 39 68 99-42q22 23 48.5 38.5T427-266l13 106Zm42-180q58 0 99-41t41-99q0-58-41-99t-99-41q-59 0-99.5 41T342-480q0 58 40.5 99t99.5 41Zm-2-140Z"/></svg>
            <span>{t("cards.settings")}</span>
          </a>
      </nav>
      <div class="sync-indicator" class:checking={checking.length > 0} aria-live="polite" aria-atomic="true">
        <span class="sync-dot" aria-hidden="true"></span>
        <span class="sync-label">{syncLabel}</span>
        <button class="sync-button" type="button" aria-label={t("dialogs.checkForUpdates")} data-tooltip={t("dialogs.checkForUpdates")} disabled={!sources.length || checking.length > 0} onclick={refreshAll}>
          <svg height="16px" viewBox="0 -960 960 960" width="16px" fill="currentColor" aria-hidden="true" class:spinning={checking.length > 0}><path d="M204-318q-22-38-33-78t-11-82q0-134 93-228t227-94h7l-64-64 56-56 160 160-160 160-56-56 64-64h-7q-100 0-170 70.5T240-478q0 26 6 51t18 49l-60 60ZM481-40 321-200l160-160 56-56-64 64h7q100 0 170-70.5T720-482q0-26-6-51t-18-49l60-60q22 38 33 78t11 82q0 134-93 228t-227 94h-7l64 64-56 56Z"/></svg>
        </button>
      </div>
    </header>
    <section class="content" bind:this={contentScroll} onscroll={event=>{if(ready)scrollState.observe(screen,event.currentTarget.scrollTop);}}>
      {#if nativePending||nativeRecoveryError}
        <section class="native-recovery" role="status">
          <strong>{t("nativeManagers.recoveryTitle")}</strong>
          {#if nativeRecoveryError}<p>{nativeRecoveryError}</p>{:else if nativePending}
            <p>{t("nativeManagers.recoveryDetail",{manager:nativePending.record.identity.manager,package:nativePending.record.identity.id})}</p>
            <p>{t("nativeManagers.processStatus."+(nativePending.processStatus??"unknown"))}</p>
            {#if nativePending.supervised}<p>{t("nativeManagers.supervisorActive")}</p>{/if}
            {#if typeof nativePending.elapsedMs==="number"}<p>{t("nativeManagers.elapsed",{seconds:Math.floor(nativePending.elapsedMs/1000)})}</p>{/if}
            {#if nativePending.record.fromRevision}<p>{nativePending.record.toRevision?t("nativeManagers.revisionTransition",{from:nativePending.record.fromRevision,to:nativePending.record.toRevision}):t("nativeManagers.installedRevision",{revision:nativePending.record.fromRevision})}</p>{/if}
            {#if nativePending.record.verifiedCompletion}<p>{t("nativeManagers.completionReview",{version:nativePending.record.verifiedCompletion.installedVersion??t("sourceStatus.notInstalled"),at:new Date(nativePending.record.verifiedCompletion.at).toLocaleString()})}</p>{/if}
          {/if}
          <div class="detail-actions">
            <button type="button" disabled={nativeRecoveryBusy||nativeRecoveryChecking} onclick={()=>void refreshNativeRecovery()}>{t("cards.checkAgain")}</button>
            {#if nativePending&&!nativeRecoveryError}<button type="button" disabled={nativeRecoveryBusy||nativeRecoveryChecking||anyOperationInFlight()||scheduledCheckRunning||!!weeklyRunning||batchBusy||updateAllInProgress||nativePending.supervised||nativePending.processStatus==="running"} onclick={acknowledgeNativeRecovery}>{t(nativePending.record.verifiedCompletion?"nativeManagers.completionCommit":"nativeManagers.recoveryAcknowledge")}</button>{/if}
          </div>
        </section>
      {/if}
      {#if showAddSection}
        <section class="add-section" aria-labelledby="add-title">
          <div class="add-heading">
            <button class="back-button" type="button" aria-label={t("dialogs.backToApps")} data-tooltip={t("dialogs.backToApps")} disabled={adding} onclick={closeEditor}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M640-80 240-480l400-400 71 71-329 329 329 329-71 71Z"/></svg>
            </button>
            <div>
              <h1 id="add-title">{editingSourceId ? t("addApp.headingEdit") : t("addApp.headingAdd")}</h1>
              <p class="add-intro">{editingSourceId ? t("addApp.introEdit") : t("addApp.introAdd")}</p>
            </div>
          </div>
          {#if !editingSourceId && ready}
            <RepositorySearch onSelect={(url) => { sourceUrl = url; sourcePrivateProvider=""; }} onTrack={importNativePackages} />
            <details><summary>{t("nativeManagers.importHeading")}</summary><ManagerDiscovery onImport={importNativePackages} existing={sources.map(source=>source.url)}/></details>
            <p><a href="/inventory" onclick={async event=>{event.preventDefault();if(anyOperationInFlight()||updateAllInProgress||batchBusy||weeklyRunning)return;try{await persistSources(true);await goto("/inventory");}catch(error){showSnackbar(messageOf(error),6000,"error");}}}>{t("localInventory.title")}</a></p>
          {/if}
          <form class="add-form" onsubmit={saveSource}>
            <fieldset disabled={adding} style="display:contents">
            <label class="add-field">
              <span class="visually-hidden">{t("addApp.sourceUrl")}</span>
              <input bind:value={sourceUrl} placeholder={t("addApp.sourceUrl")} type="url" required />
              <span class="field-symbol field-symbol-filled" aria-hidden="true">
                <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor"><path d="M440-440H200v-80h240v-240h80v240h240v80H520v240h-80v-240Z"/></svg>
              </span>
            </label>
            <label class="add-field"><span class="visually-hidden">{t("privateProvider.mode")}</span><select bind:value={sourcePrivateProvider}>
              <option value="">{t("privateProvider.public")}</option><option value="github">{t("privateProvider.github")}</option><option value="gitlab">{t("privateProvider.gitlab")}</option><option value="gitea">{t("privateProvider.gitea")}</option>
            </select></label>
            {#if sourcePrivateProvider}<p class="app-file-hint">{t("privateProvider.sourceHint")}</p>{/if}
            {#if portableSupported()}
              {#if selfPortable && (!editingSourceId || sources.some((item) => item.id === editingSourceId && item.url.toLowerCase() === selfPortable?.sourceUrl.toLowerCase()))}
                <Button class="primary-button" variant="unelevated" type="button" onclick={trackCurrentPortable}>{t("portable.trackSelf")}</Button>
              {/if}
            {/if}
            <label class="add-field">
              <span>{t("portable.mode")}</span>
              <select value={editorMode} onchange={event=>changeEditorMode(event.currentTarget.value as EditorMode)}>
                <option value="tracking">{t("addApp.modeTracking")}</option>
                <option value="link" disabled={!portableSupported()}>{t("addApp.modeLink")}</option>
                <option value="installer" disabled={!portableSupported()}>{t("addApp.modeInstaller")}</option>
                <option value="managed" disabled={!portableSupported()}>{t(platform?.os==="macos"?"portable.macManaged":platform?.os==="linux"?"portable.linuxManaged":"portable.zip")}</option>
              </select>
            </label>
            {#if sourceTrackingOnly}<p class="app-file-hint">{t("addApp.modeTrackingHint")}</p>{/if}
            {#if sourcePortable&&editorFeatures.supported}
              <label class="add-field">
                <span class="visually-hidden">{t("portable.folder")}</span>
                <input bind:value={sourcePortableDirectory} placeholder={t("portable.folder")} required />
              </label>
              <div class="identifier-field-row">
                <Button class="primary-button identify-button" variant="unelevated" type="button" onclick={choosePortableDirectory}>{t("portable.chooseFolder")}</Button>
                <Button class="primary-button identify-button" variant="unelevated" type="button" onclick={useDefaultPortableDirectory} disabled={!sourceUrl.trim()}>{t("portable.useDefault")}</Button>
              </div>
              {#if platform?.os==="windows"}<label class="add-field"><span>{t("portable.packageFormat")}</span><select bind:value={sourceExtension}><option value=".zip">ZIP</option><option value=".exe">{t("portable.standaloneExe")}</option></select></label>{/if}
              {#if platform?.os==="linux"}<label class="add-field"><span>{t("portable.packageFormat")}</span><select bind:value={sourceExtension}><option value=".appimage">AppImage</option><option value=".zip">ZIP</option><option value=".tar.gz">TAR.GZ</option></select></label>{/if}
              {#if platform?.os==="macos"}<label class="add-field"><span>{t("portable.packageFormat")}</span><select bind:value={sourceExtension}><option value=".zip">ZIP (.app)</option><option value=".dmg">DMG (.app)</option></select></label>{/if}
              {#if platform?.os==="windows"||platform?.os==="macos"||platform?.os==="linux"&&sourceExtension!==".appimage"}<label class="add-field">
                <span class="visually-hidden">{t("portable.executable")}</span>
                <input bind:value={sourcePortableExecutable} required={platform?.os==="windows"&&sourceExtension===".exe"} placeholder={t(platform?.os==="macos"?"portable.bundlePath":sourceExtension===".exe"?"portable.standaloneNameRequired":"portable.executable")} />
              </label>{/if}
              <p class="app-file-hint">{t(platform?.os==="macos"?"portable.macHint":platform?.os==="linux"?(sourceExtension===".appimage"?"portable.appimageHint":"portable.archiveHint"):sourceExtension===".exe"?"portable.standaloneHint":"portable.hint")}</p>
            {:else if editorFeatures.identify}
            <div class:app-file-drag-over={appFileDragOver} class="identifier-field-row">
              <label class="add-field">
                <span class="visually-hidden">{t("addApp.appIdentifier")}</span>
                <input bind:value={sourceAppIdentifier} required={editorFeatures.identifierRequired} placeholder={t("addApp.appIdentifier")} type="text" />
                <span class="field-symbol" aria-hidden="true">
                  <svg viewBox="0 0 24 24"><path d="M12 3 4 7v5c0 5 3.4 8 8 9 4.6-1 8-4 8-9V7l-8-4Z"></path><path d="m9 12 2 2 4-4"></path></svg>
                </span>
              </label>
              <Button
                class="primary-button identify-button"
                variant="unelevated"
                type="button"
                onclick={identifyAppIdentifier}
                disabled={identifyingAppIdentifier || !sourceUrl.trim()}
              >
                {identifyingAppIdentifier ? t("actions.searching") : t("actions.identifyId")}
              </Button>
              <Button
                class="primary-button identify-button"
                variant="unelevated"
                type="button"
                onclick={chooseAppFile}
                disabled={identifyingAppIdentifier}
              >
                {t("actions.chooseApp")}
              </Button>
            </div>
            <p class="app-file-hint">{t("addApp.dragHint")}</p>
            {/if}
            {#if editorFeatures.installerDirectory}
              <label class="add-field"><span>{t("installerLocation.title")}</span><input bind:value={sourceInstallerDirectory} maxlength="1024" placeholder={t("installerLocation.placeholder")} /></label>
              <button type="button" class="secondary-button" onclick={chooseInstallerDirectory}>{t("portable.chooseFolder")}</button>
              <button type="button" class="secondary-button" disabled={!sourceUrl.trim()} onclick={useDefaultInstallerDirectory}>{t("installerLocation.useDefault")}</button>
              <p class="app-file-hint">{t("installerLocation.hint")}</p>
            {/if}
            {#if editorFeatures.launchArguments}<label class="add-field add-field-multiline">
              <span class="visually-hidden">{t("addApp.launchArguments")}</span>
              <input bind:value={sourceLaunchArguments} placeholder={t("addApp.launchArguments")} type="text" autocomplete="off" />
            </label>{/if}
            {#if editorFeatures.launchEnvironment}<label class="add-field add-field-multiline">
              <span class="visually-hidden">{t("addApp.launchEnvironment")}</span>
              <textarea bind:value={sourceLaunchEnvironment} disabled={sourcePortable&&platform?.os==="macos"} placeholder={t("addApp.launchEnvironment")} rows="3"></textarea>
            </label>
            <p class="app-file-hint">{t("addApp.launchEnvironmentHint")}</p>{/if}
            <label class="add-field">
              <span class="visually-hidden">{t("addApp.extension")}</span>
              <input bind:value={sourceExtension} placeholder={t("addApp.extension")} type="text" disabled={sourcePortable} />
              <span class="field-symbol" aria-hidden="true">
                <svg viewBox="0 0 24 24"><circle cx="10.8" cy="10.8" r="6.8"></circle><path d="m16 16 4.5 4.5"></path></svg>
              </span>
            </label>
            <label class="add-field">
              <span class="visually-hidden">{t("addApp.assetPattern")}</span>
              <input
                bind:value={sourceAssetPattern}
                placeholder={t("addApp.assetPattern")}
                type="text"
                oninput={() => {
                  patternPreviewAssets = null;
                  patternPreviewError = "";
                }}
              />
              <span class="field-symbol" aria-hidden="true">
                <svg viewBox="0 0 24 24"><circle cx="10.8" cy="10.8" r="6.8"></circle><path d="m16 16 4.5 4.5"></path></svg>
              </span>
            </label>
            <label class="add-field">
              <span class="visually-hidden">{t("addApp.assetPatternMode")}</span>
              <select
                bind:value={sourceAssetPatternMode}
                onchange={() => {
                  patternPreviewAssets = null;
                  patternPreviewError = "";
                }}
              >
                <option value="regex">{t("addApp.assetPatternRegex")}</option>
                <option value="exact">{t("addApp.assetPatternExact")}</option>
              </select>
            </label>
            <p class="app-file-hint">{t("addApp.assetPatternHint")}</p>
            {#if sourceAssetPattern.trim()}
              <section class="pattern-preview-panel" aria-label={t("addApp.patternPreviewEmpty")}>
                <div class="pattern-preview-head">
                  <div class="pattern-preview-copy">
                    <div class="pattern-preview-subtitle">
                      {patternPreviewAssets
                        ? t("addApp.patternMatchCount", { count: patternPreviewAssets.length })
                        : t("addApp.patternPreviewEmpty")}
                    </div>
                  </div>
                  {#if isValidAssetPattern(sourceAssetPattern.trim(), sourceAssetPatternMode)}
                    <Button
                      class="primary-button pattern-preview-button"
                      variant="unelevated"
                      type="button"
                      onclick={previewAssetPattern}
                      disabled={patternPreviewLoading || !sourceUrl.trim()}
                    >
                      {#if patternPreviewLoading}
                        <span class="button-spinner" aria-hidden="true"></span>
                      {/if}
                      {patternPreviewLoading ? t("addApp.previewingAssets") : t("addApp.previewMatchingAssets")}
                    </Button>
                  {/if}
                </div>
                {#if !isValidAssetPattern(sourceAssetPattern.trim(), sourceAssetPatternMode)}
                  <p class="pattern-preview-message pattern-preview-message-error">{t("errors.invalidAssetPattern")}</p>
                {:else if patternPreviewError}
                  <p class="pattern-preview-message pattern-preview-message-error">{patternPreviewError}</p>
                {:else if patternPreviewAssets}
                  <ul class="pattern-preview-list">
                    {#each patternPreviewAssets as name}
                      <li class="pattern-preview-item">
                        <span class="pattern-preview-name">{name}</span>
                      </li>
                    {/each}
                  </ul>
                {/if}
              </section>
            {/if}
            <label class="add-field">
              <span class="visually-hidden">{t("addApp.architecture")}</span>
              <select bind:value={sourceArchitecture}>
                {#each architectures as architecture}
                  <option value={architecture.value}>{architecture.label}</option>
                {/each}
              </select>
            </label>
            <div class="add-field" style="width:100%;">
              <label style="width:100%;display:block;">
                {t("detail.updateChannel")}
                <select bind:value={editUpdateChannel} style="width:100%;">
                  {#each updateChannels as channel}
                    <option value={channel}>{t("releasePolicy.channel." + channel)}</option>
                  {/each}
                </select>
              </label>
            </div>
            <div class="add-field" style="width:100%;">
              <label style="width:100%;">
                {t("releasePolicy.tagPattern")}
                <input bind:value={releaseTagPattern} maxlength="256" placeholder="^v[0-9].*$" />
              </label>
            </div>
            <div class="add-field" style="width:100%;">
              <label style="width:100%;">
                {t("releasePolicy.extractionSource")}
                <select bind:value={versionExtractionSource}>
                  <option value="tag">{t("releasePolicy.fromTag")}</option>
                  <option value="asset">{t("releasePolicy.fromAsset")}</option>
                </select>
              </label>
              <label style="width:100%;">
                {t("releasePolicy.extractionPattern")}
                <input bind:value={versionExtractionPattern} maxlength="256" />
              </label>
            </div>
            <div class="add-actions">
              {#each extractionTemplates as template}
                <button class="mark-current-button" type="button" onclick={() => { versionExtractionPattern = template.pattern; policyPreview = ""; }}>{t("releasePolicy.template." + template.id)}</button>
              {/each}
              <button class="mark-current-button" type="button" disabled={patternPreviewLoading || !sourceUrl.trim()} onclick={previewAssetPattern}>{t("releasePolicy.preview")}</button>
            </div>
            {#if editingSourceId && sources.find(item=>item.id===editingSourceId)?.version && !comparableVersion(sources.find(item=>item.id===editingSourceId)?.version) && !versionExtractionPattern.trim()}<p class="detail-hint">{t("releasePolicy.opaqueHint")}</p>{/if}
            {#if policyPreview}<p class="detail-hint" role="status">{policyPreview}</p>{/if}
            {#if patternPreviewError && !sourceAssetPattern.trim()}<p class="detail-error" role="alert">{patternPreviewError}</p>{/if}
            {#if editingSourceId}
              <div class="add-field">
                <span class="visually-hidden">{t("detail.ignoreForDays")}</span>
                <input bind:value={editIgnoreDays} placeholder={t("addApp.ignoreDays")} type="number" min="0" />
              </div>
              <label class="filter-toggle" style="margin-top:-16px;margin-left:30px;display:flex;align-items:center;gap:6px;">
                <input type="checkbox" bind:checked={editIgnoreIndefinitely} />
                <span>{t("addApp.ignoreIndefinitely")}</span>
              </label>
            {/if}
            <div class="add-actions">
              <button class="back-link" type="button" disabled={adding} onclick={closeEditor}>{t("actions.cancel")}</button>
              <Button class="primary-button" variant="unelevated" type="submit" disabled={adding}>
                {adding ? (editingSourceId ? t("actions.saving") : t("actions.adding")) : editingSourceId ? t("actions.saveChanges") : t("actions.addApplication")}
              </Button>
            </div>
            </fieldset>
          </form>
        </section>
      {:else if selectedSource?.packageIdentity}
        {@const nativeEnabled=managerEnabled(getSettings().plugins.nativeManagers,selectedSource.packageIdentity.manager)}
        <section class="app-detail" aria-labelledby="native-detail-title">
          <div class="detail-identity native-identity"><button class="back-button" type="button" aria-label={t("dialogs.backToApps")} title={t("dialogs.backToApps")} onclick={()=>selectedSourceId=null}><span aria-hidden="true">←</span></button><div class="detail-name"><h1 id="native-detail-title">{selectedSource.packageIdentity.id}</h1><span>{selectedSource.packageIdentity.manager} · {selectedSource.packageIdentity.source} · {selectedSource.packageIdentity.scope}</span><p class="card-state">{sourceStatusLabel(selectedSource)}</p></div></div>
          <section class="detail-card">
            <NativePackagePanel source={selectedSource} identity={selectedSource.packageIdentity} enabled={nativeEnabled}
              installed={installedVersions[selectedSource.id]} installedComplete={nativeInstalledComplete[selectedSource.id]===true} updatesComplete={nativeUpdatesComplete[selectedSource.id]===true}
              checking={checking.includes(selectedSource.id)} checkingInstalled={checkingInstalledIds.includes(selectedSource.id)} busy={anyOperationInFlight()} scheduled={scheduledCheckRunning}
              actionRunning={nativeActionId===selectedSource.id} hasUpdate={hasUpdate(selectedSource)}
              onOptions={options=>changeNativeOptions(selectedSource,options)} onPin={pin=>setNativePin(selectedSource,pin)}
              onSkip={()=>skipThisVersion(selectedSource)} onUnskip={version=>reconsiderSkippedVersion(selectedSource,version)}
              onCheck={()=>checkSource(selectedSource.id)} onAction={kind=>performNativeAction(selectedSource,kind)}
              onRemove={async()=>{if(await removeSource(selectedSource))selectedSourceId=null;}}/>
          </section>
          {@render sharedDetailCards(selectedSource)}
        </section>
      {:else if selectedSource}
        {@const repoLink = repositoryPageUrl(selectedSource.url)}
        {@const releaseLink = detailReleaseLink(selectedSource)}
        <section class="app-detail" aria-labelledby="detail-title">
          <div class="detail-sticky">
          <div class="detail-identity">
            <button class="back-button" type="button" aria-label={t("dialogs.backToApps")} data-tooltip={t("dialogs.backToApps")} onclick={() => (selectedSourceId = null)}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M640-80 240-480l400-400 71 71-329 329 329 329-71 71Z"/></svg>
            </button>
            <div class="detail-avatar" aria-hidden="true">
              {selectedSource.repo.split("/").at(-1)?.slice(0, 1).toUpperCase() ?? "A"}
              {#if !selectedSource.privateProvider&&selectedSource.iconUrl}
                <img src={selectedSource.iconUrl} alt="" onerror={(event) => event.currentTarget.setAttribute("hidden", "")} />
              {/if}
            </div>
            <div class="detail-name">
              <h1 id="detail-title">{selectedSource.repo.split("/").at(-1)}</h1>
              {#if repoLink}
                <a class="detail-external-link" href={repoLink} onclick={(event) => { event.preventDefault(); void openDetailLink(repoLink); }} title={t("detail.openRepository")}>{t("library.byAuthor", { author: selectedSource.repo.split("/").slice(0, -1).join("/") })} <span aria-hidden="true">↗</span></a>
              {:else}
                <span>{t("library.byAuthor", { author: selectedSource.repo.split("/").slice(0, -1).join("/") })}</span>
              {/if}
              <p class="card-state">{sourceStatusLabel(selectedSource)}{#if installedVersionForComparison(selectedSource)} · {installedEvidenceLabel(selectedSource)}: {installedVersionForComparison(selectedSource)}{/if}{#if selectedSource.version} · {t("detail.latestRelease")}: {selectedSource.version}{/if}</p>
            </div>
          </div>

          <div class="detail-actions">
            <button class="detail-icon-button" type="button" aria-label={t("dialogs.editAppAria", { name: selectedSource.repo })} data-tooltip={t("dialogs.editApp")} onclick={() => editSource(selectedSource)} disabled={checking.includes(selectedSource.id) || operationInFlight(selectedSource)}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" class="detail-icon-filled" aria-hidden="true"><path d="M200-200h57l391-391-57-57-391 391v57Zm-80 80v-170l528-527q12-11 26.5-17t30.5-6q16 0 31 6t26 18l55 56q12 11 17.5 26t5.5 30q0 16-5.5 30.5T817-647L290-120H120Zm640-584-56-56 56 56Zm-141 85-28-29 57 57-29-28Z"/></svg>
            </button>
            <button class="detail-icon-button" type="button" aria-label={t("cards.checkAgain")} data-tooltip={t("cards.checkAgain")} onclick={() => refreshSource(selectedSource)} disabled={checking.includes(selectedSource.id)}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" class="detail-icon-filled" class:spinning={checking.includes(selectedSource.id)} aria-hidden="true"><path d="M204-318q-22-38-33-78t-11-82q0-134 93-228t227-94h7l-64-64 56-56 160 160-160 160-56-56 64-64h-7q-100 0-170 70.5T240-478q0 26 6 51t18 49l-60 60ZM481-40 321-200l160-160 56 56-64 64h7q100 0 170-70.5T720-482q0-26-6-51t-18-49l60-60q22 38 33 78t11 82q0 134-93 228t-227 94h-7l64 64-56 56Z"/></svg>
            </button>

            <button class="detail-icon-button" type="button" aria-label={t("dialogs.removeAppAria", { name: selectedSource.repo })} data-tooltip={t("dialogs.removeApp")} onclick={async () => { if (await removeSource(selectedSource)) selectedSourceId = null; }}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" class="detail-icon-filled" aria-hidden="true"><path d="M280-120q-33 0-56.5-23.5T200-200v-520h-40v-80h200v-40h240v40h200v80h-40v520q0 33-23.5 56.5T680-120H280Zm400-600H280v520h400v-520ZM360-280h80v-360h-80v360Zm160 0h80v-360h-80v360ZM280-720v520-520Z"/></svg>
            </button>
            <div class="detail-primary-actions">
              {#if isInstalled(selectedSource)}
                <button class="detail-open-button" type="button" disabled={!canOpenInstalled(selectedSource)} onclick={() => void launchInstalledApp(selectedSource)}>
                  {#if launchingApp === selectedSource.id}<span class="button-spinner"></span>{/if}
                  {t("actions.open")}
                </button>
              {/if}
            <button
              class="detail-install-button"
              type="button"
              onclick={() => runPrimaryAction(selectedSource)}
              disabled={!!weeklyRunning||scheduledCheckRunning||!canInstallOrUpdate(selectedSource)}
            >
              {#if downloading === selectedSource.id}<span class="button-spinner"></span>{/if}
              {installActionLabel(selectedSource)}
            </button>
            {#if canUninstall(selectedSource)||uninstalling===selectedSource.id}<button type="button" class="detail-install-button destructive" disabled={!canUninstall(selectedSource)} onclick={()=>uninstallApp(selectedSource)}>{t(uninstalling===selectedSource.id?"installAction.uninstalling":"actions.uninstall")}</button>{/if}
            </div>
          </div>

          </div>
          {#if pendingInstaller(normalizeHistory(getSettings().operationHistory),selectedSource)}
            {@const pending=pendingInstaller(normalizeHistory(getSettings().operationHistory),selectedSource)!}
            <section class="detail-card padded-detail" aria-label={t("download.installReviewTitle")}><strong>{t("download.installReviewTitle")}</strong><p class="detail-hint">{t("download.installReviewHint",{version:pending.to??"—"})}</p><div class="detail-tool-grid"><button class="mark-current-button" type="button" disabled={anyOperationInFlight()||checkingInstalledIds.includes(selectedSource.id)||!selectedSource.appIdentifier} onclick={()=>checkInstalled(selectedSource,true)}>{t("cards.checkAgain")}</button><button class="mark-current-button" type="button" disabled={anyOperationInFlight()} onclick={()=>editSource(selectedSource)}>{t("dialogs.editApp")}</button></div></section>
          {/if}
          {#if selectedSource.appIdentifier&&!selectedSource.trackingOnly&&lifecycleAllowed(selectedSource)&&selectedSource.installedVersionSource!=="manual"&&selectedSource.privateProvider===undefined&&!selectedSource.portableDirectory}<details class="detail-card padded-detail" bind:this={migrationRoot} open={migrationReviewId===selectedSource.id}><summary>{t("nativeManagers.migrationTitle")}</summary><p>{t("nativeManagers.migrationHint")}</p><ManagerDiscovery onImport={items=>migrateToNative(selectedSource!,items)} existing={sources.map(source=>source.url)} single /></details>{/if}
          <section class="detail-card release-card" aria-label={t("detail.latestRelease")}>
            <div class="detail-release">
              <div class="detail-section-label">
                {#if releaseLink && selectedSource.version}
                  <a class="detail-external-link" href={releaseLink} onclick={(event) => { event.preventDefault(); void openDetailLink(releaseLink); }} title={t("detail.openRelease")}>{t("detail.latestRelease")} <span aria-hidden="true">↗</span></a>
                {:else}{t("detail.latestRelease")}{/if}
              </div>
              <h2>
                {#if releaseLink && selectedSource.version}
                  <a class="detail-external-link" href={releaseLink} onclick={(event) => { event.preventDefault(); void openDetailLink(releaseLink); }} title={t("detail.openRelease")}>{selectedSource.version} <span aria-hidden="true">↗</span></a>
                {:else}
                  {selectedSource.version || (checking.includes(selectedSource.id) ? t("sourceStatus.checking") : selectedSource.releaseCheckSucceeded === false ? t("detail.releaseUnavailable") : t("cards.releaseNotChecked"))}
                {/if}
              </h2>
              {#if selectedSource.error}
                <p class="detail-error" role="status">{selectedSource.error}</p>
              {/if}
              {#if selectedSource.normalizedVersion && selectedSource.normalizedVersion !== selectedSource.version}
                <div class="detail-asset">{t("releasePolicy.normalized",{version:selectedSource.normalizedVersion})}</div>
              {/if}
              {#if selectedSource.releaseDate}
                <div class="release-published">{t("cards.releaseDateLabel", { date: releaseDateLabel(selectedSource.releaseDate) })}</div>
              {/if}
              {#if selectedSource.assetName || selectedSource.releaseCheckSucceeded !== false}
                <div class="detail-asset">{selectedSource.assetName || (selectedSource.assetExtension ? t("cards.lookingForAsset", { extension: selectedSource.assetExtension }) : t("cards.lookingForAssetGeneric"))}</div>
              {/if}
              {#if selectedSource.portableDirectory}
                <div class="detail-asset portable-folder-row">
                  <span>{t("portable.folder")}: {selectedSource.portableDirectory}</span>
                  <button class="mark-current-button folder-open-button" type="button" disabled={!portableStates[selectedSource.id]?.version || anyOperationInFlight()} title={t("portable.openFolder")} aria-label={t("portable.openFolder")} aria-describedby={!portableStates[selectedSource.id]?.version||anyOperationInFlight()?"portable-folder-unavailable":undefined} onclick={() => openPortableFolder(selectedSource)}><span aria-hidden="true">↗</span></button>
                  {#if !portableStates[selectedSource.id]?.version||anyOperationInFlight()}
                    <small id="portable-folder-unavailable" class="folder-unavailable">{t(anyOperationInFlight()?"operations.finishBeforeNavigation":"portable.folderUnavailable")}</small>
                  {/if}
                </div>
              {/if}
            </div>
            <div class="installed-version">
              <span class="detail-section-label">{installedEvidenceLabel(selectedSource)}</span>
              {#if selectedSource.installedVersionSource === "manual" && selectedSource.lastKnownInstalledVersion}
                <strong>{selectedSource.lastKnownInstalledVersion}</strong><span class="version-source">{t("cards.manuallySet")}</span>
              {:else if typeof installedVersions[selectedSource.id] === "string" && installedVersions[selectedSource.id]?.trim()}
                <strong>{installedVersions[selectedSource.id]}</strong><span class="version-source">{t("cards.detectedOnDevice")}</span>
              {:else if installedVersionForComparison(selectedSource)}
                <strong>{installedVersionForComparison(selectedSource)}</strong><span class="version-source">{t("cards.lastKnown")}</span>
              {:else if installedVersions[selectedSource.id] === null}
                <strong>{t("cards.notDetected")}</strong>
              {:else}
                <strong>{t("cards.unknown")}</strong>
              {/if}
            </div>
            {#if !selectedSource.portableDirectory}
            <div class="installed-version-actions">
            {#if selectedSource.version && selectedSource.version !== t("cards.unversionedRelease") && !installedVersionIsCurrent(selectedSource)}
              <button class="mark-current-button" type="button" onclick={() => markUpToDate(selectedSource)}>
                {t("actions.markUpToDate")}
              </button>
            {/if}
              <button class="mark-current-button" type="button" onclick={() => openInstalledVersionEditor(selectedSource)}>
                {selectedSource.installedVersionSource === "manual" ? t("actions.editSavedVersion") : t("actions.setInstalledVersion")}
              </button>
              {#if selectedSource.installedVersionSource === "manual"}
                <button class="mark-current-button" type="button" onclick={() => clearManualInstalledVersion(selectedSource)}>{t("actions.clearSavedVersion")}</button>
              {/if}
            </div>
            {#if installedVersionEditorOpenFor === selectedSource.id}
              <div class="installed-version-editor">
                <label for="installed-version-input">{t("detail.installedVersion")}</label>
                <input id="installed-version-input" bind:value={installedVersionDraft} placeholder={t("detail.placeholderVersion")} />
                <div class="installed-version-editor-actions">
                  <button class="mark-current-button" type="button" onclick={() => saveManualInstalledVersion(selectedSource)} disabled={!installedVersionDraft.trim()}>{t("actions.saveVersion")}</button>
                  <button class="mark-current-button" type="button" onclick={() => (installedVersionEditorOpenFor = null)}>{t("actions.cancel")}</button>
                </div>
                <div class="installed-version-hint">{t("detail.setOlderVersionHint")}</div>
              </div>
            {/if}
            {/if}
            {#if selectedSource.portableDirectory}
              {#if !isSelfPortable(selectedSource)&&isInstalled(selectedSource)}<button class="mark-current-button" type="button" disabled={!canRepairPortable(selectedSource)} onclick={()=>repairPortable(selectedSource)}>{t("portable.repairExact")}</button><p class="detail-hint">{t("portable.repairExactHint")}</p>{/if}
              {#if isInstalled(selectedSource) && !portableStates[selectedSource.id]?.executable}
                <p class="detail-hint">{t("portable.repairHint")}</p>

              {/if}
              {#if isSelfPortable(selectedSource)}
                <p class="detail-hint">{t("portable.selfUpdateConfirm")}</p>
              {/if}
              {#if portableStates[selectedSource.id]?.cleanupPending}<p role="status">{t("portable.cleanupPending",{count:portableStates[selectedSource.id].cleanupPending??0})}</p>{/if}
              {#if !isSelfPortable(selectedSource) && portableStates[selectedSource.id]?.rollback}
                {#each portableStates[selectedSource.id]?.snapshots ?? [{id:"previous",version:""}] as snapshot (snapshot.id)}
                  <button class="mark-current-button" type="button" disabled={anyOperationInFlight()} onclick={() => rollbackPortable(selectedSource,snapshot.id)}>{t("portable.rollback")} {snapshot.version}</button>
                {/each}
              {/if}
            {/if}
            {#if selectedSource.downloadPath && !selectedSource.portableDirectory}
              <button class="reopen-link" type="button" disabled={selectedSource.trackingOnly || isReleaseBlocked(selectedSource) || anyOperationInFlight()} onclick={() => reopenDownloaded(selectedSource)}>{t("actions.reopenDownloaded")}</button>
            {/if}
          </section>
          <section class="detail-card padded-detail" aria-label={t("detail.versionPolicy")}>
            <div class="detail-section-label">{t("detail.versionPolicy")}</div>
            {#if selectedSource.pinnedVersion}
              <div class="detail-asset">{t("detail.pinnedVersion", { version: selectedSource.pinnedVersion })}</div>
              <button class="mark-current-button" type="button" disabled={operationInFlight(selectedSource) || checking.includes(selectedSource.id)} onclick={() => setVersionPin(selectedSource, false)}>{t("detail.unpinVersion")}</button>
            {:else if installedVersionForComparison(selectedSource) || (selectedSource.version && selectedSource.version !== t("cards.unversionedRelease"))}
              <button class="mark-current-button" type="button" disabled={operationInFlight(selectedSource) || checking.includes(selectedSource.id)} onclick={() => setVersionPin(selectedSource, true)}>{t("detail.pinVersion")}</button>
            {/if}
            {#if selectedSource.version && selectedSource.version !== t("cards.unversionedRelease") && !isVersionSkipped(selectedSource, releaseIdentity(selectedSource))}
              <button class="mark-current-button" type="button" disabled={operationInFlight(selectedSource) || checking.includes(selectedSource.id)} onclick={() => skipThisVersion(selectedSource)}>{t("detail.skipRelease")}</button>
            {/if}
            {#each skippedReleaseIdentities(selectedSource) as identity (identity)}
              <div class="portable-folder-row">
                <span>{t("library.skippedVersion", { version: identity })}</span>
                <button class="mark-current-button" type="button" disabled={operationInFlight(selectedSource) || checking.includes(selectedSource.id)} onclick={() => reconsiderSkippedVersion(selectedSource, identity)}>{t("detail.restoreRelease", { version: identity })}</button>
              </div>
            {/each}
            {#if isReleaseBlocked(selectedSource)}
              <p class="detail-hint" role="status">{t("detail.releaseBlockedHint")}</p>

            {/if}
          </section>
{#if selectedSource.version && selectedSource.version !== t("cards.unversionedRelease")}
            <section class="detail-card release-notes-card" aria-label={t("detail.releaseNotes")}>
              <div class="detail-section-label">{t("detail.releaseNotes")}</div>
              <div class="heading-actions" style="justify-content: space-between;">
                <h2>{t("detail.whatsNewIn", { version: selectedSource.version })}</h2>
                {#if releaseNotesTranslationEnabled}
                  <button class="icon-button release-translate-button" type="button" aria-label={translationBusyKey===translationKey?t("actions.cancel"):translationIsShown ? t("detail.showOriginal") : t("detail.translateLocally")} data-tooltip={translationBusyKey === translationKey && translationProgress ? translationProgress : (translationIsShown ? t("detail.showOriginal") : t("detail.translateLocally"))} onclick={toggleLatestReleaseNotesTranslation} disabled={translationBusyKey !== null&&translationBusyKey!==translationKey}>
                    {#if translationBusyKey === translationKey}
                      <svg class="spinning" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" aria-hidden="true"><path d="M8.13,21.21Q6.3,20.43 4.94,19.06Q3.58,17.7 2.79,15.88T2,11.99T2.79,8.11T4.94,4.94T8.13,2.79T12,2q0.43,0 0.71,0.29T13,3q0,0.42-0.29,0.71T12,4Q8.68,4 6.34,6.34T4,12t2.34,5.66T12,20t5.66-2.34T20,12q0-0.43 0.29-0.71T21,11q0.43,0 0.71,0.29T22,12q0,2.05-0.79,3.88t-2.15,3.19t-3.17,2.15T12.01,22T8.13,21.21Z"/></svg>
                    {:else}
                      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" aria-hidden="true"><path d="M11.9,22l4.55-12h2.1L23.1,22H21l-1.07-3.05H15.08L14,22H11.9ZM4,19L2.6,17.6l5.05-5.05q-0.88-0.88-1.59-2T4.75,8h2.1q0.5,0.97 1,1.7t1.2,1.45q0.82-0.82 1.71-2.31T12.1,6H1V4H8V2h2V4h7V6H14.1q-0.53,1.8-1.58,3.7t-2.07,2.9l2.4,2.45L12.1,17.1L9.05,13.98L4,19Zm11.7-1.8h3.6l-1.8-5.1l-1.8,5.1Z"/></svg>
                    {/if}
                  </button>
                {/if}
              </div>
              {#if translationBusyKey === translationKey && translationProgress}
                <p class="detail-hint" role="status">{translationProgress}</p>
              {/if}
              {#if translationError && translationError.key === translationKey}
                <p class="translation-error" role="alert">{translationError.message}</p>
              {/if}
              {#if selectedSource.releaseNotes?.trim()}
                <div class="release-notes-content markdown-body" use:releaseNoteLinkOpener>{@html renderedReleaseNotes}</div>
              {:else}
                <p class="release-notes-empty">{t("cards.noReleaseNotes")}</p>
              {/if}
            </section>
          {/if}
          {#if platform}
            <section class="detail-card padded-detail" aria-label={t("history.heading")}>
              {#key JSON.stringify([selectedSource.id,selectedSource.url,selectedSource.privateProvider,selectedSource.assetExtension,selectedSource.assetPattern,selectedSource.assetPatternMode,selectedSource.assetArchitecture,selectedSource.portableDirectory,selectedSource.releaseTagPattern,selectedSource.versionExtractionPattern,selectedSource.versionExtractionSource,requestedHistory(selectedSource)?.nonce??null])}
                <ReleaseHistory source={selectedSource} {platform} initialRequest={requestedHistory(selectedSource)} disabled={anyOperationInFlight() || checking.includes(selectedSource.id) || isSelfPortable(selectedSource) || selectedSource.trackingOnly === true || !lifecycleAllowed(selectedSource)}
                  installedVersion={operationVersion(selectedSource)} onRepair={selectedSource.portableDirectory?(release,asset)=>installHistoricalRelease(selectedSource,release,asset,true):undefined}
                  onInstall={(release,asset) => installHistoricalRelease(selectedSource,release,asset)} />
              {/key}
            </section>
          {/if}
          {@render sharedDetailCards(selectedSource)}
          <section class="detail-card hash-card" aria-label={t("detail.hashCertificate")}>
            <div class="detail-section-label">{t("detail.hashCertificate")}</div>
            {#if selectedSource.sha256}
              <div class="hash-label">{t("cards.publishedBySource")}</div>
              <code class="hash-value">{formatSha256(selectedSource.sha256)}</code>
            {/if}
            {#if selectedSource.downloadedSha256}
              <div class="hash-label">{t("cards.downloadedFile")}</div>
              <code class="hash-value">{formatSha256(selectedSource.downloadedSha256)}</code>
            {/if}
            <div class:hash-failed={selectedSource.hashVerified === false && Boolean(selectedSource.sha256)} class="hash-status">
              {#if selectedSource.hashVerified === true}
                {t("cards.verifiedAgainstSource")}
              {:else if selectedSource.hashVerified === false && selectedSource.sha256}
                {t("cards.verificationFailed")}
              {:else if selectedSource.downloadedSha256}
                {t("cards.calculatedLocally")}
              {:else if selectedSource.sha256}
                {t("cards.pendingVerification")}
              {:else}
                {t("cards.noChecksumAvailable")}
              {/if}
            </div>
            <div class="verification-status" style={selectedSource.verificationStatus === "verified" || selectedSource.hashVerified === true ? "color: #1d9bf0;" : selectedSource.verificationStatus === "failed" || selectedSource.hashVerified === false ? "color: #e9254f;" : ""}>
              {t("cards.integrityStatus")}
              {#if selectedSource.verificationStatus === "verified" || selectedSource.hashVerified === true}
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="18px" width="18px" fill="currentColor" aria-hidden="true" style="vertical-align:middle;"><path d="M8.6,22.5L6.7,19.3L3.1,18.5l0.35-3.7L1,12L3.45,9.2L3.1,5.5L6.7,4.7L8.6,1.5L12,2.95L15.4,1.5l1.9,3.2l3.6,0.8L20.55,9.2L23,12l-2.45,2.8l0.35,3.7l-3.6,0.8l-1.9,3.2L12,21.05L8.6,22.5Zm0.85-2.55L12,18.85l2.6,1.1l1.4-2.4l2.75-0.65L18.5,14.1L20.35,12L18.5,9.85l0.25-2.8L16,6.45l-1.45-2.4L12,5.15L9.4,4.05L8,6.45L5.25,7.05L5.5,9.85L3.65,12L5.5,14.1L5.25,16.95L8,17.55l1.45,2.4ZM12,12Zm-1.05,3.55L16.6,9.9L15.2,8.45L10.95,12.7L8.8,10.6L7.4,12l3.55,3.55Z"/></svg>
              {:else if selectedSource.verificationStatus === "failed" || selectedSource.hashVerified === false}
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="18px" width="18px" fill="currentColor" aria-hidden="true" style="vertical-align:middle;"><path d="M14.65,11.85L16.6,9.9L15.2,8.45l-1.97,1.97l1.42,1.43Zm6.2,6.2l-2.2-2.2L18.5,14.1L20.35,12L18.5,9.85l0.25-2.8L16,6.45l-1.45-2.4L12,5.15L9.4,4.05L8.48,5.65L7,4.17L8.6,1.5L12,2.95L15.4,1.5l1.9,3.2l3.6,0.8L20.55,9.2L23,12l-2.45,2.8l0.3,3.25Zm-11.4,1.9L12,18.85l2.6,1.1l0.95-1.6l-3.7-3.7l-0.9,0.9L7.4,12l1.4-1.4l2.15,2.1l-0.53,0.53L5.35,8.15L5.5,9.85L3.65,12L5.5,14.1L5.25,16.95L8,17.55l1.45,2.4ZM8.6,22.5L6.7,19.3L3.1,18.5l0.35-3.7L1,12L3.45,9.2L3.15,5.95L1.4,4.2L2.8,2.8L21.2,21.2l-1.4,1.4L17,19.8l-1.6,2.7L12,21.05L8.6,22.5Zm4.63-12.08ZM9.6,12.4Z"/></svg>
              {:else if selectedSource.sha256}
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="18px" width="18px" fill="currentColor" aria-hidden="true" style="vertical-align:middle;"><path d="M8.06,13.06Q8.5,12.63 8.5,12T8.06,10.94T7,10.5T5.94,10.94T5.5,12t0.44,1.06T7,13.5t1.06-0.44Zm5,0Q13.5,12.63 13.5,12t-0.44-1.06T12,10.5t-1.06,0.44T10.5,12t0.44,1.06T12,13.5t1.06-0.44Zm5,0Q18.5,12.63 18.5,12t-0.44-1.06T17,10.5t-1.06,0.44T15.5,12t0.44,1.06T17,13.5t1.06-0.44ZM12,22q-2.07,0-3.9-0.79q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22Zm0-2q3.35,0 5.68-2.32T20,12T17.68,6.32T12,4T6.33,6.32T4,12t2.33,5.68T12,20Zm0-8Z"/></svg>
              {/if}
              <strong>
                {selectedSource.verificationStatus === "verified" || selectedSource.hashVerified === true
                  ? t("cards.verified")
                  : selectedSource.verificationStatus === "failed" || selectedSource.hashVerified === false
                    ? t("cards.verificationFailedStatus")
                    : selectedSource.sha256
                      ? t("cards.pendingVerificationStatus")
                      : t("cards.noChecksumAvailableStatus")}
              </strong>
            </div>
            {#if currentSignature(selectedSource)}
              {@const evidence=currentSignature(selectedSource)!}
              <div class="verification-status">{t("signature.title")} <strong>{t("signature."+evidence.status)}</strong></div>
              {#if evidence.signer}<div class="detail-extension">{t("signature.signer",{name:evidence.signer})}</div>{/if}
              <div class="detail-extension">{evidence.detail}</div>
            {:else}
              <div class="verification-status">{t("signature.title")} <strong>{t("signature.pending")}</strong></div>
            {/if}
            <button class="mark-current-button" type="button" title={t("signature.verify")} disabled={!selectedSource.assetUrl || selectedSource.releaseCheckSucceeded === false || anyOperationInFlight() || updateAllInProgress || !!verifying} onclick={() => verifySource(selectedSource)}>
              {verifying === selectedSource.id ? t("actions.verifying") : t("signature.verify")}
            </button>
            {#if platform?.os==="linux"&&!selectedSource.packageIdentity}
              {#key JSON.stringify([selectedSource.id,selectedSource.version,selectedSource.assetUrl,selectedSource.assetName,selectedSource.privateProvider,selectedSource.sha256])}
                <DetachedSignaturePanel source={selectedSource} rule={detachedRule(getSettings().plugins,selectedSource.id)} disabled={anyOperationInFlight()||updateAllInProgress||weeklyRunning!==null||scheduledCheckRunning} onSave={saveDetachedSignature}/>
              {/key}
            {/if}
          </section>
          <section class="detail-card source-card" aria-label={t("detail.sourceDetails")}>
            <a class="detail-repository" href={selectedSource.url} target="_blank" rel="noreferrer">{selectedSource.url}</a>
            <div class="detail-extension">{t("cards.requestedFileType", { extension: selectedSource.assetExtension || t("cards.automaticPlatformMatch") })}</div>
            {#if selectedSource.assetPattern}
              <div class="detail-extension">{t("cards.assetPattern", { pattern: selectedSource.assetPattern })}</div>
            {/if}
            {#if selectedSource.assetExtension || selectedSource.assetPattern}
              <div class="detail-extension">{t("cards.architecture", { architecture: architectures.find((architecture) => architecture.value === (selectedSource.assetArchitecture ?? "auto"))?.label ?? t("addApp.architectureAuto") })}</div>
            {/if}
            {#if selectedSource.assetUrl}
              {#if downloading === selectedSource.id}
                <div class="operation-progress">
                  <div class="operation-progress-row">
                    <span class="operation-progress-label" role="status" aria-live="polite">{downloadStatusLabel}</span>
                    {#if downloadPercent !== null}
                      <span class="operation-progress-percent">{downloadPercent}%</span>
                    {/if}
                  </div>
                  <div
                    class="operation-progress-track"
                    role="progressbar"
                    aria-label={downloadStatusLabel}
                    aria-valuemin="0"
                    aria-valuemax="100"
                    aria-valuenow={downloadPercent ?? undefined}
                  >
                    {#if downloadPercent !== null}
                      <span class="operation-progress-fill" style={`width: ${downloadPercent}%`}></span>
                    {:else}
                      <span class="linear-progress-bar primary"><span></span></span>
                      <span class="linear-progress-bar secondary"><span></span></span>
                    {/if}
                  </div>
                  {#if downloadDetailLabel}
                    <div class="operation-progress-detail">{downloadDetailLabel}</div>
                  {/if}
                </div>
              {/if}
              {#if downloading === selectedSource.id && ["downloading","paused","cancelling","control-unknown"].includes(downloadStatus)}
                <div class="download-controls">
                  {#if downloadStatus==="paused"||downloadStatus==="control-unknown"}
                    <Button
                      class="detail-download"
                      variant="text"
                      type="button"
                      onclick={() => requestDownloadControl(selectedSource,"resume")}
                      disabled={uninstalling !== null}
                    >
                      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M8,19V5l11,7L8,19Zm2-7Zm0,3.35L15.25,12L10,8.65v6.7Z"/></svg>
                      {t("actions.resume")}
                    </Button>
                  {:else}
                    <Button
                      class="detail-download"
                      variant="text"
                      type="button"
                      onclick={() => requestDownloadControl(selectedSource,"pause")}
                      disabled={uninstalling !== null || downloadStatus==="cancelling"}
                    >
                      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M13,19V5h6V19H13ZM5,19V5h6V19H5Zm10-2h2V7H15V17ZM7,17H9V7H7V17ZM7,7V17V7Zm8,0V17V7Z"/></svg>
                      {t("actions.pause")}
                    </Button>
                  {/if}
                  {#if downloadStatus==="control-unknown"}<Button class="detail-download" variant="text" type="button" onclick={()=>requestDownloadControl(selectedSource,"pause")}>{t("actions.pause")}</Button>{/if}
                  <Button
                    class="detail-download"
                    variant="text"
                    type="button"
                    onclick={() => requestDownloadControl(selectedSource,"cancel")}
                    disabled={uninstalling !== null || downloadStatus==="cancelling"}
                  >
                    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="#b00020" aria-hidden="true"><path d="M8,8v8V8ZM6,18V6H18V18H6Zm2-2h8V8H8v8Z"/></svg>
                    {t("actions.cancel")}
                  </Button>
                </div>
              {:else if downloading !== selectedSource.id}
                <Button class="detail-download" variant="text" type="button" onclick={() => runPrimaryAction(selectedSource)} disabled={!!weeklyRunning||scheduledCheckRunning||!canInstallOrUpdate(selectedSource)}>
                  <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M480-320 280-520l56-58 104 104v-326h80v326l104-104 56 58-200 200ZM240-160q-33 0-56.5-23.5T160-240v-120h80v120h480v-120h80v120q0 33-23.5 56.5T720-160H240Z"/></svg>
                  {installActionLabel(selectedSource)}
                </Button>
              {/if}
            {/if}
          </section>


        </section>
      {:else}
      <div class="page-heading">
        <div>
          <h1>{t("navigation.apps")}</h1>
        </div>
        <div class="heading-actions">
          {#if eligibleUpdateCount > 0 || updateAllInProgress}
            <Button class="primary-button" variant="unelevated" type="button" onclick={updateAllApps} disabled={updateAllInProgress || checking.length > 0 || !sources.length}>
              {updateAllInProgress ? t("updateAll.updatingAll") : t("updateAll.updateAllCount", { count: eligibleUpdateCount })}
            </Button>
            {#if updateAllInProgress}
              <button type="button" class="mark-current-button batch-cancel" disabled={updateAllCancelling} onclick={cancelUpdateAll}>{t(updateAllCancelling?"updateAll.cancelling":"actions.cancel")}</button>
            {/if}
          {/if}
          <Button
            class="icon-button refresh-button"
            variant="text"
            type="button"
aria-label={t("dialogs.checkForUpdates")}
            data-tooltip={t("dialogs.checkForUpdates")}
            onclick={refreshAll}
            disabled={!sources.length || checking.length > 0}
          >
            <svg class:spinning={checking.length > 0} xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M204-318q-22-38-33-78t-11-82q0-134 93-228t227-94h7l-64-64 56-56 160 160-160 160-56-56 64-64h-7q-100 0-170 70.5T240-478q0 26 6 51t18 49l-60 60ZM481-40 321-200l160-160 56 56-64 64h7q100 0 170-70.5T720-482q0-26-6-51t-18-49l60-60q22 38 33 78t11 82q0 134-93 228t-227 94h-7l64 64-56 56Z"/></svg>
          </Button>
          <Button class="primary-button add-button" variant="unelevated" type="button" onclick={() => {
            if (selectionMode) {
              showActionsSheet = true;
            } else {
              void startAdd();
            }
          }}>
            {#if selectionMode}
              <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" aria-hidden="true"><path d="M12,20q-0.82,0-1.41-0.59T10,18t0.59-1.41T12,16t1.41,0.59Q14,17.18 14,18t-0.59,1.41T12,20Zm0-6q-0.82,0-1.41-0.59T10,12t0.59-1.41T12,10t1.41,0.59Q14,11.18 14,12t-0.59,1.41T12,14Zm0-6q-0.82,0-1.41-0.59T10,6t0.59-1.41T12,4t1.41,0.59Q14,5.18 14,6T13.41,7.41T12,8Z"/></svg>
            {:else}
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M440-440H200v-80h240v-240h80v240h240v80H520v240h-80v-240Z"/></svg>
            {/if}
            {selectionMode ? t("cards.actions") : t("actions.add")}
          </Button>
        </div>
      </div>

      {#if selectedQueueActive}
        <div class="batch-progress">
          <span role="status">{t(selectedQueueStopping?"batch.queueStopping":selectedQueuePaused?"updateAll.queuePaused":"status.checking")}</span>
          <button type="button" class="mark-current-button" disabled={selectedQueueStopping} onclick={()=>{if(selectedQueuePaused){selectedGate?.resume();selectedQueuePaused=false;}else if(selectedGate?.pause())selectedQueuePaused=true;}}>{t(selectedQueuePaused?"updateAll.queueResume":"updateAll.queuePause")}</button>
          <button type="button" class="mark-current-button" disabled={selectedQueueStopping} onclick={()=>{selectedQueueStopping=true;selectedGate?.cancel();}}>{t("batch.queueStop")}</button>
        </div>
      {/if}
      {#if lastBatch}
        <section class="update-queue-list" aria-label={t("batch.results")}>
          <div><strong>{t("batch.results")}</strong><button class="mark-current-button" type="button" onclick={()=>lastBatch=null}>{t("actions.dismiss")}</button></div>
          {#each lastBatch.results as result (result.sourceId)}
            <div><span>{batchNames[result.sourceId]??result.sourceId}</span><small>{result.outcome?t("batch.outcome."+result.outcome):t("batch."+(result.skipped?"skipped":result.ok?"completed":"failed"))}{#if result.error||result.skipReason} · {result.error??result.skipReason}{/if}</small></div>
          {/each}
        </section>
      {/if}
      {#if updateAllInProgress&&updateAllProgress}
        <div class="batch-progress" bind:this={queueRoot} role="status" aria-live="polite">
          <span>{t("updateAll.progress",{done:updateAllProgress.completed+updateAllProgress.failed+updateAllProgress.skipped+updateAllProgress.cancelled,total:updateAllProgress.total})}</span>
          <progress aria-label={t("updateAll.updatingAll")} max={Math.max(1,updateAllProgress.total)} value={updateAllProgress.completed+updateAllProgress.failed+updateAllProgress.skipped+updateAllProgress.cancelled}></progress>
          {#if updateAllProgress.currentId}<span>{sources.find(item=>item.id===updateAllProgress?.currentId)?.repo??""}</span>{#if batchPercent!==null}<progress aria-label={t("detail.downloadStatusDownloading")} max="100" value={batchPercent}></progress><span>{batchPercent}%</span>{/if}{#if batchTransferStatus==="paused"}<span>{t("download.paused")}</span>{/if}{/if}
          {#if updateAllProgress.paused}<span>{t("updateAll.queuePaused")}</span>{/if}
          <button type="button" class="mark-current-button" disabled={updateAllCancelling} onclick={()=>updateAllProgress?.paused?activeUpdateAll?.resume():activeUpdateAll?.pause()}>{t(updateAllProgress.paused?"updateAll.queueResume":"updateAll.queuePause")}</button>
          <button type="button" class="mark-current-button" aria-expanded={queueExpanded} onclick={()=>queueExpanded=!queueExpanded}>{t("updateAll.queueDetails")}</button>
        </div>
        {#if queueExpanded}
          <section aria-label={t("updateAll.queueDetails")} class="update-queue-list">
            {#each Object.entries(updateAllProgress.statuses??{}) as [id,status] (id)}
              <div><span>{sources.find(item=>item.id===id)?.repo??id}</span><small>{t("updateAll.queueStatus."+status)}</small>
                {#if status==="pending"}<button type="button" class="mark-current-button" disabled={updateAllCancelling||updateAllProgress.skipRequested?.includes(id)} onclick={()=>activeUpdateAll?.skipPending(id)}>{t(updateAllProgress.skipRequested?.includes(id)?"updateAll.queueSkipped":"updateAll.queueSkip")}</button>{/if}
              </div>
            {/each}
          </section>
        {/if}
      {/if}
      <div class="summary-row">
        <div class="summary-card">
          <span class="summary-icon purple">
            <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="4" y="4" width="6" height="6" rx="1.5"></rect><rect x="14" y="4" width="6" height="6" rx="1.5"></rect><rect x="4" y="14" width="6" height="6" rx="1.5"></rect><rect x="14" y="14" width="6" height="6" rx="1.5"></rect></svg>
          </span>
          <div><span class="summary-label">{t("library.inYourLibrary")}</span><strong>{sources.length}</strong></div>
        </div>
        <div class="summary-card">
          <span class="summary-icon green">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m5 12 4 4L19 6"></path></svg>
          </span>
          <div><span class="summary-label">{t("library.withReleaseDetected")}</span><strong>{sources.filter((source) => source.assetUrl).length}</strong></div>
        </div>
        <div class="summary-card platform-summary">
          <span class="summary-icon blue">
            <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="13" rx="2"></rect><path d="M8 21h8M12 17v4"></path></svg>
          </span>
          <div><span class="summary-label">{t("library.installersFor", { platform: platformName })}</span></div>
        </div>
      </div>

      <div class="list-heading">
        <div class="list-heading-title"><h2>{t("library.trackedApps")}</h2><span class="list-count">{selectionMode ? t("library.selectedCount", { count: selectedAppIds.size }) : t("library.appCount", { count: visibleSources.length })}</span></div>
        <div class="search-and-controls">
          <label class="source-quick-filter"><span>{t("filters.source")}</span><select bind:value={filterSource}><option value="">{t("filters.allSources")}</option>{#each allSources as src}<option value={src}>{src}</option>{/each}</select></label>
          <div class="search-box">
            <label class="search-input">
              <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7"></circle><path d="m20 20-4-4"></path></svg>
              <input bind:value={filter} placeholder={t("library.search")} aria-label={t("library.search")} />
            </label>
            <div class="control-buttons">
              {#if selectedAppIds.size > 0}
                <Button class="icon-button" variant="text" type="button" aria-label={t("menus.clearSelection")} data-tooltip={t("menus.clearSelection")} onclick={clearSelection}>
                  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M19.78,22.6L14.18,17H7V9.82L1.4,4.22L2.8,2.8L21.2,21.2l-1.43,1.4ZM9,15h3.18L9,11.83V15Zm8-0.83l-2-2V9H11.83l-2-2H17v7.17ZM5,19v2q-0.83,0-1.41-0.59T3,19H5ZM3,17V15H5v2H3Zm0-4V11H5v2H3ZM3,9V7H5V9H3ZM7,21V19H9v2H7ZM7,5V3H9V5H7Zm4,16V19h2v2H11ZM11,5V3h2V5H11Zm4,16V19h2v2H15ZM15,5V3h2V5H15Zm4,12V15h2v2H19Zm0-4V11h2v2H19Zm0-4V7h2V9H19Zm0-4V3q0.83,0 1.41,0.59T21,5H19Z"/></svg>
                </Button>
              {:else}
                <Button class="icon-button" variant="text" type="button" aria-label={t("menus.selectAll")} data-tooltip={t("menus.selectAll")} onclick={selectAll}>
                  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M7,17V7H17V17H7Zm2-2h6V9H9v6ZM5,19v2q-0.83,0-1.41-0.59T3,19H5ZM3,17V15H5v2H3Zm0-4V11H5v2H3ZM3,9V7H5V9H3ZM5,5H3Q3,4.17 3.59,3.59T5,3V5ZM7,21V19H9v2H7ZM7,5V3H9V5H7Zm4,16V19h2v2H11ZM11,5V3h2V5H11Zm4,16V19h2v2H15ZM15,5V3h2V5H15Zm4,16V19h2q0,0.82-0.59,1.41T19,21Zm0-4V15h2v2H19Zm0-4V11h2v2H19Zm0-4V7h2V9H19Zm0-4V3q0.83,0 1.41,0.59T21,5H19Z"/></svg>
                </Button>
              {/if}
              <span class="control-count">{sources.length}</span>
              <div class="views-menu">
                <button type="button" class="icon-button" aria-label={t("menus.sort")} data-tooltip={t("menus.sort")} aria-expanded={showSortMenu} onclick={() => (showSortMenu = !showSortMenu)}>
                  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M3,18V16H9v2H3Zm0-5V11H15v2H3ZM3,8V6H21V8H3Z"/></svg>
                </button>
                {#if showSortMenu}
                  <button class="menu-overlay" type="button" aria-label={t("menus.closeSortMenu")} onclick={() => (showSortMenu = false)}></button>
                  <div class="views-menu-panel">
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.sortBy")}</span>
                      {#each sortOptions as option (option.value)}
                        <button type="button" class:active={sortBy === option.value} aria-pressed={sortBy === option.value} onclick={() => setSortBy(option.value)}>{option.label}</button>
                      {/each}
                    </div>
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.order")}</span>
                      <div class="segmented" role="group" aria-label={t("menus.sortOrder")}>
                        <button type="button" class:active={sortDirection === "asc"} aria-pressed={sortDirection === "asc"} onclick={() => setSortDirection("asc")}>{t("menus.ascending")}</button>
                        <button type="button" class:active={sortDirection === "desc"} aria-pressed={sortDirection === "desc"} onclick={() => setSortDirection("desc")}>{t("menus.descending")}</button>
                      </div>
                    </div>
                  </div>
                {/if}
              </div>
              <div class="views-menu">
                <button type="button" class="icon-button" aria-label={t("menus.viewsAndFilters")} data-tooltip={t("menus.viewsAndFilters")} onclick={() => (showViewsMenu = !showViewsMenu)}>
                  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="#1f1f1f" aria-hidden="true"><path d="M10,18V16h4v2H10ZM6,13V11H18v2H6ZM3,8V6H21V8H3Z"/></svg>
                </button>
                {#if showViewsMenu}
                  <button class="menu-overlay" type="button" aria-label={t("menus.closeViewsMenu")} onclick={() => (showViewsMenu = false)}></button>
                  <div class="views-menu-panel">
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.views")}</span>
                      <div class="segmented" role="group" aria-label={t("menus.viewsLabel")}>
                        <button type="button" class:active={primaryView === "all"} aria-pressed={primaryView === "all"} onclick={() => { setPrimaryView("all"); }}>{t("menus.all", { count: sources.length })}</button>
                        <button type="button" class:active={primaryView === "ignored"} aria-pressed={primaryView === "ignored"} onclick={() => { setPrimaryView("ignored"); }}>{t("menus.ignored", { count: sources.filter((s) => isIgnored(s,new Date(observationReviewTime))).length })}</button>
                      </div>
                    </div>
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.filters")}</span>
                      <label><input type="checkbox" bind:checked={filterIntelOnly} /><span class="filter-name">{t("menus.intelOnly")}</span><span class="filter-count">{sources.filter((s) => isIntelOnlySource(s)).length}</span></label>
                      <label><input type="checkbox" bind:checked={filterDiscontinued} /><span class="filter-name">{t("menus.discontinued")}</span><span class="filter-count">{sources.filter((s) => isDiscontinuedSource(s)).length}</span></label>
                      <label><input type="checkbox" bind:checked={filterCheckFailures} /><span class="filter-name">{t("menus.checkFailures")}</span><span class="filter-count">{sources.filter((s) => hasCheckFailure(s)).length}</span></label>
                      <label><input type="checkbox" bind:checked={filterFavorites} /><span class="filter-name">{t("menus.favorites")}</span><span class="filter-count">{favoriteIds.size}</span></label>
                      <label><input type="checkbox" bind:checked={filterRecent} /><span class="filter-name">{t("menus.recent")}</span><span class="filter-count">{sources.filter((s) => isRecentSource(s, { now: new Date(observationReviewTime) })).length}</span></label>
                    </div>
                    <div class="menu-section">
                      <div class="segmented" role="group" aria-label={t("menus.filters")}>
                        <button type="button" onclick={openFilterSheet}>{t("dialogs.filterApps")}</button>
                        <button type="button" disabled={!hasActiveFilters} onclick={()=>clearFilters()}>{t("filters.reset")}</button>
                      </div>
                    </div>
                  </div>
                {/if}
              </div>
            </div>
          </div>
          {#if checking.length > 0}
            <span class="linear-progress" role="progressbar" aria-label={t("status.checking")}>
              <span class="linear-progress-bar primary"><span></span></span>
              <span class="linear-progress-bar secondary"><span></span></span>
            </span>
          {/if}
        </div>
      </div>

      {#if ready&&localLibrary.error}<p role="alert">{t("localInventory.title")}: {localLibrary.error}</p>{/if}
      {#if !sources.length&&!visibleLocalObservations.length}
        <div class="empty-state">
          <p>{t("library.emptyState")}</p>
        </div>
      {:else if !visibleSources.length&&!visibleLocalObservations.length}
        <div class="empty-filter">{t("library.emptyFilter", { filter })}</div>
      {:else}
        <div class="app-list">
          {#each visibleSources as source (source.id)}
            {@const sourceError = source.error}
            {@const isSelectedSource = selectionMode && isSelected(source.id)}
            <Card variant="outlined" class={`app-card${isSelectedSource ? " app-card--selected" : ""}${isPinned(source.id) ? " app-card--pinned" : ""}`}>
              <article class="app-card-content">
                <button class="app-open-button" type="button" aria-label={(selectionMode?t("library.toggleSelectionFor",{name:appNameFor(source)}):t("library.openDetailsFor",{name:appNameFor(source)}))} aria-pressed={selectionMode?isSelectedSource:undefined} aria-describedby={`app-description-${source.id}`} onclick={()=>selectionMode?toggleSelection(source.id):(selectedSourceId=source.id)}>
                  <span class="avatar-status" aria-hidden="true">
                  <span class="avatar-open-button" aria-hidden="true">
                    <span class="app-avatar" class:has-icon={Boolean(!source.privateProvider&&source.iconUrl)}>
                      {source.repo.split("/").at(-1)?.slice(0, 1).toUpperCase() ?? "G"}
                      {#if !source.privateProvider&&source.iconUrl}
                        <img src={source.iconUrl} alt="" loading="lazy" decoding="async" onerror={(event) => event.currentTarget.setAttribute("hidden", "")} />
                      {/if}
                    </span>
                  </span>
                    <span class="avatar-error-badge" class:error={!!sourceError} class:checking={!sourceError&&checking.includes(source.id)} class:uptodate={!sourceError&&["sourceStatus.upToDate","nativeManagers.noReportedUpdates"].includes(sourceStatusKey(source))}></span>
                  </span>
                  <span class="app-details" id={`app-description-${source.id}`}>
                    <span class="app-title-row">
                      <span class="app-name">{source.repo.split("/").at(-1)}</span>
                      {#if hasUpdate(source)}<span class="update-badge">{t("library.updateAvailable")}</span>{/if}
                      {#if isIgnored(source,new Date(observationReviewTime))}<span class="update-badge" style="background:#9e9e9e;">{t("library.ignored")}</span>{/if}
                      {#if source.pinnedVersion}<span class="category-badge">{t("detail.pinnedVersion", { version: source.pinnedVersion })}</span>{/if}
                      {#if isVersionSkipped(source, releaseIdentity(source))}<span class="update-badge" style="background:#ff9800;">{t("library.skippedVersion", { version: releaseIdentity(source) })}</span>{/if}
                      {#if appCategories[source.id]?.length}
                        <span class="category-badges">
                          {#each appCategories[source.id] as cat}
                            <span class="category-badge">{cat}</span>
                          {/each}
                        </span>
                      {/if}
                    </span>
                    <span class="repo-link">{t("library.byAuthor", { author: source.repo.split("/").slice(0, -1).join("/") })}</span>
                    <span class="card-state">{sourceStatusLabel(source)}{#if source.version} · {source.version}{/if}{#if installedVersionForComparison(source)} · {installedEvidenceLabel(source)}: {installedVersionForComparison(source)}{/if}</span>
                  </span>
                  <span class="release-summary">
                    {#if source.version}<span class="release-version">{source.version}</span>{/if}
                    {#if source.releaseDate}<span class="release-date" title={t("library.releaseDate")}>{releaseDateLabel(source.releaseDate)}</span>{/if}
                  </span>

                </button>
                {#if sourceError}
                  <details class="card-error-disclosure">
                    <summary aria-label={t("errors.showUpdateErrorFor",{name:appNameFor(source),error:sourceError})}>!</summary>
                    <div class="card-error-panel">
                      <strong>{t("errors.updateCheckError",{error:sourceError})}</strong>
                      <span class="avatar-error-message">{sourceError}</span>
                      <button class="avatar-error-copy" type="button" onclick={()=>copySourceError(sourceError)}>{t("actions.copy")}</button>
                    </div>
                  </details>
                {/if}
                {#if isInstalled(source)}
                  <button
                    class="app-launch-button"
                    type="button"
                    aria-label={t("dialogs.openAppAria", { name: appNameFor(source) })}
                    data-tooltip={t("dialogs.openApp")}
                    disabled={!canOpenInstalled(source)}
                    onclick={(event) => {
                      event.stopPropagation();
                      void launchInstalledApp(source);
                    }}
                    onkeydown={(event) => event.stopPropagation()}
                  >
                    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" aria-hidden="true"><path d="M5,21q-0.83,0-1.41-0.59T3,19V5Q3,4.17 3.59,3.59T5,3h7V5H5V19H19V12h2v7q0,0.82-0.59,1.41T19,21H5Zm4.7-5.3L8.3,14.3L17.6,5H14V3h7v7H19V6.4L9.7,15.7Z"/></svg>
                  </button>
                {/if}
              </article>
            </Card>
          {/each}
        </div>
      {/if}
      {#if ready&&visibleLocalObservations.length}
        <LocalLibraryObservations rows={visibleLocalObservations} reviews={localReviews} disabled={anyOperationInFlight()||updateAllInProgress||batchBusy||!!weeklyRunning} onOpen={openLocalInventory}/>
      {/if}
      {/if}
    </section>
  </main>

  {#if showFilterSheet}
    <LibraryFilterSheet bind:filterName bind:filterAuthor bind:filterAppId bind:filterUpdatedOnly bind:filterNotInstalledOnly bind:filterSource bind:filterCategory bind:filterSystemCategory bind:filterTag {allSources} {allCategories} {allTags} {systemCategoryOptions} {closeFilterSheet} {clearFilters} {applyFilters}/>
  {/if}

  {#if showActionsSheet && selectionMode && selectedAppIds.size > 0}
    <LibraryActionsSheet count={selectedAppIds.size} busy={batchBusy||anyOperationInFlight()||scheduledCheckRunning}
      onClose={()=>{if(!batchBusy)showActionsSheet=false;}}
      batchDelete={()=>runSelectedBatch(batchDelete,true)} batchCheckRelease={()=>runSelectedBatch(batchCheckRelease,true)}
      batchInstallOrUpdate={()=>runSelectedBatch(batchInstallOrUpdate,true)} batchPin={()=>runSelectedBatch(batchPin)}
      batchUnpin={()=>runSelectedBatch(batchUnpin)} batchFavorite={()=>runSelectedBatch(batchFavorite)}
      batchUnfavorite={()=>runSelectedBatch(batchUnfavorite)} batchClassify={patch=>classifyTrackedSources([...selectedAppIds],patch)}/>
  {/if}

</div>
{/if}

  <Dialog bind:open={removeConfirmOpen} onSMUIDialogClosed={()=>finishConfirm()} aria-labelledby="remove-confirm-title" aria-describedby="remove-confirm-content">
    <DialogTitle id="remove-confirm-title">{t("dialogs.removeConfirmTitle", { name: removeConfirmTitle })}</DialogTitle>
    <DialogContent id="remove-confirm-content">{t("dialogs.removeConfirmMessage", { name: removeConfirmMessage })}</DialogContent>
    <DialogActions>
      <Button onclick={() => resolveConfirm(false)} variant="unelevated">{t("actions.cancel")}</Button>
      <Button onclick={() => resolveConfirm(true)} variant="unelevated" class="destructive-button">{t(removeConfirmActionLabel)}</Button>
    </DialogActions>
  </Dialog>

<style>
  :global(#remove-confirm-content) { white-space: pre-wrap; overflow-wrap: anywhere; max-height: 60vh; overflow-y: auto; }
  .batch-progress {display:flex;flex-wrap:wrap;align-items:center;gap:8px 14px;padding:12px 0;color:var(--muted);font-size:12px;overflow-wrap:anywhere;}
  .batch-progress progress {min-width:100px;flex:1;accent-color:var(--accent);}
  .batch-cancel {margin:0;white-space:nowrap;}

  .detail-external-link { color: inherit; text-decoration: underline; text-underline-offset: 0.15em; overflow-wrap: anywhere; user-select: text; }
  .detail-external-link:focus-visible { outline: 2px solid currentColor; outline-offset: 3px; }
  .portable-folder-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .portable-folder-row span { min-width: 0; overflow-wrap: anywhere; user-select: text; }

  @font-face {
    font-family: "Roboto";
    font-style: normal;
    font-weight: 100 900;
    font-display: swap;
    src: url("../assets/fonts/Roboto/Roboto-VariableFont_wdth,wght.ttf") format("truetype");
  }
  @font-face {
    font-family: "Roboto";
    font-style: italic;
    font-weight: 100 900;
    font-display: swap;
    src: url("../assets/fonts/Roboto/Roboto-Italic-VariableFont_wdth,wght.ttf") format("truetype");
  }
  .app-shell {
    margin: 0;
    color: #20212a;
    background: #f8f8fb;
    font-family: "Roboto", "Segoe UI", sans-serif;
    font-size: 14px;
    -webkit-font-smoothing: antialiased;
  }
  .app-shell :global(button), .app-shell :global(input) { font: inherit; }
  .app-shell :global(button) { color: inherit; }
  .app-shell { min-height: 100vh; }
  .sidebar {
    position: fixed; inset: 0 auto 0 0; z-index: 2; display: flex; width: 244px; flex-direction: column;
    padding: 29px 16px 19px; background: #fff; border-right: 1px solid #ececf2;
  }
  .brand { display: flex; align-items: center; gap: 11px; padding: 0 11px; color: #252332; text-decoration: none; font-size: 20px; font-weight: 760; letter-spacing: -1px; }
  .brand-logo { display: block; width: 27px; height: 27px; flex: 0 0 auto; border-radius: 8px; }
  .sidebar-label { margin: 49px 11px 12px; color: #9695a3; font-size: 10px; font-weight: 700; letter-spacing: 1.1px; text-transform: uppercase; }
  .nav-item { display: flex; width: 100%; align-items: center; gap: 12px; padding: 11px 12px; border: 0; border-radius: 8px; background: transparent; color: #6b6a78; text-align: left; cursor: default; }
  .nav-item.active { color: #6148d5; background: #f2efff; font-weight: 650; }
  .nav-item svg, .summary-icon svg, .search-box svg, :global(.icon-button svg), :global(.primary-button svg) { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }
  .nav-count { margin-left: auto; color: #888692; font-size: 12px; }
  .sidebar-bottom { margin-top: auto; }
  .system-card { display: flex; align-items: center; gap: 10px; padding: 12px 11px; border: 1px solid #eeedf3; border-radius: 9px; }
  .system-dot { width: 8px; height: 8px; flex: 0 0 auto; border-radius: 50%; background: #50bb88; box-shadow: 0 0 0 3px #e4f6ed; }
  .system-card div { display: grid; gap: 4px; min-width: 0; }
  .system-label { color: #92919d; font-size: 11px; }
  .system-card strong { overflow: hidden; color: #42414f; font-size: 11px; font-weight: 650; text-overflow: ellipsis; white-space: nowrap; }
  .sidebar-version { display: block; padding: 17px 11px 0; color: #b0afba; font-size: 9px; font-weight: 650; letter-spacing: 1px; }
  .main-content { min-height: 100vh; margin-left: 244px; }
  .topbar { position: sticky; top: 0; z-index: 1; display: flex; height: 65px; align-items: center; justify-content: space-between; padding: 0 48px; border-bottom: 1px solid #ececf2; background: rgb(255 255 255 / 88%); backdrop-filter: blur(12px); }
  .sync-indicator { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-radius: 20px; background: #f8f7fb; border: 1px solid #e9e7f1; font-size: 12px; color: #6b6a78; font-weight: 500; white-space: nowrap; }
  .sync-indicator.checking { background: #f0e7ff; border-color: #d8c7ff; color: #6148d5; }
  .sync-dot { width: 8px; height: 8px; flex: 0 0 auto; border-radius: 50%; background: #9E9E9E; box-shadow: 0 0 0 3px color-mix(in srgb, #9E9E9E 25%, transparent); }
  .sync-indicator.checking .sync-dot { background: #2196F3; animation: sync-pulse 2s ease-in-out infinite; box-shadow: 0 0 0 3px color-mix(in srgb, #2196F3 30%, transparent); }
  .sync-label { font-size: 12px; font-weight: 500; }
  .sync-button { display: grid; width: 40px; height: 40px; place-items: center; border: 0; border-radius: 50%; background: transparent; color: #6b6a78; cursor: pointer; transition: background .16s ease, color .16s ease; }
  .sync-button:hover { background: #f2efff; color: #6148d5; }
  .sync-button:disabled { opacity: .5; cursor: wait; }
  .sync-button svg { width: 21px; height: 21px; fill: currentColor; stroke: none; }
  @keyframes sync-pulse { 0%, 100% { opacity: 1; } 50% { opacity: .4; } }
  .content { width: min(1120px, 100%); margin: 0 auto; padding: 39px 48px 54px; }
  .page-heading { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px 24px; }
  .heading-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; min-width: 0; max-width: 100%; }
  h1 { margin: 0; color: #272633; font-size: 29px; font-weight: 720; letter-spacing: -1.15px; }
  :global(.mdc-button) { position: relative; display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; gap: 8px; vertical-align: middle; cursor: pointer; }
  .app-shell :global(.primary-button) { min-height: 39px; padding: 0 15px; border: 1px solid #674fdb; border-radius: 7px; background: #7058e4; box-shadow: 0 2px 4px rgb(81 60 172 / 13%); color: #fff; font-size: 12px; font-weight: 650; transition: background .15s, transform .15s; }
  .app-shell :global(.primary-button:hover) { background: #6048d2; }
  .app-shell :global(.primary-button:active) { transform: translateY(1px); }
  .app-shell :global(.primary-button svg) { width: 16px; height: 16px; }
  .app-shell :global(.primary-button:disabled) { opacity: .64; cursor: wait; }
  :global(.mdc-dialog),
  :global(.mdc-dialog__scrim) {
    position: fixed;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  :global(.mdc-dialog) {
    display: none;
    z-index: 200;
  }
  :global(.mdc-dialog--open),
  :global(.mdc-dialog--opening),
  :global(.mdc-dialog--closing) { display: flex; }
  :global(.mdc-dialog__scrim) {
    background: rgba(0, 0, 0, 0.32);
    opacity: 0;
    z-index: -1;
    transition: opacity 150ms linear;
  }
  :global(.mdc-dialog--opening .mdc-dialog__scrim),
  :global(.mdc-dialog--open .mdc-dialog__scrim) { opacity: 1; }
  :global(.mdc-dialog__container) {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100%;
    opacity: 0;
    pointer-events: none;
    z-index: 200;
    transition: opacity 75ms linear, transform 150ms 0ms cubic-bezier(0, 0, 0.2, 1);
  }
  :global(.mdc-dialog--opening .mdc-dialog__container),
  :global(.mdc-dialog--open .mdc-dialog__container) { opacity: 1; pointer-events: auto; }
  :global(.mdc-dialog__surface) {
    position: relative;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    min-width: 280px;
    max-width: 560px;
    max-height: calc(100% - 32px);
    padding: 0;
    border-radius: 12px;
    background: var(--surface-raised, #fffaff);
    overflow-y: auto;
    pointer-events: none;
    outline: 0;
    transform: scale(0.96);
    box-shadow: 0 24px 38px 3px rgba(0, 0, 0, 0.14), 0 11px 15px -7px rgba(0, 0, 0, 0.2), 0 9px 46px 8px rgba(0, 0, 0, 0.12);
    transition: transform 150ms 0ms cubic-bezier(0, 0, 0.2, 1);
  }
  :global(.mdc-dialog--opening .mdc-dialog__surface),
  :global(.mdc-dialog--open .mdc-dialog__surface) { transform: none; pointer-events: auto; }
  @media (max-width: 592px) {
    :global(.mdc-dialog__surface) { max-width: calc(100vw - 32px); }
  }
  :global(.mdc-dialog__title) {
    margin: 0;
    padding: 24px 24px 0;
    color: var(--text, #24212a);
    font-size: 18px;
    font-weight: 600;
    letter-spacing: 0.0125em;
  }
  :global(.mdc-dialog__content) {
    padding: 16px 24px 24px;
    color: var(--muted, #56515d);
    font-size: 14px;
    line-height: 1.5;
    overflow: auto;
  }
  :global(.mdc-dialog__actions) {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 12px;
    padding: 16px 24px 20px;
    border-top: 1px solid var(--border, #e9e0ec);
  }
  :global(.mdc-dialog__button) {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    height: 36px;
    min-width: 80px;
    padding: 0 18px;
    border: 0;
    border-radius: 10px;
    background: transparent;
    color: var(--text, #24212a);
    font: inherit;
    font-size: 13px;
    font-weight: 500;
    letter-spacing: normal;
    text-transform: none;
    cursor: pointer;
    transition: background 0.16s ease, color 0.16s ease, transform 0.1s ease;
  }
  :global(.mdc-dialog__button):hover {
    background: var(--surface-muted, #eee7f0);
  }
  :global(.mdc-dialog__button):active {
    transform: scale(0.98);
  }
  :global(.mdc-dialog__button):focus-visible {
    outline: 2px solid var(--accent, #705394);
    outline-offset: 2px;
  }
  :global(.mdc-dialog__button.destructive-button),
  :global(.destructive-button) {
    color: var(--accent-strong, #b00020);
    font-weight: 600;
  }
  :global(.mdc-dialog__button.destructive-button):hover,
  :global(.destructive-button):hover {
    background: color-mix(in srgb, var(--accent-strong, #b00020) 8%, transparent);
    color: var(--accent-strong, #b00020);
  }
  :global(.mdc-dialog__button.destructive-button):focus-visible,
  :global(.destructive-button):focus-visible {
    outline: 2px solid var(--accent-strong, #b00020);
    outline-offset: 2px;
  }
  .summary-row { display: grid; grid-template-columns: 1fr 1fr 1.25fr; gap: 13px; margin-top: 30px; }
  .summary-card { display: flex; min-height: 81px; align-items: center; gap: 12px; padding: 14px 15px; border: 1px solid #eeedf3; border-radius: 9px; background: #fff; }
  .summary-icon { display: grid; width: 36px; height: 36px; flex: 0 0 auto; place-items: center; border-radius: 9px; }
  .summary-icon svg { width: 17px; height: 17px; }
  .summary-icon.purple { background: #f1edff; color: #765fe0; }
  .summary-icon.green { background: #e9f8f0; color: #38a975; }
  .summary-icon.blue { background: #eaf3ff; color: #5288d8; }
  .summary-card div { display: grid; gap: 6px; min-width: 0; }
  .summary-label { color: #898894; font-size: 11px; }
  .summary-card strong { overflow: hidden; color: #33323e; font-size: 17px; font-weight: 690; letter-spacing: -.35px; text-overflow: ellipsis; white-space: nowrap; }
  .list-heading { position: relative; display: flex; align-items: center; justify-content: space-between; gap: 18px; margin: 38px 0 13px; flex-wrap: wrap; }
  .views-menu { position: relative; display: inline-flex; align-items: center; vertical-align: middle; }
  .views-menu .icon-button { display: inline-flex; align-items: center; justify-content: center; height: 28px; min-width: 28px; width: 28px; padding: 0; margin: 0; }
  .views-menu .icon-button svg { width: 20px; height: 20px; fill: #1f1f1f; stroke: none; }
  .views-menu .menu-overlay { position: fixed; inset: 0; background: transparent; border: 0; z-index: 20; }
  .views-menu-panel { position: absolute; right: 0; top: calc(100% + 8px); z-index: 21; min-width: 260px; padding: 16px; border: none; border-radius: 16px; background: color-mix(in srgb, var(--accent, #705394) 95%, var(--surface, #fff)); box-shadow: 0 12px 32px rgba(0,0,0,.18); display: flex; flex-direction: column; gap: 12px; }
  .menu-section { display: flex; flex-direction: column; gap: 8px; }
  .menu-section:not(:last-child) { padding-bottom: 8px; border-bottom: 1px solid rgba(255,255,255,.2); }
  .menu-section-title { font-size: 11px; font-weight: 700; color: rgba(255,255,255,.8); text-transform: uppercase; letter-spacing: .8px; }
  .views-menu-panel .segmented { display: flex; gap: 4px; padding: 4px; border-radius: 999px; background: rgba(0,0,0,.16); }
  .views-menu-panel .segmented button { flex: 1 1 0; padding: 8px 12px; border-radius: 999px; text-align: center; font-size: 13px; font-weight: 500; color: rgba(255,255,255,.85); }
  .views-menu-panel .segmented button:hover { background: rgba(255,255,255,.12); color: #fff; }
  .views-menu-panel .segmented button.active { background: #fff; color: var(--accent, #705394); font-weight: 600; box-shadow: 0 1px 3px rgba(0,0,0,.15); }
  .views-menu-panel .segmented button.active:hover { background: #fff; }
  .views-menu-panel button { text-align: left; border: 0; background: transparent; padding: 10px 12px; border-radius: 8px; cursor: pointer; font-size: 14px; color: rgba(255,255,255,.85); transition: all .2s ease; }
  .views-menu-panel button:hover { background: rgba(255,255,255,.12); color: #fff; }
  .views-menu-panel button.active { background: rgba(255,255,255,.25); color: #fff; font-weight: 500; }
  .views-menu-panel label { display: flex; align-items: center; gap: 12px; width: 100%; box-sizing: border-box; padding: 8px 12px; font-size: 14px; text-align: left; white-space: nowrap; cursor: pointer; color: rgba(255,255,255,.9); border-radius: 8px; transition: background .2s ease; }
  .views-menu-panel label:hover { background: rgba(255,255,255,.12); }
  .views-menu-panel label input { flex: 0 0 auto; margin: 0; width: 16px; height: 16px; cursor: pointer; accent-color: #fff; }
  .filter-name { flex: 1 1 auto; }
  .filter-count { flex: 0 0 auto; font-size: 12px; opacity: .7; }
  .list-heading > div { display: flex; align-items: baseline; gap: 10px; }
  h2 { margin: 0; color: #302f3b; font-size: 15px; font-weight: 690; letter-spacing: -.2px; }
  .list-count { color: #a09faa; font-size: 11px; }
  .linear-progress {
    position: absolute;
    right: 0;
    bottom: -9px;
    left: 0;
    height: 4px;
    overflow: hidden;
    border-radius: 4px;
    background: var(--surface-muted);
  }
  .linear-progress-bar { position: absolute; top: 0; width: 100%; height: 100%; transform-origin: top left; }
  .linear-progress-bar > span { display: block; width: 100%; height: 100%; border-radius: 4px; background: var(--accent, #705394); }
  .linear-progress-bar.primary { left: -145.166611%; animation: linear-progress-primary-translate 2s infinite linear; }
  .linear-progress-bar.primary > span { animation: linear-progress-primary-scale 2s infinite linear; }
  .linear-progress-bar.secondary { left: -54.888891%; animation: linear-progress-secondary-translate 2s infinite linear; }
  .linear-progress-bar.secondary > span { animation: linear-progress-secondary-scale 2s infinite linear; }
  @keyframes linear-progress-primary-translate {
    0% { transform: translateX(0); }
    20% { animation-timing-function: cubic-bezier(.5, 0, .701732, .495819); transform: translateX(0); }
    59.15% { animation-timing-function: cubic-bezier(.302435, .381352, .55, .956352); transform: translateX(83.67142%); }
    100% { transform: translateX(200.611057%); }
  }
  @keyframes linear-progress-primary-scale {
    0% { transform: scaleX(.08); }
    36.65% { animation-timing-function: cubic-bezier(.334731, .12482, .785844, 1); transform: scaleX(.08); }
    69.15% { animation-timing-function: cubic-bezier(.06, .11, .6, 1); transform: scaleX(.661479); }
    100% { transform: scaleX(.08); }
  }
  @keyframes linear-progress-secondary-translate {
    0% { animation-timing-function: cubic-bezier(.15, 0, .515058, .409685); transform: translateX(0); }
    25% { animation-timing-function: cubic-bezier(.31033, .284058, .8, .733712); transform: translateX(37.651913%); }
    48.35% { animation-timing-function: cubic-bezier(.4, .627035, .6, .902026); transform: translateX(84.386165%); }
    100% { transform: translateX(160.277782%); }
  }
  @keyframes linear-progress-secondary-scale {
    0% { animation-timing-function: cubic-bezier(.205028, .057051, .57661, .453971); transform: scaleX(.08); }
    19.15% { animation-timing-function: cubic-bezier(.152313, .196432, .648374, 1.004315); transform: scaleX(.457104); }
    44.15% { animation-timing-function: cubic-bezier(.257759, -.003163, .211762, 1.38179); transform: scaleX(.72796); }
    100% { transform: scaleX(.08); }
  }
  .operation-progress { display: grid; gap: 7px; margin-top: 14px; }
  .operation-progress-row { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }
  .operation-progress-label { color: var(--text, #24212a); font-size: 13px; font-weight: 560; }
  .operation-progress-percent { color: var(--accent-strong, #60427f); font-size: 13px; font-weight: 650; font-variant-numeric: tabular-nums; }
  .operation-progress-track { position: relative; height: 6px; overflow: hidden; border-radius: 4px; background: var(--surface-muted, #eee7f0); }
  .operation-progress-fill { display: block; height: 100%; border-radius: inherit; background: var(--accent, #705394); transition: width .18s ease; }
  .operation-progress-detail { color: var(--muted, #56515d); font-size: 12px; }
  .search-box { display: flex; width: min(460px, 100%); height: 34px; align-items: center; justify-content: space-between; gap: 8px; padding: 0 6px 0 10px; border: 1px solid #e9e8ef; border-radius: 6px; background: #fff; color: #a1a0ad; }
  .search-input { display: flex; min-width: 0; flex: 1 1 auto; align-items: center; gap: 8px; }
  .search-box svg { width: 15px; height: 15px; flex: 0 0 auto; }
  .search-box input { width: 100%; min-width: 0; border: 0; outline: none; background: transparent; color: #454451; font-size: 11px; }
  .search-box input::placeholder { color: #aaa9b4; }
  .app-list { display: grid; gap: 10px; }
  .app-shell :global(.app-card) { display: flex; min-height: 116px; flex-direction: column; border: 1px solid #eeedf3; border-radius: 9px; background: #fff; transition: border-color .15s, box-shadow .15s; cursor: pointer; }
  .app-shell :global(.app-card.app-card--pinned) { background: color-mix(in srgb, var(--accent, #705394) 12%, var(--surface, #f7f0f8)); border-color: color-mix(in srgb, var(--accent, #705394) 35%, var(--border, #e9e0ec)); }
  .app-shell :global(.app-card:hover) { border-color: #e0dcf5; box-shadow: 0 4px 15px rgb(38 28 87 / 4%); }
  .app-card-content { display: flex; min-height: inherit; align-items: center; gap: 15px; padding: 17px 16px; }
  .app-open-button { display: flex; min-width: 0; flex: 1; align-items: center; gap: 15px; padding: 0; border: 0; background: transparent; color: inherit; text-align: left; cursor: pointer; }
  .app-open-button:focus-visible { outline: 2px solid var(--accent, #705394); outline-offset: 4px; border-radius: 8px; }
  .app-launch-button { display: grid; width: 40px; height: 40px; flex: 0 0 auto; place-items: center; padding: 0; border: 1px solid transparent; border-radius: 50%; background: transparent; color: var(--muted, #56515d); cursor: pointer; transition: background .16s ease, color .16s ease, transform .16s ease; }
  .app-launch-button:hover:not(:disabled) { background: var(--surface-muted, #eee7f0); color: var(--accent, #705394); }
  .app-launch-button:active:not(:disabled) { transform: scale(.96); }
  .app-launch-button:focus-visible { outline: 2px solid var(--accent, #705394); outline-offset: 2px; }
  .app-launch-button:disabled { opacity: .5; cursor: wait; }
  .app-launch-button svg { width: 20px; height: 20px; fill: currentColor; }
  .avatar-status { position: relative; flex: 0 0 auto; }
  .avatar-open-button { display: block; padding: 0; border: 0; border-radius: 50%; background: transparent; cursor: pointer; }
  .avatar-open-button:focus-visible { outline: 2px solid var(--accent, #705394); outline-offset: 4px; }
  .app-avatar { position: relative; display: grid; width: 43px; height: 43px; flex: 0 0 auto; place-items: center; border: 1px solid #e5e1fb; border-radius: 21px; background: linear-gradient(145deg, #f5f2ff, #e9e4ff); color: #725bd8; font-size: 19px; font-weight: 700; }
  .app-avatar.has-icon { border: 0; border-radius: 21px; background: transparent; }
  .app-avatar img { position: absolute; inset: 0; width: 100%; height: 100%; border-radius: 21px; object-fit: contain; }
  .detail-avatar img { position: absolute; inset: 0; width: 100%; height: 100%; border-radius: inherit; object-fit: cover; }
  .app-details { min-width: 0; flex: 1; }
  .app-title-row { display: flex; align-items: center; gap: 9px; }
  .update-badge { display: inline-flex; align-items: center; padding: 4px 8px; border-radius: 999px; background: color-mix(in srgb, var(--accent, #705394) 15%, transparent); color: var(--accent-strong, #60427f); font-size: 10px; font-weight: 650; line-height: 1.2; white-space: nowrap; }
  .app-name { overflow: hidden; margin: 0; color: #34333f; font-size: 14px; font-weight: 680; text-overflow: ellipsis; white-space: nowrap; }
  .app-name { display: block; }
  .repo-link { display: inline-block; max-width: 100%; overflow: hidden; margin-top: 4px; color: #8c8a98; font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
  .avatar-error-badge { position: absolute; top: -3px; right: -3px; width: 11px; height: 11px; flex: 0 0 auto; border-radius: 50%; border: 2px solid #fff; box-sizing: border-box; }
  .avatar-error-badge.checking { background: #2196F3; border-color: #64B5F6; box-shadow: 0 0 0 2px color-mix(in srgb, #2196F3 25%, transparent); }
  .avatar-error-badge.error { background: #FF5722; border-color: #FF8A65; box-shadow: 0 0 0 2px color-mix(in srgb, #FF5722 25%, transparent); }
  .avatar-error-badge.uptodate { background: #4CAF50; border-color: #81C784; box-shadow: 0 0 0 2px color-mix(in srgb, #4CAF50 25%, transparent); }
  .avatar-error-badge:not(.checking):not(.error):not(.uptodate) { background: #9E9E9E; border-color: #BDBDBD; }
  .card-error-disclosure{position:relative;flex:0 0 auto;}
  .card-error-disclosure summary{display:grid;place-items:center;list-style:none;width:32px;height:32px;border:1px solid var(--border);border-radius:8px;color:var(--text);cursor:pointer;font-weight:700;}
  .card-error-disclosure summary::-webkit-details-marker{display:none;}
  .card-error-disclosure summary:focus-visible{outline:2px solid var(--accent);outline-offset:2px;}
  .card-error-panel{position:absolute;z-index:10;right:0;top:calc(100% + 6px);display:grid;gap:8px;width:min(320px,calc(100vw - 120px));padding:12px;border:1px solid var(--border);border-radius:10px;background:var(--surface-raised);color:var(--text);box-shadow:0 4px 12px rgb(0 0 0 / 22%);overflow-wrap:anywhere;}
  .avatar-error-message { max-height: 180px; overflow: auto; color: var(--muted, #56515d); font-size: 14px; line-height: 1.45; white-space: pre-wrap; overflow-wrap: anywhere; }
  .avatar-error-copy { justify-self: start; padding: 4px 0; border: 0; background: transparent; color: var(--accent-strong, #60427f); font: inherit; font-weight: 600; cursor: pointer; }
  .avatar-error-copy:focus-visible { outline: 2px solid var(--accent, #705394); outline-offset: 3px; border-radius: 2px; }
  .reopen-link { margin-top: 5px; padding: 0; border: 0; background: none; color: #6951da; font-size: 11px; cursor: pointer; text-decoration: underline; }
  .app-shell :global(.icon-button) { display: grid; width: 34px; height: 34px; min-width: 0; flex: 0 0 auto; place-items: center; padding: 0; border: 1px solid transparent; border-radius: 7px; background: transparent; color: #858391; cursor: pointer; }
  .app-shell :global(.icon-button:hover) { border-color: #e9e7f1; background: #f8f7fb; color: #6650d1; }
  .app-shell :global(.icon-button:disabled) { opacity: .45; cursor: wait; }
  .app-shell :global(.icon-button svg) { width: 16px; height: 16px; }
  .app-shell :global(.refresh-button svg) { width: 21px; height: 21px; fill: currentColor; stroke: none; }
  .spinning { animation: spin .8s linear infinite; }
  .icon-button.release-translate-button svg { fill: currentColor; stroke: none; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .button-spinner { width: 12px; height: 12px; border: 2px solid rgb(255 255 255 / 40%); border-top-color: #fff; border-radius: 50%; animation: spin .8s linear infinite; }
  .app-shell :global(.icon-button.refresh-button) { display: flex; width: 40px; height: 40px; min-width: 0; align-items: center; justify-content: center; gap: 0; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--accent); font-size: 12px; white-space: nowrap; transition: color .16s ease; }
  .app-shell :global(.icon-button.refresh-button:hover) { background: transparent; color: var(--accent-strong, var(--accent)); }
  .app-shell :global(.icon-button.refresh-button:disabled) { opacity: .55; }
  .empty-state { display: flex; min-height: 358px; flex-direction: column; align-items: center; justify-content: center; padding: 35px; border: 1px dashed #e5e3ed; border-radius: 10px; background: #fff; text-align: center; }
  .empty-state > p { max-width: 410px; margin: 9px 0 19px; color: #8c8a97; font-size: 12px; line-height: 1.65; }
  .empty-filter { padding: 43px 16px; border: 1px solid #eeedf3; border-radius: 8px; background: #fff; color: #8c8a97; text-align: center; font-size: 12px; }
  .add-section { width: min(760px, 100%); margin: 0 auto; animation: section-enter .2s ease-out both; }
  .add-heading { display: flex; align-items: center; gap: 15px; margin-bottom: 26px; }
  .add-heading h1 { font-size: 32px; font-weight: 450; letter-spacing: -.6px; }
  .back-button { display: grid; width: 38px; height: 38px; flex: 0 0 auto; place-items: center; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--text, #24212a); cursor: pointer; transition: background .16s ease, transform .16s ease; }
  .back-button:hover { background: var(--surface-muted, #eee7f0); }
  .back-button:active { transform: translateX(-2px); }
  .back-button svg { width: 23px; height: 23px; fill: currentColor; stroke: none; }
  .add-intro { margin: 9px 0 0; color: var(--muted, #56515d); font-size: 14px; }
  .add-form { display: grid; gap: 14px; }
  .identifier-field-row { display: flex; align-items: center; gap: 12px; }
  .identifier-field-row .add-field { min-width: 0; flex: 1; }
  .app-shell :global(.identify-button) { flex: 0 0 auto; }
  .identifier-field-row.app-file-drag-over { outline: 2px solid var(--accent, #705394); outline-offset: 4px; }
  .app-file-hint { margin: 0 30px; color: var(--muted, #56515d); font-size: 12px; line-height: 1.5; overflow-wrap: anywhere; }
  .detail-hint, .detail-error { margin: 10px 0 0; color: var(--muted, #56515d); font-size: 13px; line-height: 1.55; overflow-wrap: anywhere; }
  .detail-error { color: var(--text); padding: 10px 12px; background: var(--surface-muted); border-radius: 10px; }
  .mark-current-button:disabled { opacity: .5; cursor: not-allowed; }
  .pattern-preview-panel { display: flex; flex-direction: column; gap: 16px; padding: 22px 38px; border-radius: 32px; background: var(--surface-muted, #eee7f0); }
  .pattern-preview-head { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
  .pattern-preview-copy { min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .pattern-preview-subtitle { color: var(--text, #24212a); font-size: 18px; }
  .app-shell :global(.primary-button.pattern-preview-button) { flex: 0 0 auto; min-height: 40px; padding: 0 24px; border-radius: 20px; font-size: 14px; font-weight: 500; letter-spacing: 0.1px; white-space: nowrap; }
  .pattern-preview-message { margin: 0; padding: 12px 16px; border-radius: 12px; background: var(--surface-muted, #eee7f0); color: var(--muted, #56515d); font-size: 12px; line-height: 16px; letter-spacing: 0.4px; }
  .pattern-preview-message-error { color: #b3261e; background: color-mix(in srgb, #b3261e 8%, var(--surface-raised, #fffaff)); }
  .pattern-preview-list { display: flex; flex-direction: column; margin: 0; padding: 0; list-style: none; border: 1px solid var(--border, #e9e0ec); border-radius: 16px; background: var(--surface-raised, #fffaff); overflow: hidden; }
  .pattern-preview-item { display: flex; min-width: 0; align-items: center; min-height: 48px; padding: 12px 16px; }
  .pattern-preview-item + .pattern-preview-item { border-top: 1px solid var(--border, #e9e0ec); }
  .pattern-preview-name { min-width: 0; overflow-wrap: anywhere; color: var(--text, #24212a); font-family: "Roboto Mono", monospace; font-size: 13px; line-height: 20px; letter-spacing: 0.25px; }
  .add-field { display: flex; min-height: 76px; align-items: center; gap: 14px; padding: 0 22px 0 26px; border: 1px solid transparent; border-radius: 26px; background: var(--surface-muted, #eee7f0); color: var(--muted, #56515d); transition: border-color .18s ease, background .18s ease, box-shadow .18s ease; }
  .add-field:focus-within { border-color: color-mix(in srgb, var(--accent, #705394) 34%, transparent); background: var(--surface-raised, #fffaff); box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent, #705394) 9%, transparent); }
  .add-field input { width: 100%; min-width: 0; border: 0; outline: 0; background: transparent; color: var(--text, #24212a); font-size: 17px; }
  .add-field input::placeholder { color: var(--muted, #56515d); opacity: .82; }
  .add-field textarea { width: 100%; min-width: 0; min-height: 72px; padding: 10px 0; border: 0; outline: 0; resize: vertical; background: transparent; color: var(--text, #24212a); font: inherit; font-size: 15px; line-height: 1.45; }
  .add-field textarea::placeholder { color: var(--muted, #56515d); opacity: .82; }
  .add-field-multiline { align-items: center; padding-top: 14px; padding-bottom: 14px; }
  .add-field select { width: 100%; min-width: 0; border: 0; outline: 0; background: transparent; color: var(--text, #24212a); font-size: 17px; }
  .field-symbol { display: grid; width: 30px; height: 30px; flex: 0 0 auto; place-items: center; color: var(--muted, #56515d); opacity: .8; }
  .field-symbol svg { width: 23px; height: 23px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .field-symbol-filled svg { fill: currentColor; stroke: none; }
  .visually-hidden { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0, 0, 0, 0); white-space: nowrap; clip-path: inset(50%); }
  .add-actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 7px; }
  .back-link { padding: 10px 14px; border: 0; border-radius: 20px; background: transparent; color: var(--muted, #56515d); cursor: pointer; transition: background .16s ease; }
  .back-link:hover { background: var(--surface-muted, #eee7f0); }
  .app-detail { width: 100%; min-width: 0; animation: section-enter .2s ease-out both; }
  .detail-identity { display: flex; min-height: 118px; align-items: center; gap: 17px; padding: 20px 23px; border-radius: 23px; background: var(--surface, #f7f0f8); }
  .detail-avatar { position: relative; display: grid; width: 68px; height: 68px; flex: 0 0 auto; place-items: center; border-radius: 21px; color: var(--accent, #705394); font-size: 27px; }
  .detail-name { min-width: 0; }
  .detail-name h1 { overflow: hidden; margin: 0 0 5px; color: var(--text, #24212a); font-size: 24px; font-weight: 450; letter-spacing: -.35px; text-overflow: ellipsis; white-space: nowrap; }
  .detail-name span { color: var(--muted, #56515d); font-size: 14px; }
  .native-recovery { display:grid;gap:8px;margin:12px 0;padding:16px;border:1px solid var(--border,#e9e0ec);border-radius:16px;background:var(--surface,#f7f0f8);color:var(--text,#24212a);overflow-wrap:anywhere; }
  .native-recovery p { margin:0; }
  .detail-card { min-width: 0; max-width: 100%; overflow-wrap: anywhere; overflow: hidden; margin-top: 17px; border-radius: 22px; background: var(--surface, #f7f0f8); color: var(--text, #24212a); }
  .release-card { padding: 23px 24px; }
  .detail-release { min-width: 0; user-select: text; overflow-wrap: anywhere; }
  .detail-release .folder-open-button { margin: 0; min-width: 32px; min-height: 32px; flex: 0 0 auto; }
  .detail-release .folder-open-button:focus-visible { outline: 2px solid currentColor; outline-offset: 3px; }
  .detail-release .folder-open-button:disabled { opacity: .6; cursor: not-allowed; }
  .detail-release .folder-unavailable { flex: 1 1 100%; color: var(--muted); line-height: 1.4; }
  .release-notes-card { padding: 21px 24px; }
  .release-notes-card h2 { margin: 0; color: var(--text, #24212a); font-size: 17px; font-weight: 500; }
  .release-notes-content { max-height: 360px; margin-top: 12px; overflow: auto; overflow-wrap: anywhere; }
  .release-notes-content.markdown-body {
    min-width: 0;
    max-width: none;
    padding: 0;
    font-family: inherit;
    font-size: 13px;
    line-height: 1.6;
    --fgColor-default: var(--text, #24212a);
    --fgColor-muted: var(--muted, #56515d);
    --fgColor-accent: var(--accent-strong, #60427f);
    --borderColor-default: var(--border, #e9e0ec);
    --borderColor-muted: var(--border, #e9e0ec);
    --bgColor-default: transparent;
    --bgColor-muted: var(--surface-raised, #fffaff);
    --bgColor-neutral-muted: var(--surface-muted, #eee7f0);
  }
  .release-notes-content :global(.private-release-notes) { white-space: pre-wrap; overflow-wrap: anywhere; font: inherit; }
  .release-notes-content :global(img) { border-radius: 9px; }
  .release-notes-empty { margin: 12px 0 0; color: var(--subtle, #817b87); font-size: 13px; }
  .detail-section-label { margin-bottom: 8px; color: var(--subtle, #817b87); font-size: 12px; }
  .detail-release h2 { margin: 0; color: var(--text, #24212a); font-size: 20px; font-weight: 500; }
  .detail-asset { margin-top: 7px; color: var(--muted, #56515d); font-size: 14px; overflow-wrap: anywhere; }
  .release-published { margin-top: 7px; color: var(--subtle, #817b87); font-size: 12px; }
  .installed-version { display: flex; flex-wrap: wrap; align-items: baseline; gap: 7px; margin-top: 17px; color: var(--text, #24212a); font-size: 13px; }
  .installed-version .detail-section-label { flex-basis: 100%; margin: 0; }
  .installed-version-actions, .installed-version-editor-actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .installed-version-actions { margin-top: 12px; }
  .installed-version-editor { display: grid; gap: 8px; margin-top: 13px; }
  .installed-version-editor label { color: var(--muted, #56515d); font-size: 12px; }
  .installed-version-editor input { width: min(100%, 300px); padding: 9px 11px; border: 1px solid var(--border, #e9e0ec); border-radius: 12px; background: var(--surface-raised, #fffaff); color: var(--text, #24212a); font: inherit; }
  .installed-version strong { font-weight: 550; }
  .version-source { color: var(--subtle, #817b87); font-size: 11px; }
  .mark-current-button { margin-top: 13px; padding: 7px 12px; border: 1px solid var(--border, #e9e0ec); border-radius: 16px; background: var(--surface-raised, #fffaff); color: var(--accent-strong, #60427f); font-size: 12px; cursor: pointer; }
  .mark-current-button:hover { background: var(--surface-muted, #eee7f0); }
  .installed-version-hint { margin-top: 6px; color: var(--subtle, #817b87); font-size: 11px; }
  .release-card .reopen-link { margin-top: 7px; }
  .hash-card { padding: 20px 24px; }
  .hash-label { margin-top: 10px; color: var(--muted, #56515d); font-size: 12px; }
  .hash-value { display: block; margin-top: 4px; color: var(--text, #24212a); font-family: "Roboto Mono", monospace; font-size: 12px; overflow-wrap: anywhere; user-select: all; }
  .hash-status { margin-top: 12px; color: var(--muted, #56515d); font-size: 12px; line-height: 1.5; }
  .hash-status.hash-failed { color: #b84b48; }
  .source-card { padding: 19px 24px; }
  .detail-repository { display: block; overflow-wrap: anywhere; color: var(--text, #24212a); font-size: 15px; font-style: italic; text-decoration: underline; text-underline-offset: 3px; }
  .detail-extension { margin-top: 9px; color: var(--muted, #56515d); font-size: 14px; }
  .app-shell :global(.detail-download) { display: flex; width: calc(100% + 48px); min-height: 58px; margin: 19px -24px -19px; align-items: center; justify-content: center; gap: 10px; border: 0; border-top: 1px solid color-mix(in srgb, var(--border, #e9e0ec) 60%, transparent); border-radius: 0; background: color-mix(in srgb, var(--surface) 72%, var(--surface-raised)); color: var(--accent-strong, #60427f); font-size: 15px; transition: background .16s ease; }
  .app-shell :global(.detail-download:hover) { background: var(--surface-muted, #eee7f0); }
  .app-shell :global(.detail-download svg) { width: 19px; height: 19px; fill: currentColor; stroke: none; }
  .app-shell :global(.detail-download:disabled) { opacity: .65; cursor: wait; }
  .download-controls { display: flex; gap: 10px; margin: 16px -24px -19px; padding: 0 24px; }
  .download-controls :global(.detail-download) { flex: 1; width: auto; margin: 0; border-radius: 0; border: 0; border-top: 0; background: transparent; color: var(--muted, #56515d); font-size: 13px; padding: 8px 12px; }
  .download-controls :global(.detail-download):hover { background: var(--surface-muted, #eee7f0); color: var(--accent, #705394); }
  .download-controls :global(.detail-download svg) { width: 16px; height: 16px; }
  .download-controls :global(.detail-download:disabled) { opacity: .5; cursor: not-allowed; }
  .detail-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-top: 18px; padding: 20px 22px; border-radius: 22px; background: var(--surface, #f7f0f8); }
  .detail-primary-actions { margin-left: auto; display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px; min-width: 0; max-width: 100%; }
  .detail-open-button { min-height: 44px; padding: 8px 20px; display: inline-flex; align-items: center; justify-content: center; gap: 8px; border: 1px solid var(--border); border-radius: 22px; background: var(--surface-raised); color: var(--text); font: inherit; cursor: pointer; }
  .detail-open-button:hover:not(:disabled) { background: var(--surface-muted); }
  .detail-open-button:disabled { opacity: .48; cursor: not-allowed; }
  .detail-install-button { min-height: 44px; min-width: 104px; max-width: 100%; padding: 8px 22px; border: 0; border-radius: 22px; background: #e9dcff; color: #4e3973; font-size: 15px; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; gap: 8px; }
  .detail-install-button:hover:not(:disabled) { background: #ddcaff; }
  .detail-install-button:disabled { opacity: .48; cursor: not-allowed; }
  .detail-install-button.destructive { background: #fbdcdc; color: #8a2b2b; }
  .detail-install-button.destructive:hover:not(:disabled) { background: #f6c9c9; }
  .detail-install-button .button-spinner { border-color: rgb(78 57 115 / 30%); border-top-color: #4e3973; }
  .detail-icon-button { display: grid; flex: 0 0 44px; width: 44px; height: 44px; place-items: center; border: 1px solid var(--border, #e9e0ec); border-radius: 50%; background: var(--surface-raised, #fffaff); color: var(--muted, #56515d); cursor: pointer; transition: background .16s ease, color .16s ease, transform .16s ease; }
  .detail-icon-button:hover { background: var(--surface-muted, #eee7f0); color: var(--accent, #705394); }
  .detail-icon-button:active { transform: scale(.96); }
  .detail-icon-button:disabled { opacity: .5; cursor: wait; }
  .detail-icon-button svg { width: 19px; height: 19px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .detail-icon-button svg.detail-icon-filled { fill: currentColor; stroke: none; }
  @keyframes section-enter { from { opacity: 0; transform: translateY(7px); } to { opacity: 1; transform: translateY(0); } }
  @media (prefers-reduced-motion: reduce) {
    .add-section, .app-detail { animation: none; }
    .back-button, .add-field, .back-link, .detail-icon-button, :global(.detail-download) { transition: none; }
    .operation-progress-fill { transition: none; }
    .linear-progress-bar, .linear-progress-bar > span { animation: none; }
    .linear-progress-bar.primary { left: 0; }
    .linear-progress-bar.primary > span { transform: none; }
    .linear-progress-bar.secondary { display: none; }
  }
  @media (max-width: 1020px) {
    .sidebar { width: 210px; }
    .main-content { margin-left: 210px; }
    .content { padding-right: 30px; padding-left: 30px; }
    .topbar { padding-right: 30px; padding-left: 30px; }
    .summary-row { grid-template-columns: 1fr 1fr; }
    .platform-summary { grid-column: 1 / -1; }
  }
  @media (max-width: 740px) {
    .sidebar { position: static; width: auto; height: auto; padding: 15px 18px; border-right: 0; border-bottom: 1px solid #ececf2; }
    .brand { font-size: 18px; }
    .sidebar-label, .nav-item, .sidebar-bottom { display: none; }
    .main-content { margin-left: 0; }
    .topbar { height: 49px; padding: 0 19px; }
    .content { padding: 27px 18px 40px; }
    .page-heading { align-items: flex-start; }
    .page-heading :global(.primary-button) { width: 39px; min-width: 39px; overflow: hidden; padding: 0 11px; font-size: 0; }
    .page-heading :global(.primary-button svg) { flex: 0 0 auto; }
    h1 { font-size: 25px; }
    .summary-row { gap: 8px; margin-top: 22px; }
    .summary-card { min-height: 69px; gap: 8px; padding: 10px; }
    .summary-icon { width: 31px; height: 31px; }
    .summary-label { font-size: 9px; }
    .summary-card strong { font-size: 15px; }
    .list-heading { align-items: flex-start; flex-direction: column; margin-top: 29px; }
    .search-box { width: 100%; }
    .app-card-content { align-items: flex-start; gap: 10px; padding: 13px 11px; }
    .app-open-button { gap: 10px; }
    .app-launch-button { width: 34px; height: 34px; }
    .app-launch-button svg { width: 18px; height: 18px; }
    .app-avatar { width: 36px; height: 36px; border-radius: 21px; font-size: 16px; }
    .app-title-row { flex-wrap: wrap; gap: 5px; }
    .app-name { font-size: 12px; }
  }
  @media (max-width: 420px) {
    .content { padding-right: 13px; padding-left: 13px; }
    .topbar { padding-right: 13px; padding-left: 13px; }
    .summary-row { grid-template-columns: 1fr; }
    .platform-summary { grid-column: auto; }
    .summary-card { min-height: 58px; }
    .empty-state { min-height: 320px; padding: 24px 17px; }
  }
  @media (min-width: 741px) {
    .app-shell {
      color: var(--text);
      background: var(--page);
      font-family: "Roboto", "Segoe UI", sans-serif;
    }
    .sidebar { background: var(--page); border-color: var(--border); }
    .brand { color: var(--text); }
    .sidebar-label, .system-label, .summary-label, .list-count, .repo-link { color: var(--subtle); }
    .nav-item { color: var(--muted); }
    .nav-item.active { color: var(--accent); background: var(--surface-muted); }
    .system-card { border-color: var(--border); background: var(--surface); }
    .system-card strong, h1, h2, .summary-card strong,
    .app-name { color: var(--text); }
    .main-content { background: var(--page); }
    .topbar { border-color: var(--border); background: color-mix(in srgb, var(--page) 88%, transparent); }
    .content { width: min(1240px, 100%); padding: 45px 52px 60px; }
    h1 { font-size: 36px; font-weight: 500; letter-spacing: -.8px; }
    .summary-card, .empty-filter, .empty-state {
      border-color: var(--border);
      background: var(--surface-raised);
    }
    .summary-card { min-height: 88px; border-radius: 18px; }
    .summary-icon.purple { background: var(--surface-muted); color: var(--accent); }
    .list-heading { margin-top: 36px; }
    h2 { font-size: 20px; font-weight: 500; }
    .search-box {
      width: min(470px, 52vw);
      height: 46px;
      gap: 11px;
      padding: 0 17px;
      border: 0;
      border-radius: 24px;
      background: var(--surface-muted);
      color: var(--muted);
    }
    .search-box input { color: var(--text); font-size: 14px; }
    .search-box input::placeholder { color: var(--subtle); }
    .app-list { gap: 12px; }
    .app-shell :global(.app-card) {
      overflow: hidden;
      border: 1px solid transparent;
      border-radius: 22px;
      background: var(--surface);
      box-shadow: none;
      color: var(--text);
      transition: border-color .15s, background .15s;
    }
    .app-shell :global(.app-card:hover) {
      border-color: var(--border);
      background: var(--surface-raised);
      box-shadow: none;
    }
    .app-card-content {
      display: flex;
      min-height: 112px;
      align-items: center;
      gap: 18px;
      padding: 20px 22px;
    }
    .app-avatar {
      width: 58px;
      height: 58px;
      border: 0;
      border-radius: 50%;
      background: var(--surface-muted);
      color: var(--accent);
      font-size: 23px;
      font-weight: 500;
    }
    .app-name { font-size: 20px; font-weight: 400; }
    .repo-link { margin-top: 5px; font-size: 13px; }
    .app-shell :global(.primary-button) {
      min-width: 0;
      border: 0;
      border-radius: 22px;
      background: #e9dcff;
      box-shadow: none;
      color: #4e3973;
      font-size: 13px;
      font-weight: 500;
      text-transform: none;
      transition: background .15s, transform .15s;
    }
    .app-shell :global(.primary-button:hover) {
      background: #ddcaff;
    }
    .app-shell :global(.primary-button:active) {
      transform: translateY(1px);
    }
    .app-shell :global(.primary-button svg) {
      width: 18px;
      height: 18px;
    }
    .app-shell :global(.icon-button) { color: var(--muted); }
    .app-shell :global(.icon-button:hover) {
      border-color: transparent;
      background: var(--surface-muted);
      color: var(--accent);
    }
    .empty-state { min-height: 390px; border-style: solid; border-radius: 22px; }
    .empty-filter { border-radius: 20px; color: var(--muted); }
    .empty-state > p { color: var(--muted); font-size: 14px; }
  }
  @media (min-width: 741px) and (prefers-color-scheme: dark) {
    .summary-icon.green { background: #22392d; color: #91d7ad; }
    .summary-icon.blue { background: #222f40; color: #9bc2ff; }
    .app-shell :global(.primary-button) {
      background: #503d70;
      color: #f2e9ff;
    }
    .app-shell :global(.primary-button:hover) { background: #624b88; }
    .add-field:focus-within { border-color: var(--accent); box-shadow: 0 0 0 4px rgb(210 183 255 / 10%); }
  }
  .app-shell {
    color: var(--text);
    background: var(--page);
    font-family: "Roboto", "Segoe UI", sans-serif;
  }
  .sidebar, .summary-row { display: none; }
  .main-content { margin: 0; }
  .content { width: min(940px, 100%); padding: 42px 34px 110px; }
  .page-heading { align-items: center; }
  h1 { color: var(--text); font-size: 34px; font-weight: 400; letter-spacing: -.5px; }
  .list-heading { margin: 22px 0 30px; }
  .list-heading > .list-heading-title { display:flex; flex-wrap:wrap; align-items:center; gap:8px; }
  .search-box {
    width: 100%;
    height: 58px;
    gap: 16px;
    padding: 0 23px;
    border: 0;
    border-radius: 32px;
    background: var(--surface-muted);
    color: var(--muted);
  }
  .search-box svg { width: 21px; height: 21px; }
  .search-box input { color: var(--text); font-size: 17px; }
  .search-box input::placeholder { color: var(--muted); }
  .app-list { gap: 12px; }
  .app-shell :global(.app-card) {
    min-height: 108px;
    overflow: visible;
    border: 1px solid transparent;
    border-radius: 24px;
    background: var(--surface);
    box-shadow: none;
    color: var(--text);
  }
  .app-shell :global(.app-card:hover) { border-color: var(--border); background: var(--surface-raised); box-shadow: none; }
  .app-card-content { min-height: 108px; gap: 18px; padding: 18px 24px; }
  .app-open-button { gap: 18px; }
  .app-avatar {
    width: 60px;
    height: 60px;
    border: 0;
    border-radius: 50%;
    background: var(--surface-raised);
    color: var(--accent);
    font-size: 24px;
    font-weight: 500;
  }
  .app-details { flex: 1; }
  .app-name { color: var(--text); font-size: 21px; font-weight: 400; }
  .repo-link { margin-top: 5px; color: var(--muted); font-size: 15px; }
  .release-summary { display: grid; min-width: 120px; gap: 5px; justify-items: end; color: var(--muted); }
  .release-version { font-size: 15px; }
  .release-date { font-size: 14px; font-style: italic; text-decoration: underline; text-underline-offset: 2px; }
  .add-heading h1 { color: var(--text); }
  .add-field { border-radius: 32px; }
  .add-field input { font-size: 18px; }
  .add-field textarea { font-size: 16px; }
  .detail-card, .detail-actions { background: var(--surface); }
  .detail-card { border-radius: 25px; }
  .detail-section-label, .detail-name span { color: var(--muted); }
  .app-shell :global(.detail-download) { background: var(--surface-raised); color: var(--accent); }
  .detail-icon-button { border-color: color-mix(in srgb, var(--border) 75%, transparent); background: var(--surface-raised); }
  .app-shell :global(.primary-button.add-button) {
    position: fixed;
    right: max(34px, calc((100vw - 940px) / 2 + 34px));
    bottom: 34px;
    z-index: 3;
    min-height: 64px;
    padding: 0 26px;
    border: 0;
    border-radius: 30px;
    background: #e9dcff;
    box-shadow: 0 5px 12px rgb(35 25 48 / 20%);
    color: #503c71;
    font-size: 17px;
    font-weight: 400;
  }
  .app-shell :global(.primary-button.add-button:hover) { background: #dfcefb; }
  .app-shell :global(.primary-button.add-button svg) { width: 25px; height: 25px; fill: currentColor; stroke: none; }
  .empty-state { min-height: 150px; justify-content: center; border: 0; border-radius: 24px; background: var(--surface); }
  .empty-state > p { margin: 0; color: var(--muted); font-size: 15px; }
  .empty-filter { border: 0; border-radius: 24px; background: var(--surface); color: var(--muted); }
  @media (prefers-color-scheme: dark) {
    .detail-install-button { background: #503d70; color: #f2e9ff; }
    .detail-install-button:hover:not(:disabled) { background: #624b88; }
    .detail-install-button.destructive { background: #6e3232; color: #ffdede; }
    .detail-install-button.destructive:hover:not(:disabled) { background: #824040; }
    .detail-install-button .button-spinner { border-color: rgb(242 233 255 / 30%); border-top-color: #f2e9ff; }
    .app-shell :global(.primary-button.add-button) { background: #503d70; color: #f2e9ff; }
    .app-shell :global(.primary-button.add-button:hover) { background: #624b88; }
  }
  @media (max-width: 600px) {
    .content { padding: 25px 18px 105px; }
    .page-heading { align-items: center; }
    h1 { font-size: 30px; }
    .search-box { height: 54px; }
    .app-card-content { min-height: 96px; gap: 12px; padding: 15px 16px; }
    .app-open-button { gap: 12px; }
    .app-launch-button { width: 36px; height: 36px; }
    .app-avatar { width: 50px; height: 50px; }
    .app-name { font-size: 18px; }
    .repo-link { font-size: 13px; }
    .release-summary { min-width: 72px; }
    .release-version { font-size: 13px; }
    .release-date { font-size: 12px; }
    .app-shell :global(.primary-button.add-button) { right: 20px; bottom: 20px; min-height: 58px; padding: 0 22px; }
    .add-heading { gap: 9px; margin-bottom: 23px; }
    .add-heading h1 { font-size: 29px; }
    .add-intro { margin: 7px 0 0; font-size: 13px; }
    .add-form { gap: 12px; }
    .add-field { min-height: 76px; padding: 0 17px 0 22px; border-radius: 28px; }
    .add-field input { font-size: 16px; }
    .add-field textarea { font-size: 14px; }
    .pattern-preview-panel { padding: 15px 16px; border-radius: 20px; }
    .pattern-preview-head { align-items: stretch; flex-direction: column; gap: 12px; }
    .app-shell :global(.primary-button.pattern-preview-button) { width: 100%; }
    .identifier-field-row { flex-wrap: wrap; }
    .identifier-field-row .add-field { flex-basis: 100%; }
    .add-actions { margin-top: 8px; }
    .detail-identity { min-height: 112px; gap: 12px; padding: 17px 14px; }
    .detail-identity .back-button { width: 30px; height: 36px; }
    .detail-avatar { width: 58px; height: 58px; border-radius: 18px; font-size: 23px; }
    .detail-name h1 { font-size: 21px; }
    .detail-name span { font-size: 13px; }
    .detail-card { margin-top: 14px; border-radius: 22px; }
    .release-card { padding: 21px 19px; }
    .detail-release h2 { font-size: 18px; }
    .detail-asset, .detail-extension { font-size: 13px; }
    .source-card { padding: 19px 19px 0; }
    .detail-repository { font-size: 14px; }
    .app-shell :global(.detail-download) { width: calc(100% + 38px); min-height: 58px; margin-right: -19px; margin-left: -19px; font-size: 14px; }
    .detail-actions { gap: 8px; margin-top: 14px; padding: 17px 12px; border-radius: 22px; }
    .detail-primary-actions { flex: 1 1 100%; }
    .detail-install-button { min-width: 82px; padding: 8px 12px; font-size: 13px; }
  }

  .search-and-controls {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: 1;
    justify-content: flex-end;
  }
  .control-buttons {
    display: flex;
    flex: 0 0 auto;
    align-items: center;
    gap: 4px;
    transform: none;
  }
  .search-box :global(.icon-button),
  .search-box :global(.actions-button) {
    height: 28px;
    margin: 0;
    align-self: center;
  }
  .search-box :global(.icon-button) {
    min-width: 28px;
    width: 28px;
    padding: 0;
  }
  .search-box :global(.actions-button) {
    min-width: 0;
    padding: 0 10px;
    font-size: 11px;
  }
  .control-buttons :global(.mdc-button.icon-button),
  .views-menu .icon-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    min-width: 28px;
    height: 28px;
    margin: 0;
    padding: 0;
  }
  .control-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 16px;
    height: 28px;
    margin: 0;
    color: var(--muted, #6b6a78);
    font-size: 12px;
    line-height: 1;
  }
  .control-buttons :global(.icon-button svg) {
    width: 20px;
    height: 20px;
    fill: currentColor;
    stroke: none;
  }
  .app-shell :global(.app-card--selected) {
    border-color: var(--accent, #705394);
    background: color-mix(in srgb, var(--accent, #705394) 5%, transparent);
  }
  .category-badges {
    display: flex;
    gap: 4px;
    margin-left: 8px;
    flex-wrap: wrap;
  }
  .category-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 6px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent, #705394) 15%, transparent);
    color: var(--accent-strong, #60427f);
    font-size: 9px;
    font-weight: 600;
    line-height: 1.2;
    white-space: nowrap;
  }

  .filter-field {
    display: grid;
    gap: 6px;
    margin-bottom: 12px;
  }
  .filter-field:last-child {
    margin-bottom: 0;
  }
  .filter-field input,
  .filter-field select {
    padding: 10px 12px;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 10px;
    background: var(--surface, #f7f0f8);
    color: var(--text, #24212a);
    font: inherit;
    font-size: 14px;
  }
  .filter-field input:focus,
  .filter-field select:focus {
    outline: none;
    border-color: var(--accent, #705394);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent, #705394) 20%, transparent);
  }
  .filter-toggle {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 0;
    cursor: pointer;
  }
  .filter-toggle input[type="checkbox"] {
    width: 20px;
    height: 20px;
    accent-color: var(--accent, #705394);
    flex-shrink: 0;
  }
  .filter-toggle span {
    font-size: 14px;
    color: var(--text, #24212a);
  }
  .category-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .category-chip {
    padding: 6px 12px;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 999px;
    background: var(--surface, #f7f0f8);
    color: var(--muted, #56515d);
    font-size: 12px;
    cursor: pointer;
    transition: all 0.16s ease;
  }
  .category-chip:hover {
    border-color: var(--accent, #705394);
    color: var(--accent-strong, #60427f);
  }
  .category-chip.active {
    background: var(--accent, #705394);
    border-color: var(--accent, #705394);
    color: white;
  }
  .update-queue-list{display:grid;gap:6px;max-height:18rem;overflow:auto;padding:8px 0}
  .update-queue-list>div{display:grid;grid-template-columns:minmax(0,1fr) auto auto;gap:8px;align-items:center;padding:6px 8px;border-bottom:1px solid var(--border-color, currentColor)}
  .update-queue-list>div>span{overflow-wrap:anywhere;min-width:0}
  .inventory-entry { display:inline-flex; align-items:center; width:auto; min-width:0; padding:0 10px; gap:6px; white-space:normal; text-decoration:none; border-radius:10px; }
  .inventory-entry span { font-size:12px; line-height:1.2; }
  .inventory-entry svg { flex:none; fill:none; }
  .card-state { display:block; font-size:12px; line-height:1.45; color:var(--muted); margin:4px 0 0; overflow-wrap:anywhere; }
  .source-quick-filter { display:flex; flex-wrap:wrap; align-items:center; gap:6px; min-width:0; color:var(--muted); font-size:12px; }
  .source-quick-filter select { max-width:min(220px,100%); min-width:0; padding:8px; border:1px solid var(--border); border-radius:8px; background:var(--surface-raised); color:var(--text); font:inherit; }
  .source-quick-filter select:focus-visible { outline:2px solid var(--accent); outline-offset:2px; }
  .search-and-controls { flex-wrap:wrap; min-width:0; }
  .detail-sticky { position:sticky; top:65px; z-index:1; background:var(--page); padding-bottom:8px; }
  .detail-sticky .detail-identity { min-height:0; padding:12px 16px; }
  .detail-sticky .detail-actions { margin-top:6px; padding:8px 12px; }
  .detail-sticky .detail-name h1 { white-space:normal; overflow-wrap:anywhere; }
  .app-detail .padded-detail { padding:18px 22px; }
  .detail-disclosure > summary { cursor:pointer; font-weight:600; color:var(--text); overflow-wrap:anywhere; }
  .detail-disclosure[open] > summary { margin-bottom:14px; }
  .detail-disclosure > summary:focus-visible { outline:2px solid var(--accent); outline-offset:3px; border-radius:4px; }
  .detail-tool-grid { display:grid; gap:12px; min-width:0; }
  .detail-tool-grid > :global(*) { min-width:0; max-width:100%; }
  .padded-detail .filter-field:has(input[type=checkbox]) { display:flex; align-items:center; justify-content:space-between; gap:12px; }
  .padded-detail .filter-field input[type=checkbox] { width:18px; height:18px; padding:0; margin:0; flex:none; accent-color:var(--accent); }
  .padded-detail .filter-field select,.padded-detail .filter-field input { min-width:0; max-width:100%; }
  @media(max-width:740px){.app-detail .padded-detail{padding:14px 16px}}
  .app-shell{height:var(--workspace-height,100dvh);min-height:0}
  .main-content{min-height:0;height:100%;display:flex;flex-direction:column;overflow:hidden}
  .topbar{position:relative;flex:none;height:auto;min-height:49px;max-height:30dvh;overflow:auto;z-index:5;gap:8px;flex-wrap:wrap;padding:8px 18px;background:var(--page);border-color:var(--border)}
  .header-nav{display:flex;align-items:center;flex-wrap:wrap;gap:5px;min-width:0}
  .header-link{display:inline-flex;align-items:center;gap:5px;min-height:34px;padding:6px 9px;border:1px solid var(--border);border-radius:8px;background:var(--surface-raised);color:var(--text);text-decoration:none;font:inherit;font-size:12px;white-space:normal;overflow-wrap:anywhere;cursor:pointer}
  .header-link svg{width:16px;height:16px;flex:none}.header-link:disabled,.header-link[aria-disabled="true"]{opacity:.7;cursor:default}.header-link:hover:not(:disabled):not([aria-disabled="true"]){background:var(--surface-muted)}.header-link:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  .sync-indicator{background:var(--surface);border-color:var(--border);color:var(--muted);max-width:100%;white-space:normal}.sync-button{width:30px;height:30px;flex:none;color:var(--muted)}
  .content{flex:1;min-height:0;min-width:0;overflow:auto;scrollbar-gutter:stable;overscroll-behavior:contain}
  .app-detail{animation:none}.detail-sticky,.native-identity{position:sticky;top:0;z-index:2;background:var(--surface)}.detail-sticky{background:var(--page)}.native-identity h1{white-space:normal;overflow-wrap:anywhere}
  .list-heading{flex-wrap:wrap}.list-heading-title{min-width:0}.search-box{min-width:0}.header-nav .inventory-entry{width:auto}
  @media(max-width:600px){.topbar{padding:6px 10px}.header-link{font-size:11px;padding:4px 7px}.header-nav{gap:4px}}
  @media(max-height:500px){.detail-sticky,.native-identity{position:static}}
</style>
