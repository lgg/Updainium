<script lang="ts">
  import {invoke} from "@tauri-apps/api/core";
  import {onDestroy} from "svelte";
  import {open} from "@tauri-apps/plugin-dialog";
  import {getSetting,setSetting} from "./settings.svelte";
  import {t} from "./i18n";
  import {packageUrl,packageIdentityKey,packageUrlKey,selectedPackages,importScopes,importTarget,type ManagerInfo,type InstalledPackage,type ManagerId} from "./packageIdentity";
  import {packageMatches} from "./packageMatches";
  import type {TrackedSource} from "./catalog";
  let {existing,catalog=[],onImport,disabled=false}:{existing:string[];catalog?:TrackedSource[];onImport:(items:InstalledPackage[])=>Promise<void>;disabled?:boolean}=$props();
  let managers=$state<ManagerInfo[]>([]);
  type AdapterReview={manifest:{id:string;name:string;platform:string;executable:string;inventory:boolean;search:boolean;updateCheck:boolean;contractVersion:number};fingerprint:string};
  let adapterPath=$state("");
  let adapterReview=$state<AdapterReview|null>(null);
  let trustConfirmed=$state(false);
  async function reviewAdapter(){
    const path=await open({multiple:false,directory:false,filters:[{name:"Adapter manifest",extensions:["json"]}]});
    if(typeof path!=="string"||disposed)return;
    adapterReview=null;trustConfirmed=false;adapterPath=path;
    adapterReview=await invoke<AdapterReview>("package_adapter_preview",{manifestPath:path});
  }
  async function approveAdapter(){
    if(!adapterReview||!trustConfirmed)return;
    await invoke("package_adapter_register",{manifestPath:adapterPath,fingerprint:adapterReview.fingerprint});
    adapterReview=null;trustConfirmed=false;adapterPath="";await discover();
  }
  async function removeAdapter(id:ManagerId){
    await invoke("package_adapter_remove",{id});items=[];selected=new Set();manager=undefined;await discover();
  }
  let versions=$state<Record<string,string>>({});
  let items=$state<InstalledPackage[]>([]);
  let manager=$state<ManagerId|"all"|undefined>();
  let sourceErrors=$state<{manager:string;error:string}[]>([]);
  let searchable=$derived(managers.filter(m=>m.search&&m.enabled&&m.available&&m.contractVersion===1));
  let searchSelection=$state(new Set<ManagerId>());
  let selected=$state(new Set<string>());
  let scopeChoices=$state<Record<string,"user"|"system"|"unknown">>({});
  let busy=$state(false);
  let error=$state("");
  let scanned=$state(false);
  let searching=$state(false);
  let searchTerm=$state("");
  let filter=$state("");
  let page=$state(1);
  let requestId=$state<string|null>(null);
  let cancelling=$state(false);
  let disposed=false;
  const pageSize=100;
  let filtered=$derived(items.filter(item=>item.identity.id.toLowerCase().includes(filter.trim().toLowerCase())));
  let totalPages=$derived(Math.max(1,Math.ceil(filtered.length/pageSize)));
  let visible=$derived(filtered.slice((page-1)*pageSize,page*pageSize));
  let existingKeys=$derived(new Set(existing.map(packageUrlKey)));
  let chosen=$derived(selectedPackages(items,selected,searching?new Set():new Set(existing)));
  function allScopesTracked(item:InstalledPackage){return importScopes(item.identity,searching).every(scope=>existingKeys.has(packageIdentityKey(importTarget({...item.identity,scope},searching))));}
  function chosenIdentity(item:InstalledPackage){
    const scope=scopeChoices[packageUrl(item.identity)]??item.identity.scope;
    return {...item.identity,scope};
  }
  let importable=$derived.by(()=>{
    const seen=new Set(existing.map(packageUrlKey));
    return chosen.flatMap(item=>{
      const identity=chosenIdentity(item),key=packageIdentityKey(importTarget(identity,searching));
      if(seen.has(key))return [];
      seen.add(key);
      return [{identity,version:searching?"":item.version}];
    });
  });
  async function run(work:()=>Promise<void>){if(busy||disabled||disposed)return;busy=true;error="";sourceErrors=[];try{await work();}catch(e){if(!disposed)error=String(e);}finally{if(!disposed)busy=false;}}
  async function discover(){
    const next=await invoke<ManagerInfo[]>("package_manager_discover");
    if(disposed)return;
    const previous=new Set(managers.map(m=>m.id));
    managers=next;
    searchSelection=new Set(next.filter(m=>m.search&&m.enabled&&m.available&&(!previous.has(m.id)||searchSelection.has(m.id))).map(m=>m.id));
  }
  async function version(id:ManagerId){
    const value=await invoke<string>("package_manager_version",{manager:id});
    if(!disposed)versions={...versions,[id]:value};
  }
  async function toggle(id:ManagerId,enabled:boolean){
    const value=getSetting("plugins.packageManagers.enabled");
    const list=Array.isArray(value)?value.filter((v):v is string=>typeof v==="string"):[];
    await setSetting("plugins.packageManagers.enabled",enabled?[...new Set([...list,id])]:list.filter(v=>v!==id));
    const next=new Set(searchSelection);if(enabled)next.add(id);else next.delete(id);searchSelection=next;
    items=[];selected=new Set();manager=undefined;await discover();
  }
  function toggleSource(id:ManagerId,checked:boolean){const next=new Set(searchSelection);if(checked)next.add(id);else next.delete(id);searchSelection=next;}
  function resetResult(id:ManagerId|"all",isSearch:boolean){
    manager=id;items=[];selected=new Set();scopeChoices={};filter="";page=1;scanned=false;searching=isSearch;
  }
  async function inventory(id:ManagerId){
    resetResult(id,false);
    const result=await invoke<InstalledPackage[]>("package_manager_inventory",{manager:id});
    if(!disposed){items=result;scanned=true;}
  }
  async function searchMany(ids:ManagerId[]){
    if(!ids.length)return;
    resetResult(ids.length===1?ids[0]:"all",true);
    const ticket=crypto.randomUUID();requestId=ticket;cancelling=false;
    try{
      const results=await invoke<{manager:string;items:InstalledPackage[];error:string|null}[]>("package_manager_search_many",{managers:ids,query:searchTerm,requestId:ticket});
      if(disposed||requestId!==ticket)return;
      items=results.flatMap(result=>result.items);
      sourceErrors=results.flatMap(result=>result.error?[{manager:result.manager,error:result.error}]:[]);
      scanned=true;
    }finally{if(!disposed&&requestId===ticket){requestId=null;cancelling=false;}}
  }
  async function cancel(){
    const ticket=requestId;if(!ticket||cancelling)return;cancelling=true;
    try{await invoke("package_manager_search_cancel",{requestId:ticket});}catch(e){if(!disposed){error=String(e);cancelling=false;}}
  }
  onDestroy(()=>{disposed=true;if(requestId)void invoke("package_manager_search_cancel",{requestId}).catch(()=>{});});
  function select(key:string,checked:boolean){const next=new Set(selected);if(checked)next.add(key);else next.delete(key);selected=next;}
</script>
<section class="packages">
  <h2>{t("packageManagers.title")}</h2>
  <p>{t("packageManagers.intro")}</p>
  <button type="button" disabled={busy||disabled} onclick={()=>run(discover)}>{t("packageManagers.discover")}</button>
  <details>
    <summary>{t("packageManagers.externalAdapters")}</summary>
    <p>{t("packageManagers.externalWarning")}</p>
    <button type="button" disabled={busy||disabled} onclick={()=>run(reviewAdapter)}>{t("packageManagers.reviewAdapter")}</button>
    {#if adapterReview}
      <p>{adapterReview.manifest.name} · {adapterReview.manifest.id} · {adapterReview.manifest.platform}</p>
      <p>{adapterReview.manifest.executable}</p>
      <p>SHA-256: <code style="overflow-wrap:anywhere">{adapterReview.fingerprint}</code></p>
      <label><input type="checkbox" bind:checked={trustConfirmed} disabled={busy||disabled}/> {t("packageManagers.trustAdapter")}</label>
      <button type="button" disabled={busy||disabled||!trustConfirmed} onclick={()=>run(approveAdapter)}>{t("packageManagers.approveAdapter")}</button>
      <button type="button" disabled={busy||disabled} onclick={()=>{adapterReview=null;trustConfirmed=false;adapterPath="";}}>{t("packageManagers.cancelSearch")}</button>
    {/if}
  </details>
  {#each managers as m (m.id)}
    <div class="manager">
      <strong>{m.name}</strong> <span>{m.available?t("packageManagers.available"):t("packageManagers.unavailable")}</span>
      <label><input type="checkbox" checked={m.enabled} disabled={busy||disabled||(!m.enabled&&(!m.available||(!m.inventory&&!m.search)))||m.contractVersion!==1} onchange={e=>{const checked=e.currentTarget.checked;void run(()=>toggle(m.id,checked));}} /> {t("packageManagers.enable")}</label>
      {#if m.enabled&&m.available}<button type="button" disabled={busy||disabled} onclick={()=>run(()=>version(m.id))}>{versions[m.id]??t("packageManagers.managerVersion")}</button>{/if}
      {#if m.external&&!m.enabled}<button type="button" disabled={busy||disabled} onclick={()=>run(()=>removeAdapter(m.id))}>{t("packageManagers.removeAdapter")}</button>{/if}
      {#if m.inventory}<button type="button" disabled={busy||disabled||!m.available||!m.enabled||m.contractVersion!==1} onclick={()=>run(()=>inventory(m.id))}>{t("packageManagers.inventory")}</button>{:else}<small>{t("packageManagers.noInventory")}</small>{/if}
    </div>
  {/each}
  {#if searchable.length}
    <fieldset disabled={busy||disabled}>
      <legend>{t("packageManagers.searchSources")}</legend>
      {#each searchable as m (m.id)}<label><input type="checkbox" checked={searchSelection.has(m.id)} onchange={e=>toggleSource(m.id,e.currentTarget.checked)}/> {m.name}</label>{/each}
      <input type="search" bind:value={searchTerm} placeholder={t("packageManagers.search")} aria-label={t("packageManagers.search")}/>
      <button type="button" disabled={busy||disabled||searchTerm.trim().length<2||!searchable.some(m=>searchSelection.has(m.id))} onclick={()=>run(()=>searchMany(searchable.filter(m=>searchSelection.has(m.id)).map(m=>m.id)))}>{t("packageManagers.searchSelected")}</button>
    </fieldset>
  {/if}
  {#if requestId}<button type="button" disabled={cancelling} onclick={()=>cancel()}>{t("packageManagers.cancelSearch")}</button>{/if}
  {#if manager&&scanned}
    <h3>{t("packageManagers.preview",{manager,count:items.length})}</h3>
    <p>{t(searching?"packageManagers.searchPreview":"packageManagers.partial")}</p>
    <input type="search" bind:value={filter} oninput={()=>page=1} placeholder={t("packageManagers.filter")} aria-label={t("packageManagers.filter")} />
    {#each visible as item (packageUrl(item.identity))}
      {@const key=packageUrl(item.identity)}
      {@const tracked=existingKeys.has(packageIdentityKey(importTarget(chosenIdentity(item),searching)))}
      <div class="package">
        <label><input type="checkbox" disabled={busy||disabled||allScopesTracked(item)} checked={allScopesTracked(item)||selected.has(key)} onchange={e=>select(key,e.currentTarget.checked)} />
          <span>{item.identity.id} — {item.version}<small>{item.identity.manager} · {item.identity.source} · {item.identity.scope}{tracked?" · "+t("packageManagers.tracked"):""}</small></span>
        </label>
        {#if searching&&item.identity.manager==="chocolatey"&&item.identity.source==="community"}
          <small>{t("packageManagers.chocolateyImportHint")}</small>
        {/if}
        {#if packageMatches(item.identity,catalog).some(match=>match.kind==="possible")}
          <small>{t("packageManagers.possibleMatch",{names:packageMatches(item.identity,catalog).filter(match=>match.kind==="possible").map(match=>match.source.repo).join(", ")})}</small>
        {/if}
        {#if importScopes(item.identity,searching).length>1&&selected.has(key)}
          <label>{t("packageManagers.installScope")}
            <select value={scopeChoices[key]??item.identity.scope} disabled={busy||disabled} onchange={e=>{scopeChoices={...scopeChoices,[key]:e.currentTarget.value as "user"|"system"|"unknown"};}}>
              {#if item.identity.manager!=="scoop"}<option value="unknown">{t("packageManagers.scopeUnknown")}</option>{/if}<option value="user">{t("packageManagers.scopeUser")}</option>{#if item.identity.manager!=="msstore"}<option value="system">{t("packageManagers.scopeSystem")}</option>{/if}
            </select>
          </label>
        {/if}
      </div>
    {/each}
    {#if totalPages>1}<div class="pagination"><button type="button" disabled={page<=1||busy} onclick={()=>page--}>{t("packageManagers.previousPage")}</button><span>{page} / {totalPages}</span><button type="button" disabled={page>=totalPages||busy} onclick={()=>page++}>{t("packageManagers.nextPage")}</button></div>{/if}
    <button type="button" disabled={busy||disabled||!importable.length} onclick={()=>run(async()=>{await onImport(importable);selected=new Set();scopeChoices={};})}>{t("packageManagers.import",{count:importable.length})}</button>
  {/if}
  {#if busy}<p role="status">{t("packageManagers.working")}</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#each sourceErrors as failure (failure.manager)}<p role="alert">{failure.manager}: {failure.error}</p>{/each}
</section>
<style>
  .packages{border:1px solid currentColor;border-radius:12px;padding:16px;margin:12px 0;}
  .manager,.package,.pagination,fieldset{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin:8px 0;}
  .package label{display:flex;align-items:center;gap:6px;}
  .package small{display:block;opacity:.8;}
  .packages button{padding:7px 10px;border-radius:6px;cursor:pointer;}
  .packages button:disabled{opacity:.5;cursor:default;}
</style>
