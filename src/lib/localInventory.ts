// Device-local observations only. Never convert these rows into executable catalog sources.
import contract from "./inventoryContract.json" with {type:"json"};
export const inventoryContractVersion=contract.version;
export type InventoryAdapter=keyof typeof contract.adapters;
export const inventoryAdapters=Object.keys(contract.adapters) as InventoryAdapter[];
export type Origin=keyof typeof contract.origins;
export const originChoices=Object.keys(contract.origins) as Origin[];
export type Authority=keyof typeof contract.authorities;
export const authorityChoices=Object.keys(contract.authorities) as Authority[];
export const originName=(origin:Origin):string=>contract.origins[origin];
export type InventoryEvidence=keyof typeof contract.evidence;
export const evidenceName=(value:InventoryEvidence):string=>contract.evidence[value];
export const validEvidence=(value:unknown):value is InventoryEvidence=>typeof value==="string"&&Object.hasOwn(contract.evidence,value);
export type InventoryCandidate={adapter:InventoryAdapter;nativeId:string;scope:string;name:string;path?:string;build?:string;evidence?:InventoryEvidence};
export type LocalEntry=InventoryCandidate&{id:string;observedAt:number;originOverride?:Origin;authorityOverride?:Authority};
export type LocalInventory={version:1;entries:LocalEntry[]};
const MAX_ENTRIES=1000;
const MAX_BYTES=1024*1024;
const text=(value:unknown,max:number):value is string=>typeof value==="string"&&!!value.trim()&&value.length<=max&&!/[\x00-\x1f\x7f-\x9f]/.test(value)&&wellFormed(value);
function wellFormed(value:string):boolean{try{encodeURIComponent(value);return true;}catch{return false;}}
const record=(v:unknown):v is Record<string,unknown>=>!!v&&typeof v==="object"&&!Array.isArray(v);
const validId=(v:unknown):v is string=>typeof v==="string"&&/^local-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(v);
export const validOrigin=(v:unknown):v is Origin=>originChoices.some(x=>x===v);
export const validAuthority=(v:unknown):v is Authority=>authorityChoices.some(x=>x===v);
export function candidate(value:unknown):InventoryCandidate{
  if(!record(value)||!inventoryAdapters.some(x=>x===value.adapter)||!text(value.nativeId,1024)||!text(value.scope,128)||!text(value.name,1024)||(value.path!==undefined&&!text(value.path,4096))||(value.build!==undefined&&!text(value.build,256))||(value.evidence!==undefined&&!validEvidence(value.evidence)))throw Error("Invalid local inventory observation");
  return {adapter:value.adapter as InventoryAdapter,nativeId:value.nativeId,scope:value.scope,name:value.name,...(typeof value.path==="string"?{path:value.path}:{}),...(typeof value.build==="string"?{build:value.build}:{}),...(validEvidence(value.evidence)?{evidence:value.evidence}:{})};
}
// Include exact path and native scope, not name; distinct copies stay distinct.
export function candidateKey(row:InventoryCandidate):string{
  return JSON.stringify([row.adapter,row.nativeId,row.scope,row.path??null]);
}
function bounded(entries:LocalEntry[]):LocalInventory{
  const result:LocalInventory={version:1,entries};
  if(entries.length>MAX_ENTRIES||new TextEncoder().encode(JSON.stringify(result)).length>MAX_BYTES)throw Error("Local inventory limit reached");
  return result;
}
export function parseLocalInventory(value:unknown):LocalInventory{
  if(value===undefined||value===null)return {version:1,entries:[]};
  if(!record(value)||value.version!==1||!Array.isArray(value.entries)||value.entries.length>MAX_ENTRIES)throw Error("Invalid local inventory");
  const keys=new Set<string>(),ids=new Set<string>();
  const entries=value.entries.map(raw=>{
    if(!record(raw)||!validId(raw.id)||typeof raw.observedAt!=="number"||!Number.isSafeInteger(raw.observedAt)||raw.observedAt<=0||raw.observedAt>Date.now()+86400000||(raw.originOverride!==undefined&&!validOrigin(raw.originOverride))||(raw.authorityOverride!==undefined&&!validAuthority(raw.authorityOverride)))throw Error("Invalid local inventory entry");
    const row:LocalEntry={...candidate(raw),id:raw.id,observedAt:raw.observedAt,...(validOrigin(raw.originOverride)?{originOverride:raw.originOverride}:{}),...(validAuthority(raw.authorityOverride)?{authorityOverride:raw.authorityOverride}:{})};
    const key=candidateKey(row);
    if(keys.has(key)||ids.has(row.id))throw Error("Ambiguous local inventory identity");
    keys.add(key);ids.add(row.id);return row;
  });
  return bounded(entries);
}
export function importObservations(current:LocalInventory,items:readonly InventoryCandidate[],now:number,makeId:()=>string):LocalInventory{
  if(!Number.isSafeInteger(now)||now<=0||now>Date.now()+86400000||items.length===0||items.length>100)throw Error("Invalid inventory import or selection limit");
  current=parseLocalInventory(current);
  const entries=new Map(current.entries.map(row=>[candidateKey(row),row]));
  const incoming=new Set<string>(),ids=new Set(current.entries.map(row=>row.id));
  for(const raw of items){
    const row=candidate(raw),key=candidateKey(row);
    if(incoming.has(key))throw Error("Duplicate observation in selection");
    incoming.add(key);
    const previous=entries.get(key);
    if(previous){
      // A preview can stay open while a newer scan is imported elsewhere.
      if(now<previous.observedAt)throw Error("Inventory observation is older than the saved observation; scan again.");
      if(now===previous.observedAt){
        if(previous.name!==row.name||previous.build!==row.build||previous.evidence!==row.evidence)throw Error("Conflicting inventory observations have the same timestamp; scan again.");
        continue;
      }
      entries.set(key,{...row,id:previous.id,observedAt:now,...(previous.originOverride?{originOverride:previous.originOverride}:{}),...(previous.authorityOverride?{authorityOverride:previous.authorityOverride}:{})});continue;}
    const id=makeId();if(!validId(id)||ids.has(id))throw Error("Invalid or conflicting local ID");
    ids.add(id);entries.set(key,{...row,id,observedAt:now});
  }
  return bounded([...entries.values()]);
}
export function detectedOrigin(row:InventoryCandidate):Origin{
  const origin=contract.adapters[row.adapter];return validOrigin(origin)?origin:"unknown";
}
export const originOf=(row:LocalEntry):Origin=>row.originOverride??detectedOrigin(row);
export const authorityOf=(row:LocalEntry):Authority=>row.authorityOverride??"unknown";
/** Compare the reviewed evidence and classification, not just a reusable local ID. */
export function sameObservationReview(review:LocalEntry,current:LocalEntry|undefined):boolean{
  return Boolean(current&&current.id===review.id&&current.adapter===review.adapter&&current.nativeId===review.nativeId&&current.scope===review.scope&&current.name===review.name&&current.path===review.path&&current.build===review.build&&current.evidence===review.evidence&&current.observedAt===review.observedAt&&current.originOverride===review.originOverride&&current.authorityOverride===review.authorityOverride);
}
export function reviewedInventoryIds(current:LocalInventory,reviewed:readonly LocalEntry[]):string[]{
  current=parseLocalInventory(current);
  const ids=reviewed.map(row=>row.id);
  if(!ids.length||ids.length>100||new Set(ids).size!==ids.length||
    reviewed.some(row=>!sameObservationReview(row,current.entries.find(entry=>entry.id===row.id))))throw Error("Inventory selection changed; review it again.");
  return ids;
}
export function classifyEntries(current:LocalInventory,ids:readonly string[],origin:Origin|"keep"|undefined,authority:Authority|"keep"|undefined):LocalInventory{
  if((origin!==undefined&&origin!=="keep"&&!validOrigin(origin))||(authority!==undefined&&authority!=="keep"&&!validAuthority(authority)))throw Error("Invalid classification");
  current=parseLocalInventory(current);
  const selected=selectedInventoryIds(current,ids);
  return bounded(current.entries.map(row=>{
    if(!selected.has(row.id))return row;
    const {originOverride:_o,authorityOverride:_a,...base}=row;
    const nextOrigin=origin==="keep"?row.originOverride:origin,nextAuthority=authority==="keep"?row.authorityOverride:authority;
    return {...base,...(nextOrigin!==undefined?{originOverride:nextOrigin}:{}),...(nextAuthority!==undefined?{authorityOverride:nextAuthority}:{})};
  }));
}
function selectedInventoryIds(current:LocalInventory,ids:readonly string[]):Set<string>{
  const selected=new Set(ids);
  const known=new Set(current.entries.map(row=>row.id));
  if(!ids.length||ids.length>100||selected.size!==ids.length||[...selected].some(id=>!known.has(id)))throw Error("Inventory selection changed");
  return selected;
}
export function forgetEntries(current:LocalInventory,ids:readonly string[]):LocalInventory{
  current=parseLocalInventory(current);
  const selected=selectedInventoryIds(current,ids);
  return bounded(current.entries.filter(row=>!selected.has(row.id)));
}
