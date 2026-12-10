<script lang="ts">
  import {open} from "@tauri-apps/plugin-dialog";
  import {invoke} from "@tauri-apps/api/core";
  import {t} from "./i18n.ts";
  type Row={productId:string;name:string;path:string;build?:string|null};
  type Result={adapter:string;rows:Row[];complete:boolean;rejected:number};
  let adapter=$state("steam"),busy=$state(false),result=$state<Result|null>(null),error=$state(""),query=$state(""),page=$state(1);
  const filtered=$derived(result?.rows.filter(row=>[row.name,row.productId,row.path].some(s=>s.toLowerCase().includes(query.trim().toLowerCase())))??[]);
  async function inspect(){
    if(busy)return;
    const selected=adapter;
    busy=true;error="";result=null;query="";page=1;
    try{
      const root=await open({directory:true,multiple:false,title:t("storeInventory.choose",{directory:selected==="steam"?"steamapps":"Manifests"})});
      if(typeof root!=="string")return;
      result=await invoke<Result>("inspect_store_inventory",{adapter:selected,root});
    }catch(e){error=String(e);}finally{busy=false;}
  }
</script>
<section class="inventory">
  <p>{t("storeInventory.hint")}</p>
  <div class="controls">
    <label>{t("storeInventory.launcher")}<select bind:value={adapter} disabled={busy} onchange={()=>{result=null;error="";}}><option value="steam">Steam</option><option value="epic">Epic Games Launcher</option></select></label>
    <button type="button" disabled={busy} onclick={inspect}>{t(busy?"storeInventory.scanning":"storeInventory.scan")}</button>
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if result}
    <p role="status">{t(result.complete?"storeInventory.complete":"storeInventory.partial",{count:result.rows.length,rejected:result.rejected})}</p>
    <label>{t("storeInventory.search")}<input type="search" bind:value={query} oninput={()=>page=1}/></label>
    <div class="controls pagination"><button type="button" disabled={page<=1} onclick={()=>page--} aria-label={t("storeInventory.previous")}>←</button><span>{page} / {Math.max(1,Math.ceil(filtered.length/50))}</span><button type="button" disabled={page*50>=filtered.length} onclick={()=>page++} aria-label={t("storeInventory.next")}>→</button></div>
    {#each filtered.slice((page-1)*50,page*50) as row (row.productId)}
      <article><strong>{row.name}</strong><small>{row.productId}{row.build?" · "+t("storeInventory.build",{build:row.build}):""}</small><small>{row.path}</small></article>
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
  .pagination{align-items:center}
  article{display:grid;gap:4px;padding:10px 0;border-top:1px solid var(--border)}
  small{color:var(--muted)}
</style>
