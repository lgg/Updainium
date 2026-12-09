import { invoke } from "@tauri-apps/api/core";
import { parseBackup } from "./backup.ts";
import { portableBackupContent } from "./portableBackup.svelte";
import { getSettings,loadSettings,setSetting,updateSettings,isSettingsFileValid } from "./settings.svelte";
import { backupHash,normalizeSyncConfig,syncDecision,syncDue,syncIdentity,syncTargetsMain,type SyncConfig,type SyncInterval } from "./gistSync.ts";

const key="plugins.gistSync";
let busy=$state(false);
let generation=0;
let running:Promise<void>|undefined;
let manual=0;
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
  manual++;
  try{await stopSync();return await action();}finally{manual--;}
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
  if(manual)return;
  const config=getSyncConfig();
  if(!config||!syncTargetsMain(config,getSettings().mainBackups)||(!force&&!syncDue(config,Date.now())))return;
  const identity=syncIdentity(config),attempt=++generation;
  busy=true;
  const work=async()=>{
    try{
      await loadSettings();
      if(!current(identity,attempt))return;
      const account=await invoke<{login:string}|null>("github_status");
      if(!current(identity,attempt))return;
      if(account?.login.toLowerCase()!==config.login)throw new Error("Sign in to the selected GitHub account.");
      const snapshot=await invoke<{revision:string;content:string}>("github_sync_snapshot",{id:config.gistId,accountLogin:config.login});
      if(!current(identity,attempt))return;
      const content=await portableBackupContent();
      if(!config.allowPrivateSources&&parseBackup(content).sources.some(source=>source.privateProvider))throw new Error("Private repository identities require separate Gist synchronization consent.");
      const [localHash,remoteHash]=await Promise.all([backupHash(content),backupHash(snapshot.content)]);
      if(!current(identity,attempt))return;
      const decision=syncDecision(localHash,remoteHash,config.baselineHash);
      const checked=Date.now();
      if(decision==="synced"){
        await patch(identity,attempt,{baselineHash:localHash,baselineRevision:snapshot.revision,lastChecked:checked,lastSync:checked,status:"synced",failures:0,error:undefined});
      }else if(decision==="upload"){
        if(await backupHash(await portableBackupContent())!==localHash||!current(identity,attempt))return;
        await invoke("github_sync_upload",{id:config.gistId,accountLogin:config.login,content,expectedRevision:snapshot.revision,allowPrivateSources:config.allowPrivateSources===true});
        if(!current(identity,attempt))return;
        const confirmed=await invoke<{revision:string;content:string}>("github_sync_snapshot",{id:config.gistId,accountLogin:config.login});
        if(!current(identity,attempt))return;
        if(await backupHash(confirmed.content)!==localHash){
          await patch(identity,attempt,{status:"conflict",lastChecked:checked,error:undefined});
          return;
        }
        await patch(identity,attempt,{baselineHash:localHash,baselineRevision:confirmed.revision,lastChecked:checked,lastSync:Date.now(),status:"synced",failures:0,error:undefined});
      }else{
        await patch(identity,attempt,{status:decision,lastChecked:checked,failures:0,error:undefined});
      }
    }catch(cause){
      if(current(identity,attempt)){
        const error=cause instanceof Error?cause.message:String(cause);
        await patch(identity,attempt,{status:"error",lastChecked:Date.now(),failures:Math.min(10,(config.failures??0)+1),error:error.slice(0,256)});
      }
    }
  };
  running=work();
  try{await running;}finally{running=undefined;busy=false;}
}

export async function acknowledgeManualUpload(login:string,gistId:string,content:string){
  const config=getSyncConfig();
  if(!config||config.login!==login.toLowerCase()||config.gistId!==gistId.toLowerCase())return;
  await withManualSync(async()=>{
    if(!syncTargetsMain(config,getSettings().mainBackups))return;
    const identity=syncIdentity(config),attempt=++generation;
    const remote=await invoke<{revision:string;content:string}>("github_sync_snapshot",{id:gistId,accountLogin:login});
    const [localHash,remoteHash]=await Promise.all([backupHash(content),backupHash(remote.content)]);
    if(localHash===remoteHash)await patch(identity,attempt,{baselineHash:localHash,baselineRevision:remote.revision,lastChecked:Date.now(),lastSync:Date.now(),status:"synced",failures:0,error:undefined});
    else await patch(identity,attempt,{status:"conflict",lastChecked:Date.now()});
  });
}
export function startSyncScheduler(onError:(error:unknown)=>void){
  const tick=()=>{void runSync().catch(onError);};
  tick();
  const timer=setInterval(tick,60000);
  return ()=>{clearInterval(timer);void stopSync().catch(onError);};
}
