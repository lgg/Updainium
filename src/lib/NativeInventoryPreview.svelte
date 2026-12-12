<script lang="ts">
  import {onDestroy} from "svelte";
  import {invoke} from "@tauri-apps/api/core";
  import {t} from "./i18n.ts";
  import {nativeInventoryAdapter} from "./nativeInventoryAdapter.ts";
  import {inventoryResponseAllowed} from "./inventoryRequest.ts";
  import {candidate,candidateKey,evidenceName,validEvidence,type InventoryCandidate} from "./localInventory.ts";
  let {platform,onImport}:{platform:string;onImport:(rows:InventoryCandidate[],observedAt:number)=>Promise<void>}=$props();
  type NativeRow={id:string;name:string;scope:string;source:string;version?:string|null;path?:string|null;installLocation?:string|null;evidence?:string|null};
  type Result={rows:NativeRow[];complete:boolean;cancelled:boolean;error?:string|null};
  let request=$state<string|null>(null),error=$state(""),result=$state<Result|null>(null),selected=$state<Set<string>>(new Set()),rows=$state<InventoryCandidate[]>([]),query=$state(""),page=$state(1),saving=$state(false);
  let disposed=false,discarded=false;
  let observedAt=0;
  const filtered=$derived(rows.filter(row=>[row.name,row.nativeId,row.scope,row.path??""].some(s=>s.toLowerCase().includes(query.trim().toLowerCase()))));
  async function scan(){
    if(request||saving)return;
    const id=crypto.randomUUID(),started=Date.now();request=id;discarded=false;error="";result=null;rows=[];selected=new Set();page=1;observedAt=0;
    try{
      const data=await invoke<Result>("installed_inventory",{requestId:id,workspace:true});
      if(!inventoryResponseAllowed(request,id,discarded,disposed))return;
      if(!data||!Array.isArray(data.rows)||typeof data.complete!=="boolean"||typeof data.cancelled!=="boolean")throw Error("Invalid native inventory response.");
      result=data;
      if(data.cancelled)return;
      observedAt=started;
      const candidates=new Map<string,InventoryCandidate|null>();
      for(const row of data.rows){
        try{
          const adapter=nativeInventoryAdapter(platform,row.source);
          if(!adapter)continue;
          if(row.evidence!=null&&!validEvidence(row.evidence))continue;
          const path=row.source==="msix"?row.installLocation:row.path;
          const entry=candidate({adapter,nativeId:row.id,scope:row.scope+":"+row.source,name:row.name,...(path?{path}:{}),...(row.version?{build:row.version}:{}),...(validEvidence(row.evidence)?{evidence:row.evidence}:{})});
          const key=candidateKey(entry);
          candidates.set(key,candidates.has(key)?null:entry);
        }catch{/* Malformed native evidence stays outside the import selection. */}
      }
      rows=[...candidates.values()].filter((row):row is InventoryCandidate=>row!==null);
    }catch(e){if(!disposed)error=String(e);}finally{if(request===id)request=null;}
  }
  async function cancel(){
    const id=request;if(!id||discarded)return;
    discarded=true;observedAt=0;rows=[];selected=new Set();
    if(!disposed)result={rows:[],complete:false,cancelled:true};
    await invoke("cancel_installed_inventory",{requestId:id}).catch(e=>{if(!disposed&&request===id)error=String(e);});
  }
  onDestroy(()=>{disposed=true;void cancel();});
  function toggle(row:InventoryCandidate){const key=candidateKey(row),next=new Set(selected);if(next.has(key))next.delete(key);else if(next.size<100)next.add(key);selected=next;}
  async function save(){
    if(disposed||discarded||saving||request||!selected.size||!observedAt||result?.cancelled)return;saving=true;error="";
    try{
      const reviewed=rows.filter(row=>selected.has(candidateKey(row))).map(row=>({...row}));
      if(reviewed.length!==selected.size)throw Error(t("operations.notCompleted"));
      await onImport(reviewed,observedAt);if(!disposed)selected=new Set();
    }catch(e){if(!disposed)error=String(e);}finally{saving=false;}
  }
</script>
<section class="preview">
  <p>{t("localInventory.nativeHint")}</p>
  <div class="controls"><button type="button" disabled={!!request||saving} onclick={scan}>{t("localInventory.scanNative")}</button>{#if request}<button type="button" onclick={cancel}>{t("actions.cancel")}</button><span role="status">{t("settingsPage.working")}</span>{/if}</div>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if !result&&!request&&!error}<p>{t("localInventory.scanHint")}</p>{/if}
  {#if result}
    <p role="status">{t(result.cancelled?"localInventory.cancelled":result.complete&&rows.length===result.rows.length?"localInventory.nativeComplete":"storeInventory.partial",{count:rows.length,rejected:result.rows.length-rows.length})} {result.error??""}</p>
    <button type="button" disabled={saving||!selected.size||result.cancelled} onclick={save}>{t("localInventory.importCount",{count:selected.size})}</button>
    <label>{t("storeInventory.search")}<input type="search" bind:value={query} oninput={()=>page=1}/></label>
    <div class="controls"><button type="button" disabled={page<=1} onclick={()=>page--} aria-label={t("storeInventory.previous")}>←</button><span>{page} / {Math.max(1,Math.ceil(filtered.length/50))}</span><button type="button" disabled={page*50>=filtered.length} onclick={()=>page++} aria-label={t("storeInventory.next")}>→</button></div>
    {#each filtered.slice((page-1)*50,page*50) as row (candidateKey(row))}
      <label class="row"><input type="checkbox" checked={selected.has(candidateKey(row))} disabled={saving||(!selected.has(candidateKey(row))&&selected.size>=100)} onchange={()=>toggle(row)}/><span><strong>{row.name}</strong><small>{row.nativeId} · {row.scope}{row.build?" · "+row.build:""}</small>{#if row.path}<small>{row.path}</small>{/if}{#if row.evidence}<small>{evidenceName(row.evidence)}</small>{/if}</span></label>
    {/each}
  {/if}
</section>
<style>
  .preview{display:grid;gap:12px;padding:12px 0;overflow-wrap:anywhere}p{margin:0;color:var(--muted)}
  .controls{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
  label{display:grid;gap:5px;font-size:13px;color:var(--muted)}
  button,input[type=search]{font:inherit;color:var(--text);background:var(--surface);border:1px solid var(--border);border-radius:8px;padding:8px 10px}
  button:disabled{opacity:.5}button:focus-visible,input:focus-visible{outline:2px solid var(--accent);outline-offset:2px}.row{display:flex;align-items:start;gap:8px;border-top:1px solid var(--border);padding:10px 0}.row span{display:grid;gap:4px}.row strong{color:var(--text)}
</style>
