import {invoke} from "@tauri-apps/api/core";
import {getSettings,isSettingsFileValid,updateSettings} from "./settings.svelte";
import {catalogLocation,diffCatalog,localSubscriptions,locationKey,nextRefresh,parseCatalog,MAX_SUBSCRIPTIONS,type Location,type Catalog,type Subscription,type CatalogCredentialRef} from "./sharedCatalog.ts";

let active:string|null=null;
export type CatalogPreview={catalog:Catalog;stale:boolean;warning?:string;credentialScope?:string;credentialRef?:CatalogCredentialRef;allowOffline?:boolean};
export async function fetchCatalog(location:Location,requestId:string,expectedScope?:string,credentialRef?:CatalogCredentialRef,allowOffline=false):Promise<CatalogPreview>{
  if(active)throw Error("Another catalog refresh is active.");
  active=requestId;
  try{
    const reply=await invoke<{body:string;notModified:boolean;stale:boolean;warning?:string|null;credentialScope?:string|null}>("fetch_shared_catalog",{location:catalogLocation(location),requestId,expectedScope,credentialRef,allowOffline});
    return {catalog:parseCatalog(reply.body),stale:reply.stale===true,warning:reply.warning??undefined,credentialScope:reply.credentialScope??undefined,credentialRef:location.kind==="github"?credentialRef:undefined,allowOffline:location.kind==="github"&&allowOffline};
  }finally{if(active===requestId)active=null;}
}
export async function cancelCatalog(requestId:string):Promise<void>{if(active===requestId)await invoke("cancel_shared_catalog",{requestId});}
export async function saveSubscription(location:Location,preview:CatalogPreview,intervalHours=24){
  const key=locationKey(location),catalog=preview.catalog;
  if(preview.stale||location.kind==="github"&&!preview.credentialScope)throw Error("A fresh authorized preview is required.");
  await updateSettings(current=>{
    const rows=localSubscriptions(current.plugins.sharedCatalogs);
    const old=rows.find(r=>locationKey(r.location)===key);
    if(!old&&rows.length>=MAX_SUBSCRIPTIONS)throw Error("Subscription limit reached.");
    if(old?.catalogId&&old.catalogId!==catalog.id)throw Error("Catalog identity changed; unsubscribe and review a new subscription.");
    const row:Subscription={location,credentialRef:preview.credentialRef,allowOffline:preview.allowOffline,catalogId:catalog.id,credentialScope:location.kind==="github"?preview.credentialScope:undefined,paused:old?.credentialScope!==preview.credentialScope?true:old?.paused??true,intervalHours:old?.intervalHours??intervalHours,checkedAt:Date.now(),attemptAt:Date.now(),catalog:location.kind==="public"?catalog:undefined};
    return {...current,plugins:{...current.plugins,sharedCatalogs:localSubscriptions([...rows.filter(r=>locationKey(r.location)!==key),row])}};
  });
}
export async function changeSubscription(location:Location,change:{paused:boolean;intervalHours:number}|null){
  const key=locationKey(location);
  await updateSettings(current=>{
    const rows=localSubscriptions(current.plugins.sharedCatalogs);
    if(!rows.some(r=>locationKey(r.location)===key))throw Error("Subscription no longer exists.");
    if(change&&(!Number.isInteger(change.intervalHours)||change.intervalHours<1||change.intervalHours>720))throw Error("Use an interval of 1–720 hours.");
    const next=change?rows.map(r=>locationKey(r.location)===key?{...r,paused:change.paused||r.location.kind==="github"&&!r.credentialScope,intervalHours:change.intervalHours,attemptAt:Date.now()}:r):rows.filter(r=>locationKey(r.location)!==key);
    return {...current,plugins:{...current.plugins,sharedCatalogs:next}};
  });
}
export async function refreshSubscription(reviewed:Subscription,requestId:string,valid:()=>boolean=()=>true):Promise<CatalogPreview>{
  const key=locationKey(reviewed.location);
  const original=JSON.stringify(reviewed);
  let result:CatalogPreview|undefined,problem:string|undefined;
  try{
    if(reviewed.location.kind==="github"&&!reviewed.credentialScope)throw Error("Preview and reauthorize the private subscription.");
    result=await fetchCatalog(reviewed.location,requestId,reviewed.credentialScope,reviewed.credentialRef,reviewed.allowOffline===true);
    if(reviewed.catalogId&&result.catalog.id!==reviewed.catalogId)throw Error("Publisher changed catalog identity; review a new subscription.");
    if(result.stale)problem=result.warning??"Showing cached catalog.";
  }catch(error){problem=String(error).slice(0,250);result=undefined;}
  if(!valid())throw Error("Catalog refresh cancelled.");
  const now=Date.now();
  await updateSettings(current=>{
    if(!valid())throw Error("Catalog refresh cancelled.");
    const rows=localSubscriptions(current.plugins.sharedCatalogs);
    const row=rows.find(r=>locationKey(r.location)===key);
    if(!row||JSON.stringify(row)!==original)throw Error("Subscription changed during refresh.");
    const fresh=result&&!result.stale?result.catalog:undefined;
    const diff=fresh&&row.catalog?diffCatalog(row.catalog,fresh):undefined;
    const authorizationLost=row.location.kind==="github"&&!!problem&&/credential changed|reauthorize|access denied|Configure an authorized GitHub API token/i.test(problem);
    const updated:Subscription={...row,paused:authorizationLost||row.paused,credentialScope:authorizationLost?undefined:row.credentialScope,attemptAt:now,error:problem,
      ...(fresh?{checkedAt:now,catalogId:fresh.id,catalog:row.location.kind==="public"?fresh:undefined,changes:diff?.metadata?{added:diff.added.length,removed:diff.removed.length,changed:diff.changed.length}:row.changes}:{}),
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
