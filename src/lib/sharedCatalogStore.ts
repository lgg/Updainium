import {invoke} from "@tauri-apps/api/core";
import {getSettings,isSettingsFileValid,updateSettings} from "./settings.svelte";
import {catalogLocation,diffCatalog,localSubscriptions,locationKey,nextRefresh,parseCatalog,MAX_SUBSCRIPTIONS,type Location,type Catalog,type Subscription} from "./sharedCatalog.ts";

let active:string|null=null;
export async function fetchCatalog(location:Location,requestId:string):Promise<Catalog>{
  if(active)throw Error("Another catalog refresh is active.");
  active=requestId;
  try{
    const reply=await invoke<{body:string;notModified:boolean}>("fetch_shared_catalog",{location:catalogLocation(location),requestId});
    return parseCatalog(reply.body);
  }finally{if(active===requestId)active=null;}
}
export async function cancelCatalog(requestId:string):Promise<void>{if(active===requestId)await invoke("cancel_shared_catalog",{requestId});}
export async function saveSubscription(location:Location,catalog:Catalog,intervalHours=24){
  const key=locationKey(location);
  await updateSettings(current=>{
    const rows=localSubscriptions(current.plugins.sharedCatalogs);
    const old=rows.find(r=>locationKey(r.location)===key);
    if(!old&&rows.length>=MAX_SUBSCRIPTIONS)throw Error("Subscription limit reached.");
    if(old?.catalog&&old.catalog.id!==catalog.id)throw Error("Catalog identity changed; unsubscribe and review a new subscription.");
    const row:Subscription={location,paused:old?.paused??true,intervalHours:old?.intervalHours??intervalHours,checkedAt:Date.now(),attemptAt:Date.now(),catalog:location.kind==="public"?catalog:undefined};
    return {...current,plugins:{...current.plugins,sharedCatalogs:localSubscriptions([...rows.filter(r=>locationKey(r.location)!==key),row])}};
  });
}
export async function changeSubscription(location:Location,change:{paused:boolean;intervalHours:number}|null){
  const key=locationKey(location);
  await updateSettings(current=>{
    const rows=localSubscriptions(current.plugins.sharedCatalogs);
    if(!rows.some(r=>locationKey(r.location)===key))throw Error("Subscription no longer exists.");
    if(change&&(!Number.isInteger(change.intervalHours)||change.intervalHours<1||change.intervalHours>720))throw Error("Use an interval of 1–720 hours.");
    const next=change?rows.map(r=>locationKey(r.location)===key?{...r,paused:change.paused||r.location.kind==="github",intervalHours:change.intervalHours,attemptAt:Date.now()}:r):rows.filter(r=>locationKey(r.location)!==key);
    return {...current,plugins:{...current.plugins,sharedCatalogs:next}};
  });
}
export async function refreshSubscription(reviewed:Subscription,requestId:string,valid:()=>boolean=()=>true):Promise<Catalog>{
  const key=locationKey(reviewed.location);
  const original=JSON.stringify(reviewed);
  let result:Catalog|undefined,problem:string|undefined;
  try{
    result=await fetchCatalog(reviewed.location,requestId);
    if(reviewed.catalog&&result.id!==reviewed.catalog.id)throw Error("Publisher changed catalog identity; review a new subscription.");
  }catch(error){problem=String(error).slice(0,250);result=undefined;}
  if(!valid())throw Error("Catalog refresh cancelled.");
  const now=Date.now();
  await updateSettings(current=>{
    if(!valid())throw Error("Catalog refresh cancelled.");
    const rows=localSubscriptions(current.plugins.sharedCatalogs);
    const row=rows.find(r=>locationKey(r.location)===key);
    if(!row||JSON.stringify(row)!==original)throw Error("Subscription changed during refresh.");
    const diff=result&&row.catalog?diffCatalog(row.catalog,result):undefined;
    const updated:Subscription={...row,attemptAt:now,error:problem,
      ...(result?{checkedAt:now,catalog:row.location.kind==="public"?result:undefined,changes:diff?.metadata?{added:diff.added.length,removed:diff.removed.length,changed:diff.changed.length}:row.changes}:{}),
    };
    return {...current,plugins:{...current.plugins,sharedCatalogs:localSubscriptions(rows.map(r=>locationKey(r.location)===key?updated:r))}};
  });
  if(!result)throw Error(problem??"Catalog refresh failed.");
  return result;
}
export function startCatalogScheduler(onError:(error:unknown)=>void):()=>void{
  let disposed=false,requestId:string|null=null,timer:ReturnType<typeof setTimeout>|undefined;
  const tick=async()=>{
    if(disposed)return;
    try{
      if(!active&&isSettingsFileValid()){
        const now=Date.now();
        const due=localSubscriptions(getSettings().plugins.sharedCatalogs).filter(r=>nextRefresh(r,now)<=now).sort((a,b)=>nextRefresh(a,now)-nextRefresh(b,now))[0];
        if(due){requestId=crypto.randomUUID();try{await refreshSubscription(due,requestId,()=>!disposed);}catch(error){if(!disposed)onError(error);}finally{requestId=null;}}
      }
    }finally{if(!disposed)timer=setTimeout(()=>void tick(),60000);}
  };
  // No startup network fan-out. Check at most one explicitly enabled feed per minute.
  timer=setTimeout(()=>void tick(),60000);
  return()=>{disposed=true;if(timer)clearTimeout(timer);if(requestId)void cancelCatalog(requestId).catch(()=>{});};
}
