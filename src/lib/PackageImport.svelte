<script lang="ts">
  import {invoke} from "@tauri-apps/api/core";
  import {getSetting,setSetting} from "./settings.svelte";
  import {t} from "./i18n";
  import {packageUrl,selectedPackages,type ManagerInfo,type InstalledPackage,type ManagerId} from "./packageIdentity";
  let {existing,onImport,disabled=false}:{existing:string[];onImport:(items:InstalledPackage[])=>Promise<void>;disabled?:boolean}=$props();
  let managers=$state<ManagerInfo[]>([]);
  let items=$state<InstalledPackage[]>([]);
  let manager=$state<ManagerId|"all"|undefined>();
  let sourceErrors=$state<{manager:string;error:string}[]>([]);
  let searchable=$derived(managers.filter(m=>m.search&&m.enabled&&m.available&&m.contractVersion===1));
  let selected=$state(new Set<string>());
  let busy=$state(false);
  let error=$state("");
  let scanned=$state(false);
  let searching=$state(false);
  let searchTerm=$state("");
  let filter=$state("");
  let visible=$derived(items.filter(item=>item.identity.id.toLowerCase().includes(filter.trim().toLowerCase())).slice(0,500));
  let chosen=$derived(selectedPackages(items,selected,new Set(existing)));
  async function run(work:()=>Promise<void>){if(busy||disabled)return;busy=true;error="";sourceErrors=[];try{await work();}catch(e){error=String(e);}finally{busy=false;}}
  async function discover(){managers=await invoke<ManagerInfo[]>("package_manager_discover");}
  async function toggle(id:ManagerId,enabled:boolean){
    const value=getSetting("plugins.packageManagers.enabled");
    const list=Array.isArray(value)?value.filter((v):v is string=>typeof v==="string"):[];
    await setSetting("plugins.packageManagers.enabled",enabled?[...new Set([...list,id])]:list.filter(v=>v!==id));
    items=[];selected=new Set();manager=undefined;await discover();
  }
  async function inventory(id:ManagerId){
    manager=id;items=[];selected=new Set();filter="";scanned=false;searching=false;
    items=await invoke<InstalledPackage[]>("package_manager_inventory",{manager:id});scanned=true;
  }
  async function search(id:ManagerId){
    manager=id;items=[];selected=new Set();filter="";scanned=false;searching=true;
    items=await invoke<InstalledPackage[]>("package_manager_search",{manager:id,query:searchTerm});scanned=true;
  }
  async function searchAll(){
    manager="all";items=[];selected=new Set();filter="";scanned=false;searching=true;
    const results=await invoke<{manager:string;items:InstalledPackage[];error:string|null}[]>("package_manager_search_many",{managers:searchable.map(m=>m.id),query:searchTerm});
    items=results.flatMap(result=>result.items);
    sourceErrors=results.flatMap(result=>result.error?[{manager:result.manager,error:result.error}]:[]);
    scanned=true;
  }
  function select(key:string,checked:boolean){const next=new Set(selected);if(checked)next.add(key);else next.delete(key);selected=next;}
</script>
<section class="packages">
  <h2>{t("packageManagers.title")}</h2>
  <p>{t("packageManagers.intro")}</p>
  <button type="button" disabled={busy||disabled} onclick={()=>run(discover)}>{t("packageManagers.discover")}</button>
  {#if searchable.length}<input type="search" bind:value={searchTerm} placeholder={t("packageManagers.search")} aria-label={t("packageManagers.search")}/>
    {#if searchable.length>1}<button type="button" disabled={busy||disabled||searchTerm.trim().length<2} onclick={()=>run(searchAll)}>{t("packageManagers.searchAll")}</button>{/if}
  {/if}
  {#each managers as m (m.id)}
    <div class="manager">
      <strong>{m.name}</strong> <span>{m.available?t("packageManagers.available"):t("packageManagers.unavailable")}</span>
      <label><input type="checkbox" checked={m.enabled} disabled={busy||disabled||!m.available||!m.inventory||m.contractVersion!==1} onchange={e=>{const checked=e.currentTarget.checked;void run(()=>toggle(m.id,checked));}} /> {t("packageManagers.enable")}</label>
      <button type="button" disabled={busy||disabled||!m.available||!m.enabled||!m.inventory||m.contractVersion!==1} onclick={()=>run(()=>inventory(m.id))}>{t("packageManagers.inventory")}</button>
      {#if m.search}<button type="button" disabled={busy||disabled||!m.enabled||!m.available||searchTerm.trim().length<2} onclick={()=>run(()=>search(m.id))}>{t("packageManagers.search")}</button>{/if}
      {#if !m.inventory}<small>{t("packageManagers.noInventory")}</small>{/if}
    </div>
  {/each}
  {#if manager&&scanned}
    <h3>{t("packageManagers.preview",{manager,count:items.length})}</h3>
    <p>{t("packageManagers.partial")}</p>
    <input type="search" bind:value={filter} placeholder={t("packageManagers.filter")} aria-label={t("packageManagers.filter")} />
    {#each visible as item (packageUrl(item.identity))}
      {@const key=packageUrl(item.identity)}
      <label class="package"><input type="checkbox" disabled={busy||disabled||existing.includes(key)} checked={existing.includes(key)||selected.has(key)} onchange={e=>select(key,e.currentTarget.checked)} />
        <span>{item.identity.id} — {item.version}<small>{item.identity.manager} · {item.identity.source} · {item.identity.scope}{existing.includes(key)?" · "+t("packageManagers.tracked"):""}</small></span>
      </label>
    {/each}
    {#if visible.length===500}<p>{t("packageManagers.limit")}</p>{/if}
    <button type="button" disabled={busy||disabled||!chosen.length} onclick={()=>run(async()=>{await onImport(searching?chosen.map(item=>({...item,version:""})):chosen);selected=new Set();})}>{t("packageManagers.import",{count:chosen.length})}</button>
  {/if}
  {#if busy}<p role="status">{t("packageManagers.working")}</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#each sourceErrors as failure (failure.manager)}<p role="alert">{failure.manager}: {failure.error}</p>{/each}
</section>
<style>
  .packages{border:1px solid currentColor;border-radius:12px;padding:16px;margin:12px 0;}
  .manager,.package{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin:8px 0;}
  .package small{display:block;opacity:.8;}
  .packages button{padding:7px 10px;border-radius:6px;cursor:pointer;}
  .packages button:disabled{opacity:.5;cursor:default;}
</style>
