import {invoke} from "@tauri-apps/api/core";
import {guiShutdown} from "./guiShutdown.ts";
import {getSettings,isSettingsFileValid,updateSettings} from "./settings.svelte";
import {watchForInstalledVersion,confirmedInstallReadback} from "./installedDetection";
import {boundedObservation} from "./boundedObservation";
import {directInstallationBinding,historySource,normalizeHistory,pendingInstaller,reconcileHistory} from "./operationHistory";
import {libraryObservations} from "./libraryObservations";
import {notifyObserver} from "./progressObservers";
import {showSnackbar} from "./snackbar.svelte";
import {t} from "./i18n";
import type {TrackedSource} from "./catalog";
import {createInstallWatchRegistry,installWatchWindow} from "./installWatchRegistry";
const listeners=new Set<(source:TrackedSource)=>void>();
const errorText=(error:unknown)=>error instanceof Error?error.message:String(error);
const reportError=(error:unknown)=>showSnackbar(t("download.installCheckError",{error:errorText(error)}),10000,"error");
const registry=createInstallWatchRegistry(4,reportError);
class StaleWatch extends Error{}
const binding=(source:TrackedSource)=>JSON.stringify([source.id,source.url,source.appIdentifier,source.portableDirectory,source.packageIdentity,source.trackingOnly,source.installerDirectory,source.updateAuthority]);
const eligible=(source:TrackedSource)=>!source.packageIdentity&&!source.portableDirectory&&!source.trackingOnly;

export function onOrdinaryInstallVerified(listener:(source:TrackedSource)=>void):()=>void{
  listeners.add(listener);return ()=>{listeners.delete(listener);};
}
export const cancelOrdinaryInstallWatch=registry.cancel;
export const stopOrdinaryInstallWatches=registry.stop;

export function startOrdinaryInstallWatch(reviewed:TrackedSource,expectedTarget?:string,recovering=false){
  if(guiShutdown.pending()||!isSettingsFileValid()||!eligible(reviewed))return;
  const settings=getSettings(),row=settings.sources.find(source=>source.id===reviewed.id);
  if(!row||!eligible(row)||binding(row)!==binding(reviewed))return;
  const pending=pendingInstaller(normalizeHistory(settings.operationHistory),row);
  if(!pending?.to||expectedTarget!==undefined&&pending.to!==expectedTarget||
    pending.installationBinding!==(directInstallationBinding(row)??undefined))return;
  const source=JSON.parse(JSON.stringify(row)) as TrackedSource;
  const target=pending.to,window=installWatchWindow(pending.at,Date.now(),recovering,!!directInstallationBinding(source));
  if(!window)return;
  const {mode,deadline}=window;
  registry.submit(source.id,JSON.stringify([pending.id,binding(source)]),async(cancelled)=>{
    const current=(settings=getSettings())=>{
      if(cancelled()||guiShutdown.pending()||!isSettingsFileValid())return undefined;
      const row=settings.sources.find(item=>item.id===source.id);
      if(!row||binding(row)!==binding(source))return undefined;
      const latest=pendingInstaller(normalizeHistory(settings.operationHistory),row);
      return latest?.id===pending.id&&latest.to===target&&latest.installationBinding===pending.installationBinding?row:undefined;
    };
    const unconfirmed=(error?:string)=>{
      if(!current()||mode==="readback")return;
      showSnackbar(t("download.installUnconfirmed",{name:source.repo.split("/").at(-1)??source.repo,version:target})+(error?"\n"+t("download.installCheckError",{error}):""),10000,error?"error":undefined);
    };
    if(!current()||Date.now()>=deadline)return;
    const remaining=()=>Math.max(0,deadline-Date.now());
    if(mode==="poll"){
      const result=await watchForInstalledVersion(source,{
        invoke,attempts:64,intervalMs:2500,maxIntervalMs:30000,maxDurationMs:remaining(),
        expectedVersion:target,isCancelled:()=>!current(),
      });
      if(!current()||result.cancelled)return;
      if(result.suggestion){
        showSnackbar(t("download.identitySuggestion",{id:result.suggestion.identifier,version:result.suggestion.version}),10000);
        return;
      }
      if(!result.detected||!source.appIdentifier||result.identifier!==source.appIdentifier||remaining()<=0){
        unconfirmed(result.error);return;
      }
    }
    const identifier=source.appIdentifier;
    if(!identifier||!current()||remaining()<=0)return;
    try{
      // The poll is only a hint. Require an independent, bounded readback
      // before certifying the exact persisted attempt, even off-route.
      const observed=await boundedObservation(()=>invoke<string|null>("get_installed_app_version",{identifier}),Math.min(30000,remaining()));
      const observedAt=Date.now();
      if(!current())return;
      if(remaining()<=0||!confirmedInstallReadback(observed,target,observedAt,false)||!observed){unconfirmed();return;}
      const release=guiShutdown.acquire();
      if(!release)return;
      try{
      let committed=false;
      await updateSettings(saved=>{
        const row=current(saved);
        if(!row||remaining()<=0||Date.now()-observedAt>30000)throw new StaleWatch();
        const before=normalizeHistory(saved.operationHistory);
        const history=reconcileHistory(before,row.id,observed,historySource(row),false,directInstallationBinding(row));
        if(history===before)throw new StaleWatch();
        committed=true;
        return {...saved,operationHistory:history};
      });
      if(!committed||cancelled())return;
      libraryObservations.invalidate(source.id);
      // A mounted library can refresh its ordinary observation lane. If no
      // library exists, the durable history remains authoritative and the
      // next library mount will perform a fresh local observation.
      for(const listener of [...listeners])if(listeners.has(listener))notifyObserver(listener,source);
      }finally{release();}
    }catch(error){
      if(error instanceof StaleWatch){unconfirmed();return;}
      unconfirmed(errorText(error));
    }
  });
}

export function resumeOrdinaryInstallWatches(){
  if(!isSettingsFileValid())return;
  const settings=getSettings();
  const candidates=new Set(normalizeHistory(settings.operationHistory).filter(entry=>entry.outcome==="installer-opened").map(entry=>entry.sourceId));
  for(const source of settings.sources)if(candidates.has(source.id))startOrdinaryInstallWatch(source,undefined,true);
}
