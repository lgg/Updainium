<script lang="ts">
 import {onDestroy} from "svelte";
 import {invoke} from "@tauri-apps/api/core";
 import {open,confirm} from "@tauri-apps/plugin-dialog";
 import type {TrackedSource} from "./catalog";
 import type {ManagedOperation} from "./managedReview";
 import {releaseReviewKey,verifiedImportFormat,validImportLaunch,type ImportPreview} from "./portableAdoption";
 import {t} from "./i18n";
 let {source,platform,disabled,withOperation,onImport}:{source:TrackedSource;platform:string;disabled:boolean;withOperation:ManagedOperation;onImport:(preview:ImportPreview,requestId:string)=>Promise<void>}=$props();
 let original=$state(""),destination=$state(""),launch=$state(""),request=$state<string|null>(null),preview=$state<ImportPreview|null>(null),reviewed=$state(""),error=$state(""),committing=$state(false);
 let disposed=false,cancelled=false;
 const format=$derived(verifiedImportFormat(source,platform));
 function key(){return releaseReviewKey(source,JSON.stringify([original,destination,format,format===".appimage"?"":launch.trim()]));}
 const current=$derived(preview!==null&&reviewed===key());
 const ready=$derived(Boolean(format&&original&&destination&&validImportLaunch(format,format===".appimage"?"":launch.trim())));
 async function choose(target:"original"|"destination"){
  if(disabled||request)return;const before=key();error="";
  try{const path=await open({directory:target==="destination"||format!==".appimage",multiple:false,title:t(target==="original"?"portableImport.chooseOriginal":"portableImport.chooseDestination")});
   if(typeof path==="string"&&!disposed&&!disabled&&before===key()){if(target==="original")original=path;else destination=path;preview=null;}}
  catch(e){if(!disposed)error=String(e);}
 }
 async function cancel(){cancelled=true;const id=request;if(id)await invoke("cancel_portable_adoption",{requestId:id}).catch(e=>{if(!disposed)error=String(e);});}
 onDestroy(()=>{disposed=true;if(!committing)void cancel();});
 async function inspect(){
  if(disabled||request||!ready||!format)return;
  const id=crypto.randomUUID(),binding=key(),args={requestId:id,sourceId:source.id,sourceUrl:source.url,original,destination,executable:format===".appimage"?null:launch.trim()};
  request=id;cancelled=false;preview=null;error="";
  try{const result=await withOperation(()=>{if(disposed||cancelled||binding!==key())throw Error(t("adoption.changed"));return invoke<ImportPreview>("portable_import_preview",args);});
   if(!disposed&&!cancelled&&binding===key()){preview=result;reviewed=binding;}}
  catch(e){if(!disposed)error=String(e);}finally{if(request===id)request=null;}
 }
 async function apply(){
  if(disabled||request||!preview||!current)return;const selected=preview,binding=key(),id=crypto.randomUUID();request=id;cancelled=false;error="";
  try{if(!await confirm(t("portableImport.confirm",{original:selected.originalPath,destination:selected.directory,version:selected.version,owned:selected.ownedCount,extra:selected.extraCount}),{title:t("portableImport.title")}))return;
   if(disposed||cancelled||disabled||binding!==key())return;
   committing=true;await onImport(selected,id);preview=null;
  }catch(e){if(!disposed){error=String(e);preview=null;}}finally{committing=false;if(request===id)request=null;}
 }
</script>
<section class="import-card">
 <strong>{t("portableImport.title")}</strong><p>{t("portableImport.hint")}</p>
 {#if !format}<p>{t("portableImport.needsRelease")}</p>{:else}
 <label>{t("portableImport.original")}<input value={original} readonly/><button type="button" disabled={disabled||!!request} onclick={()=>choose("original")}>{t("portableImport.chooseOriginal")}</button></label>
 <label>{t("portableImport.destination")}<input value={destination} readonly/><button type="button" disabled={disabled||!!request} onclick={()=>choose("destination")}>{t("portableImport.chooseDestination")}</button></label>
 {#if format!==".appimage"}<label>{t("portableImport.launch")}<input bind:value={launch} maxlength="4096" placeholder={platform==="macos"?"Example.app":"bin/example"} disabled={disabled||!!request}/></label>{/if}
 <div class="actions"><button type="button" disabled={disabled||!!request||!ready} onclick={inspect}>{t("adoption.inspect")}</button>{#if request&&!committing}<button type="button" onclick={cancel}>{t("actions.cancel")}</button>{/if}</div>
 {/if}
 {#if request}<p role="status">{t("adoption.working")}</p>{/if}
 {#if preview&&current}<p>{preview.version} · {preview.assetExtension}</p><p>{preview.originalPath} → {preview.directory}</p><p>{t("adoption.count",{owned:preview.ownedCount,extra:preview.extraCount})}</p><details><summary>{t("adoption.owned")}</summary>{#each preview.ownedSample as path}<p>{path}</p>{/each}</details><details><summary>{t("adoption.extra")}</summary>{#each preview.extraSample as path}<p>{path}</p>{/each}</details><button type="button" disabled={disabled||!!request} onclick={apply}>{t("portableImport.apply")}</button>{/if}
 {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>.import-card{padding:12px;border:1px solid var(--border);border-radius:10px;display:grid;gap:8px;overflow-wrap:anywhere}p{margin:0}label{display:grid;gap:4px}.actions{display:flex;gap:6px;flex-wrap:wrap}button,input{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;background:var(--surface);color:var(--text);min-width:0}button:disabled{opacity:.5}</style>
