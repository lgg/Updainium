import {invoke} from "@tauri-apps/api/core";
import {isEnabled} from "@tauri-apps/plugin-autostart";
import {getSettings,getSetting,setSetting,loadSettings,isSettingsFileValid} from "./settings.svelte.ts";
import {createBackup} from "./backup.ts";
import {collectAppearance} from "./backupAppearance.ts";
import {parseSyncConfig,runSync,syncDue,fingerprintBackup,type SyncConfig,type RemoteBackup} from "./gistSync.ts";
export const gistSyncState=$state({busy:false,manual:false});
let generation=0;
export function getSyncConfig(){return parseSyncConfig(getSetting("plugins.gistSync"));}
function selectedMain(login:string,id:string):boolean{return getSettings().mainBackups[login.toLowerCase()]===id;}
export async function localBackupContent():Promise<string>{
  if(!isSettingsFileValid())throw new Error("Local library is unavailable.");
  const settings=getSettings();
  return JSON.stringify(createBackup({sources:settings.sources,backgroundEnabled:settings.backgroundEnabled,portableRollbackRetention:settings.portableRollbackRetention,appearance:await collectAppearance(),plugins:settings.plugins},await isEnabled()),null,2);
}
export function setManualBackupBusy(value:boolean){gistSyncState.manual=value;}
async function read(id:string,login:string):Promise<RemoteBackup>{return invoke("github_read_owned_backup",{id,expectedLogin:login});}
export async function configureSync(login:string,id:string,intervalMinutes:number,publicGist:boolean):Promise<void>{
  if(gistSyncState.busy)throw new Error("Synchronization is already running.");
  gistSyncState.busy=true;
  const ticket=++generation;
  try{
    if(!selectedMain(login,id))throw new Error("Save the selected main Gist before enabling synchronization.");
    const local=await localBackupContent(),remote=await read(id,login);
    const localHash=await fingerprintBackup(local),remoteHash=await fingerprintBackup(remote.content);
    if(ticket!==generation||!selectedMain(login,id))throw new Error("Synchronization cancelled or main Gist changed.");
    if(remote.public!==publicGist||remote.login.toLowerCase()!==login.toLowerCase())throw new Error("Backup account or visibility changed.");
    const now=Date.now();
    const config=parseSyncConfig({enabled:true,login,gistId:id,public:publicGist,intervalMinutes,revision:remote.revision,fingerprint:remoteHash,lastAttempt:now,lastSync:localHash===remoteHash?now:0,failures:0,status:localHash===remoteHash?"ready":"conflict",error:localHash===remoteHash?undefined:"Local and remote differ. Manually review and restore or upload before enabling synchronization."});
    if(!config)throw new Error("Invalid synchronization preferences.");
    await setSetting("plugins.gistSync",config);
  }finally{gistSyncState.busy=false;}
}
export async function disableSync():Promise<void>{
  generation++;
  const config=getSyncConfig();
  try{if(gistSyncState.busy)await invoke("github_cancel_request");}
  finally{if(config)await setSetting("plugins.gistSync",{...config,enabled:false});}
}
export async function tickGistSync(manual=false):Promise<void>{
  await loadSettings();
  const config=getSyncConfig();
  if(!isSettingsFileValid()||gistSyncState.busy||gistSyncState.manual||!config||!selectedMain(config.login,config.gistId)||!syncDue(config,Date.now(),manual))return;
  gistSyncState.busy=true;
  const ticket=generation;
  const current=()=>{const latest=getSyncConfig();return generation===ticket&&selectedMain(config.login,config.gistId)&&latest?.enabled===true&&latest.gistId===config.gistId&&latest.login===config.login&&latest.revision===config.revision&&latest.public===config.public;};
  try{
    const account=await invoke<{login:string}|null>("github_status");
    if(!current())return;
    if(account?.login.toLowerCase()!==config.login.toLowerCase()){
      await setSetting("plugins.gistSync",{...config,enabled:false,status:"error",error:"The selected GitHub account is disconnected or changed."});return;
    }
    const result=await runSync(config,{now:Date.now,local:localBackupContent,read:()=>read(config.gistId,config.login),write:async(content,revision)=>{await invoke("github_write_backup",{id:config.gistId,content,isPublic:config.public,expectedRevision:revision});},current});
    if(current())await setSetting("plugins.gistSync",result);
  }catch{
    if(current())await setSetting("plugins.gistSync",{...config,lastAttempt:Date.now(),failures:Math.min(config.failures+1,12),status:"error",error:"Synchronization could not finish. Check account, connection or backup format."});
  }finally{gistSyncState.busy=false;}
}
