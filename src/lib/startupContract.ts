export const startupContractVersion=1;
export type StartupEntry={adapter:string;id:string;name:string;scope:string;kind:string;trigger:string;configured:string;runtime:string;target?:string|null;revision?:string|null;canToggle:boolean;canReview?:boolean;runtimeActions?:string[];limitation?:string|null;trackedSourceId?:string|null;trackedSourceName?:string|null};
export type StartupAdapter={adapter:string;entries:StartupEntry[];complete:boolean;error?:string|null};
export type StartupInventory={contractVersion:number;adapters:StartupAdapter[];cancelled:boolean};
export type StartupFilters={adapter?:string;scope?:string;trigger?:string;configured?:string;runtime?:string;ownership?:"tracked"|"unmatched"|""};
export const startupFilterFields=["adapter","scope","trigger","configured","runtime"] as const;
export type StartupFilterField=typeof startupFilterFields[number];
export function startupFilterOptions(rows:readonly StartupEntry[],field:StartupFilterField):string[]{
 return [...new Set(rows.map(row=>row[field]).filter(Boolean))].sort((a,b)=>a.localeCompare(b));
}
const entryKey=(row:StartupEntry)=>JSON.stringify([row.adapter,row.id]);
export function startupRows(inventory:StartupInventory|null,section:"all"|"application"|"service",query:string,filters:StartupFilters={}):StartupEntry[]{
 if(!inventory||inventory.contractVersion!==startupContractVersion)return [];
 const needle=query.trim().toLocaleLowerCase();
 const counts=new Map<string,number>(),adapters=new Map<string,number>();
 for(const adapter of inventory.adapters){
  adapters.set(adapter.adapter,(adapters.get(adapter.adapter)??0)+1);
  for(const row of adapter.entries)counts.set(entryKey(row),(counts.get(entryKey(row))??0)+1);
 }
 const rows:StartupEntry[]=[];
 for(const adapter of inventory.adapters)for(const row of adapter.entries){
  // Do not select an arbitrary duplicate or use contradictory source identity.
  if(row.adapter!==adapter.adapter||counts.get(entryKey(row))!==1)continue;
  const reviewable=adapter.complete&&!inventory.cancelled&&adapters.get(adapter.adapter)===1;
  rows.push({...row,canToggle:row.canToggle&&reviewable,canReview:row.canReview&&reviewable,runtimeActions:reviewable?(row.runtimeActions??[]).filter(v=>["start","stop","restart"].includes(v)):[]});
 }
 return rows.filter(e=>(section==="all"||(section==="service"?e.kind!=="application":e.kind==="application"))&&
  startupFilterFields.every(field=>!filters[field]||filters[field]===e[field])&&
  (!filters.ownership||(filters.ownership==="tracked"?!!e.trackedSourceId:!e.trackedSourceId))&&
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
 if(matches.length!==1||matches[0].revision!==reviewed.revision||matches[0].configured!==reviewed.configured||matches[0].runtime!==reviewed.runtime||
  inventory.cancelled||matchingAdapters.length!==1||!matchingAdapters[0].complete)throw Error("Startup review is no longer current; scan again.");
 return {...inventory,adapters:inventory.adapters.map(a=>a.adapter===reviewed.adapter?{...a,entries:a.entries.map(row=>row.id===reviewed.id?updated:row)}:a)};
}
export function canToggleStartup(row:StartupEntry):boolean{return row.canToggle&&!!row.revision&&/^[a-f0-9]{64}$/i.test(row.revision)&&["enabled","disabled"].includes(row.configured);}

export function canControlStartupRuntime(row:StartupEntry,action:string):boolean{return row.scope==="user"&&row.kind==="service"&&!!row.revision&&/^[a-f0-9]{64}$/i.test(row.revision)&&["start","stop","restart"].includes(action)&&!!row.runtimeActions?.includes(action);}
