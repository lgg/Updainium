<script lang="ts">
 import {invoke} from "@tauri-apps/api/core";
 import {confirm} from "@tauri-apps/plugin-dialog";
 import type {TrackedSource} from "./catalog";
 import {t} from "./i18n";
 type Row={path:string;kind:string;bytes?:number|null;location?:string|null;revision?:string|null;reason?:string|null};
 type Inventory={rows:Row[];complete:boolean;errors:string[]};
 let {source,disabled,beforeAction}:{source:TrackedSource;disabled:boolean;beforeAction:()=>Promise<void>}=$props();
 let result=$state<Inventory|null>(null),selected=$state<string[]>([]),busy=$state(false),error=$state("");
 function argumentsForSource(){return {sourceId:source.id,sourceUrl:source.url,directory:source.portableDirectory};}
 async function inspect(){if(disabled||busy)return;busy=true;result=null;selected=[];error="";try{await beforeAction();result=await invoke<Inventory>("leftover_scan",argumentsForSource());}catch(e){error=String(e);}finally{busy=false;}}
 async function cleanup(){
   if(disabled||busy||!result?.complete)return;
   const rows=result.rows.filter(row=>row.location&&row.revision&&selected.includes(row.location));
   if(!rows.length)return;busy=true;error="";
   try{if(!await confirm(t("leftovers.confirm",{paths:rows.map(r=>r.path).join("\n")}),{title:t("leftovers.title")}))return;await beforeAction();result=await invoke<Inventory>("leftover_remove",{...argumentsForSource(),selection:rows.map(row=>({location:row.location,revision:row.revision}))});selected=[];}
   catch(e){error=String(e);result=null;selected=[];}finally{busy=false;}
 }
</script>
<section class="leftovers"><strong>{t("leftovers.title")}</strong><p>{t("leftovers.hint")}</p><button type="button" disabled={busy||disabled} onclick={inspect}>{t("leftovers.scan")}</button>
 {#if result}<p role="status">{t(result.complete?"startup.complete":"startup.partial")}</p>{#each result.errors as item}<p role="alert">{item}</p>{/each}
 {#each result.rows as row (row.path)}<div class="entry">{#if row.location&&row.revision}<label><input type="checkbox" value={row.location} bind:group={selected} disabled={!result.complete||busy||disabled}/>{row.path}</label>{:else}<p>{row.path}</p>{/if}<p>{t("leftovers.kind."+row.kind)} · {row.bytes==null?t("leftovers.sizeUnknown"):t("leftovers.bytes",{count:row.bytes.toLocaleString()})}</p>{#if row.reason}<p>{row.reason}</p>{/if}</div>{/each}
 <button type="button" disabled={busy||disabled||!selected.length||!result.complete} onclick={cleanup}>{t("leftovers.remove",{count:selected.length})}</button>{/if}{#if error}<p role="alert">{error}</p>{/if}
</section>
<style>.leftovers{display:grid;gap:8px;padding:12px;border:1px solid var(--border);border-radius:10px;overflow-wrap:anywhere}p{margin:0}.entry{padding:8px;border:1px solid var(--border);border-radius:6px;display:grid;gap:4px}button{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;background:var(--surface);color:var(--text)}button:disabled{opacity:.5}</style>
