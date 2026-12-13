import {invoke} from "@tauri-apps/api/core";
import {guiShutdown} from "./guiShutdown.ts";
import {catalogNotificationClaim,handoffNotification,nextNotificationIntent,type NotificationIntent} from "./catalogNotifications.ts";
import {getSettings,isSettingsFileValid,updateSettings} from "./settings.svelte";
import {catalogLocation,diffCatalog,localSubscriptions,locationKey,nextRefresh,parseCatalog,MAX_SUBSCRIPTIONS,type Location,type Catalog,type Subscription,type CatalogCredentialRef} from "./sharedCatalog.ts";

let active:string|null=null,cancelled=false;
const recentDiffs=new Map<string,ReturnType<typeof diffCatalog>>();
function diffKey(location:Location,scope?:string){return JSON.stringify([locationKey(location),scope??"public"]);}
export function forgetCatalogDiff(location:Location){for(const key of recentDiffs.keys()){if(JSON.parse(key)[0]===locationKey(location))recentDiffs.delete(key);}}
function rememberDiff(location:Location,scope:string|undefined,diff:ReturnType<typeof diffCatalog>){const key=diffKey(location,scope);recentDiffs.delete(key);recentDiffs.set(key,diff);while(recentDiffs.size>MAX_SUBSCRIPTIONS)recentDiffs.delete(recentDiffs.keys().next().value!);}
export type CatalogPreview={reviewRequest?:string;baselineRevision?:string;catalog:Catalog;stale:boolean;warning?:string;credentialScope?:string;credentialRef?:CatalogCredentialRef;allowOffline?:boolean;diff?:ReturnType<typeof diffCatalog>;newDiff?:ReturnType<typeof diffCatalog>};
export async function fetchCatalog(location:Location,requestId:string,expectedScope?:string,credentialRef?:CatalogCredentialRef,allowOffline=false,expectedCatalogId?:string):Promise<CatalogPreview>{
  if(active)throw Error("Another catalog refresh is active.");
  const release=guiShutdown.acquire();
  if(!release)throw Error("Application shutdown is pending.");
  active=requestId;cancelled=false;
  try{
    const reply=await invoke<{body:string;notModified:boolean;stale:boolean;warning?:string|null;credentialScope?:string|null;previousBody?:string|null;needsAcceptance?:boolean;reviewRevision?:string|null}>("fetch_shared_catalog",{location:catalogLocation(location),requestId,expectedScope,credentialRef,allowOffline});
    const catalog=parseCatalog(reply.body),scope=reply.credentialScope??undefined;
    if(expectedCatalogId&&catalog.id!==expectedCatalogId)throw Error("Publisher changed catalog identity; review a new subscription.");
    if(cancelled)throw Error("Catalog refresh cancelled.");
    let diff=recentDiffs.get(diffKey(location,scope)),newDiff:ReturnType<typeof diffCatalog>|undefined;
    if(reply.previousBody){const previous=parseCatalog(reply.previousBody);if(previous.id===catalog.id){const change=diffCatalog(previous,catalog);if(change.metadata){diff=change;newDiff=change;}}else{forgetCatalogDiff(location);diff=undefined;}}
    if(reply.needsAcceptance)await invoke("accept_shared_catalog",{requestId});
    if(cancelled)throw Error("Catalog refresh cancelled.");
    if(newDiff)rememberDiff(location,scope,newDiff);
    const reviewRevision=location.kind==="github"&&!reply.stale?reply.reviewRevision??undefined:undefined;
    if(location.kind==="github"&&!reply.stale&&(!reviewRevision||!reply.needsAcceptance||!/^[a-f0-9]{64}$/.test(reviewRevision)))throw Error("Private catalog review unavailable.");
    return {catalog,diff,newDiff,reviewRequest:reviewRevision?requestId:undefined,baselineRevision:reviewRevision,stale:reply.stale===true,warning:reply.warning??undefined,credentialScope:reply.credentialScope??undefined,credentialRef:location.kind==="github"&&credentialRef==="dedicated"?credentialRef:undefined,allowOffline:location.kind==="github"&&allowOffline};
  }catch(e){
    // Retire rejected, malformed or cancelled previews as well as accepted ones.
    // Keep the frontend lease until the native cancellation settles.
    try{await invoke("cancel_shared_catalog",{requestId});}catch(cancelError){console.error("Catalog preview retirement failed",cancelError);}
    if(location.kind==="github"&&/credential|reauthorize|access denied/i.test(String(e)))forgetCatalogDiff(location);
    throw e;
  }finally{if(active===requestId)active=null;release();}
}
export async function cancelCatalog(requestId:string):Promise<void>{if(active===requestId){cancelled=true;await invoke("cancel_shared_catalog",{requestId});}}
export function catalogCommitReview(preview:CatalogPreview|undefined,baseline:boolean){
  if(!preview?.reviewRequest||!preview.baselineRevision||preview.stale)throw Error("Fresh private catalog review required.");
  return {requestId:preview.reviewRequest,baseline};
}
export async function saveSubscription(location:Location,preview:CatalogPreview,intervalHours=24){
  const key=locationKey(location),catalog=preview.catalog;
  if(!Number.isInteger(intervalHours)||intervalHours<1||intervalHours>720)throw Error("Use an interval of 1–720 hours.");
  if(preview.stale||location.kind==="github"&&!preview.credentialScope)throw Error("A fresh authorized preview is required.");
  await updateSettings(current=>{
    const rows=localSubscriptions(current.plugins.sharedCatalogs);
    const old=rows.find(r=>locationKey(r.location)===key);
    if(!old&&rows.length>=MAX_SUBSCRIPTIONS)throw Error("Subscription limit reached.");
    if(old?.catalogId&&old.catalogId!==catalog.id)throw Error("Catalog identity changed; unsubscribe and review a new subscription.");
    const row:Subscription={location,baselineRevision:location.kind==="github"?preview.baselineRevision:undefined,notifyNew:old?.notifyNew,notifiedRevision:old?.credentialScope===preview.credentialScope?old?.notifiedRevision:undefined,notificationIntent:old?.credentialScope===preview.credentialScope?old?.notificationIntent:undefined,credentialRef:preview.credentialRef,allowOffline:preview.allowOffline,catalogId:catalog.id,credentialScope:location.kind==="github"?preview.credentialScope:undefined,paused:old?.credentialScope!==preview.credentialScope?true:old?.paused??true,intervalHours:old?.intervalHours??intervalHours,checkedAt:Date.now(),attemptAt:Date.now(),catalog:location.kind==="public"?catalog:undefined};
    return {...current,plugins:{...current.plugins,sharedCatalogs:localSubscriptions([...rows.filter(r=>locationKey(r.location)!==key),row])}};
  },undefined,false,location.kind==="github"?catalogCommitReview(preview,true):undefined);
}
export async function changeSubscription(location:Location,change:{paused:boolean;intervalHours:number;notifyNew?:boolean}|null){
  const key=locationKey(location);
  await updateSettings(current=>{
    const rows=localSubscriptions(current.plugins.sharedCatalogs);
    if(!rows.some(r=>locationKey(r.location)===key))throw Error("Subscription no longer exists.");
    if(change&&(!Number.isInteger(change.intervalHours)||change.intervalHours<1||change.intervalHours>720))throw Error("Use an interval of 1–720 hours.");
    const next=change?rows.map(r=>locationKey(r.location)===key?{...r,notifyNew:change.notifyNew??r.notifyNew,notificationIntent:change.notifyNew===false?undefined:r.notificationIntent,paused:change.paused||r.location.kind==="github"&&!r.credentialScope,intervalHours:change.intervalHours,attemptAt:Date.now()}:r):rows.filter(r=>locationKey(r.location)!==key);
    return {...current,plugins:{...current.plugins,sharedCatalogs:next}};
  });
}
type NotificationDelivery={allowed:()=>Promise<boolean>};
const refreshingSubscriptions=new Set<string>();
export async function refreshSubscription(reviewed:Subscription,requestId:string,valid:()=>boolean=()=>true,notify?:NotificationDelivery):Promise<CatalogPreview>{
  const key=locationKey(reviewed.location);
  if(refreshingSubscriptions.has(key))throw Error("This subscription is already being refreshed.");
  return guiShutdown.track(async()=>{
    refreshingSubscriptions.add(key);
    try{return await refreshSubscriptionInner(reviewed,requestId,valid,notify);}
    finally{refreshingSubscriptions.delete(key);}
  });
}
async function refreshSubscriptionInner(reviewed:Subscription,requestId:string,valid:()=>boolean,notify?:NotificationDelivery):Promise<CatalogPreview>{
  const key=locationKey(reviewed.location);
  const original=JSON.stringify(reviewed);
  let result:CatalogPreview|undefined,problem:string|undefined;
  try{
    if(reviewed.location.kind==="github"&&!reviewed.credentialScope)throw Error("Preview and reauthorize the private subscription.");
    result=await fetchCatalog(reviewed.location,requestId,reviewed.credentialScope,reviewed.credentialRef,reviewed.allowOffline===true,reviewed.catalogId);
    if(reviewed.catalogId&&result.catalog.id!==reviewed.catalogId)throw Error("Publisher changed catalog identity; review a new subscription.");
    if(result.stale)problem=result.warning??"Showing cached catalog.";
  }catch(error){problem=String(error).slice(0,250);result=undefined;}
  if(!valid())throw Error("Catalog refresh cancelled.");
  const now=Date.now();
  const fresh=result&&!result.stale?result.catalog:undefined;
  const actualDiff=fresh&&reviewed.catalog&&reviewed.catalog.id===fresh.id?diffCatalog(reviewed.catalog,fresh):result?.newDiff;
  const claim=fresh?await catalogNotificationClaim({enabled:reviewed.notifyNew===true,fresh:true,added:actualDiff?.added??[],catalog:fresh,previous:reviewed.notifiedRevision}):undefined;
  await updateSettings(current=>{
    if(!valid())throw Error("Catalog refresh cancelled.");
    const rows=localSubscriptions(current.plugins.sharedCatalogs);
    const row=rows.find(r=>locationKey(r.location)===key);
    if(!row||JSON.stringify(row)!==original)throw Error("Subscription changed during refresh.");
    const fresh=result&&!result.stale?result.catalog:undefined;
    const diff=fresh&&row.catalog?diffCatalog(row.catalog,fresh):fresh?result?.newDiff:undefined;
    if(result&&diff?.metadata){result.diff=diff;rememberDiff(reviewed.location,reviewed.credentialScope,diff);}
    const identityChanged=!!problem&&/Publisher changed catalog identity/.test(problem);
    const authorizationLost=row.location.kind==="github"&&!!problem&&/credential changed|reauthorize|access denied|Configure an authorized GitHub API token/i.test(problem);
    const updated:Subscription={...row,notificationIntent:authorizationLost||identityChanged?undefined:nextNotificationIntent(row.notificationIntent,claim),paused:identityChanged||authorizationLost||row.paused,credentialScope:authorizationLost?undefined:row.credentialScope,baselineRevision:authorizationLost?undefined:fresh&&row.location.kind==="github"?result?.baselineRevision:row.baselineRevision,attemptAt:now,error:problem,
      ...(fresh?{checkedAt:now,catalogId:fresh.id,catalog:row.location.kind==="public"?fresh:undefined,changes:diff?.metadata?{added:diff.added.length,removed:diff.removed.length,changed:diff.changed.length}:row.changes}:{}),
    };
    return {...current,plugins:{...current.plugins,sharedCatalogs:localSubscriptions(rows.map(r=>locationKey(r.location)===key?updated:r))}};
  },undefined,false,fresh&&reviewed.location.kind==="github"?catalogCommitReview(result,true):undefined);
  if(valid()&&notify&&fresh){
    const row=localSubscriptions(getSettings().plugins.sharedCatalogs).find(r=>locationKey(r.location)===key);
    const intent=row?.notificationIntent;
    if(row&&intent?.state==="pending"&&row.notifyNew===true){
      if(!await notify.allowed())throw Error("Catalog notification is pending: system permission is unavailable.");
      const binding=JSON.stringify(row);
      const change=async(expected:NotificationIntent,next:NotificationIntent|undefined,handedOff=false)=>{
        await updateSettings(current=>{
          const rows=localSubscriptions(current.plugins.sharedCatalogs);
          const latest=rows.find(r=>locationKey(r.location)===key);
          if(!latest||!latest.notifyNew||latest.credentialScope!==row.credentialScope||
             JSON.stringify(latest.notificationIntent)!==JSON.stringify(expected)||
             (!handedOff&&JSON.stringify(latest)!==binding)||(!handedOff&&!valid()))throw Error("Catalog notification review changed.");
          const updated={...latest,notificationIntent:next,notifiedRevision:handedOff?expected.revision:latest.notifiedRevision};
          return {...current,plugins:{...current.plugins,sharedCatalogs:localSubscriptions(rows.map(r=>locationKey(r.location)===key?updated:r))}};
        },undefined,false,reviewed.location.kind==="github"?catalogCommitReview(result,false):undefined);
      };
      const dispatch:NotificationIntent={...intent,state:"uncertain"};
      await handoffNotification(async()=>{await change(intent,dispatch);return dispatch;},async(claim)=>{
        if(!valid())throw Error("Catalog notification dispatch requires review.");
        const current=localSubscriptions(getSettings().plugins.sharedCatalogs).find(r=>locationKey(r.location)===key);
        if(!current?.notifyNew||current.credentialScope!==row.credentialScope||JSON.stringify(current.notificationIntent)!==JSON.stringify(claim))throw Error("Catalog notification review changed.");
        await invoke("handoff_catalog_notification",{location:catalogLocation(row.location),revision:claim.revision,count:claim.count,review:row.location.kind==="github"?catalogCommitReview(result,false):undefined});
      },async(claim)=>change(claim,undefined,true));
    }
  }
  if(!result)throw Error(problem??"Catalog refresh failed.");
  return result;
}
export function startCatalogScheduler(onError:(error:unknown)=>void,notify?:NotificationDelivery):()=>void{
  let disposed=false,requestId:string|null=null,timer:ReturnType<typeof setTimeout>|undefined;
  const tick=async()=>{
    if(disposed)return;
    try{
      if(!active&&!guiShutdown.pending()&&isSettingsFileValid()){
        const now=Date.now();
        const due=localSubscriptions(getSettings().plugins.sharedCatalogs).filter(r=>!refreshingSubscriptions.has(locationKey(r.location))&&nextRefresh(r,now)<=now).sort((a,b)=>nextRefresh(a,now)-nextRefresh(b,now))[0];
        if(due){requestId=crypto.randomUUID();try{await refreshSubscription(due,requestId,()=>!disposed,notify);}catch(error){if(!disposed)onError(error);}finally{requestId=null;}}
      }
    }finally{if(!disposed)timer=setTimeout(()=>void tick(),60000);}
  };
  // No startup network fan-out. Check at most one explicitly enabled feed per minute.
  timer=setTimeout(()=>void tick(),60000);
  return()=>{disposed=true;if(timer)clearTimeout(timer);if(requestId)void cancelCatalog(requestId).catch(()=>{});};
}

export async function acknowledgeCatalogNotification(location:Location,revision:string){
 const key=locationKey(location);
 await updateSettings(current=>{
   const rows=localSubscriptions(current.plugins.sharedCatalogs);
   const row=rows.find(r=>locationKey(r.location)===key);
   if(row?.notificationIntent?.state!=="uncertain"||row.notificationIntent.revision!==revision)throw Error("Notification review changed.");
   return {...current,plugins:{...current.plugins,sharedCatalogs:localSubscriptions(rows.map(r=>locationKey(r.location)===key?{...r,notificationIntent:undefined,notifiedRevision:revision}:r))}};
 });
}
