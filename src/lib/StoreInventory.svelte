<script lang="ts">
  import {open} from "@tauri-apps/plugin-dialog";
  import {onDestroy} from "svelte";
  import {inventoryResponseAllowed} from "./inventoryRequest.ts";
  import {invoke} from "@tauri-apps/api/core";
  import {t} from "./i18n.ts";
  import {candidate,candidateKey,type InventoryCandidate,type InventoryAdapter} from "./localInventory.ts";
  import contract from "./inventoryContract.json" with {type:"json"};
  const adapters=contract.launcherAdapters;
  type LauncherAdapter=keyof typeof adapters;
  let {onImport,platform}:{onImport?:(items:InventoryCandidate[],observedAt:number)=>Promise<void>;platform?:string}=$props();
  const available=$derived(Object.entries(adapters).filter(([,descriptor])=>!("platforms" in descriptor)||(descriptor.platforms as string[]).includes(platform??"")));
  type Row={productId:string;name:string;path:string;build?:string|null};
  const diagnosticCodes=new Set(["launcher-busy","limit","unavailable","changed","unsupported-evidence","ambiguous","cancelled","deadline","root-unavailable","library-limit"]);
  type Diagnostic={rootIndex:number;code:string;count:number};
  type Result={adapter:InventoryAdapter;rows:Row[];complete:boolean;cancelled:boolean;rejected:number;rootsInspected:number;diagnostics:Diagnostic[]};
  let adapter=$state<LauncherAdapter>("steam"),busy=$state(false),result=$state<Result|null>(null),error=$state(""),query=$state(""),page=$state(1),selected=$state<Set<string>>(new Set());
  let request=$state<string|null>(null),includeLibraries=$state(false);
  let disposed=false,discarded=false;
  let observedAt=0;
  async function cancel(){
    const id=request;if(!id||discarded)return;
    discarded=true;observedAt=0;selected=new Set();
    if(!disposed)result={adapter,rows:[],complete:false,cancelled:true,rejected:0,rootsInspected:0,diagnostics:[]};
    await invoke("cancel_store_inventory",{requestId:id}).catch(e=>{if(!disposed&&request===id)error=String(e);});
  }
  onDestroy(()=>{disposed=true;void cancel();});
  const candidateFor=(source:InventoryAdapter,row:Row):InventoryCandidate=>candidate({adapter:source,nativeId:row.productId,scope:"library",name:row.name,path:row.path,...(row.build!=null?{build:row.build}:{}),...(source==="xbox-gdk"?{evidence:"gdk-association"}:source==="minecraft-java"?{evidence:"minecraft-client-cache"}:{})});
  const toCandidate=(row:Row):InventoryCandidate=>candidateFor(result!.adapter,row);
  function toggle(row:Row){const key=candidateKey(toCandidate(row)),next=new Set(selected);if(next.has(key))next.delete(key);else if(next.size<100)next.add(key);selected=next;}
  async function importSelected(){if(disposed||discarded||!onImport||!result||result.cancelled||!observedAt||busy||!selected.size)return;busy=true;error="";try{const reviewed=result.rows.map(toCandidate).filter(row=>selected.has(candidateKey(row)));if(reviewed.length!==selected.size||reviewed.length>100)throw Error(t("operations.notCompleted"));await onImport(reviewed,observedAt);selected=new Set();}catch(e){error=String(e);}finally{busy=false;}}
  const filtered=$derived(result?.rows.filter(row=>[row.name,row.productId,row.path].some(s=>s.toLowerCase().includes(query.trim().toLowerCase())))??[]);
  async function inspect(){
    if(busy||!available.some(([id])=>id===adapter))return;
    const selectedAdapter=adapter,includeLibraryFolders=adapter==="steam"&&includeLibraries;
    const id=crypto.randomUUID();
    busy=true;error="";
    try{
      const picked=await open({directory:true,multiple:true,title:t("storeInventory.choose",{directory:adapters[selectedAdapter].directory})});
      const roots=Array.isArray(picked)?picked:typeof picked==="string"?[picked]:[];
      if(!roots.length||disposed)return;
      if(roots.length>16)throw Error(t("storeInventory.rootLimit"));
      result=null;query="";page=1;selected=new Set();observedAt=0;
      request=id;discarded=false;
      const started=Date.now();
      const data=await invoke<Result>("inspect_store_inventory",{adapter:selectedAdapter,root:roots[0],extraRoots:roots.slice(1),requestId:id,includeLibraryFolders});
      if(inventoryResponseAllowed(request,id,discarded,disposed)){
        if(data.adapter!==selectedAdapter)throw Error("Launcher inventory response does not match the selected adapter");
        if(!Array.isArray(data.rows)||!Number.isSafeInteger(data.rejected)||data.rejected<0||!Number.isSafeInteger(data.rootsInspected)||data.rootsInspected<0||typeof data.complete!=="boolean"||typeof data.cancelled!=="boolean")throw Error("Invalid launcher inventory response");
        if(!Array.isArray(data.diagnostics)||data.diagnostics.length>160||data.diagnostics.some(row=>!row||!Number.isSafeInteger(row.rootIndex)||row.rootIndex<0||row.rootIndex>16||!diagnosticCodes.has(row.code)||!Number.isSafeInteger(row.count)||row.count<1))throw Error("Invalid launcher diagnostic response");
        if(data.cancelled){result={...data,rows:[],complete:false};return;}
        observedAt=started;
        const rows=new Map<string,Row>(),duplicates=new Set<string>();
        let invalid=0;
        for(const row of data.rows){
          try{
            const value=candidateFor(selectedAdapter,row);
            if(value.path===undefined)throw Error("Missing observation path");
            const key=candidateKey(value);
            if(duplicates.has(key)){invalid++;continue;}
            if(rows.has(key)){rows.delete(key);duplicates.add(key);invalid+=2;continue;}
            rows.set(key,row);
          }catch{invalid++;}
        }
        result={...data,rows:[...rows.values()],rejected:data.rejected+invalid,complete:data.complete&&invalid===0};
      }
    }catch(e){if(!disposed)error=String(e);}finally{if(request===id)request=null;busy=false;}
  }
</script>
<section class="inventory">
  <p>{t("storeInventory.hint")}</p>
  <div class="controls">
    <label>{t("storeInventory.launcher")}<select bind:value={adapter} disabled={busy} onchange={()=>{result=null;error="";selected=new Set();observedAt=0;page=1;}}>{#each available as [id,descriptor]}<option value={id}>{descriptor.label}</option>{/each}</select></label>
    {#if adapter==="steam"}<label class="selection"><input type="checkbox" bind:checked={includeLibraries} disabled={busy} onchange={()=>{result=null;error="";selected=new Set();observedAt=0;page=1;}}/>{t("storeInventory.followSteamLibraries")}</label>{/if}
    <button type="button" disabled={busy||!available.some(([id])=>id===adapter)} onclick={inspect}>{t(request?"storeInventory.scanning":"storeInventory.scan")}</button>
    {#if request}<button type="button" onclick={cancel}>{t("actions.cancel")}</button>{/if}
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if result}
    <p role="status">{t(result.cancelled?"localInventory.cancelled":result.complete?"storeInventory.complete":"storeInventory.partial",{count:result.rows.length,rejected:result.rejected,roots:result.rootsInspected})}</p>
    {#if result.diagnostics.length}
      <details><summary>{t("storeInventory.diagnostics")}</summary><ul>{#each result.diagnostics as diagnostic (diagnostic.rootIndex+":"+diagnostic.code)}<li>{t("storeInventory.diagnosticRow",{root:diagnostic.rootIndex,reason:t("storeInventory.diagnostic."+diagnostic.code),count:diagnostic.count})}</li>{/each}</ul></details>
    {/if}
    {#if onImport}<button type="button" disabled={busy||!selected.size||result.cancelled} onclick={importSelected}>{t("localInventory.importCount",{count:selected.size})}</button>{/if}
    <label>{t("storeInventory.search")}<input type="search" bind:value={query} oninput={()=>page=1}/></label>
    <div class="controls pagination"><button type="button" disabled={page<=1} onclick={()=>page--} aria-label={t("storeInventory.previous")}>←</button><span>{page} / {Math.max(1,Math.ceil(filtered.length/50))}</span><button type="button" disabled={page*50>=filtered.length} onclick={()=>page++} aria-label={t("storeInventory.next")}>→</button></div>
    {#each filtered.slice((page-1)*50,page*50) as row (candidateKey(toCandidate(row)))}
      <article>{#if onImport}<label class="selection"><input type="checkbox" checked={selected.has(candidateKey(toCandidate(row)))} disabled={busy||(!selected.has(candidateKey(toCandidate(row)))&&selected.size>=100)} onchange={()=>toggle(row)}/>{t("localInventory.select",{name:row.name})}</label>{/if}<strong>{row.name}</strong><small>{row.productId}{row.build?" · "+t("storeInventory.build",{build:row.build}):""}</small><small>{row.path}</small></article>
    {/each}
  {/if}
</section>
<style>
  .inventory{display:grid;gap:12px;padding:12px 0;overflow-wrap:anywhere}
  p{margin:0;color:var(--muted)}
  .controls{display:flex;align-items:end;gap:8px;flex-wrap:wrap}
  label{display:grid;gap:5px;font-size:13px;color:var(--muted)}
  select,input,button{font:inherit;color:var(--text);background:var(--surface);border:1px solid var(--border);border-radius:8px;padding:8px 10px}
  button:disabled{opacity:.5}
  button,input,select{min-width:0;max-width:100%}button:focus-visible,input:focus-visible,select:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  .selection{display:flex;align-items:center;gap:6px}
  .pagination{align-items:center}
  article{display:grid;gap:4px;padding:10px 0;border-top:1px solid var(--border)}
  small{color:var(--muted)}
</style>
