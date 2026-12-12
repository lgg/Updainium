<script lang="ts">
 import {onMount,onDestroy} from "svelte";
 import {guiShutdown} from "#lib/guiShutdown";
 import {inventoryResponseAllowed} from "#lib/inventoryRequest";
 import {invoke} from "@tauri-apps/api/core";
 import {listen} from "@tauri-apps/api/event";
 import {confirm} from "@tauri-apps/plugin-dialog";
 import {storageTotals,storageBytes,maxCacheCleanupSelection,cacheTotalBytes,cachePage,reviewedCacheSelection,type StorageInventory,type CachePreview} from "#lib/storageModel";
 import {t} from "#lib/i18n";
 let result=$state<StorageInventory|null>(null),preview=$state<CachePreview|null>(null),request=$state<string|null>(null),busy=$state(false),selected=$state<string[]>([]),error=$state(""),message=$state(""),progress=$state({completed:0,total:0});
 let disposed=false;
 let cancelling=$state(false);
 onMount(()=>guiShutdown.register({check:()=>busy?"busy":undefined}));
 const totals=$derived(storageTotals(result?.apps??[]));
 const chosen=$derived(preview?.entries.filter(e=>selected.includes(e.fileName))??[]);
 let cacheQuery=$state(""),cachePageNumber=$state(1),selectedOnly=$state(false);
 const visibleCache=$derived(cachePage(selectedOnly?chosen:preview?.entries??[],selectedOnly?"":cacheQuery,cachePageNumber));
 $effect(()=>{cacheQuery;selectedOnly;cachePageNumber=1;});
 onMount(()=>{let stop:(()=>void)|undefined;void listen<{requestId:string;completed:number;total:number}>("storage-progress",e=>{if(!disposed&&!cancelling&&e.payload.requestId===request)progress=e.payload;}).then(fn=>{if(disposed)fn();else stop=fn;}).catch(e=>{if(!disposed)error=String(e);});return()=>stop?.();});
 async function cancel(){const id=request;if(!id||cancelling)return;cancelling=true;if(!disposed)result={apps:[],complete:false,cancelled:true};await invoke("cancel_storage_inventory",{requestId:id}).catch(e=>{if(!disposed&&request===id)error=String(e);});}
 onDestroy(()=>{disposed=true;void cancel();});
 async function scan(verifyFiles:boolean){
  if(request||busy)return;const id=crypto.randomUUID();request=id;cancelling=false;result=null;error="";progress={completed:0,total:0};
  try{const data=await invoke<StorageInventory>("storage_inventory",{requestId:id,verifyFiles});if(inventoryResponseAllowed(request,id,cancelling,disposed)){if(!data||!Array.isArray(data.apps)||typeof data.complete!=="boolean"||typeof data.cancelled!=="boolean")throw Error("Invalid storage inventory response.");result=data.cancelled?{...data,complete:false}:data;}}catch(e){if(inventoryResponseAllowed(request,id,cancelling,disposed))error=String(e);}finally{if(request===id){request=null;cancelling=false;}}
 }
 async function cache(){
  if(request||busy)return;busy=true;error="";message="";preview=null;selected=[];selectedOnly=false;cacheQuery="";cachePageNumber=1;
  try{const data=await invoke<CachePreview>("cache_cleanup_preview");if(!disposed)preview=data;}catch(e){if(!disposed)error=String(e);}finally{busy=false;}
 }
 async function cleanup(){
  if(!preview?.complete||!selectedOnly||!chosen.length||chosen.length>maxCacheCleanupSelection||request||busy)return;busy=true;error="";message="";
  try{const reviewed=reviewedCacheSelection(preview,selected);if(!await confirm(t("storage.confirm",{count:reviewed.length,size:storageBytes(reviewed.reduce((sum,e)=>sum+e.bytes,0))})+"\n\n"+reviewed.map(e=>e.fileName+" · "+storageBytes(e.bytes)+(e.recoveryKind?" · "+t("storage.recovery."+e.recoveryKind):"")).join("\n"),{title:t("storage.cache")}))return;if(disposed)return;const data=await invoke<{removed:number;freedBytes:number;failed:number}>("cache_cleanup_selected",{entries:reviewed});if(!disposed){preview=null;selected=[];message=t("storage.cleaned",{count:data.removed,size:storageBytes(data.freedBytes),failed:data.failed});}}
  catch(e){if(!disposed){error=String(e);preview=null;selected=[];}}finally{busy=false;}
 }
</script>
<main class="storage"><header><a href="/"><span aria-hidden="true">←</span> {t("dialogs.backToApps")}</a><h1>{t("storage.title")}</h1></header><p>{t("storage.description")}</p>
 <section><h2>{t("storage.apps")}</h2><div class="controls"><button type="button" disabled={!!request||busy} onclick={()=>scan(false)}>{t("storage.measure")}</button><button type="button" disabled={!!request||busy} onclick={()=>scan(true)}>{t("storage.verify")}</button>{#if request}<button type="button" disabled={cancelling} onclick={cancel}>{t("nativeManagers.cancelQuery")}</button><span role="status">{cancelling?t("settingsPage.cancelling"):`${progress.completed}/${progress.total||"?"}`}</span>{/if}</div>
 {#if result}<p role="status">{result.cancelled?t("storage.cancelledScan"):result.complete?t("startup.complete"):t("startup.partial")} · {t("storage.unknown",{count:totals.unknown})} · {t("storage.unassigned",{count:totals.unassigned})}</p>
  {#each totals.volumes as v}<p><strong>{v.volume}</strong> · {t("storage.managed")}: {storageBytes(v.managed)} · {t("storage.rollback")}: {storageBytes(v.rollback)} · {t("storage.nativeMeasured")}: {storageBytes(v.nativeMeasured)} · {t("storage.nativeEstimated")}: {storageBytes(v.nativeEstimated)} {v.partial?t("startup.partial"):""}</p>{/each}
  {#each result.apps as app (app.sourceId)}<article><strong>{app.name}</strong><p>{t("storage.managed")}: {app.managed?storageBytes(app.managed.bytes):"—"} {app.managed&&!app.managed.complete?t("startup.partial"):""} · {t("storage.rollback")}: {app.rollback?storageBytes(app.rollback.bytes):"—"} {app.rollback&&!app.rollback.complete?t("startup.partial"):""}</p>{#if app.nativeMeasured}<p>{t("storage.nativeMeasured")}: {storageBytes(app.nativeMeasured.bytes)} {app.nativeMeasured.complete?"":t("startup.partial")}</p>{/if}{#if app.nativeEstimatedBytes!=null}<p>{t("storage.nativeEstimated")}: {storageBytes(app.nativeEstimatedBytes)}</p>{/if}{#if app.integrity}<p>{t("storage.integrity",{checked:app.integrity.checked,missing:app.integrity.missing,modified:app.integrity.modified})} {app.integrity.complete?"":t("startup.partial")}</p>{/if}{#if app.error}<p role="status">{app.error}</p>{/if}</article>{/each}
 {/if}</section>
 <section><h2>{t("storage.cache")}</h2><button type="button" disabled={!!request||busy} onclick={cache}>{t("storage.preview")}</button>
 {#if preview}
 <p role="status">{preview.complete?t("startup.complete"):t("startup.partial")} · {t("storage.cacheTotal",{size:storageBytes(cacheTotalBytes(preview.usage))})}</p>
 <div class="cache-summary">
  {#each ["completedBytes","referencedBytes","resumableBytes","interruptedBytes","reclaimableBytes","metadataBytes","unknownBytes"] as field}
   <div><small>{t("storage.cacheUsage."+field)}</small><strong>{storageBytes(preview.usage[field as keyof typeof preview.usage])}</strong></div>
  {/each}
 </div>
 <p>{t("storage.selectionLimit",{count:selected.length,max:maxCacheCleanupSelection})} · {t("storage.protected",{size:storageBytes(preview.protectedBytes)})}</p>
 <div class="controls"><input aria-label={t("storage.cacheFilter")} placeholder={t("storage.cacheFilter")} bind:value={cacheQuery} disabled={busy||selectedOnly}/><button type="button" aria-pressed={selectedOnly} disabled={busy||!selected.length&&!selectedOnly} onclick={()=>selectedOnly=!selectedOnly}>{t("storage.reviewSelection",{count:chosen.length})}</button><button type="button" disabled={busy||!selected.length} onclick={()=>{selected=[];selectedOnly=false;}}>{t("storage.clearSelection")}</button><span>{t("nativeManagers.count",{count:visibleCache.total})}</span></div>
 {#if visibleCache.count>1}<div class="controls"><button type="button" disabled={visibleCache.current<=1||busy} onclick={()=>cachePageNumber=visibleCache.current-1}>{t("repositorySearch.previous")}</button><span>{visibleCache.current} / {visibleCache.count}</span><button type="button" disabled={visibleCache.current>=visibleCache.count||busy} onclick={()=>cachePageNumber=visibleCache.current+1}>{t("repositorySearch.next")}</button></div>{/if}
 {#each visibleCache.entries as e (e.fileName)}<label><input type="checkbox" disabled={busy||!preview.complete||selected.length>=maxCacheCleanupSelection&&!selected.includes(e.fileName)} checked={selected.includes(e.fileName)} onchange={event=>{selected=event.currentTarget.checked?[...selected,e.fileName]:selected.filter(name=>name!==e.fileName);}}/>{e.fileName} · {storageBytes(e.bytes)}{#if e.interruptedPrefetch} · {t("storage.interruptedPrefetch")}{:else if e.recoveryKind} · {t("storage.recovery."+e.recoveryKind)}{/if}</label>{/each}
 <button type="button" disabled={busy||!!request||!selectedOnly||!chosen.length||chosen.length>maxCacheCleanupSelection||!preview.complete} onclick={cleanup}>{t("storage.cleanup")}</button>{/if}</section>
 {#if error}<p role="alert">{error}</p>{/if}{#if message}<p role="status">{message}</p>{/if}
</main>
<style>.cache-summary{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(150px,100%),1fr));gap:8px}.cache-summary>div{display:grid;gap:4px;padding:10px;border:1px solid var(--border);border-radius:8px}.cache-summary small{color:var(--muted)}input:not([type=checkbox]){font:inherit;padding:8px;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text)}.storage{max-width:980px;height:var(--workspace-height,100dvh);overflow:auto;scrollbar-gutter:stable;margin:auto;padding:20px;display:flex;flex-direction:column;gap:14px}.storage > :global(*){flex-shrink:0}section{display:grid;gap:8px}article,label{padding:10px;border:1px solid var(--border);border-radius:8px;overflow-wrap:anywhere}label{display:flex;align-items:center;gap:8px}.controls{display:flex;flex-wrap:wrap;gap:8px;align-items:center}p{margin:4px 0}button{font:inherit;padding:8px;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text)}button:disabled{opacity:.5}header{position:sticky;top:0;z-index:2;background:var(--page);padding:10px 0;border-bottom:1px solid var(--border)}header a{color:var(--accent);text-decoration:none}h1{margin:6px 0}section,article{min-width:0}button:not(:disabled){cursor:pointer}button:focus-visible,input:focus-visible,a:focus-visible{outline:2px solid var(--accent);outline-offset:2px}input[type=checkbox]{width:16px;height:16px;flex:none;accent-color:var(--accent)}</style>
