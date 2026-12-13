<script lang="ts">
 import {onDestroy} from "svelte";
 import {invoke} from "@tauri-apps/api/core";
 import {confirm} from "@tauri-apps/plugin-dialog";
 import type {TrackedSource} from "./catalog";
 import {t} from "./i18n";
 import {managedReviewKey,managedReviewActive,reviewedLeftovers,isSelectableLeftover,cleanupSelectionLimit,type ManagedOperation} from "./managedReview";
 type Row={path:string;kind:string;bytes?:number|null;location?:string|null;revision?:string|null;reason?:string|null};
 type Inventory={rows:Row[];complete:boolean;errors:string[]};
 let {source,disabled,withOperation}:{source:TrackedSource;disabled:boolean;withOperation:ManagedOperation}=$props();
 let result=$state<Inventory|null>(null),selected=$state<string[]>([]),busy=$state(false),error=$state("");
 function argumentsForSource(){return {sourceId:source.id,sourceUrl:source.url,directory:source.portableDirectory};}
 function binding(){return managedReviewKey(source,"leftovers");}
 let inspected=$state("");
 let scanGeneration=0;
 let scanning=$state(false);
 let disposed=false;
 onDestroy(()=>{disposed=true;scanGeneration++;});
 const current=$derived(result!==null&&inspected===binding());
 const chosen=$derived(current&&result?reviewedLeftovers(result.rows,selected,result.complete):[]);
 async function inspect(){
   if(disabled||busy||scanning)return;
   const generation=++scanGeneration,key=binding();
   scanning=true;result=null;selected=[];error="";
   try{const response=await invoke<Inventory>("leftover_scan",argumentsForSource());if(!disposed&&generation===scanGeneration&&key===binding()){result=response;inspected=key;}}
   catch(e){if(!disposed&&generation===scanGeneration)error=String(e);}
   finally{if(!disposed&&generation===scanGeneration)scanning=false;}
 }
 async function cleanup(){
   if(disabled||busy||scanning||!chosen.length)return;
   const rows=[...chosen],key=binding(),args=argumentsForSource();
   busy=true;error="";
   try{if(!await confirm(t("leftovers.confirm",{paths:rows.map(r=>r.path).join("\n")}),{title:t("leftovers.title")}))return;if(!managedReviewActive(key,binding(),disposed)||disabled){if(!disposed){result=null;selected=[];}return;}const response=await withOperation(()=>{if(!managedReviewActive(key,binding(),disposed))throw Error(t("relocation.changed"));return invoke<Inventory>("leftover_remove",{...args,selection:rows.map(row=>({location:row.location,revision:row.revision}))});});if(disposed)return;if(managedReviewActive(key,binding(),disposed)){result=response;inspected=key;}else result=null;selected=[];}
   catch(e){if(!disposed){if(key===binding())error=String(e);result=null;selected=[];}}finally{if(!disposed)busy=false;}
 }
</script>
<section class="leftovers"><strong>{t("leftovers.title")}</strong><p>{t("leftovers.hint")}</p><button type="button" disabled={busy||disabled||scanning} onclick={inspect}>{t("leftovers.scan")}</button>{#if scanning}<p role="status">{t("status.checking")}</p>{/if}
 {#if result&&current}<p role="status">{t(result.complete?"startup.complete":"startup.partial")}</p>{#each result.errors as item}<p role="alert">{item}</p>{/each}
 {#each result.rows as row (row.path)}<div class="entry">{#if row.location&&isSelectableLeftover(row)}<label><input type="checkbox" value={row.location} bind:group={selected} disabled={!result.complete||busy||disabled||(selected.length>=cleanupSelectionLimit&&!selected.includes(row.location))}/>{row.path}</label>{:else}<p>{row.path}</p>{/if}<p>{t("leftovers.kind."+row.kind)} · {row.bytes==null?t("leftovers.sizeUnknown"):t("leftovers.bytes",{count:row.bytes.toLocaleString()})}</p>{#if row.reason}<p>{row.reason}</p>{/if}</div>{/each}
 <button type="button" disabled={busy||disabled||!chosen.length} onclick={cleanup}>{t("leftovers.remove",{count:selected.length})}</button>{/if}{#if error}<p role="alert">{error}</p>{/if}
</section>
<style>.leftovers{display:grid;gap:8px;padding:12px;border:1px solid var(--border);border-radius:10px;overflow-wrap:anywhere}p{margin:0}.entry{padding:8px;border:1px solid var(--border);border-radius:6px;display:grid;gap:4px}button{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;background:var(--surface);color:var(--text)}button:disabled{opacity:.5}</style>
