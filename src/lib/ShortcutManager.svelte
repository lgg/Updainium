<script lang="ts">
 import {onDestroy} from "svelte";
 import {invoke} from "@tauri-apps/api/core";
 import {confirm} from "@tauri-apps/plugin-dialog";
 import type {TrackedSource} from "./catalog";
 import {t} from "./i18n";
 import {managedReviewKey,managedReviewActive,type ManagedOperation} from "./managedReview";
 type Location={id:string;label:string};
 type Status={path:string;state:"absent"|"missing"|"owned"|"conflict";revision?:string|null;reason?:string|null;canCreate:boolean;canRefresh:boolean;canRemove:boolean;creationBlockedReason?:string|null};
 let {source,disabled,withOperation}:{source:TrackedSource;disabled:boolean;withOperation:ManagedOperation}=$props();
 let locations=$state<Location[]>([]),location=$state(""),status=$state<Status|null>(null),busy=$state(false),error=$state(""),loaded=$state(false);
 let disposed=false;
 onDestroy(()=>{disposed=true;});
 function binding(){return managedReviewKey(source,location);}
 const active=(key:string)=>managedReviewActive(key,binding(),disposed);
 type DataReview={revision:string|null;files:{path:string;bytes:number;sha256:string;text:string}[]};
 let reviewedData=$state<DataReview|null>(null),reviewKey=$state(""),reviewAccepted=$state(false);
 function clearReview(){reviewedData=null;reviewKey="";reviewAccepted=false;}
 let inspected=$state("");
 const current=$derived(status!==null&&inspected===binding());
 const currentReview=$derived(reviewKey===binding()?reviewedData:null);
 async function inspect(){
  if(disabled||busy)return;busy=true;status=null;error="";clearReview();
  try{await withOperation(async()=>{if(disposed)return;if(!loaded){const found=await invoke<Location[]>("shortcut_locations");if(disposed)return;locations=found;loaded=true;location=locations[0]?.id??"";}if(location){const key=binding();const result=await invoke<Status>("shortcut_status",{sourceId:source.id,sourceUrl:source.url,location});if(active(key)){status=result;inspected=key;}}});}catch(e){if(!disposed)error=String(e);}finally{busy=false;}
 }
 async function mutate(operation:string){
  if(disabled||busy||!status||!current)return;
  if(operation==="create"&&!status.canCreate||operation==="refresh"&&!status.canRefresh||operation==="remove"&&!status.canRemove)return;
  const before=status,selected=location,key=binding();busy=true;error="";
  try{
   let revision:string|null=null;
   if(selected==="startup"&&operation!=="remove"){
    if(!currentReview){
     const result=await withOperation(()=>invoke<DataReview|null>("shortcut_startup_review",{sourceId:source.id,sourceUrl:source.url}));
     if(!active(key))return;
     if(result?.files.length){
      reviewedData=result;reviewKey=key;reviewAccepted=false;return;
     }
    }else{
     if(!reviewAccepted)return;
     revision=currentReview.revision;
    }
   }
   if(!await confirm(t(selected==="startup"?(revision?"shortcuts.startupDataConfirm":"shortcuts.startupConfirm"):"shortcuts.confirm",{operation,path:before.path}),{title:t("shortcuts.title")}))return;
   if(!active(key)||disabled){status=null;clearReview();return;}
   const result=await withOperation(()=>{if(!active(key))throw Error(t("relocation.changed"));return invoke<Status>("shortcut_apply",{sourceId:source.id,sourceUrl:source.url,location:selected,operation,expectedRevision:before.revision??null,startupDataRevision:revision});});
   if(active(key)){status=result;inspected=key;clearReview();}
  }catch(e){if(!disposed)error=String(e);status=null;clearReview();}finally{busy=false;}
 }
</script>
<section class="shortcut-card"><strong>{t("shortcuts.title")}</strong><p>{t("shortcuts.hint")}</p>
 <div class="actions">{#if loaded&&locations.length}<select bind:value={location} disabled={busy||disabled} aria-label={t("shortcuts.location")} onchange={()=>{status=null;clearReview();}}>{#each locations as item}<option value={item.id}>{item.label}</option>{/each}</select>{/if}<button type="button" disabled={busy||disabled} onclick={inspect}>{t("shortcuts.inspect")}</button></div>
 {#if loaded&&!locations.length}<p>{t("shortcuts.unavailable")}</p>{/if}
 {#if location==="startup"}<p>{t("shortcuts.startupHint")}</p>{/if}
 {#if currentReview&&currentReview.files.length}
  <section class="data-review" aria-label={t("shortcuts.startupDataTitle")}>
   <strong>{t("shortcuts.startupDataTitle")}</strong><p>{t("shortcuts.startupDataHint")}</p>
   {#each currentReview.files as file (file.path)}
    <details><summary>{file.path} · {file.bytes} B</summary><code>{file.sha256}</code><textarea readonly rows="6" aria-label={file.path} value={file.text}></textarea></details>
   {/each}
   <label><input type="checkbox" bind:checked={reviewAccepted} disabled={busy||disabled}/> {t("shortcuts.startupDataAccept")}</label>
   <button type="button" disabled={busy||disabled} onclick={clearReview}>{t("actions.cancel")}</button>
  </section>
 {/if}
 {#if status&&current}<p>{status.path}</p><p>{t("shortcuts.state."+status.state)} {status.reason??""}</p>{#if status.creationBlockedReason}<p role="status">{status.creationBlockedReason}</p>{/if}<div class="actions">{#if status.canCreate}<button type="button" disabled={busy||disabled||!!currentReview&&!reviewAccepted} onclick={()=>mutate("create")}>{t("shortcuts.create")}</button>{/if}{#if status.canRefresh}<button type="button" disabled={busy||disabled||!!currentReview&&!reviewAccepted} onclick={()=>mutate("refresh")}>{t("shortcuts.refresh")}</button>{/if}{#if status.canRemove}<button type="button" disabled={busy||disabled} onclick={()=>mutate("remove")}>{t("shortcuts.remove")}</button>{/if}</div>{/if}
 {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>.shortcut-card{padding:12px;border:1px solid var(--border);border-radius:10px;display:grid;gap:8px;overflow-wrap:anywhere}p{margin:0}.actions{display:flex;flex-wrap:wrap;gap:6px}button,select{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;color:var(--text);background:var(--surface)}button:disabled{opacity:.5}.data-review{display:grid;gap:8px;min-width:0;border:1px solid var(--border);padding:10px;border-radius:8px}.data-review details{min-width:0}.data-review textarea{box-sizing:border-box;width:100%;min-width:0;white-space:pre-wrap;overflow-wrap:anywhere;max-height:200px;overflow:auto;resize:vertical;background:var(--surface-muted);color:var(--text);border:1px solid var(--border);padding:8px;border-radius:6px}.data-review code{overflow-wrap:anywhere;user-select:all}.data-review label{display:flex;align-items:flex-start;gap:6px}</style>
