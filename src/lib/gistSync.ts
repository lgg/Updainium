import {parseBackup} from "./backup.ts";
export const syncIntervals=[60,360,1440,10080] as const;
export type SyncConfig={enabled:boolean;login:string;gistId:string;public:boolean;intervalMinutes:number;revision:string;fingerprint:string;lastAttempt:number;lastSync:number;failures:number;status:"ready"|"conflict"|"error";error?:string};
export type RemoteBackup={login:string;revision:string;content:string;public:boolean};
export function parseSyncConfig(value:unknown):SyncConfig|undefined{
  if(!value||typeof value!=="object")return undefined;
  const c=value as Partial<SyncConfig>;
  if(typeof c.enabled!=="boolean"||typeof c.login!=="string"||!/^[a-z0-9-]{1,39}$/i.test(c.login)||typeof c.gistId!=="string"||!/^[a-f0-9]{1,64}$/i.test(c.gistId)||typeof c.public!=="boolean"||!syncIntervals.includes(c.intervalMinutes as typeof syncIntervals[number])||typeof c.revision!=="string"||!/^[a-f0-9]{40,64}$/i.test(c.revision)||typeof c.fingerprint!=="string"||!/^[a-f0-9]{64}$/i.test(c.fingerprint)||!["ready","conflict","error"].includes(String(c.status)))return undefined;
  for(const n of [c.lastAttempt,c.lastSync,c.failures])if(typeof n!=="number"||!Number.isSafeInteger(n)||n<0)return undefined;
  return {enabled:c.enabled,login:c.login,gistId:c.gistId,public:c.public,intervalMinutes:c.intervalMinutes!,revision:c.revision,fingerprint:c.fingerprint,lastAttempt:c.lastAttempt!,lastSync:c.lastSync!,failures:Math.min(c.failures!,12),status:c.status!,error:typeof c.error==="string"?c.error.slice(0,160):undefined};
}
function ordered(value:unknown):unknown{
  if(Array.isArray(value))return value.map(ordered);
  if(value&&typeof value==="object")return Object.fromEntries(Object.entries(value).sort(([a],[b])=>a<b?-1:a>b?1:0).map(([k,v])=>[k,ordered(v)]));
  return value;
}
export async function fingerprintBackup(content:string):Promise<string>{
  const {exportedAt,version,...data}=parseBackup(content);
  const bytes=new TextEncoder().encode(JSON.stringify(ordered(data)));
  return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),n=>n.toString(16).padStart(2,"0")).join("");
}
export function syncDue(config:SyncConfig,now:number,manual=false):boolean{
  if(!config.enabled||config.status==="conflict")return false;
  const backoff=config.failures?Math.min(24*60,Math.max(config.intervalMinutes,15*2**Math.min(config.failures,8))):config.intervalMinutes;
  return manual||now<config.lastAttempt||now-config.lastAttempt>=backoff*60_000;
}
export function decideSync(config:SyncConfig,remote:RemoteBackup,localHash:string,remoteHash:string):"unchanged"|"adopt"|"upload"|"conflict"{
  if(remote.login.toLowerCase()!==config.login.toLowerCase()||remote.public!==config.public)return "conflict";
  if(localHash===remoteHash)return "adopt";
  if(remote.revision!==config.revision||remoteHash!==config.fingerprint)return "conflict";
  if(localHash===config.fingerprint)return "unchanged";
  return "upload";
}
export async function runSync(config:SyncConfig,dependencies:{now:()=>number;local:()=>Promise<string>;read:()=>Promise<RemoteBackup>;write:(content:string,revision:string)=>Promise<void>;current:()=>boolean}):Promise<SyncConfig>{
  const now=dependencies.now();
  const next={...config,lastAttempt:now};
  const conflict=(error:string):SyncConfig=>({...next,status:"conflict",error});
  const ensureCurrent=()=>{if(!dependencies.current())throw new Error("Synchronization cancelled.");};
  let attemptedWrite=false;
  try{
    ensureCurrent();
    const local=await dependencies.local(); const localHash=await fingerprintBackup(local);
    ensureCurrent();const remote=await dependencies.read();const remoteHash=await fingerprintBackup(remote.content);
    ensureCurrent();
    const action=decideSync(config,remote,localHash,remoteHash);
    if(action==="conflict")return conflict("Remote or account changed. Review the backup before resuming.");
    if(action==="upload"){
      // A newer local edit is left for the next cycle, never overwritten by a remote restore.
      attemptedWrite=true;
      try{await dependencies.write(local,remote.revision);}catch{return conflict("Upload outcome uncertain or remote changed. Review revision history before resuming.");}
      ensureCurrent();const verified=await dependencies.read();
      if(verified.login.toLowerCase()!==config.login.toLowerCase()||verified.public!==config.public||await fingerprintBackup(verified.content)!==localHash)return conflict("Remote backup differs after upload. Review revision history.");
      ensureCurrent();
      return {...next,revision:verified.revision,fingerprint:localHash,lastSync:now,failures:0,status:"ready",error:undefined};
    }
    return {...next,revision:remote.revision,fingerprint:remoteHash,lastSync:now,failures:0,status:"ready",error:undefined};
  }catch{if(attemptedWrite)return conflict("Upload could not be verified. Review revision history before resuming.");return {...next,failures:Math.min(config.failures+1,12),status:"error",error:"Synchronization could not finish. Check account, connection or backup format."};}
}
