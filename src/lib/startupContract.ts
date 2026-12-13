import contract from "./startupAdapterContract.json" with {type:"json"};
import {startupIdentityKey} from "./startupIdentity.ts";
export const startupContractVersion=contract.version;
type ScopeTransition={kind:string;trigger:string;fromScope:string;fromConfigured:string;toScope:string;toConfigured:string};
type AdapterCapability={platform:string;toggle:boolean;review:boolean;runtime:boolean;diagnostic:boolean;associationPrefix:string|null;scopeTransitions:readonly ScopeTransition[]};
export function startupCapability(adapter:string):AdapterCapability|undefined{
 return Object.hasOwn(contract.adapters,adapter)?contract.adapters[adapter as keyof typeof contract.adapters]:undefined;
}
export type StartupEntry={adapter:string;id:string;name:string;scope:string;kind:string;trigger:string;configured:string;runtime:string;target?:string|null;revision?:string|null;canToggle:boolean;canReview?:boolean;runtimeActions?:string[];limitation?:string|null;trackedSourceId?:string|null;trackedSourceName?:string|null};
export type StartupAdapter={adapter:string;entries:StartupEntry[];complete:boolean;error?:string|null};
export type StartupInventory={contractVersion:number;adapters:StartupAdapter[];cancelled:boolean};
export type StartupFilters={adapter?:string;scope?:string;trigger?:string;configured?:string;runtime?:string;ownership?:"tracked"|"unmatched"|"";sourceId?:string};
export const startupFilterFields=["adapter","scope","trigger","configured","runtime"] as const;
export type StartupFilterField=typeof startupFilterFields[number];
export function startupFilterOptions(rows:readonly StartupEntry[],field:StartupFilterField):string[]{
 return [...new Set(rows.map(row=>row[field]).filter(Boolean))].sort((a,b)=>a.localeCompare(b));
}
const entryKey=(row:StartupEntry)=>startupIdentityKey(row.adapter,row.id);
const validText=(value:unknown):value is string=>typeof value==="string"&&value.length>0&&value.length<=1024&&!/[\x00-\x1f\x7f-\x9f]/.test(value);
function validEntry(row:StartupEntry):boolean{
 return !!row&&[row.adapter,row.id,row.name,row.scope,row.kind,row.trigger,row.configured,row.runtime].every(validText)&&typeof row.canToggle==="boolean"&&(row.canReview===undefined||typeof row.canReview==="boolean")&&
  (row.runtimeActions===undefined||Array.isArray(row.runtimeActions)&&row.runtimeActions.every(v=>typeof v==="string"))&&
  (row.target==null||typeof row.target==="string")&&(row.trackedSourceId==null||typeof row.trackedSourceId==="string")&&(row.trackedSourceName==null||typeof row.trackedSourceName==="string");
}
const runtimeActionsFor=(row:StartupEntry):string[]=>startupCapability(row.adapter)?.runtime===true&&row.scope==="user"&&row.kind==="service"?
 [...new Set((row.runtimeActions??[]).filter(v=>row.runtime==="active"?v==="stop"||v==="restart":(row.runtime==="inactive"||row.runtime==="failed")&&v==="start"))]:[];
export function startupAdapterComplete(inventory:StartupInventory,adapter:StartupAdapter):boolean{
 return inventory.contractVersion===startupContractVersion&&inventory.cancelled===false&&adapter.complete===true&&!!startupCapability(adapter.adapter)&&inventory.adapters.filter(item=>item.adapter===adapter.adapter).length===1&&adapter.entries.length<=contract.maxRows&&adapter.entries.every(row=>validEntry(row)&&row.adapter===adapter.adapter)&&new Set(adapter.entries.map(entryKey)).size===adapter.entries.length;
}
export function startupSourceFilter(raw:string|null):string{
 return raw&&raw.length<=128&&/^[a-zA-Z0-9][a-zA-Z0-9._-]*$/.test(raw)&&!["constructor","prototype","toString","toLocaleString","valueOf","hasOwnProperty","isPrototypeOf","propertyIsEnumerable"].includes(raw)?raw:"";
}
export function startupSourceUrl(id:string):string{
 const valid=startupSourceFilter(id);
 if(!valid)throw Error("Invalid tracked application identity.");
 return "/startup?source="+encodeURIComponent(valid);
}
export function startupRows(inventory:StartupInventory|null,section:"all"|"application"|"service",query:string,filters:StartupFilters={}):StartupEntry[]{
 if(!inventory||inventory.contractVersion!==startupContractVersion)return [];
 const needle=query.trim().toLocaleLowerCase();
 const counts=new Map<string,number>();
 for(const adapter of inventory.adapters)for(const row of adapter.entries){
  if(!row||typeof row.id!=="string")continue;
  const key=startupIdentityKey(adapter.adapter,row.id);counts.set(key,(counts.get(key)??0)+1);
 }
 const rows:StartupEntry[]=[];
 for(const adapter of inventory.adapters){
  const reviewable=startupAdapterComplete(inventory,adapter);
  const capabilities=startupCapability(adapter.adapter);
  for(const row of adapter.entries.slice(0,contract.maxRows)){
   if(!validEntry(row)||row.adapter!==adapter.adapter||counts.get(entryKey(row))!==1)continue;
   rows.push({...row,canToggle:row.canToggle&&reviewable&&capabilities?.toggle===true,canReview:row.canReview===true&&reviewable&&capabilities?.review===true,runtimeActions:reviewable?runtimeActionsFor(row):[]});
  }
 }
 return rows.filter(e=>(section==="all"||(section==="service"?e.kind!=="application":e.kind==="application"))&&
  startupFilterFields.every(field=>!filters[field]||filters[field]===e[field])&&
  (!filters.ownership||(filters.ownership==="tracked"?!!e.trackedSourceId:!e.trackedSourceId))&&
  (!filters.sourceId||e.trackedSourceId===filters.sourceId)&&
  [e.name,e.id,e.adapter,e.scope,e.configured,e.runtime,e.trigger,e.target??"",e.trackedSourceId??"",e.trackedSourceName??""].some(v=>v.toLocaleLowerCase().includes(needle)));
}
/** Only a scope transition declared in the compiled adapter contract may
 * change the effective scope of an explicitly reviewed toggle. */
export function replaceStartupEntry(inventory:StartupInventory,reviewed:StartupEntry,updated:StartupEntry,toggled=false):StartupInventory{
 const scopeTransition=toggled&&startupCapability(reviewed.adapter)?.scopeTransitions.some(rule=>reviewed.kind===rule.kind&&reviewed.trigger===rule.trigger&&updated.trigger===rule.trigger&&
  reviewed.scope===rule.fromScope&&reviewed.configured===rule.fromConfigured&&updated.scope===rule.toScope&&updated.configured===rule.toConfigured);
 if(!validEntry(updated)||updated.adapter!==reviewed.adapter||updated.id!==reviewed.id||updated.kind!==reviewed.kind||updated.scope!==reviewed.scope&&!scopeTransition||(toggled&&updated.trigger!==reviewed.trigger))throw Error("Startup entry identity changed; scan again.");
 const matchingAdapters=inventory.adapters.filter(a=>a.adapter===reviewed.adapter);
 const matches=matchingAdapters.flatMap(a=>a.entries.filter(row=>row.adapter===reviewed.adapter&&row.id===reviewed.id));
 if(matchingAdapters.length!==1||!startupAdapterComplete(inventory,matchingAdapters[0]))throw Error("Startup adapter evidence is ambiguous; scan again.");
 if(matches.length!==1||matches[0].revision!==reviewed.revision||matches[0].configured!==reviewed.configured||matches[0].runtime!==reviewed.runtime||matches[0].scope!==reviewed.scope||matches[0].kind!==reviewed.kind||matches[0].trigger!==reviewed.trigger||
  inventory.cancelled||matchingAdapters.length!==1||!matchingAdapters[0].complete)throw Error("Startup review is no longer current; scan again.");
 // The adapter response is a new observation, not evidence that an old catalog association still holds.
 return {...inventory,adapters:inventory.adapters.map(a=>a.adapter===reviewed.adapter?{...a,entries:a.entries.map(row=>row.id===reviewed.id?updated:row)}:a)};
}
export function canToggleStartup(row:StartupEntry):boolean{return startupCapability(row.adapter)?.toggle===true&&row.canToggle===true&&!!row.revision&&/^[a-f0-9]{64}$/i.test(row.revision)&&["enabled","disabled"].includes(row.configured);}

export function canControlStartupRuntime(row:StartupEntry,action:string):boolean{return !!row.revision&&/^[a-f0-9]{64}$/i.test(row.revision)&&runtimeActionsFor(row).includes(action);}
