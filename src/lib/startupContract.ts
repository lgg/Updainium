export const startupContractVersion=1;
export type StartupEntry={adapter:string;id:string;name:string;scope:string;kind:string;trigger:string;configured:string;runtime:string;target?:string|null;revision?:string|null;canToggle:boolean;canReview?:boolean;runtimeActions?:string[];limitation?:string|null;trackedSourceId?:string|null;trackedSourceName?:string|null};
export type StartupAdapter={adapter:string;entries:StartupEntry[];complete:boolean;error?:string|null};
export type StartupInventory={contractVersion:number;adapters:StartupAdapter[];cancelled:boolean};
export type StartupFilters={adapter?:string;scope?:string;trigger?:string;configured?:string;runtime?:string;ownership?:"tracked"|"unmatched"|"";sourceId?:string};
export const startupFilterFields=["adapter","scope","trigger","configured","runtime"] as const;
export type StartupFilterField=typeof startupFilterFields[number];
export function startupFilterOptions(rows:readonly StartupEntry[],field:StartupFilterField):string[]{
 return [...new Set(rows.map(row=>row[field]).filter(Boolean))].sort((a,b)=>a.localeCompare(b));
}
const entryKey=(row:StartupEntry)=>JSON.stringify([row.adapter,row.id]);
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
 const counts=new Map<string,number>(),adapters=new Map<string,number>(),invalidAdapters=new Set<string>();
 for(const adapter of inventory.adapters){
  adapters.set(adapter.adapter,(adapters.get(adapter.adapter)??0)+1);
  for(const row of adapter.entries){
   if(row.adapter!==adapter.adapter)invalidAdapters.add(adapter.adapter);
   const key=entryKey(row);const count=(counts.get(key)??0)+1;counts.set(key,count);
   if(count>1)invalidAdapters.add(adapter.adapter);
  }
 }
 const rows:StartupEntry[]=[];
 for(const adapter of inventory.adapters)for(const row of adapter.entries){
  // Do not select an arbitrary duplicate or use contradictory source identity.
  if(row.adapter!==adapter.adapter||counts.get(entryKey(row))!==1)continue;
  const reviewable=adapter.complete&&!inventory.cancelled&&adapters.get(adapter.adapter)===1&&!invalidAdapters.has(adapter.adapter);
  rows.push({...row,canToggle:row.canToggle&&reviewable,canReview:row.canReview&&reviewable,runtimeActions:reviewable?(row.runtimeActions??[]).filter(v=>["start","stop","restart"].includes(v)):[]});
 }
 return rows.filter(e=>(section==="all"||(section==="service"?e.kind!=="application":e.kind==="application"))&&
  startupFilterFields.every(field=>!filters[field]||filters[field]===e[field])&&
  (!filters.ownership||(filters.ownership==="tracked"?!!e.trackedSourceId:!e.trackedSourceId))&&
  (!filters.sourceId||e.trackedSourceId===filters.sourceId)&&
  [e.name,e.id,e.adapter,e.scope,e.configured,e.runtime,e.trigger,e.target??"",e.trackedSourceId??"",e.trackedSourceName??""].some(v=>v.toLocaleLowerCase().includes(needle)));
}
/** XDG override creation/removal deliberately changes the effective scope.
 * All other responses retain their exact adapter, ID, kind and scope. */
export function replaceStartupEntry(inventory:StartupInventory,reviewed:StartupEntry,updated:StartupEntry,toggled=false):StartupInventory{
 const xdgOverride=toggled&&reviewed.adapter==="xdg"&&reviewed.kind==="application"&&reviewed.trigger==="login"&&updated.trigger==="login"&&
  (reviewed.scope==="system"&&reviewed.configured==="enabled"&&updated.scope==="user"&&updated.configured==="disabled"||
   reviewed.scope==="user"&&reviewed.configured==="disabled"&&updated.scope==="system"&&updated.configured==="enabled");
 if(updated.adapter!==reviewed.adapter||updated.id!==reviewed.id||updated.kind!==reviewed.kind||updated.scope!==reviewed.scope&&!xdgOverride)throw Error("Startup entry identity changed; scan again.");
 const matchingAdapters=inventory.adapters.filter(a=>a.adapter===reviewed.adapter);
 const matches=matchingAdapters.flatMap(a=>a.entries.filter(row=>row.adapter===reviewed.adapter&&row.id===reviewed.id));
 const identities=new Set(matchingAdapters[0]?.entries.map(entryKey));
 if(matchingAdapters.some(a=>a.entries.some(row=>row.adapter!==a.adapter))||identities.size!==matchingAdapters[0]?.entries.length)throw Error("Startup adapter evidence is ambiguous; scan again.");
 if(matches.length!==1||matches[0].revision!==reviewed.revision||matches[0].configured!==reviewed.configured||matches[0].runtime!==reviewed.runtime||matches[0].scope!==reviewed.scope||matches[0].kind!==reviewed.kind||matches[0].trigger!==reviewed.trigger||
  inventory.cancelled||matchingAdapters.length!==1||!matchingAdapters[0].complete)throw Error("Startup review is no longer current; scan again.");
 // The adapter response is a new observation, not evidence that an old catalog association still holds.
 return {...inventory,adapters:inventory.adapters.map(a=>a.adapter===reviewed.adapter?{...a,entries:a.entries.map(row=>row.id===reviewed.id?updated:row)}:a)};
}
export function canToggleStartup(row:StartupEntry):boolean{return row.canToggle&&!!row.revision&&/^[a-f0-9]{64}$/i.test(row.revision)&&["enabled","disabled"].includes(row.configured);}

export function canControlStartupRuntime(row:StartupEntry,action:string):boolean{return row.scope==="user"&&row.kind==="service"&&!!row.revision&&/^[a-f0-9]{64}$/i.test(row.revision)&&["start","stop","restart"].includes(action)&&!!row.runtimeActions?.includes(action);}
