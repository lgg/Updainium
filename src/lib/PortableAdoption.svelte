<script lang="ts">
 import {onMount,onDestroy} from "svelte";
 import {listen} from "@tauri-apps/api/event";
 import {invoke} from "@tauri-apps/api/core";
 import {open,confirm} from "@tauri-apps/plugin-dialog";
 import type {TrackedSource} from "./catalog";
 import type {AdoptionPreview,PortableDiscovery} from "./portableAdoption";
 import {t} from "./i18n";
 let {source,disabled,beforePreview,onAdopt}:{source:TrackedSource;disabled:boolean;beforePreview:()=>Promise<void>;onAdopt:(preview:AdoptionPreview,executable:string,requestId:string)=>Promise<void>}=$props();
 let preview=$state<AdoptionPreview|null>(null),executable=$state(""),request=$state<string|null>(null),error=$state("");
 let discovery=$state<PortableDiscovery|null>(null),filename=$state(""),depth=$state(2),limit=$state(2500),progress=$state({visited:0,limit:0,candidates:0});
 let disposed=false;
 onMount(()=>{let stop:(()=>void)|undefined;void listen<{requestId:string;visited:number;limit:number;candidates:number}>("portable-discovery-progress",e=>{if(e.payload.requestId===request)progress=e.payload;}).then(fn=>{if(disposed)fn();else stop=fn;}).catch(()=>{});return()=>stop?.();});
 const ready=$derived(Boolean(source.downloadPath&&source.hashVerified&&source.sha256&&/\.zip$/i.test(source.assetName)&&source.releaseCheckSucceeded));
 async function cancel(){if(request)await invoke("cancel_portable_adoption",{requestId:request}).catch(e=>{if(!disposed)error=String(e);});}
 onDestroy(()=>{disposed=true;void cancel();});
 async function discover(){
  if(disabled||request||!ready||!filename.trim())return;const id=crypto.randomUUID();request=id;discovery=null;preview=null;error="";progress={visited:0,limit,candidates:0};
  try{const root=await open({directory:true,multiple:false,title:t("adoption.discoveryRoot")});if(typeof root!=="string"||disposed)return;const result=await invoke<PortableDiscovery>("portable_discovery",{requestId:id,root,executableName:filename.trim(),depth,limit});if(!disposed&&request===id)discovery=result;}
  catch(e){if(!disposed)error=String(e);}finally{if(request===id)request=null;}
 }
 async function inspect(candidate?:string){
  if(disabled||request||!ready)return;const id=crypto.randomUUID();request=id;preview=null;error="";
  try{const dir=candidate??await open({directory:true,multiple:false,title:t("adoption.choose")});if(typeof dir!=="string"||disposed)return;await beforePreview();if(disposed)return;const result=await invoke<AdoptionPreview>("portable_adoption_preview",{requestId:id,sourceId:source.id,sourceUrl:source.url,directory:dir});if(!disposed){preview=result;executable=result.executables.length===1?result.executables[0]:"";}}
  catch(e){if(!disposed)error=String(e);}finally{if(request===id)request=null;}
 }
 async function adopt(){
  if(!preview||!executable||disabled||request)return;const selected=preview;const id=crypto.randomUUID();request=id;error="";
  try{if(!await confirm(t("adoption.confirm",{version:selected.version,directory:selected.directory,owned:selected.ownedCount,extra:selected.extraCount}),{title:t("adoption.title")}))return;if(disposed)return;await onAdopt(selected,executable,id);preview=null;}
  catch(e){if(!disposed){error=String(e);preview=null;}}finally{if(request===id)request=null;}
 }
</script>
<section class="adoption"><strong>{t("adoption.title")}</strong><p>{t("adoption.hint")}</p>
 <div class="actions"><button type="button" disabled={disabled||!!request||!ready} onclick={()=>inspect()}>{t("adoption.inspect")}</button>{#if request}<button type="button" onclick={cancel}>{t("actions.cancel")}</button><span role="status">{t("adoption.working")}</span>{/if}</div>
 <details><summary>{t("adoption.discovery")}</summary><p>{t("adoption.discoveryHint")}</p>
  <label>{t("adoption.executableName")}<input type="text" bind:value={filename} placeholder="Example.exe" maxlength="255" disabled={!!request||disabled}/></label>
  <label>{t("adoption.discoveryDepth")}<select bind:value={depth} disabled={!!request||disabled}>{#each [1,2,3,4] as n}<option value={n}>{n}</option>{/each}</select></label>
  <label>{t("adoption.discoveryBudget")}<select bind:value={limit} disabled={!!request||disabled}>{#each [500,2500,5000,10000] as n}<option value={n}>{n}</option>{/each}</select></label>
  <button type="button" disabled={disabled||!!request||!ready||!filename.trim()} onclick={discover}>{t("adoption.discoveryRoot")}</button>
  {#if request&&progress.visited>0}<p role="status">{progress.visited}/{progress.limit} · {progress.candidates}</p>{/if}
  {#if discovery}<p role="status">{discovery.complete?t("startup.complete"):t("startup.partial")} · {t("adoption.discoveryResult",{count:discovery.candidates.length,visited:discovery.visited})}</p>{#if discovery.reason}<p>{discovery.reason}</p>{/if}{#each discovery.candidates as candidate (candidate.executable)}<p>{candidate.executable}</p><button type="button" disabled={disabled||!!request||!ready} onclick={()=>inspect(candidate.directory)}>{t("adoption.inspect")}</button>{/each}{/if}
 </details>
 {#if !ready}<p>{t("adoption.needsZip")}</p>{/if}
 {#if preview}<p>{preview.directory} · {preview.version}</p><p>{t("adoption.count",{owned:preview.ownedCount,extra:preview.extraCount})}</p><details><summary>{t("adoption.owned")}</summary>{#each preview.ownedSample as path}<p>{path}</p>{/each}</details><details><summary>{t("adoption.extra")}</summary>{#each preview.extraSample as path}<p>{path}</p>{/each}</details><label>{t("portable.executable")}<select bind:value={executable} disabled={!!request}><option value="">{t("adoption.select")}</option>{#each preview.executables as file}<option value={file}>{file}</option>{/each}</select></label><button type="button" disabled={disabled||!!request||!executable} onclick={adopt}>{t("adoption.apply")}</button>{/if}
 {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>.adoption{padding:12px;border:1px solid var(--border);border-radius:10px;display:grid;gap:8px;overflow-wrap:anywhere}p{margin:0}.actions{display:flex;flex-wrap:wrap;gap:6px}label{display:grid;gap:4px}button,select{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;color:var(--text);background:var(--surface)}button:disabled{opacity:.5}</style>
