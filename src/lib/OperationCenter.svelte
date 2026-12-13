<script lang="ts">
 import {goto} from "$app/navigation";
 import {page} from "$app/state";
 import {tick} from "svelte";
 import {invoke} from "@tauri-apps/api/core";
 import {confirm} from "@tauri-apps/plugin-dialog";
 import {getCenter,type CenterControl} from "./operationCenter.svelte.ts";
 import {transferPercent} from "./transferPresentation";
 import {getSettings} from "./settings.svelte";
 import {normalizeHistory,historySource,directInstallationBinding,type HistoryEntry} from "./operationHistory";
 import {dispatchToLibrary} from "./externalActions";
 import {storageBytes} from "./storageModel";
 import {showSnackbar} from "./snackbar.svelte";
 import {t} from "./i18n";
 let opened=$state(false),busy=$state(false),trigger=$state<HTMLButtonElement>(),panel=$state<HTMLElement>();
 type OrdinaryReview={record:{sourceId:string,kind:"installer"|"uninstall",version:string},token:string,processStatus:"running"|"exited"|"unknown",supervised:boolean};
 let pending=$state<OrdinaryReview|null>(null),pendingError=$state(""),pendingLoading=$state(false);
 const active=$derived(getCenter());
 const percent=$derived(transferPercent(active?.progress));
 const history=$derived(normalizeHistory(getSettings().operationHistory).slice().reverse().slice(0,12));
 const sourceFor=(entry:HistoryEntry)=>getSettings().sources.find(source=>source.id===entry.sourceId&&!!entry.sourceRef&&historySource(source)===entry.sourceRef&&(entry.installationBinding===undefined||directInstallationBinding(source)===entry.installationBinding));
 function close(){opened=false;trigger?.focus({preventScroll:true});}
 async function refreshPending(){
   if(pendingLoading)return;
   pendingLoading=true;pendingError="";
   try{pending=await invoke<OrdinaryReview|null>("pending_ordinary_action");}
   catch(e){pending=null;pendingError=String(e);}
   finally{pendingLoading=false;}
 }
 async function acknowledgePending(){
   const reviewed=pending;
   if(!reviewed||reviewed.supervised||reviewed.processStatus==="running"||pendingLoading||busy)return;
   busy=true;
   try{
     if(!await confirm(t("operationCenter.ordinaryConfirm")))return;
     await invoke("acknowledge_ordinary_action",{token:reviewed.token});
     await refreshPending();
   }catch(e){showSnackbar(String(e),6000,"error");await refreshPending();}
   finally{busy=false;}
 }
 async function toggle(){if(opened){close();return;}opened=true;await tick();panel?.focus({preventScroll:true});void refreshPending();}
 async function control(action:CenterControl){
   const reviewed=active;if(!reviewed||busy||!reviewed.controls.includes(action))return;
   busy=true;try{await reviewed.control(action);}catch(e){showSnackbar(String(e),6000,"error");}finally{busy=false;}
 }
 async function review(entry:HistoryEntry,launch=false){
   if(active||busy||!sourceFor(entry))return;busy=true;
   try{
     if(page.url.pathname==="/"){
       if(!await dispatchToLibrary({kind:launch?"launch":"review",payload:entry.sourceId}))throw Error(t("operations.notCompleted"));
     }else{
       await goto("/?reviewApp="+encodeURIComponent(entry.sourceId));
       if(page.url.pathname!=="/")throw Error(t("operations.notCompleted"));
     }
     close();
   }catch(e){showSnackbar(String(e),6000,"error");}finally{busy=false;}
 }
 const phaseKey=(phase:string|undefined)=>phase==="closing"?"detail.downloadStatusClosing":phase==="verifying"?"detail.downloadStatusVerifying":phase==="installing"?"portable.installing":phase==="opening"?"detail.downloadStatusOpening":"detail.downloadStatusDownloadingIndefinite";
 const label=(action:CenterControl)=>action==="pause"?"actions.pause":action==="resume"?"actions.resume":action==="cancel"?"actions.cancel":action==="pause-queue"?"updateAll.queuePause":action==="resume-queue"?"updateAll.queueResume":"actions.cancel";
 function handleEscape(event:KeyboardEvent){
   if(opened&&event.key==="Escape"&&event.target instanceof Node&&(panel?.contains(event.target)||trigger?.contains(event.target))){event.preventDefault();close();}
 }
</script>
<svelte:window onkeydown={handleEscape}/>
<div class="operations-bar">
 <button class="trigger" type="button" bind:this={trigger} onclick={toggle} aria-expanded={opened} aria-controls={opened?"global-download-panel":undefined}>
  <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4"/></svg>
  {t("operationCenter.title")}{#if active}<span class="active-count">{active.queue?Math.max(0,active.queue.total-active.queue.done):1}</span>{#if percent!==null}<small>{percent}%</small>{/if}{/if}
 </button>
 {#if opened}
  <section id="global-download-panel" class="panel" bind:this={panel} tabindex="-1" aria-label={t("operationCenter.title")}>
   <header><strong>{t("operationCenter.title")}</strong><button type="button" onclick={close} aria-label={t("actions.close")}>×</button></header>
   {#if active}
    <article><strong>{active.name||t("updateAll.updatingAll")}</strong>
     <p role="status">{t(active.status==="paused"?"download.paused":active.status==="cancelling"?"download.cancelling":active.status==="control-unknown"?"download.controlUnknown":active.progress?phaseKey(active.progress.phase):"settingsPage.working")}</p>
     {#if active.id}<progress aria-label={t("operationCenter.transfer")} max="100" value={percent??undefined}></progress>{#if active.progress&&["downloading","paused"].includes(active.progress.phase)}<small>{storageBytes(active.progress.received)}{#if active.progress.total!==null} / {storageBytes(active.progress.total)}{/if}{#if percent!==null} · {percent}%{/if}</small>{/if}{/if}
     {#if active.queue}<p>{t("updateAll.progress",{done:active.queue.done,total:active.queue.total})}</p><progress aria-label={t("updateAll.updatingAll")} max={Math.max(1,active.queue.total)} value={active.queue.done}></progress>{#if active.queue.paused}<small>{t("updateAll.queuePaused")}</small>{/if}{/if}
     <div class="actions">{#each active.controls as action}<button type="button" disabled={busy} onclick={()=>control(action)}>{t(label(action))}{#if action==="cancel-queue"} · {t("updateAll.queueDetails")}{/if}</button>{/each}</div>
    </article>
   {:else}<p class="muted">{t("operationCenter.idle")}</p>{/if}
   <h3>{t("operationCenter.ordinaryTitle")}</h3>
   {#if pendingLoading}<p role="status">{t("settingsPage.working")}</p>{:else if pendingError}<p role="alert">{pendingError}</p>{:else if pending}
     <article><strong>{getSettings().sources.find(source=>source.id===pending?.record.sourceId)?.repo??pending.record.sourceId}</strong>
       <p>{t(pending.record.kind==="installer"?"operationCenter.ordinaryInstaller":"operationCenter.ordinaryUninstall")} · {pending.record.version}</p>
       <p role="status">{t(pending.supervised||pending.processStatus==="running"?"operationCenter.ordinaryRunning":pending.processStatus==="exited"?"operationCenter.ordinaryExited":"operationCenter.ordinaryUnknown")}</p>
       <div class="actions"><button type="button" disabled={busy||pendingLoading||pending.supervised||pending.processStatus==="running"} onclick={acknowledgePending}>{t("operationCenter.ordinaryAcknowledge")}</button></div>
     </article>
   {:else}<p class="muted">{t("operationCenter.ordinaryNone")}</p>{/if}
   <div class="actions"><button type="button" disabled={pendingLoading||busy} onclick={refreshPending}>{t("operationCenter.ordinaryRefresh")}</button></div>
   <h3>{t("operations.title")}</h3>
   {#each history as entry,index (entry.id+":"+index)}
    {@const source=sourceFor(entry)}
    <article><strong>{source?.repo??entry.sourceRef??entry.sourceId}</strong>
     <p>{t("operations.kind."+entry.operation)} · {t("operations.outcome."+entry.outcome)}</p>
     <small>{new Date(entry.at).toLocaleString()}{#if entry.to} · {entry.to}{/if}</small>
     {#if source}<div class="actions"><button type="button" disabled={busy||!!active} onclick={()=>review(entry)}>{t(entry.outcome==="downloaded"||entry.outcome==="installer-opened"||entry.outcome==="reconciliation-required"?"operationCenter.reviewInstall":"operationCenter.review")}</button>
      {#if page.url.pathname==="/"&&!source.trackingOnly&&!source.packageIdentity&&(entry.outcome==="verified"||entry.outcome==="completed")&&["install","update","rollback"].includes(entry.operation)}<button type="button" disabled={busy||!!active} onclick={()=>review(entry,true)}>{t("actions.open")}</button>{/if}</div>{/if}
    </article>
   {:else}<p class="muted">{t("operations.empty")}</p>{/each}
  </section>
 {/if}
</div>
<style>
 .operations-bar{display:flex;justify-content:flex-end;position:relative;flex:none;padding:5px 16px;background:var(--page);border-bottom:1px solid var(--border);z-index:30}
 button{font:inherit;color:var(--text);background:var(--surface-raised);border:1px solid var(--border);border-radius:8px;padding:7px 10px;cursor:pointer}
 button:disabled{opacity:.55;cursor:not-allowed}button:focus-visible,.panel:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
 .trigger,.actions,header{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
 .active-count{min-width:20px;text-align:center;padding:1px 5px;background:var(--accent);color:var(--on-accent);border-radius:999px;font-size:12px}
 .panel{position:absolute;right:12px;top:calc(100% + 4px);width:min(420px,calc(100vw - 24px));max-height:calc(100dvh - 60px);overflow:auto;padding:14px;background:var(--surface-raised);color:var(--text);border:1px solid var(--border);border-radius:14px;box-shadow:0 12px 36px rgb(0 0 0 / 25%);display:grid;gap:10px}
 header{justify-content:space-between}article{display:grid;gap:5px;padding:9px 0;border-top:1px solid var(--border);overflow-wrap:anywhere;min-width:0}p,h3{margin:0}h3{font-size:14px}small,.muted{color:var(--muted)}progress{width:100%;height:8px;accent-color:var(--accent)}
</style>
