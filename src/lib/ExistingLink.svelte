<script lang="ts">
 import {open,confirm} from "@tauri-apps/plugin-dialog";
 import {onMount,onDestroy} from "svelte";
 import {listen} from "@tauri-apps/api/event";
 import {releaseReviewKey,type PortableDiscovery} from "./portableAdoption";
 import {invoke} from "@tauri-apps/api/core";
 import type {TrackedSource} from "./catalog";
 import {reviewedInstalledVersion,type ExistingInstallation} from "./installationLink";
 import {validVersionIdentity} from "./versionComparison";
 import {t} from "./i18n";
 import {inventoryResponseAllowed} from "./inventoryRequest.ts";
 import type {LocalEntry} from "./localInventory.ts";
 import {eligibleInventoryTarget,verifyObservationPreview,sameObservationReview} from "./inventoryLink.ts";
 let {source,disabled,onLink,platform,observation}:{source:TrackedSource;disabled:boolean;platform?:string;observation?:LocalEntry;onLink:(preview:ExistingInstallation,version:string,review?:LocalEntry)=>Promise<void>}=$props();
 let preview=$state<ExistingInstallation|null>(null),manual=$state(""),busy=$state(false),error=$state("");
 type NativeRow={id:string;name:string;scope:string;source:string;version?:string|null;path?:string|null;canLink:boolean;reason?:string|null};
 type Inventory={rows:NativeRow[];complete:boolean;cancelled:boolean;error?:string|null};
 let inventory=$state<Inventory|null>(null),request=$state<string|null>(null),query=$state(""),page=$state(1);
 const filtered=$derived(inventory?.rows.filter(row=>[row.name,row.id,row.scope,row.source,row.version??""].some(s=>s.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())))??[]);
 let disposed=false,inventoryDiscarded=false;
 let discovered=$state<PortableDiscovery|null>(null),filename=$state(""),depth=$state(2),limit=$state(2500),discoveryRequest=$state<string|null>(null);
 let cancelled=$state(false);
 let progress=$state({visited:0,limit:0,candidates:0});
 onMount(()=>{let stop:(()=>void)|undefined;void listen<{requestId:string;visited:number;limit:number;candidates:number}>("portable-discovery-progress",e=>{if(!disposed&&!cancelled&&e.payload.requestId===discoveryRequest)progress=e.payload;}).then(fn=>{if(disposed)fn();else stop=fn;}).catch(e=>{if(!disposed)error=String(e);});return()=>stop?.();});
 function binding(){return releaseReviewKey(source,"existing-link");}
 let reviewed=$state("");
 let reviewedObservation=$state<LocalEntry|undefined>(undefined);
 const current=$derived(preview!==null&&reviewed===binding()&&(!reviewedObservation||sameObservationReview(reviewedObservation,observation)));
 async function searchPortable(){
  if(disabled||busy||request||discoveryRequest||!filename.trim())return;
  const id=crypto.randomUUID(),key=binding(),name=filename.trim(),maxDepth=depth,maxEntries=limit;
  discoveryRequest=id;cancelled=false;discovered=null;preview=null;error="";progress={visited:0,limit:maxEntries,candidates:0};
  try{const root=await open({directory:true,multiple:false,title:t("adoption.discoveryRoot")});if(typeof root!=="string"||disposed||cancelled||disabled||key!==binding())return;
   const data=await invoke<PortableDiscovery>("portable_discovery",{requestId:id,root,executableName:name,depth:maxDepth,limit:maxEntries});
   if(inventoryResponseAllowed(discoveryRequest,id,cancelled,disposed,data.cancelled)&&key===binding())discovered=data;
  }catch(e){if(!disposed)error=String(e);}finally{if(discoveryRequest===id)discoveryRequest=null;}
 }
 async function cancelDiscovery(){cancelled=true;const id=discoveryRequest;if(!id)return;discovered=null;await invoke("cancel_portable_adoption",{requestId:id}).catch(e=>{if(!disposed&&discoveryRequest===id)error=String(e);});}
 async function inspectCandidate(path:string){
  if(disabled||busy||request||discoveryRequest)return;busy=true;preview=null;reviewedObservation=undefined;manual="";error="";const key=binding();
  try{const data=await invoke<ExistingInstallation>("inspect_existing_installation",{path});if(!disposed&&key===binding()){preview=data;reviewed=key;}}catch(e){if(!disposed)error=String(e);}finally{busy=false;}
 }
 async function cancel(){const id=request;if(!id)return;inventoryDiscarded=true;inventory=null;await invoke("cancel_installed_inventory",{requestId:id}).catch(e=>{if(!disposed&&request===id)error=String(e);});}
 onDestroy(()=>{disposed=true;void cancel();void cancelDiscovery();});
 async function browse(){
  if(disabled||busy||request||discoveryRequest)return;const id=crypto.randomUUID(),key=binding();request=id;inventoryDiscarded=false;inventory=null;preview=null;reviewedObservation=undefined;manual="";error="";page=1;
  try{const data=await invoke<Inventory>("installed_inventory",{requestId:id});if(inventoryResponseAllowed(request,id,inventoryDiscarded,disposed,data.cancelled)&&key===binding())inventory=data;}catch(e){if(!disposed)error=String(e);}finally{if(request===id)request=null;}
 }
 async function reviewObservation(){
  if(!observation||!eligibleInventoryTarget(observation,source,platform)||disabled||busy||request||discoveryRequest)return;
  const saved=observation,key=binding();busy=true;preview=null;reviewedObservation=undefined;manual="";error="";
  try{
    const data=await invoke<ExistingInstallation>("inspect_existing_installation",{path:saved.path!});
    if(!verifyObservationPreview(saved,data,platform))throw Error(t("installationLink.changed"));
    if(!disposed&&key===binding()&&sameObservationReview(saved,observation)){preview=data;reviewed=key;reviewedObservation=saved;}
  }catch(e){if(!disposed)error=String(e);}finally{busy=false;}
 }
 async function selectNative(row:NativeRow){
  if(disabled||busy||request||discoveryRequest||!row.canLink||!row.path)return;busy=true;preview=null;reviewedObservation=undefined;manual="";error="";const key=binding();
  try{const data=await invoke<ExistingInstallation>("inspect_existing_installation",{path:row.path});if(data.identifier!==row.id||data.version!==row.version)throw Error(t("installationLink.changed"));if(!disposed&&key===binding()){preview=data;reviewed=key;}}catch(e){if(!disposed)error=String(e);}finally{busy=false;}
 }
 async function inspect(directory:boolean){
  if(disabled||busy||request||discoveryRequest)return;busy=true;preview=null;reviewedObservation=undefined;manual="";error="";const key=binding();
  try{const path=await open({directory,multiple:false,title:t("installationLink.choose")});if(typeof path==="string"&&!disposed&&!disabled&&key===binding()){const data=await invoke<ExistingInstallation>("inspect_existing_installation",{path});if(!disposed&&key===binding()){preview=data;reviewed=key;}}}
  catch(e){error=String(e);}finally{busy=false;}
 }
 async function link(){
  if(!preview||!current||disabled||busy||request||discoveryRequest||!validVersionIdentity(preview.version??manual.trim()))return;
  const selected={...preview},key=binding(),version=manual,review=reviewedObservation?{...reviewedObservation}:undefined;busy=true;error="";
  const changes=[!source.trackingOnly?t("installationLink.convertTracking"):"",source.installerDirectory?t("installationLink.clearLocation"):"",source.launchArguments?t("installationLink.clearArguments"):"",source.launchEnvironment?t("installationLink.clearEnvironment"):""].filter(Boolean);
  try{if(!await confirm(t("installationLink.confirm",{repo:source.url,version:reviewedInstalledVersion(selected,version),path:selected.path,identifier:selected.identifier??"—",asset:source.assetName||"—"})+(changes.length?"\n\n"+changes.join("\n"):""),{title:t("installationLink.title"),kind:"warning"}))return;if(disposed||disabled||key!==binding()||(!selected.version&&version!==manual)||(review&&!sameObservationReview(review,observation)))return;await onLink(selected,version,review);preview=null;reviewedObservation=undefined;manual="";}
  catch(e){error=String(e);}finally{busy=false;}
 }
</script>
<section class="link-card"><strong>{t("installationLink.title")}</strong><p>{t(source.trackingOnly?"installationLink.active":"installationLink.hint")}</p>
 {#if observation&&eligibleInventoryTarget(observation,source,platform)}<div class="preview"><p>{observation.name} · {observation.build}</p><p>{observation.path}</p><p>{t("localInventory.linkHint")}</p><button type="button" disabled={disabled||busy||!!request||!!discoveryRequest} onclick={reviewObservation}>{t("installationLink.reviewNative")}</button></div>{/if}
 <div class="actions"><button type="button" disabled={disabled||busy||!!request||!!discoveryRequest} onclick={()=>inspect(false)}>{t("installationLink.file")}</button><button type="button" disabled={disabled||busy||!!request||!!discoveryRequest} onclick={()=>inspect(true)}>{t("installationLink.folder")}</button>{#if platform==="windows"||platform==="macos"}<button type="button" disabled={disabled||busy||!!request||!!discoveryRequest} onclick={browse}>{t("installationLink.browse")}</button>{/if}{#if request}<button type="button" onclick={cancel}>{t("actions.cancel")}</button><span role="status">{t("installationLink.scanning")}</span>{/if}</div>
 {#if inventory}<p role="status">{inventory.complete?t("startup.complete"):t("startup.partial")} {inventory.error??""}</p><input aria-label={t("installationLink.filter")} placeholder={t("installationLink.filter")} bind:value={query} oninput={()=>page=1}/><p>{filtered.length} · {page}/{Math.max(1,Math.ceil(filtered.length/50))}</p><div class="actions"><button type="button" disabled={page<=1} onclick={()=>page--}>←</button><button type="button" disabled={page*50>=filtered.length} onclick={()=>page++}>→</button></div>{#each filtered.slice((page-1)*50,page*50) as row}<div class="preview"><p><strong>{row.name}</strong> · {row.version??"—"}</p><p>{row.id} · {row.scope} · {row.source}</p>{#if row.canLink}<button type="button" disabled={disabled||busy||!!request||!!discoveryRequest} onclick={()=>selectNative(row)}>{t("installationLink.reviewNative")}</button>{:else}<p>{row.reason??""}</p>{/if}</div>{/each}{/if}
 {#if platform==="linux"||platform==="macos"}
 <details><summary>{t("adoption.discovery")}</summary><p>{t("installationLink.portableDiscoveryHint")}</p>
 <label>{t("adoption.executableName")}<input bind:value={filename} placeholder={platform==="macos"?"Example.app":"Example.AppImage"} maxlength="255" disabled={!!discoveryRequest||disabled}/></label>
 <div class="actions"><label>{t("adoption.discoveryDepth")}<select bind:value={depth} disabled={!!discoveryRequest||disabled}>{#each [1,2,3,4] as n}<option value={n}>{n}</option>{/each}</select></label><label>{t("adoption.discoveryBudget")}<select bind:value={limit} disabled={!!discoveryRequest||disabled}>{#each [500,2500,5000,10000] as n}<option value={n}>{n}</option>{/each}</select></label></div>
 <button type="button" disabled={disabled||busy||!!request||!!discoveryRequest||!filename.trim()} onclick={searchPortable}>{t("adoption.discoveryRoot")}</button>
 {#if discoveryRequest}<button type="button" onclick={cancelDiscovery}>{t("actions.cancel")}</button><p role="status">{t("installationLink.scanning")} · {progress.visited}/{progress.limit} · {progress.candidates}</p>{/if}
 {#if discovered}<p role="status">{t(discovered.complete?"startup.complete":"startup.partial")} · {t("adoption.discoveryResult",{count:discovered.candidates.length,visited:discovered.visited})}</p>{#if discovered.reason}<p>{discovered.reason}</p>{/if}{#each discovered.candidates as candidate (candidate.executable)}<div class="preview"><p>{candidate.executable}</p><button type="button" disabled={disabled||busy||!!request||!!discoveryRequest} onclick={()=>inspectCandidate(candidate.executable)}>{t("installationLink.reviewNative")}</button></div>{/each}{/if}</details>
 {/if}
 {#if preview&&current}<div class="preview"><p>{preview.path}</p><p>{t("installationLink.repository")}: {source.url}</p><p>{t("installationLink.asset")}: {source.assetName||"—"}</p><p>{t("installationLink.compatibilityNotice")}</p>{#if preview.identifier}<p>{t("installationLink.identifier")}: {preview.identifier}</p>{/if}{#if preview.reason}<p>{preview.reason}</p>{/if}{#if preview.version!=null}<p>{t("installationLink.observedVersion")}: {preview.version}</p>{:else}<label>{t("installationLink.manual")}<input bind:value={manual} maxlength="256" disabled={busy||disabled} /></label>{/if}<button type="button" disabled={busy||disabled||!validVersionIdentity(preview.version??manual.trim())} onclick={link}>{t("installationLink.link")}</button></div>{/if}
 {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>.link-card{padding:12px;border:1px solid var(--border);border-radius:10px;display:grid;gap:8px;overflow-wrap:anywhere}p{margin:0}.actions{display:flex;flex-wrap:wrap;gap:6px}.preview{display:grid;gap:6px}label{display:grid;gap:4px}button,input,select{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;color:var(--text);background:var(--surface)}button:disabled{opacity:.5}</style>
