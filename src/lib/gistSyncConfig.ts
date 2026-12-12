import {gistRevision,gistDigest,gistWritePaused,normalizeGistJournal,type PendingGistWrite} from "./gistSyncJournal.ts";

export const syncIntervals = ["hourly","daily","weekly"] as const;
export type SyncInterval = typeof syncIntervals[number];
const intervals:Record<SyncInterval,number>={hourly:3600000,daily:86400000,weekly:604800000};
export type SyncStatus="idle"|"synced"|"review"|"incoming"|"conflict"|"error"|"writing";
export const SYNC_DEBOUNCE_MS=60000;
export type PendingSyncChange={hash:string;observedAt:number};
export type SyncConfig={login:string;gistId:string;interval:SyncInterval;allowPrivateSources?:boolean;baselineHash?:string;baselineRevision?:string;lastChecked?:number;lastSync?:number;failures?:number;status?:SyncStatus;error?:string;pendingWrite?:PendingGistWrite;pendingChange?:PendingSyncChange};

export function normalizeSyncConfig(value:unknown):SyncConfig|null{
  if(!value||typeof value!=="object"||Array.isArray(value))return null;
  const raw=value as Record<string,unknown>;
  if(typeof raw.login!=="string"||raw.login.trim()!==raw.login||!/^[a-z0-9-]{1,39}$/i.test(raw.login)||typeof raw.gistId!=="string"||raw.gistId.trim()!==raw.gistId||!/^[a-f0-9]{1,64}$/i.test(raw.gistId)||!syncIntervals.includes(raw.interval as SyncInterval))return null;
  const hash=(value:unknown)=>gistDigest(value)?value:undefined;
  const rev=(value:unknown)=>gistRevision(value)?value:undefined;
  const time=(value:unknown)=>typeof value==="number"&&Number.isSafeInteger(value)&&value>=0&&value<=8640000000000000?value:undefined;
  const journal=normalizeGistJournal(raw.status,raw.pendingWrite);
  const knownStatus=typeof journal.status==="string"&&["idle","synced","review","incoming","conflict","error","writing"].includes(journal.status)?journal.status as SyncStatus:undefined;
  const baselineHash=hash(raw.baselineHash),baselineRevision=rev(raw.baselineRevision);
  const malformedBaseline=(raw.baselineHash!==undefined||raw.baselineRevision!==undefined)&&(!baselineHash||!baselineRevision);
  const status:SyncStatus|undefined=malformedBaseline||journal.status!==undefined&&!knownStatus?"review":knownStatus;
  const failures=typeof raw.failures==="number"&&Number.isInteger(raw.failures)?Math.max(0,Math.min(10,raw.failures)):0;
  const pending=raw.pendingChange as Partial<PendingSyncChange>|undefined;
  const pendingChange=baselineHash&&baselineRevision&&!malformedBaseline&&!gistWritePaused(status)&&!failures&&!journal.pendingWrite&&pending&&gistDigest(pending.hash)&&pending.hash!==baselineHash&&time(pending.observedAt)!==undefined?{hash:pending.hash,observedAt:pending.observedAt!}:undefined;
  return {login:raw.login.toLowerCase(),gistId:raw.gistId.toLowerCase(),interval:raw.interval as SyncInterval,allowPrivateSources:raw.allowPrivateSources===true,
    baselineHash:malformedBaseline?undefined:baselineHash,baselineRevision:malformedBaseline?undefined:baselineRevision,lastChecked:time(raw.lastChecked),lastSync:time(raw.lastSync),
    failures,status,pendingChange,pendingWrite:status==="writing"?journal.pendingWrite:undefined,
    error:typeof raw.error==="string"?raw.error.slice(0,256):undefined};
}
export function syncTargetsMain(config:SyncConfig,mainBackups:Record<string,string>):boolean{
  const value=Object.hasOwn(mainBackups,config.login)?mainBackups[config.login]:undefined;
  return typeof value==="string"&&value.toLowerCase()===config.gistId;
}
export function syncIdentity(config:SyncConfig):string{return [config.login,config.gistId,config.interval,config.allowPrivateSources===true].join("|");}
export function syncDue(config:SyncConfig,now:number):boolean{
  if(!Number.isSafeInteger(now)||now<0||now>8640000000000000||!syncIntervals.includes(config.interval)||gistWritePaused(config.status)||config.pendingWrite)return false;
  if(config.pendingChange&&!config.failures)return now<config.pendingChange.observedAt||now-config.pendingChange.observedAt>=SYNC_DEBOUNCE_MS;
  const delay=config.failures?Math.max(intervals[config.interval],Math.min(24*3600000,60000*2**config.failures)):intervals[config.interval];
  return config.lastChecked===undefined||config.lastChecked>now||now-config.lastChecked>=delay;
}
/** Observe a stable portable projection twice, without authorizing any remote write. */
export function observeSyncChange(config:SyncConfig,hash:string,now:number):{ready:boolean;pendingChange?:PendingSyncChange}{
  if(!gistDigest(hash)||!Number.isSafeInteger(now)||now<0||now>8640000000000000)throw Error("Invalid synchronization observation.");
  if(!config.baselineHash||hash===config.baselineHash||gistWritePaused(config.status)||config.pendingWrite)return {ready:true};
  const previous=config.pendingChange;
  if(previous?.hash===hash&&now>=previous.observedAt){
    return now-previous.observedAt>=SYNC_DEBOUNCE_MS?{ready:true}:{ready:false,pendingChange:previous};
  }
  return {ready:false,pendingChange:{hash,observedAt:now}};
}
/** A manually restored catalog is never treated as an ordinary local edit. */
export function syncAfterRestore(value:unknown):SyncConfig|null{
  const config=normalizeSyncConfig(value);
  return config?{...config,baselineHash:undefined,baselineRevision:undefined,pendingWrite:undefined,pendingChange:undefined,status:"review",failures:0,error:undefined}:null;
}
/** Moving the main Gist or changing accounts revokes the previous opt-in. */
export function syncForSelection(value:unknown,login:string,mainBackups:Record<string,string>):SyncConfig|null{
  const config=normalizeSyncConfig(value);
  return config&&config.login===login.toLowerCase()&&syncTargetsMain(config,mainBackups)?config:null;
}
