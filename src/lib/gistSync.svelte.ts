import { invoke } from "@tauri-apps/api/core";
import { parseBackup } from "./backup.ts";
import { ManualSyncGate } from "./manualSyncGate.ts";
import { portableBackupContent } from "./portableBackup.svelte";
import { getSettings,loadSettings,setSetting,updateSettings,isSettingsFileValid } from "./settings.svelte";
import { backupHash,normalizeSyncConfig,syncCycle,syncDue,syncIdentity,syncTargetsMain,type SyncConfig,type SyncInterval,type SyncSnapshot } from "./gistSync.ts";

const key="plugins.gistSync";
let busy=$state(false);
let generation=0;
let running:Promise<void>|undefined;
const manual=new ManualSyncGate();
export function getSyncConfig(){return normalizeSyncConfig(getSettings().plugins.gistSync);}
export function syncBusy(){return busy;}
function current(identity:string,attempt:number){const config=getSyncConfig();return attempt===generation&&config&&syncTargetsMain(config,getSettings().mainBackups)&&syncIdentity(config)===identity;}
async function patch(identity:string,attempt:number,changes:Partial<SyncConfig>){
  if(!current(identity,attempt))return;
  await updateSettings(settings=>{
    const config=normalizeSyncConfig(settings.plugins.gistSync);
    if(!config||attempt!==generation||!syncTargetsMain(config,settings.mainBackups)||syncIdentity(config)!==identity)return settings;
    return {...settings,plugins:{...settings.plugins,gistSync:{...config,...changes}}};
  });
}
export async function stopSync(){
  generation++;
  const active=running;
  if(active){try{await invoke("github_cancel_sync");}finally{await active;}}
}
export async function withManualSync<T>(action:()=>Promise<T>):Promise<T>{
  return manual.run(stopSync,action);
}
export async function disableSync(){
  await withManualSync(async()=>{if(getSyncConfig()&&isSettingsFileValid())await setSetting(key,null);});
}
export async function configureSync(login:string,gistId:string,interval:SyncInterval,allowPrivateSources=false){
  const candidate=normalizeSyncConfig({login,gistId,interval,allowPrivateSources,status:"idle"});
  if(!candidate)throw new Error("Select an account and Gist before enabling synchronization.");
  if(!await invoke<boolean>("github_atomic_backup_available"))throw new Error("Install Git separately before enabling automatic Gist backups.");
  await withManualSync(async()=>{
    if(!syncTargetsMain(candidate,getSettings().mainBackups))throw new Error("Synchronization requires the selected main Gist.");
    const old=getSyncConfig();
    const same=old?.login===candidate.login&&old?.gistId===candidate.gistId;
    await setSetting(key,same?{...old,interval,allowPrivateSources}:candidate);
  });
}
export async function runSync(force=false):Promise<void>{
  if(running)return running;
  if(manual.busy)return;
  const config=getSyncConfig();
  if(!config||!syncTargetsMain(config,getSettings().mainBackups)||(!force&&!syncDue(config,Date.now())))return;
  const identity=syncIdentity(config),attempt=++generation;
  busy=true;
  const work=async()=>{
    await loadSettings();
    const changes=await syncCycle(config,{
      active:()=>!!current(identity,attempt)&&isSettingsFileValid(),
      now:Date.now,
      account:()=>invoke<{login:string}|null>("github_status"),
      local:()=>portableBackupContent(),
      snapshot:()=>invoke<SyncSnapshot>("github_sync_snapshot",{id:config.gistId,accountLogin:config.login}),
      upload:async(content,expectedRevision)=>{await invoke("github_sync_upload",{id:config.gistId,accountLogin:config.login,content,expectedRevision,allowPrivateSources:config.allowPrivateSources===true});},
      hash:backupHash,
      privateSources:content=>parseBackup(content).sources.some(source=>source.privateProvider),
    });
    if(changes)await patch(identity,attempt,changes);
  };
  running=work();
  try{await running;}finally{running=undefined;busy=false;}
}

export async function acknowledgeManualUploadLocked(login:string,gistId:string,content:string){
  const config=getSyncConfig();
  if(!config||config.login!==login.toLowerCase()||config.gistId!==gistId.toLowerCase())return;
  if(!syncTargetsMain(config,getSettings().mainBackups))return;
  const identity=syncIdentity(config),attempt=++generation;
  try{
    const remote=await invoke<SyncSnapshot>("github_sync_snapshot",{id:gistId,accountLogin:login});
    if(!/^[a-f0-9]{40}$/i.test(remote.revision))throw Error("Invalid Gist revision.");
    const [localHash,remoteHash]=await Promise.all([backupHash(content),backupHash(remote.content)]);
    if(localHash===remoteHash)await patch(identity,attempt,{baselineHash:localHash,baselineRevision:remote.revision,lastChecked:Date.now(),lastSync:Date.now(),status:"synced",failures:0,error:undefined});
    else await patch(identity,attempt,{status:"conflict",lastChecked:Date.now()});
  }catch(error){
    await patch(identity,attempt,{status:"review",lastChecked:Date.now(),error:"Manual backup was saved but its revision could not be confirmed."});
    throw error;
  }
}
export function startSyncScheduler(onError:(error:unknown)=>void){
  const tick=()=>{void runSync().catch(onError);};
  tick();
  const timer=setInterval(tick,60000);
  return ()=>{clearInterval(timer);void stopSync().catch(onError);};
}
