<script lang="ts">
 import {onDestroy,onMount} from "svelte";
 import {invoke} from "@tauri-apps/api/core";
 import {confirm} from "@tauri-apps/plugin-dialog";
 import {startupContractVersion,startupAdapterComplete,startupRows,startupFilterOptions,startupFilterFields,startupSourceFilter,replaceStartupEntry,canToggleStartup,canControlStartupRuntime,type StartupEntry,type StartupInventory,type StartupFilters} from "#lib/startupContract";
 import {t} from "#lib/i18n";
 let result=$state<StartupInventory|null>(null),query=$state(""),section=$state<"all"|"application"|"service">("all"),error=$state(""),request=$state<string|null>(null),mutating=$state(false);
 let disposed=false;
 let nativeSettings=$state(false),includeDiagnostics=$state(false);
 onMount(()=>{const id=startupSourceFilter(new URLSearchParams(location.search).get("source"));if(id)filters={sourceId:id};void invoke<{os:string}>("get_platform").then(p=>{if(!disposed)nativeSettings=["windows","macos"].includes(p.os);}).catch(()=>{});});
 async function openNativeSettings(){try{await invoke("startup_open_native_settings");}catch(e){if(!disposed)error=String(e);}}
 let page=$state(1);const pageSize=100;
 let filters=$state<StartupFilters>({});
 const allRows=$derived(startupRows(result,"all",""));
 const rows=$derived(startupRows(result,section,query,filters));
 const visible=$derived(rows.slice((page-1)*pageSize,page*pageSize));
 $effect(()=>{query;section;JSON.stringify(filters);page=1;});
 $effect(()=>{if(page>Math.max(1,Math.ceil(rows.length/pageSize)))page=Math.max(1,Math.ceil(rows.length/pageSize));});
 async function refresh(){
  if(request||mutating)return;
  const id=crypto.randomUUID();request=id;error="";result=null;
  try{const response=await invoke<StartupInventory>("startup_inventory",{requestId:id,includeDiagnostics});if(!disposed&&request===id){if(response.contractVersion!==startupContractVersion)throw Error(t("startup.unsupported"));result=response;}}
  catch(e){if(!disposed&&request===id)error=String(e);}
  finally{if(request===id)request=null;}
 }
 async function cancel(){if(request)await invoke("cancel_startup_inventory",{requestId:request}).catch(e=>{if(!disposed)error=String(e);});}
 onDestroy(()=>{disposed=true;void cancel();});
 async function review(row:StartupEntry){
  if(request||mutating||!row.canReview)return;mutating=true;error="";
  try{const updated=await invoke<StartupEntry>("startup_review_entry",{adapter:row.adapter,id:row.id});if(!disposed&&result){if(!updated.canToggle&&!updated.runtimeActions?.length)throw Error(t("operations.notCompleted"));result=replaceStartupEntry(result,row,updated);}}
  catch(e){if(!disposed){error=String(e);result=null;}}finally{mutating=false;}
 }
 async function runtimeAction(row:StartupEntry,action:string){
  if(request||mutating||!canControlStartupRuntime(row,action))return;
  mutating=true;error="";
  try{
   if(!await confirm(t("startup.runtimeConfirm",{name:row.name,action:t("startup.runtimeActions."+action)}),{title:t("startup.title")}))return;
   if(disposed)return;
   const updated=await invoke<StartupEntry>("startup_runtime_action",{adapter:row.adapter,id:row.id,revision:row.revision,expectedRuntime:row.runtime,action});
   if(!disposed&&result){if(updated.configured!==row.configured||updated.revision!==row.revision||updated.trigger!==row.trigger||updated.runtime!==(action==="stop"?"inactive":"active"))throw Error(t("operations.notCompleted"));result=replaceStartupEntry(result,row,updated);}
  }catch(e){if(!disposed){error=String(e);result=null;}}
  finally{mutating=false;}
 }
 async function toggle(row:StartupEntry){
  if(request||mutating||!canToggleStartup(row))return;
  const enabled=row.configured==="disabled";mutating=true;error="";
  try{
   if(!await confirm(t("startup.confirm",{name:row.name,from:row.configured,to:enabled?"enabled":"disabled"}),{title:t("startup.title")}))return;
   if(disposed)return;
   const updated=await invoke<StartupEntry>("startup_set_enabled",{adapter:row.adapter,id:row.id,revision:row.revision,enabled});
   if(!disposed&&result){if(updated.configured!==(enabled?"enabled":"disabled"))throw Error(t("operations.notCompleted"));result=replaceStartupEntry(result,row,updated,true);}
  }catch(e){if(!disposed){error=String(e);result=null;}}
  finally{mutating=false;}
 }
</script>
<main class="startup">
 <header><a href="/">{t("dialogs.backToApps")}</a><h1>{t("startup.title")}</h1><p>{t("startup.description")}</p></header>
 <div class="controls"><button type="button" disabled={!!request||mutating} onclick={refresh}>{t("startup.scan")}</button>{#if nativeSettings}<button type="button" disabled={!!request||mutating} onclick={openNativeSettings}>{t("startup.nativeSettings")} ↗</button><label><input type="checkbox" bind:checked={includeDiagnostics} disabled={!!request||mutating}/>{t("startup.diagnostics")}</label>{/if}{#if request}<button type="button" onclick={cancel}>{t("nativeManagers.cancelQuery")}</button><span role="status">{t("settingsPage.working")}</span>{/if}<input aria-label={t("startup.filter")} placeholder={t("startup.filter")} bind:value={query}/><select aria-label={t("startup.section")} bind:value={section}><option value="all">{t("startup.all")}</option><option value="application">{t("startup.applications")}</option><option value="service">{t("startup.services")}</option></select></div>
 {#if filters.sourceId}<p role="status">{t("startup.sourceFocus",{id:filters.sourceId})} <button type="button" onclick={()=>filters={...filters,sourceId:undefined}}>{t("startup.clearSourceFocus")}</button></p>{/if}
 {#if error}<p role="alert">{error}</p>{/if}
 {#if result}
  <div class="controls">
   {#each startupFilterFields as field}<label>{t("startup.filters."+field)}<select value={filters[field]??""} onchange={event=>filters={...filters,[field]:event.currentTarget.value}}><option value="">{t("startup.all")}</option>{#each startupFilterOptions(allRows,field) as value}<option {value}>{value}</option>{/each}</select></label>{/each}
   <label>{t("startup.filters.ownership")}<select bind:value={filters.ownership}><option value="">{t("startup.all")}</option><option value="tracked">{t("startup.filters.tracked")}</option><option value="unmatched">{t("startup.filters.unmatched")}</option></select></label>
   <button type="button" onclick={()=>{filters={};query="";section="all";}}>{t("startup.filters.reset")}</button>
  </div>
  {#if result.cancelled}<p role="status">{t("localInventory.cancelled",{count:allRows.length})}</p>{/if}
  {#each result.adapters as adapter}<p class="status">{adapter.adapter}: {startupAdapterComplete(result,adapter)?t("startup.complete"):t("startup.partial")} {adapter.error??""}</p>{/each}
  <p>{t("nativeManagers.count",{count:rows.length})}</p>{#if rows.length>pageSize}<div class="controls"><button type="button" disabled={page<=1} onclick={()=>page--}>{t("repositorySearch.previous")}</button><span>{t("repositorySearch.page",{page})}</span><button type="button" disabled={page*pageSize>=rows.length} onclick={()=>page++}>{t("repositorySearch.next")}</button></div>{/if}
  {#if !rows.length}<p role="status">{t("startup.filters.empty")}</p>{/if}
  {#each visible as row (JSON.stringify([row.adapter,row.id]))}
   <article><div><strong>{row.name}</strong><p>{row.adapter} · {row.scope} · {row.trigger}</p><p>{row.id}</p>{#if row.trackedSourceId}<p>{t("startup.trackedApp",{name:row.trackedSourceName??row.trackedSourceId})}</p>{/if}{#if row.target}<p>{row.target}</p>{/if}</div><div><p>{t("startup.configured")}: {row.configured}</p><p>{t("startup.runtime")}: {row.runtime}</p>{#if canToggleStartup(row)}<button type="button" disabled={!!request||mutating} onclick={()=>toggle(row)}>{t(row.configured==="disabled"?"startup.enable":"startup.disable")}</button>{:else if row.canReview}<button type="button" disabled={!!request||mutating} onclick={()=>review(row)}>{t("startup.review")}</button><p>{row.limitation??""}</p>{:else}<p>{row.limitation??t("startup.partial")}</p>{/if}{#each row.runtimeActions??[] as action}{#if canControlStartupRuntime(row,action)}<button type="button" disabled={!!request||mutating} onclick={()=>runtimeAction(row,action)}>{t("startup.runtimeActions."+action)}</button>{/if}{/each}</div></article>
  {/each}
 {/if}
</main>
<style>
 .startup{max-width:980px;margin:auto;padding:20px;display:grid;gap:12px}.controls{display:flex;flex-wrap:wrap;gap:8px;align-items:center}article{display:grid;grid-template-columns:repeat(auto-fit,minmax(220px,1fr));gap:16px;border:1px solid var(--border);border-radius:10px;padding:12px;overflow-wrap:anywhere}p{margin:4px 0}.status{color:var(--muted)}label{display:grid;gap:4px;font-size:13px;color:var(--muted)}button,input,select{font:inherit;padding:8px;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text)}button:disabled{opacity:.5}
</style>
