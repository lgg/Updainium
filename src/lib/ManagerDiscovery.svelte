<script lang="ts">
  import AurReview from "./AurReview.svelte";
  import { onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { t } from "./i18n";
  import {packageObservations} from "./inventoryPackages.ts";
  import type {InventoryCandidate} from "./localInventory.ts";
  import { getSettings, setSetting } from "./settings.svelte";
  import { enabledManagerIds, managerEnabled, nativeMigrationBinding } from "./packageIdentity";
  type Manager={id:string;platform:string;platformSupported:boolean;executableFound:boolean;executableName?:string;capabilities:string[];operations:Record<string,string[]>};
  import { identityFromRow,packageIdentityKey,packageUrlKey,uniqueInventoryIdentities,toggleInventorySelection,type PackageIdentity,type NativeQueryResult } from "./packageIdentity";
  let {onImport,onObserve,existing=[],configure=false,single=false}:{onImport?:(items:PackageIdentity[])=>Promise<void>;onObserve?:(items:InventoryCandidate[],observedAt:number)=>Promise<void>;existing?:string[];configure?:boolean;single?:boolean}=$props();
  const enabled=$derived(enabledManagerIds(getSettings().plugins.nativeManagers));
  async function toggle(id:string,checked:boolean){
    if(busy)return;busy=true;error="";
    try{await setSetting("plugins.nativeManagers",checked?[...enabled,id]:enabled.filter(item=>item!==id));if(!checked&&selected===id){selected="";result=null;selectedKeys=[];}}
    catch(cause){error=String(cause);}finally{busy=false;}
  }
  type Result=NativeQueryResult;
  let selected=$state("");
  let kind=$state("");
  let result=$state<Result|null>(null);
  let observedAt=0;
  let selectedKeys=$state<string[]>([]);
  let resultPage=$state(1);
  const pageSize=100;
  const visibleRows=$derived((result?.packages??[]).slice((resultPage-1)*pageSize,resultPage*pageSize));
  const importable=$derived(result&&kind==="installed"&&result.manager===selected&&managerEnabled(enabled,result.manager)?uniqueInventoryIdentities(result):[]);
  const importableKeys=$derived(new Set(importable.map(packageIdentityKey)));
  const existingKeys=$derived(new Set(existing.map(url=>{try{return packageUrlKey(url);}catch{return url;}})));
  async function importSelected(){
    if((!onImport&&!onObserve)||busy||!selectedKeys.length||(single&&selectedKeys.length!==1))return;
    busy=true;error="";
    try{
      if(onObserve&&result&&kind==="installed"){
        if(!observedAt||!managerEnabled(enabled,result.manager)||result.manager!==selected)throw Error("Inventory selection changed; scan again.");
        const rows=packageObservations(result).filter(row=>selectedKeys.includes(row.nativeId));
        if(rows.length!==selectedKeys.length)throw Error("Inventory selection changed; scan again.");
        await onObserve(rows,observedAt);
      }
      else if(onImport){
        const reviewed=importable.filter(row=>selectedKeys.includes(packageIdentityKey(row))&&!existingKeys.has(packageIdentityKey(row)));
        if(reviewed.length!==selectedKeys.length||reviewed.length>100)throw Error("Inventory selection changed; scan again.");
        await onImport(reviewed.map(row=>({...row})));
      }
      selectedKeys=[];
    }
    catch(cause){error=String(cause);}finally{busy=false;}
  }
  let managers=$state<Manager[]>([]);
  let busy=$state(false);
  let loaded=$state(false);
  let query=$state("");
  let error=$state("");
  let requestId=$state<string|null>(null);
  let discarded=$state(false),cancelPending=$state(false),disposed=false;
  async function cancel(){
    const id=requestId;if(!id||cancelPending)return;
    discarded=true;cancelPending=true;error="";
    try{await invoke("cancel_package_query",{requestId:id});}
    catch(cause){if(!disposed&&requestId===id)error=String(cause);}
    finally{if(!disposed&&requestId===id)cancelPending=false;}
  }
  onDestroy(()=>{disposed=true;const id=requestId;requestId=null;if(id)void invoke("cancel_package_query",{requestId:id}).catch(cause=>console.error("Could not cancel disposed package query",cause));});
  const manager=$derived(managers.find(row=>row.id===selected));
  async function discover(){
    if(busy)return;busy=true;error="";discarded=false;result=null;selectedKeys=[];resultPage=1;
    try{managers=await invoke<Manager[]>("discover_package_managers");loaded=true;if(!managers.some(row=>row.id===selected&&row.executableFound&&managerEnabled(enabled,row.id)))selected="";}
    catch(cause){error=String(cause);}finally{busy=false;}
  }
  async function run(next:"version"|"installed"|"updates"|"search"){
    if(busy||!manager?.capabilities.includes(next)||!managerEnabled(enabled,selected))return;
    busy=true;error="";discarded=false;cancelPending=false;result=null;selectedKeys=[];resultPage=1;kind=next;
    const id=crypto.randomUUID(),requestedManager=selected,started=Date.now();requestId=id;observedAt=0;
    try{const response=await invoke<Result>("query_package_manager",{manager:requestedManager,request:next==="search"?{kind:next,query:query.trim()}:{kind:next},requestId:id});if(!disposed&&requestId===id&&!discarded){if(response.manager!==requestedManager||!managerEnabled(enabled,requestedManager))throw Error("Package inventory no longer matches the selected manager.");result=response;observedAt=started;}}
    catch(cause){if(!disposed&&requestId===id&&!discarded)error=String(cause);}finally{if(!disposed&&requestId===id){requestId=null;cancelPending=false;busy=false;}}
  }
</script>
<div class="native-manager">
  <p>{t("nativeManagers.description")}</p>
  <button type="button" disabled={busy} onclick={discover}>{t("nativeManagers.discover")}</button>
  {#if busy}<p role="status">{t("settingsPage.working")}</p>{/if}
  {#if requestId}<button type="button" disabled={cancelPending} onclick={cancel}>{t("nativeManagers.cancelQuery")}</button>{/if}
  {#if discarded}<p role="status">{t(requestId?"nativeManagers.discardingQuery":"nativeManagers.queryDiscarded")}</p>{/if}
  {#if loaded}
    {#if configure}<p>{t("nativeManagers.enableHint")}</p>{#each managers.filter(row=>row.platformSupported) as row}<label class="manager-toggle"><input type="checkbox" checked={managerEnabled(enabled,row.id)} disabled={busy||(!row.executableFound&&!managerEnabled(enabled,row.id))} onchange={event=>toggle(row.id,event.currentTarget.checked)}/>{row.id} — {row.executableFound?t("nativeManagers.found"):t("nativeManagers.missing")}</label>{/each}{/if}
    {#if !enabled.length}<p>{t("nativeManagers.enableHint")}</p>{/if}
    <label>{t("nativeManagers.manager")}
      <select bind:value={selected} disabled={busy} onchange={()=>{result=null;selectedKeys=[];error="";discarded=false;}}>
        <option value="">{t("nativeManagers.choose")}</option>
        {#each managers.filter(row=>row.platformSupported&&managerEnabled(enabled,row.id)&&(!single||nativeMigrationBinding(row.id)!==null)) as row}
          <option value={row.id} disabled={!row.executableFound}>{row.id} — {row.executableFound ? t("nativeManagers.found") : t("nativeManagers.missing")}</option>
        {/each}
      </select>
    </label>
    {#if manager}
      {#if manager.id==="aur"}<p>{t("nativeManagers.aurForeignHint")}</p>{/if}
      <div class="controls">
        {#if manager.capabilities.includes("version")}<button type="button" disabled={busy} onclick={()=>run("version")}>{t("nativeManagers.version")}</button>{/if}
        {#if manager.capabilities.includes("installed")}<button type="button" disabled={busy} onclick={()=>run("installed")}>{t("nativeManagers.installed")}</button>{/if}
        {#if manager.capabilities.includes("updates")}<button type="button" disabled={busy} onclick={()=>run("updates")}>{t("nativeManagers.updates")}</button>{/if}
      </div>
      {#if manager.capabilities.includes("search")}
        <form onsubmit={event=>{event.preventDefault();void run("search");}}>
          <label>{t("nativeManagers.query")}<input bind:value={query} maxlength="128" disabled={busy}/></label>
          <button type="submit" disabled={busy||!query.trim()}>{t("nativeManagers.search")}</button>
        </form>
      {/if}
      {#if Object.keys(manager.operations).length}<p>{Object.entries(manager.operations).map(([scope,ops])=>scope+": "+ops.join(", ")).join(" · ")}</p>{:else}<p>{t("nativeManagers.readOnly")}</p>{/if}
      {#if !manager.capabilities.length}<p>{t("nativeManagers.unsupported")}</p>{/if}
    {/if}
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if result}
    {#if kind==="version"}<p>{result.version}</p>
    {:else}
      <p>{t("nativeManagers.count",{count:result.packages.length})}{result.truncated?" — "+t("nativeManagers.truncated"):""}</p>
      {#if result.packages.length>pageSize}<div class="controls"><button type="button" disabled={busy||resultPage<=1} onclick={()=>resultPage--}>{t("repositorySearch.previous")}</button><span>{t("repositorySearch.page",{page:resultPage})}</span><button type="button" disabled={busy||resultPage*pageSize>=result.packages.length} onclick={()=>resultPage++}>{t("repositorySearch.next")}</button></div>{/if}
      <div class="rows" role="region" aria-label={t("nativeManagers.results")}>
        {#each visibleRows as pkg}
          {@const identity=identityFromRow(result.manager,pkg)}
          <div class="package">{#if (onImport||onObserve) && kind==="installed" && identity && importableKeys.has(packageIdentityKey(identity))}<label><input type="checkbox" checked={selectedKeys.includes(packageIdentityKey(identity))} onchange={event=>selectedKeys=toggleInventorySelection(selectedKeys,packageIdentityKey(identity),event.currentTarget.checked,single)} disabled={busy||existingKeys.has(packageIdentityKey(identity))||selectedKeys.length>=100&&!selectedKeys.includes(packageIdentityKey(identity))}/><strong>{pkg.id}</strong></label>{:else}<strong>{pkg.id}</strong>{/if}<span>{[pkg.version,pkg.source,pkg.scope,pkg.variant,pkg.channel,pkg.repository].filter(Boolean).join(" · ")}</span>{#if result.manager==="aur"&&["foreign","aur"].includes(pkg.source??"")}{#key pkg.id}<AurReview id={pkg.id} disabled={busy||!managerEnabled(enabled,"aur")}/>{/key}{/if}</div>
        {/each}
      </div>
      {#if (onImport||onObserve) && kind==="installed" && importable.length}<button type="button" disabled={busy||!selectedKeys.length} onclick={importSelected}>{onObserve?t("localInventory.importCount",{count:selectedKeys.length}):single?t("nativeManagers.migrationTitle"):t("nativeManagers.importSelected",{count:selectedKeys.length})}</button>{/if}
      {#if onObserve}<p>{t("localInventory.managerHint")}</p>{:else if onImport}<p>{t("nativeManagers.importHint")}</p>{/if}
    {/if}
  {/if}
</div>
<style>
  .native-manager{display:grid;gap:12px}.controls,form{display:flex;gap:8px;align-items:end;flex-wrap:wrap}
  .manager-toggle{display:flex;align-items:center;gap:8px}label{display:grid;gap:4px}select,input,button{font:inherit;padding:7px 10px;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text)}
  button:disabled{opacity:.55}button,input,select{min-width:0;max-width:100%}button:focus-visible,input:focus-visible,select:focus-visible{outline:2px solid var(--accent);outline-offset:2px}.rows{display:grid;gap:0}.package{display:flex;gap:8px;justify-content:space-between;overflow-wrap:anywhere;padding:6px;border-bottom:1px solid var(--border)}.package span{color:var(--muted)}
</style>
