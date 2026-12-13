<script lang="ts">
 import {onDestroy,onMount,tick} from "svelte";
 import {guiShutdown} from "#lib/guiShutdown";
 import {inventoryResponseAllowed} from "#lib/inventoryRequest";
 import {page as routePage} from "$app/state";
 import {startupViewCache,startupRowsForView,acceptStartupScan,type StartupSection} from "#lib/startupView";
 import {invoke} from "@tauri-apps/api/core";
 import {confirm} from "@tauri-apps/plugin-dialog";
 import {startupContractVersion,startupAdapterComplete,startupRows,startupFilterOptions,startupFilterFields,startupSourceFilter,replaceStartupEntry,canToggleStartup,canControlStartupRuntime,type StartupEntry,type StartupInventory,type StartupFilters} from "#lib/startupContract";
 import {t} from "#lib/i18n";
 const cached=startupViewCache.read();
 let result=$state<StartupInventory|null>(cached?.result??null),query=$state(cached?.query??""),section=$state<StartupSection>(cached?.section??"all"),error=$state(""),request=$state<string|null>(null),mutating=$state(false);
 let stale=$state(!!cached?.result),cancelledRefresh=$state(false),scrollArea=$state<HTMLDivElement>();
 let scrollTop=cached?.scrollTop??0;
 let disposed=false;
 let cancelling=$state(false);
 onMount(()=>guiShutdown.register({check:()=>mutating?"busy":undefined}));
 type StartupHistory={attempt:string;adapter:string;entryId:string;action:string;before:string;after:string;at:number;outcome:string};
 let historyOpen=$state(false),historyBusy=$state(false),historyRows=$state<StartupHistory[]>([]),historyError=$state("");
 let historyReload=false;
 const historyPending=$derived(historyRows.filter(row=>row.outcome==="reconciliation-required").length);
 async function loadHistory(){
  if(disposed)return;
  if(historyBusy){historyReload=true;return;}
  historyBusy=true;historyError="";
  try{const rows=await invoke<StartupHistory[]>("startup_history");if(!disposed)historyRows=rows.slice().reverse();}
  catch(e){if(!disposed){historyError=String(e);historyOpen=true;}}
  finally{historyBusy=false;if(historyReload&&!disposed){historyReload=false;void loadHistory();}}
 }
 onMount(()=>{void loadHistory();});
 function toggleHistory(){historyOpen=!historyOpen;if(historyOpen)void loadHistory();}
 async function acknowledgeHistory(row:StartupHistory){if(historyBusy||mutating||request||row.outcome!=="reconciliation-required")return;mutating=true;historyError="";try{if(!await confirm(t("startup.historyAcknowledgeConfirm"),{title:t("startup.historyTitle")} )||disposed)return;await invoke("startup_acknowledge_history",{attempt:row.attempt});if(!disposed)stale=!!result;}catch(e){if(!disposed)historyError=String(e);}finally{mutating=false;if(!disposed)void loadHistory();}}
 let nativeSettings=$state(false),includeDiagnostics=$state(cached?.includeDiagnostics??false);
 onMount(()=>{void tick().then(()=>{if(!disposed&&scrollArea)scrollArea.scrollTop=cached?.scrollTop??0;});void invoke<{os:string}>("get_platform").then(p=>{if(!disposed)nativeSettings=["windows","macos"].includes(p.os);}).catch(e=>{if(!disposed)error=String(e);});});
 async function openNativeSettings(){if(request||mutating||disposed)return;mutating=true;stale=!!result;error="";try{await invoke("startup_open_native_settings");}catch(e){if(!disposed)error=String(e);}finally{mutating=false;}}
 let page=$state(cached?.page??1);const pageSize=100;
 let filters=$state<StartupFilters>(cached?.filters??{});
 let previousFilterKey:string|undefined;
 let previousSourceFocus:string|undefined;
 $effect(()=>{const id=startupSourceFilter(routePage.url.searchParams.get("source"));if(id!==previousSourceFocus){previousSourceFocus=id;filters={...filters,sourceId:id||undefined};}});
 const allRows=$derived(startupRows(result,"all",""));
 const rows=$derived(startupRowsForView(result,section,query,filters,stale));
 const filterCount=$derived(startupFilterFields.filter(field=>!!filters[field]).length+(filters.ownership?1:0));
 const visible=$derived(rows.slice((page-1)*pageSize,page*pageSize));
 $effect(()=>{const key=JSON.stringify([query,section,filters]);if(previousFilterKey!==undefined&&key!==previousFilterKey)page=1;previousFilterKey=key;});
 $effect(()=>{if(page>Math.max(1,Math.ceil(rows.length/pageSize)))page=Math.max(1,Math.ceil(rows.length/pageSize));});
 async function refresh(){
  if(request||mutating)return;
  const id=crypto.randomUUID();request=id;error="";cancelling=false;cancelledRefresh=false;stale=!!result;
  try{const response=await invoke<StartupInventory>("startup_inventory",{requestId:id,includeDiagnostics});if(inventoryResponseAllowed(request,id,cancelling,disposed)){if(response?.contractVersion!==startupContractVersion)throw Error(t("startup.unsupported"));const next=acceptStartupScan(result,response);result=next.result;stale=next.stale;cancelledRefresh=next.cancelled&&next.stale;}}
  catch(e){if(inventoryResponseAllowed(request,id,cancelling,disposed))error=String(e);}
  finally{if(request===id){request=null;cancelling=false;}}
 }
 async function cancel(){const id=request;if(!id||cancelling)return;cancelling=true;cancelledRefresh=true;stale=!!result;await invoke("cancel_startup_inventory",{requestId:id}).catch(e=>{if(!disposed&&request===id)error=String(e);});}
 onDestroy(()=>{disposed=true;startupViewCache.save({result:$state.snapshot(result),query,section,filters:$state.snapshot(filters),page,scrollTop,includeDiagnostics});void cancel();});
 async function review(row:StartupEntry){
  if(request||mutating||stale||!row.canReview)return;mutating=true;error="";
  try{const updated=await invoke<StartupEntry>("startup_review_entry",{adapter:row.adapter,id:row.id});if(!disposed&&result){if(!updated.canToggle&&!updated.runtimeActions?.length)throw Error(t("operations.notCompleted"));result=replaceStartupEntry(result,row,updated);}}
  catch(e){if(!disposed){error=String(e);stale=!!result;}}finally{mutating=false;}
 }
 async function runtimeAction(row:StartupEntry,action:string){
  if(request||mutating||stale||!canControlStartupRuntime(row,action))return;
  mutating=true;error="";
  try{
   if(!await confirm(t("startup.runtimeConfirm",{name:row.name,action:t("startup.runtimeActions."+action)}),{title:t("startup.title")}))return;
   if(disposed)return;
   const updated=await invoke<StartupEntry>("startup_runtime_action",{adapter:row.adapter,id:row.id,revision:row.revision,expectedRuntime:row.runtime,action});
   if(!disposed&&result){if(updated.configured!==row.configured||updated.revision!==row.revision||updated.trigger!==row.trigger||updated.runtime!==(action==="stop"?"inactive":"active"))throw Error(t("operations.notCompleted"));result=replaceStartupEntry(result,row,updated);}
  }catch(e){if(!disposed){error=String(e);stale=!!result;}}
  finally{mutating=false;if(!disposed)void loadHistory();}
 }
 async function toggle(row:StartupEntry){
  if(request||mutating||stale||!canToggleStartup(row))return;
  const enabled=row.configured==="disabled";mutating=true;error="";
  try{
   if(!await confirm(t("startup.confirm",{name:row.name,from:row.configured,to:enabled?"enabled":"disabled"}),{title:t("startup.title")}))return;
   if(disposed)return;
   const updated=await invoke<StartupEntry>("startup_set_enabled",{adapter:row.adapter,id:row.id,revision:row.revision,enabled});
   if(!disposed&&result){if(updated.configured!==(enabled?"enabled":"disabled"))throw Error(t("operations.notCompleted"));result=replaceStartupEntry(result,row,updated,true);}
  }catch(e){if(!disposed){error=String(e);stale=!!result;}}
  finally{mutating=false;if(!disposed)void loadHistory();}
 }
</script>
<main class="startup native-controls">
 <header><div class="heading"><a class="back" href="/" aria-label={t("dialogs.backToApps")}><span aria-hidden="true">←</span> {t("dialogs.backToApps")}</a><h1>{t("startup.title")}</h1></div><div class="controls"><button type="button" disabled={!!request||mutating} onclick={refresh}>{t("startup.scan")}</button>{#if request}<button type="button" disabled={cancelling} onclick={cancel}>{t("nativeManagers.cancelQuery")}</button><span role="status">{t(cancelling?"settingsPage.cancelling":"settingsPage.working")}</span>{/if}</div></header>
 <div class="content" bind:this={scrollArea} onscroll={event=>{scrollTop=event.currentTarget.scrollTop;}}>
 <p class="status">{t("startup.description")}</p>
 <button type="button" aria-expanded={historyOpen} onclick={toggleHistory}>{t("startup.historyTitle")}{#if historyPending} · {t("startup.historyUncertain")} ({historyPending}){/if}</button>
 {#if historyOpen}<section class="filter-panel"><p class="status">{t("startup.historyHint")}</p><button type="button" disabled={historyBusy||mutating} onclick={loadHistory}>{t("startup.historyRefresh")}</button>{#if historyError}<p role="alert">{historyError}</p>{/if}{#if historyBusy}<p role="status">{t("settingsPage.working")}</p>{:else if !historyRows.length&&!historyError}<p>{t("startup.historyEmpty")}</p>{/if}{#each historyRows as row (row.attempt)}<article><div><strong>{row.adapter} · {row.entryId}</strong><p>{new Date(row.at).toLocaleString()}</p></div><div><p>{row.action}: {row.before} → {row.after}</p><p>{t(row.outcome==="completed"?"startup.historyCompleted":row.outcome==="reviewed"?"startup.historyReviewed":"startup.historyUncertain")}</p>{#if row.outcome==="reconciliation-required"}<button type="button" disabled={historyBusy||mutating||!!request} onclick={()=>acknowledgeHistory(row)}>{t("startup.historyAcknowledge")}</button>{/if}</div></article>{/each}</section>{/if}
 <div class="controls">{#if nativeSettings}<button type="button" disabled={!!request||mutating} onclick={openNativeSettings}>{t("startup.nativeSettings")} ↗</button><label class="check"><input type="checkbox" checked={includeDiagnostics} onchange={event=>{includeDiagnostics=event.currentTarget.checked;stale=!!result;}} disabled={!!request||mutating}/>{t("startup.diagnostics")}</label>{/if}<input aria-label={t("startup.filter")} placeholder={t("startup.filter")} bind:value={query}/><select aria-label={t("startup.section")} bind:value={section}><option value="all">{t("startup.all")}</option><option value="application">{t("startup.applications")}</option><option value="service">{t("startup.services")}</option></select></div>
 {#if filters.sourceId}<p role="status">{t("startup.sourceFocus",{id:filters.sourceId})} <button type="button" onclick={()=>filters={...filters,sourceId:undefined}}>{t("startup.clearSourceFocus")}</button></p>{/if}
 {#if error}<p role="alert">{error}</p>{/if}
 {#if cancelledRefresh}<p role="status">{t("startup.cancelledRefresh")}</p>{/if}
 {#if stale}<p class="notice" role="status">{t("startup.cachedResults")}</p>{/if}
 {#if result}
  <details class="filter-panel"><summary>{t("startup.moreFilters")}{#if filterCount} ({filterCount}){/if}</summary><div class="controls">
   {#each startupFilterFields as field}<label>{t("startup.filters."+field)}<select value={filters[field]??""} onchange={event=>filters={...filters,[field]:event.currentTarget.value}}><option value="">{t("startup.all")}</option>{#each startupFilterOptions(allRows,field) as value}<option {value}>{value}</option>{/each}</select></label>{/each}
   <label>{t("startup.filters.ownership")}<select bind:value={filters.ownership}><option value="">{t("startup.all")}</option><option value="tracked">{t("startup.filters.tracked")}</option><option value="unmatched">{t("startup.filters.unmatched")}</option></select></label>
   <button type="button" onclick={()=>{filters={};query="";section="all";}}>{t("startup.filters.reset")}</button>
  </div></details>
  {#if result.cancelled}<p role="status">{t("localInventory.cancelled",{count:allRows.length})}</p>{/if}
  <details class="filter-panel"><summary>{t("startup.inventorySources")}</summary>{#each result.adapters as adapter}<p class="status">{adapter.adapter}: {startupAdapterComplete(result,adapter)?t("startup.complete"):t("startup.partial")} {adapter.error??""}</p>{/each}</details>
  <p>{t("startup.entryCount",{count:rows.length,total:allRows.length})}</p>{#if rows.length>pageSize}<div class="controls"><button type="button" disabled={page<=1} onclick={()=>page--}>{t("repositorySearch.previous")}</button><span>{t("repositorySearch.page",{page})}</span><button type="button" disabled={page*pageSize>=rows.length} onclick={()=>page++}>{t("repositorySearch.next")}</button></div>{/if}
  {#if !rows.length}<p role="status">{t("startup.filters.empty")}</p>{/if}
  {#each visible as row (JSON.stringify([row.adapter,row.id]))}
   <article><div><strong>{row.name}</strong><p class="status">{row.scope} · {row.trigger}</p><details class="technical"><summary>{t("startup.technicalDetails")}</summary><p>{row.adapter}</p><p>{row.id}</p>{#if row.target}<p>{row.target}</p>{/if}</details>{#if row.trackedSourceId}<p>{t("startup.trackedApp",{name:row.trackedSourceName??row.trackedSourceId})}</p>{/if}</div><div><p>{t("startup.configured")}: {row.configured}</p><p>{t("startup.runtime")}: {row.runtime}</p>{#if canToggleStartup(row)}<button type="button" disabled={!!request||mutating} onclick={()=>toggle(row)}>{t(row.configured==="disabled"?"startup.enable":"startup.disable")}</button>{:else if row.canReview}<button type="button" disabled={!!request||mutating} onclick={()=>review(row)}>{t("startup.review")}</button><p>{row.limitation??""}</p>{:else if !stale&&row.limitation}<p class="status">{row.limitation}</p>{/if}{#each row.runtimeActions??[] as action}{#if canControlStartupRuntime(row,action)}<button type="button" disabled={!!request||mutating} onclick={()=>runtimeAction(row,action)}>{t("startup.runtimeActions."+action)}</button>{/if}{/each}</div></article>
  {/each}
 {/if}
 </div>
</main>
<style>
 .startup{box-sizing:border-box;max-width:980px;height:var(--workspace-height,100dvh);margin:auto;padding:0 20px;display:flex;flex-direction:column;min-width:0}
 header{flex:none;padding:16px 0 12px;border-bottom:1px solid var(--border);display:flex;flex-wrap:wrap;justify-content:space-between;align-items:center;gap:12px}
 .heading{min-width:0}h1{font-size:clamp(20px,3vw,26px);margin:6px 0 0;overflow-wrap:anywhere}
 .back{display:inline-flex;align-items:center;gap:6px;color:var(--text);text-decoration:none;font-size:13px}
 .content{flex:1;min-height:0;min-width:0;overflow:auto;display:flex;flex-direction:column;gap:12px;padding:12px 4px 20px;scrollbar-gutter:stable}
 .content > :global(*){flex-shrink:0}
 .controls{display:flex;flex-wrap:wrap;gap:8px;align-items:center}
 article{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(220px,100%),1fr));gap:16px;border:1px solid var(--border);border-radius:10px;padding:12px;overflow-wrap:anywhere}
 article>div{min-width:0}article button{margin:4px 4px 0 0}
 p{margin:4px 0}.status{color:var(--muted);font-size:13px;overflow-wrap:anywhere}
 .notice,.filter-panel{border:1px solid var(--border);border-radius:10px;padding:10px 12px}.filter-panel .controls{margin-top:10px}
 summary{cursor:pointer;overflow-wrap:anywhere}.technical{color:var(--muted);font-size:12px;margin:6px 0}
 label{display:grid;gap:4px;font-size:13px;color:var(--muted);min-width:0}.check{display:inline-flex;align-items:center;gap:6px}.check input{margin:0;flex:none}

 input[type=checkbox]{width:16px;height:16px;padding:0;accent-color:var(--accent,currentColor)}
</style>
