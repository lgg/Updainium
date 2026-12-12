<script lang="ts">
 import {onMount,onDestroy} from "svelte";
 import {listen} from "@tauri-apps/api/event";
 import {invoke} from "@tauri-apps/api/core";
 import {open,confirm} from "@tauri-apps/plugin-dialog";
 import type {TrackedSource} from "./catalog";
 import {releaseReviewKey,verifiedImportFormat,type AdoptionPreview,type PortableDiscovery} from "./portableAdoption";
 import type {ManagedOperation} from "./managedReview";
 import {t} from "./i18n";
 import {inventoryResponseAllowed} from "./inventoryRequest.ts";
 let {source,disabled,withOperation,onAdopt}:{source:TrackedSource;disabled:boolean;withOperation:ManagedOperation;onAdopt:(preview:AdoptionPreview,executable:string,requestId:string)=>Promise<void>}=$props();
 let preview=$state<AdoptionPreview|null>(null),executable=$state(""),request=$state<string|null>(null),error=$state("");
 let discovery=$state<PortableDiscovery|null>(null),filename=$state(""),depth=$state(2),limit=$state(2500),progress=$state({visited:0,limit:0,candidates:0});
 let disposed=false,cancelled=false;
 let committing=$state(false);
 let reviewed=$state("");
 function binding(){return releaseReviewKey(source,"windows-adoption");}
 const current=$derived(preview!==null&&reviewed===binding());
 onMount(()=>{let stop:(()=>void)|undefined;void listen<{requestId:string;visited:number;limit:number;candidates:number}>("portable-discovery-progress",e=>{if(!disposed&&!cancelled&&e.payload.requestId===request)progress=e.payload;}).then(fn=>{if(disposed)fn();else stop=fn;}).catch(e=>{if(!disposed)error=String(e);});return()=>stop?.();});
 const format=$derived(verifiedImportFormat(source,"windows"));
 const ready=$derived(format===".zip"||format===".exe");
 async function cancel(){cancelled=true;const id=request;if(!id)return;discovery=null;await invoke("cancel_portable_adoption",{requestId:id}).catch(e=>{if(!disposed&&request===id)error=String(e);});}
 onDestroy(()=>{disposed=true;if(!committing)void cancel();});
 async function discover(){
  if(disabled||request||!ready||!filename.trim())return;const id=crypto.randomUUID(),key=binding(),name=filename.trim(),maxDepth=depth,maxEntries=limit;request=id;cancelled=false;discovery=null;preview=null;error="";progress={visited:0,limit,candidates:0};
  try{const root=await open({directory:true,multiple:false,title:t("adoption.discoveryRoot")});if(typeof root!=="string"||disposed||cancelled||disabled||key!==binding())return;const result=await invoke<PortableDiscovery>("portable_discovery",{requestId:id,root,executableName:name,depth:maxDepth,limit:maxEntries});if(inventoryResponseAllowed(request,id,cancelled,disposed,result.cancelled)&&key===binding())discovery=result;}
  catch(e){if(!disposed)error=String(e);}finally{if(request===id)request=null;}
 }
 async function inspect(candidate?:string){
  if(disabled||request||!ready)return;const id=crypto.randomUUID(),key=binding();request=id;cancelled=false;preview=null;error="";
  try{const dir=candidate??await open({directory:true,multiple:false,title:t("adoption.choose")});if(typeof dir!=="string"||disposed||cancelled||disabled||key!==binding())return;const args={requestId:id,sourceId:source.id,sourceUrl:source.url,directory:dir};const result=await withOperation(()=>{if(disposed||cancelled||key!==binding())throw Error(t("adoption.changed"));return invoke<AdoptionPreview>("portable_adoption_preview",args);});if(!disposed&&!cancelled&&key===binding()){preview=result;reviewed=key;executable=result.executables.length===1?result.executables[0]:"";}}
  catch(e){if(!disposed)error=String(e);}finally{if(request===id)request=null;}
 }
 async function adopt(){
  if(!preview||!current||!preview.executables.includes(executable)||disabled||request)return;const selected=preview,key=binding(),selectedExe=executable;const id=crypto.randomUUID();request=id;cancelled=false;error="";
  try{if(!await confirm(t("adoption.confirm",{version:selected.version,directory:selected.directory,owned:selected.ownedCount,extra:selected.extraCount}),{title:t("adoption.title")}))return;if(disposed||cancelled||disabled||key!==binding()||selectedExe!==executable)return;committing=true;await onAdopt(selected,selectedExe,id);preview=null;}
  catch(e){if(!disposed){error=String(e);preview=null;}}finally{committing=false;if(request===id)request=null;}
 }
</script>
<section class="adoption"><strong>{t("adoption.title")}</strong><p>{t(format===".exe"?"adoption.exeHint":"adoption.hint")}</p>
 <div class="actions"><button type="button" disabled={disabled||!!request||!ready} onclick={()=>inspect()}>{t("adoption.inspect")}</button>{#if request}{#if !committing}<button type="button" onclick={cancel}>{t("actions.cancel")}</button>{/if}<span role="status">{t("adoption.working")}</span>{/if}</div>
 <details><summary>{t("adoption.discovery")}</summary><p>{t("adoption.discoveryHint")}</p>
  <label>{t("adoption.executableName")}<input type="text" bind:value={filename} placeholder="Example.exe" maxlength="255" disabled={!!request||disabled}/></label>
  <label>{t("adoption.discoveryDepth")}<select bind:value={depth} disabled={!!request||disabled}>{#each [1,2,3,4] as n}<option value={n}>{n}</option>{/each}</select></label>
  <label>{t("adoption.discoveryBudget")}<select bind:value={limit} disabled={!!request||disabled}>{#each [500,2500,5000,10000] as n}<option value={n}>{n}</option>{/each}</select></label>
  <button type="button" disabled={disabled||!!request||!ready||!filename.trim()} onclick={discover}>{t("adoption.discoveryRoot")}</button>
  {#if request&&progress.visited>0}<p role="status">{progress.visited}/{progress.limit} · {progress.candidates}</p>{/if}
  {#if discovery}<p role="status">{discovery.complete?t("startup.complete"):t("startup.partial")} · {t("adoption.discoveryResult",{count:discovery.candidates.length,visited:discovery.visited})}</p>{#if discovery.reason}<p>{discovery.reason}</p>{/if}{#each discovery.candidates as candidate (candidate.executable)}<p>{candidate.executable}</p><button type="button" disabled={disabled||!!request||!ready} onclick={()=>inspect(candidate.directory)}>{t("adoption.inspect")}</button>{/each}{/if}
 </details>
 {#if !ready}<p>{t("adoption.needsZip")}</p>{/if}
 {#if preview&&current}<p>{preview.directory} · {preview.version}</p><p>{t("adoption.count",{owned:preview.ownedCount,extra:preview.extraCount})}</p><details><summary>{t("adoption.owned")}</summary>{#each preview.ownedSample as path}<p>{path}</p>{/each}</details><details><summary>{t("adoption.extra")}</summary>{#each preview.extraSample as path}<p>{path}</p>{/each}</details><label>{t("portable.executable")}<select bind:value={executable} disabled={!!request}><option value="">{t("adoption.select")}</option>{#each preview.executables as file}<option value={file}>{file}</option>{/each}</select></label><button type="button" disabled={disabled||!!request||!executable} onclick={adopt}>{t("adoption.apply")}</button>{/if}
 {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>.adoption{padding:12px;border:1px solid var(--border);border-radius:10px;display:grid;gap:8px;overflow-wrap:anywhere}p{margin:0}.actions{display:flex;flex-wrap:wrap;gap:6px}label{display:grid;gap:4px}button,select{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;color:var(--text);background:var(--surface)}button:disabled{opacity:.5}</style>
