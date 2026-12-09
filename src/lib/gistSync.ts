import { parseBackup, type Backup } from "./backup.ts";

export const syncIntervals = ["hourly","daily","weekly"] as const;
export type SyncInterval = typeof syncIntervals[number];
const intervals:Record<SyncInterval,number>={hourly:3600000,daily:86400000,weekly:604800000};
export type SyncStatus="idle"|"synced"|"review"|"incoming"|"conflict"|"error";
export type SyncConfig={login:string;gistId:string;interval:SyncInterval;baselineHash?:string;baselineRevision?:string;lastChecked?:number;lastSync?:number;failures?:number;status?:SyncStatus;error?:string};

export function normalizeSyncConfig(value:unknown):SyncConfig|null{
  if(!value||typeof value!=="object"||Array.isArray(value))return null;
  const raw=value as Record<string,unknown>;
  if(typeof raw.login!=="string"||!/^[a-z0-9-]{1,39}$/i.test(raw.login)||typeof raw.gistId!=="string"||!/^[a-f0-9]{1,64}$/i.test(raw.gistId)||!syncIntervals.includes(raw.interval as SyncInterval))return null;
  const hash=(value:unknown)=>typeof value==="string"&&/^[a-f0-9]{64}$/.test(value)?value:undefined;
  const rev=(value:unknown)=>typeof value==="string"&&/^[a-f0-9]{40}$/i.test(value)?value:undefined;
  const time=(value:unknown)=>typeof value==="number"&&Number.isFinite(value)&&value>=0?value:undefined;
  const status=["idle","synced","review","incoming","conflict","error"].includes(String(raw.status))?raw.status as SyncStatus:undefined;
  return {login:raw.login.toLowerCase(),gistId:raw.gistId.toLowerCase(),interval:raw.interval as SyncInterval,
    baselineHash:hash(raw.baselineHash),baselineRevision:rev(raw.baselineRevision),lastChecked:time(raw.lastChecked),lastSync:time(raw.lastSync),
    failures:typeof raw.failures==="number"&&Number.isInteger(raw.failures)?Math.max(0,Math.min(10,raw.failures)):0,status,
    error:typeof raw.error==="string"?raw.error.slice(0,256):undefined};
}
export function syncIdentity(config:SyncConfig):string{return [config.login,config.gistId,config.interval].join("|");}
export function syncDue(config:SyncConfig,now:number):boolean{
  if(config.status==="review"||config.status==="incoming"||config.status==="conflict")return false;
  const delay=config.failures?Math.max(intervals[config.interval],Math.min(24*3600000,60000*2**config.failures)):intervals[config.interval];
  return config.lastChecked===undefined||config.lastChecked>now||now-config.lastChecked>=delay;
}
function sorted(value:unknown):unknown{
  if(Array.isArray(value))return value.map(sorted);
  if(value&&typeof value==="object")return Object.fromEntries(Object.entries(value).sort(([a],[b])=>a<b?-1:a>b?1:0).map(([key,v])=>[key,sorted(v)]));
  return value;
}
export function canonicalBackup(backup:Backup):string{
  return JSON.stringify(sorted({settings:backup.settings,sources:backup.sources}));
}
export async function backupHash(text:string):Promise<string>{
  const data=new TextEncoder().encode(canonicalBackup(parseBackup(text)));
  const digest=await crypto.subtle.digest("SHA-256",data);
  return [...new Uint8Array(digest)].map(byte=>byte.toString(16).padStart(2,"0")).join("");
}
export function syncDecision(local:string,remote:string,base?:string):"synced"|"upload"|"review"|"incoming"|"conflict"{
  if(local===remote)return "synced";
  if(!base)return "review";
  if(remote===base)return "upload";
  if(local===base)return "incoming";
  return "conflict";
}
