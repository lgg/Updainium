// Device-local observations only. Never convert these rows into executable catalog sources.
export const inventoryAdapters=["windows-registry","macos-bundle","steam","epic"] as const;
export type InventoryAdapter=typeof inventoryAdapters[number];
export const originChoices=["unknown","manual","os","updainium","winget","msstore","scoop","chocolatey","homebrew","macports","apt","dnf","pacman","aur","flatpak","snap","mac-app-store","steam","epic","gog","ea","ubisoft","battle-net","xbox","riot","rockstar","itch","amazon-games","heroic","lutris","minecraft","roblox","wargaming","hoyoplay"] as const;
export type Origin=typeof originChoices[number];
export const authorityChoices=["unknown","manual","vendor","os","manager","store","launcher","updainium"] as const;
export type Authority=typeof authorityChoices[number];
export type InventoryCandidate={adapter:InventoryAdapter;nativeId:string;scope:string;name:string;path?:string;build?:string};
export type LocalEntry=InventoryCandidate&{id:string;observedAt:number;originOverride?:Origin;authorityOverride?:Authority};
export type LocalInventory={version:1;entries:LocalEntry[]};
const MAX_ENTRIES=1000;
const MAX_BYTES=1024*1024;
const text=(value:unknown,max:number):value is string=>typeof value==="string"&&!!value.trim()&&value.length<=max&&!/[\x00-\x1f\x7f]/.test(value);
const record=(v:unknown):v is Record<string,unknown>=>!!v&&typeof v==="object"&&!Array.isArray(v);
const validId=(v:unknown):v is string=>typeof v==="string"&&/^local-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(v);
export const validOrigin=(v:unknown):v is Origin=>originChoices.some(x=>x===v);
export const validAuthority=(v:unknown):v is Authority=>authorityChoices.some(x=>x===v);
export function candidate(value:unknown):InventoryCandidate{
  if(!record(value)||!inventoryAdapters.some(x=>x===value.adapter)||!text(value.nativeId,1024)||!text(value.scope,128)||!text(value.name,1024)||(value.path!==undefined&&!text(value.path,4096))||(value.build!==undefined&&!text(value.build,256)))throw Error("Invalid local inventory observation");
  return {adapter:value.adapter as InventoryAdapter,nativeId:value.nativeId,scope:value.scope,name:value.name,...(typeof value.path==="string"?{path:value.path}:{}),...(typeof value.build==="string"?{build:value.build}:{})};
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
  if(!Number.isSafeInteger(now)||now<=0||now>Date.now()+86400000||items.length>100)throw Error("Invalid inventory import or selection limit");
  const entries=new Map(current.entries.map(row=>[candidateKey(row),row]));
  const incoming=new Set<string>(),ids=new Set(current.entries.map(row=>row.id));
  for(const raw of items){
    const row=candidate(raw),key=candidateKey(row);
    if(incoming.has(key))throw Error("Duplicate observation in selection");
    incoming.add(key);
    const previous=entries.get(key);
    if(previous){entries.set(key,{...row,id:previous.id,observedAt:now,...(previous.originOverride?{originOverride:previous.originOverride}:{}),...(previous.authorityOverride?{authorityOverride:previous.authorityOverride}:{})});continue;}
    const id=makeId();if(!validId(id)||ids.has(id))throw Error("Invalid or conflicting local ID");
    ids.add(id);entries.set(key,{...row,id,observedAt:now});
  }
  return bounded([...entries.values()]);
}
export function detectedOrigin(row:InventoryCandidate):Origin{
  return row.adapter==="steam"||row.adapter==="epic"?row.adapter:"unknown";
}
export const originOf=(row:LocalEntry):Origin=>row.originOverride??detectedOrigin(row);
export const authorityOf=(row:LocalEntry):Authority=>row.authorityOverride??"unknown";
export function classifyEntries(current:LocalInventory,ids:readonly string[],origin:Origin|undefined,authority:Authority|undefined):LocalInventory{
  if((origin!==undefined&&!validOrigin(origin))||(authority!==undefined&&!validAuthority(authority))||ids.length>100)throw Error("Invalid classification");
  const selected=new Set(ids);
  if([...selected].some(id=>!current.entries.some(row=>row.id===id)))throw Error("Inventory selection changed");
  return bounded(current.entries.map(row=>{
    if(!selected.has(row.id))return row;
    const {originOverride:_o,authorityOverride:_a,...base}=row;
    return {...base,...(origin!==undefined?{originOverride:origin}:{}),...(authority!==undefined?{authorityOverride:authority}:{})};
  }));
}
export function forgetEntries(current:LocalInventory,ids:readonly string[]):LocalInventory{
  const selected=new Set(ids);
  if(ids.length>100||[...selected].some(id=>!current.entries.some(row=>row.id===id)))throw Error("Inventory selection changed");
  return bounded(current.entries.filter(row=>!selected.has(row.id)));
}
