import { invoke } from "@tauri-apps/api/core";
import {guiShutdown} from "./guiShutdown.ts";
import { parseBackup } from "./backup.ts";
import { ManualSyncGate } from "./manualSyncGate.ts";
import { portableBackupContent } from "./portableBackup.svelte";
import { getSettings,loadSettings,setSetting,updateSettings,isSettingsFileValid } from "./settings.svelte";
import { backupHash,normalizeSyncConfig,syncCycle,syncDue,syncIdentity,syncTargetsMain,type SyncConfig,type SyncInterval,type SyncSnapshot } from "./gistSync.ts";
import {gistWritePaused,prepareGistWrite} from "./gistSyncJournal.ts";

const key="plugins.gistSync";
let busy=$state(false);
let generation=0;
let running:Promise<void>|undefined;
const manual=new ManualSyncGate();
export function getSyncConfig(){return normalizeSyncConfig(getSettings().plugins.gistSync);}
export function syncBusy(){return busy||manual.busy;}
function current(identity:string,attempt:number):SyncConfig|null{
  const config=getSyncConfig();
  return attempt===generation&&config&&syncTargetsMain(config,getSettings().mainBackups)&&syncIdentity(config)===identity?config:null;
}
async function patch(identity:string,attempt:number,changes:Partial<SyncConfig>){
  if(!current(identity,attempt))return;
  await updateSettings(settings=>{
    const config=normalizeSyncConfig(settings.plugins.gistSync);
    if(!config||attempt!==generation||!syncTargetsMain(config,settings.mainBackups)||syncIdentity(config)!==identity)return settings;
    return {...settings,plugins:{...settings.plugins,gistSync:{...config,pendingChange:undefined,...changes}}};
  });
}
export async function stopSync(){
  generation++;
  const active=running;
  if(active){try{await invoke("github_cancel_sync");}finally{await active;}}
}
export async function withManualSync<T>(action:()=>Promise<T>):Promise<T>{
  return guiShutdown.track(()=>manual.run(stopSync,action));
}
export async function disableSync(){
  await withManualSync(async()=>{if(getSyncConfig()&&isSettingsFileValid())await setSetting(key,null);});
}
export async function configureSync(login:string,gistId:string,interval:SyncInterval,allowPrivateSources=false){
  const candidate=normalizeSyncConfig({login,gistId,interval,allowPrivateSources,status:"idle"});
  if(!candidate)throw new Error("Select an account and Gist before enabling synchronization.");
  if(!await invoke<boolean>("github_atomic_backup_available"))throw new Error("Install Git separately before enabling automatic Gist backups.");
  await withManualSync(async()=>{
    const account=await invoke<{login:string}|null>("github_status");
    if(account?.login.toLowerCase()!==candidate.login)throw Error("Sign in to the selected GitHub account.");
    if(!isSettingsFileValid()||!syncTargetsMain(candidate,getSettings().mainBackups))throw new Error("Synchronization requires the selected main Gist.");
    const old=getSyncConfig();
    const same=old?.login===candidate.login&&old?.gistId===candidate.gistId;
    await setSetting(key,same?{...old,interval,allowPrivateSources,pendingChange:undefined}:candidate);
  });
}
export async function runSync(force=false):Promise<void>{
  if(running)return running;
  if(manual.busy||guiShutdown.pending())return;
  const config=getSyncConfig();
  if(!config||!syncTargetsMain(config,getSettings().mainBackups)||(!force&&!syncDue(config,Date.now())))return;
  const identity=syncIdentity(config),attempt=++generation;
  busy=true;
  const work=async()=>{
    await loadSettings();
    const latest=current(identity,attempt);
    if(!latest||!isSettingsFileValid()||(!force&&!syncDue(latest,Date.now())))return;
    const config=latest;
    const changes=await syncCycle(config,{
      active:()=>!!current(identity,attempt)&&isSettingsFileValid(),
      now:Date.now,
      account:()=>invoke<{login:string}|null>("github_status"),
      local:()=>portableBackupContent(),
      snapshot:()=>invoke<SyncSnapshot>("github_sync_snapshot",{id:config.gistId,accountLogin:config.login}),
      beginWrite:async(content,expectedRevision)=>{
        const pendingWrite=await prepareGistWrite(content,expectedRevision,Date.now());
        await updateSettings(settings=>{
          const latest=normalizeSyncConfig(settings.plugins.gistSync);
          if(!latest||attempt!==generation||syncIdentity(latest)!==identity||!syncTargetsMain(latest,settings.mainBackups)||
             latest.baselineHash!==config.baselineHash||latest.baselineRevision!==config.baselineRevision||gistWritePaused(latest.status)||latest.pendingWrite){
            throw Error("Gist write authorization changed before the backup could be saved.");
          }
          return {...settings,plugins:{...settings.plugins,gistSync:{...latest,status:"writing",pendingChange:undefined,pendingWrite}}};
        });
        if(!current(identity,attempt)||!isSettingsFileValid())throw Error("Gist write review was superseded.");
      },
      upload:async(content,expectedRevision)=>{const written=await invoke<{revision:string}>("github_sync_upload",{id:config.gistId,accountLogin:config.login,content,expectedRevision,allowPrivateSources:config.allowPrivateSources===true});return written.revision;},
      hash:backupHash,
      privateSources:content=>parseBackup(content).sources.some(source=>source.privateProvider||source.privateCatalogOrigin),
    },!force);
    if(changes)await patch(identity,attempt,changes);
  };
  running=work();
  try{await running;}finally{running=undefined;busy=false;}
}

export async function acknowledgeManualUploadLocked(login:string,gistId:string,content:string,writtenRevision?:string|null){
  const config=getSyncConfig();
  if(!config||config.login!==login.toLowerCase()||config.gistId!==gistId.toLowerCase())return;
  if(!syncTargetsMain(config,getSettings().mainBackups))return;
  const identity=syncIdentity(config),attempt=++generation;
  try{
    const remote=await invoke<SyncSnapshot>("github_sync_snapshot",{id:gistId,accountLogin:login});
    if(!writtenRevision||!/^[a-f0-9]{40}$/i.test(writtenRevision)||remote.revision.toLowerCase()!==writtenRevision.toLowerCase())throw Error("The verified Gist write revision changed or is unavailable.");
    const [localHash,remoteHash]=await Promise.all([backupHash(content),backupHash(remote.content)]);
    if(localHash===remoteHash)await patch(identity,attempt,{baselineHash:localHash,baselineRevision:remote.revision,pendingWrite:undefined,lastChecked:Date.now(),lastSync:Date.now(),status:"synced",failures:0,error:undefined});
    else await patch(identity,attempt,{status:"conflict",pendingWrite:undefined,lastChecked:Date.now()});
  }catch(error){
    await patch(identity,attempt,{status:"review",pendingWrite:undefined,lastChecked:Date.now(),error:"Manual backup was saved but its revision could not be confirmed."});
    throw error;
  }
}
export function startSyncScheduler(onError:(error:unknown)=>void){
  const tick=()=>{void runSync().catch(onError);};
  tick();
  const timer=setInterval(tick,60000);
  return ()=>{clearInterval(timer);void stopSync().catch(onError);};
}
