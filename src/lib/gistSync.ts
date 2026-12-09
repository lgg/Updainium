import { parseBackup, sourceKey, type Backup } from "./backup.ts";
import { canonicalPackageIdentity } from "./packageIdentity.ts";

export const syncIntervals = ["hourly","daily","weekly"] as const;
export type SyncInterval = typeof syncIntervals[number];
const intervals:Record<SyncInterval,number>={hourly:3600000,daily:86400000,weekly:604800000};
export type SyncStatus="idle"|"synced"|"review"|"incoming"|"conflict"|"error";
export type SyncConfig={login:string;gistId:string;interval:SyncInterval;allowPrivateSources?:boolean;baselineHash?:string;baselineRevision?:string;lastChecked?:number;lastSync?:number;failures?:number;status?:SyncStatus;error?:string};

export function normalizeSyncConfig(value:unknown):SyncConfig|null{
  if(!value||typeof value!=="object"||Array.isArray(value))return null;
  const raw=value as Record<string,unknown>;
  if(typeof raw.login!=="string"||!/^[a-z0-9-]{1,39}$/i.test(raw.login)||typeof raw.gistId!=="string"||!/^[a-f0-9]{1,64}$/i.test(raw.gistId)||!syncIntervals.includes(raw.interval as SyncInterval))return null;
  const hash=(value:unknown)=>typeof value==="string"&&/^[a-f0-9]{64}$/.test(value)?value:undefined;
  const rev=(value:unknown)=>typeof value==="string"&&/^[a-f0-9]{40}$/i.test(value)?value:undefined;
  const time=(value:unknown)=>typeof value==="number"&&Number.isFinite(value)&&value>=0?value:undefined;
  const status=typeof raw.status==="string"&&["idle","synced","review","incoming","conflict","error"].includes(raw.status)?raw.status as SyncStatus:undefined;
  return {login:raw.login.toLowerCase(),gistId:raw.gistId.toLowerCase(),interval:raw.interval as SyncInterval,allowPrivateSources:raw.allowPrivateSources===true,
    baselineHash:hash(raw.baselineHash),baselineRevision:rev(raw.baselineRevision),lastChecked:time(raw.lastChecked),lastSync:time(raw.lastSync),
    failures:typeof raw.failures==="number"&&Number.isInteger(raw.failures)?Math.max(0,Math.min(10,raw.failures)):0,status,
    error:typeof raw.error==="string"?raw.error.slice(0,256):undefined};
}
export function syncTargetsMain(config:SyncConfig,mainBackups:Record<string,string>):boolean{return mainBackups[config.login]?.toLowerCase()===config.gistId;}
export function syncIdentity(config:SyncConfig):string{return [config.login,config.gistId,config.interval,config.allowPrivateSources===true].join("|");}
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
  const ids=new Map(backup.sources.map(source=>[source.id,sourceKey(source.url)]));
  const remapList=(value:unknown)=>Array.isArray(value)?[...new Set(value.flatMap(id=>typeof id==="string"&&ids.has(id)?[ids.get(id)!]:[]))].sort():value;
  const remapRecord=(value:unknown)=>value&&typeof value==="object"&&!Array.isArray(value)?Object.fromEntries(Object.entries(value).flatMap(([id,entry])=>ids.has(id)?[[ids.get(id)!,entry]]:[])):value;
  const plugins={...backup.settings.plugins};
  for(const key of ["favorites","pinned"])if(Object.hasOwn(plugins,key))plugins[key]=remapList(plugins[key]);
  if(plugins.libraryOrganization&&typeof plugins.libraryOrganization==="object"){
    const org=plugins.libraryOrganization as Record<string,unknown>;
    plugins.libraryOrganization={...org,assignments:remapRecord(org.assignments),tags:remapRecord(org.tags)};
  }
  if(plugins.updateChecks&&typeof plugins.updateChecks==="object"){
    const checks=plugins.updateChecks as Record<string,unknown>;
    plugins.updateChecks={...checks,...(Object.hasOwn(checks,"apps")?{apps:remapRecord(checks.apps)}:{})};
  }
  const sources=backup.sources.map(({id,...source})=>{const native=source.packageIdentity?canonicalPackageIdentity(source.packageIdentity):undefined;return {...source,url:ids.get(id)!,...(native?{packageIdentity:native,repo:native.manager+"/"+native.id}:{})};}).sort((a,b)=>a.url<b.url?-1:a.url>b.url?1:0);
  return JSON.stringify(sorted({settings:{...backup.settings,plugins},sources}));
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

/** A manually restored catalog is never treated as an ordinary local edit. */
export function syncAfterRestore(value:unknown):SyncConfig|null{
  const config=normalizeSyncConfig(value);
  return config?{...config,baselineHash:undefined,baselineRevision:undefined,status:"review",failures:0,error:undefined}:null;
}
/** Moving the main Gist or changing accounts revokes the previous opt-in. */
export function syncForSelection(value:unknown,login:string,mainBackups:Record<string,string>):SyncConfig|null{
  const config=normalizeSyncConfig(value);
  return config&&config.login===login.toLowerCase()&&syncTargetsMain(config,mainBackups)?config:null;
}
export type SyncSnapshot={revision:string;content:string};
export type SyncCycleDependencies={
  active:()=>boolean;
  now:()=>number;
  account:()=>Promise<{login:string}|null>;
  local:()=>Promise<string>;
  snapshot:()=>Promise<SyncSnapshot>;
  upload:(content:string,revision:string)=>Promise<void>;
  hash:(content:string)=>Promise<string>;
  privateSources:(content:string)=>boolean;
};
/** One bounded sync cycle. All I/O is injected so conflict and cancellation behavior can be tested without GitHub. */
export async function syncCycle(config:SyncConfig,deps:SyncCycleDependencies):Promise<Partial<SyncConfig>|undefined>{
  const {active,now,account,local,snapshot,upload,hash,privateSources}=deps;
  if(!active())return;
  let writeAttempted=false;
  try{
    const signedIn=await account();
    if(!active())return;
    if(signedIn?.login.toLowerCase()!==config.login)throw new Error("Sign in to the selected GitHub account.");
    const content=await local();
    if(!active())return;
    if(!config.allowPrivateSources&&privateSources(content))throw new Error("Private repository identities require separate Gist synchronization consent.");
    const remote=await snapshot();
    if(!active())return;
    if(!/^[a-f0-9]{40}$/i.test(remote.revision))throw new Error("Invalid Gist revision.");
    const [localHash,remoteHash]=await Promise.all([hash(content),hash(remote.content)]);
    if(!active())return;
    const decision=syncDecision(localHash,remoteHash,config.baselineHash);
    const checked=now();
    if(decision==="synced")return {baselineHash:localHash,baselineRevision:remote.revision,lastChecked:checked,lastSync:checked,status:"synced",failures:0,error:undefined};
    if(decision!=="upload")return {status:decision,lastChecked:checked,failures:0,error:undefined};
    if(config.status==="review"||config.status==="incoming"||config.status==="conflict")return {status:"review",lastChecked:checked,failures:0,error:undefined};
    const latest=await local();
    if(!active())return;
    const latestHash=await hash(latest);
    if(!active())return;
    if(latestHash!==localHash)return {status:"idle",lastChecked:checked,failures:0,error:undefined};
    writeAttempted=true;
    await upload(content,remote.revision);
    if(!active())return;
    const confirmed=await snapshot();
    if(!active())return;
    const confirmedHash=await hash(confirmed.content);
    if(!active())return;
    if(!/^[a-f0-9]{40}$/i.test(confirmed.revision)||confirmedHash!==localHash)return {status:"conflict",lastChecked:checked,failures:0,error:undefined};
    return {baselineHash:localHash,baselineRevision:confirmed.revision,lastChecked:checked,lastSync:now(),status:"synced",failures:0,error:undefined};
  }catch(cause){
    if(!active())return;
    return {status:writeAttempted?"review":"error",lastChecked:now(),failures:Math.min(10,(config.failures??0)+1),error:(cause instanceof Error?cause.message:String(cause)).slice(0,256)};
  }
}
