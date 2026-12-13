<script lang="ts">
  import {onMount} from "svelte";
  import {guiShutdown} from "#lib/guiShutdown";
  import {invoke} from "@tauri-apps/api/core";
  import {confirm} from "@tauri-apps/plugin-dialog";
  import {getSetting,getSettings,loadSettings,isSettingsFileValid,updateSettings} from "#lib/settings.svelte";
  import {t} from "#lib/i18n";
  import StoreInventory from "#lib/StoreInventory.svelte";
  import ManagerDiscovery from "#lib/ManagerDiscovery.svelte";
  import {trackedAssociation} from "#lib/inventoryPackages";
  import {eligibleInventoryTarget,linkableObservation,inventoryReviewUrl} from "#lib/inventoryLink";
  import {goto} from "$app/navigation";
  import {reconcileInventory,originGroups,originGroupLabel,matchesOriginFilter} from "#lib/inventoryReconciliation";
  import NativeInventoryPreview from "#lib/NativeInventoryPreview.svelte";
  import {parseLocalInventory,importObservations,classifyEntries,forgetEntries,reviewedInventoryIds,originOf,authorityOf,detectedOrigin,originChoices,authorityChoices,originName,evidenceName,type InventoryCandidate,type LocalInventory,type LocalEntry,type Origin,type Authority} from "#lib/localInventory";
  let inventory=$state<LocalInventory>({version:1,entries:[]}),ready=$state(false),busy=$state(false),error=$state(""),platform=$state(""),query=$state(""),originFilter=$state(""),authorityFilter=$state(""),reviewOnly=$state(false),page=$state(1),reviewTime=$state(Date.now());
  let linkId=$state(""),linkTarget=$state("");
  const linkRow=$derived(inventory.entries.find(row=>row.id===linkId));
  const linkTargets=$derived(linkRow?getSettings().sources.filter(source=>eligibleInventoryTarget(linkRow,source,platform)):[]);
  function selectLink(row:import("#lib/localInventory").LocalEntry){linkId=row.id;linkTarget="";}
  async function reviewLink(){if(!linkRow||!linkTargets.some(source=>source.id===linkTarget)||busy)return;await goto(inventoryReviewUrl(linkTarget,linkRow.id));}
  let selection=$state<Set<string>>(new Set()),origin=$state<Origin|"keep"|"">("keep"),authority=$state<Authority|"keep"|"">("keep");
  const reconciliation=$derived(reconcileInventory(inventory.entries,reviewTime));
  const filtered=$derived(inventory.entries.filter(row=>(!reviewOnly||reconciliation.byId.get(row.id)?.needsReview)&&matchesOriginFilter(originOf(row),originFilter)&&(!authorityFilter||authorityOf(row)===authorityFilter)&&[row.name,row.nativeId,row.path??""].some(s=>s.toLowerCase().includes(query.trim().toLowerCase()))).sort((a,b)=>a.name.localeCompare(b.name)||a.id.localeCompare(b.id)));
  $effect(()=>{query;originFilter;authorityFilter;reviewOnly;page=1;selection=new Set();});
  onMount(()=>guiShutdown.register({check:()=>busy?"busy":undefined}));
  onMount(()=>{const refresh=()=>{if(!document.hidden)reviewTime=Date.now();};const timer=setInterval(refresh,30_000);window.addEventListener("focus",refresh);document.addEventListener("visibilitychange",refresh);return()=>{clearInterval(timer);window.removeEventListener("focus",refresh);document.removeEventListener("visibilitychange",refresh);};});
  onMount(async()=>{
    try{await loadSettings();if(!isSettingsFileValid())throw Error(t("external.invalidCatalog"));inventory=parseLocalInventory(getSetting("plugins.localInventory"));ready=true;}
    catch(e){error=String(e);}
    try{platform=(await invoke<{os:string}>("get_platform")).os;}catch(e){error=String(e);}
  });
  async function change(transform:(value:LocalInventory)=>LocalInventory){
    if(!ready||busy)throw Error(t("operations.notCompleted"));
    busy=true;error="";
    try{
      await updateSettings(current=>({...current,plugins:{...current.plugins,localInventory:transform(parseLocalInventory(current.plugins.localInventory))}}));
      inventory=parseLocalInventory(getSetting("plugins.localInventory"));
      reviewTime=Date.now();
      page=Math.min(page,Math.max(1,Math.ceil(filtered.length/50)));
    }finally{busy=false;}
  }
  async function add(items:InventoryCandidate[],observedAt:number){await change(current=>importObservations(current,items,observedAt,()=>"local-"+crypto.randomUUID()));}
  function toggle(id:string){const next=new Set(selection);if(next.has(id))next.delete(id);else if(next.size<100)next.add(id);selection=next;}
  function reviewedSelection():LocalEntry[]{return inventory.entries.filter(row=>selection.has(row.id)).map(row=>({...row}));}
  async function classify(reset=false){const reviewed=reviewedSelection();if(!reviewed.length||reviewed.length!==selection.size)return;const nextOrigin=reset?undefined:origin||undefined,nextAuthority=reset?undefined:authority||undefined;try{await change(current=>classifyEntries(current,reviewedInventoryIds(current,reviewed),nextOrigin,nextAuthority));selection=new Set();origin="keep";authority="keep";}catch(e){error=String(e);}}
  async function forget(){const reviewed=reviewedSelection();if(!reviewed.length||reviewed.length!==selection.size)return;try{if(!await confirm(t("localInventory.forgetConfirm",{count:reviewed.length}),{title:t("localInventory.title")}))return;await change(current=>forgetEntries(current,reviewedInventoryIds(current,reviewed)));selection=new Set();}catch(e){error=String(e);}}
  const originLabel=(value:Origin)=>["unknown","manual","os","updainium"].includes(value)?t("localInventory.origins."+value):originName(value);
</script>
<main class="inventory-page">
  <header><a href="/"><span aria-hidden="true">←</span> {t("dialogs.backToApps")}</a><h1>{t("localInventory.title")}</h1></header>
  <p>{t("localInventory.description")}</p>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if !ready&&!error}<p role="status">{t("settingsPage.working")}</p>{/if}
  {#if ready}
    <section class="discovery">
      {#if platform==="windows"||platform==="macos"||platform==="linux"}<details open><summary>{t("localInventory.native")}</summary><NativeInventoryPreview {platform} onImport={add}/></details>{/if}
      <details><summary>{t("localInventory.managerTitle")}</summary><ManagerDiscovery onObserve={add}/></details>
      <details><summary>{t("storeInventory.title")}</summary><StoreInventory onImport={add} {platform}/></details>
    </section>
    <section class="catalog">
      <h2>{t("localInventory.saved",{count:inventory.entries.length})}</h2>
      <p>{t("localInventory.exactGroups",{count:reconciliation.exactGroups})}</p>
      <div class="filters">
        <label>{t("storeInventory.search")}<input type="search" bind:value={query}/></label>
        <label>{t("localInventory.origin")}<select bind:value={originFilter}><option value="">{t("localInventory.all")}</option>{#each originGroups as group}<option value={"group:"+group}>{originGroupLabel(group)}</option>{/each}{#each originChoices as value}<option value={value}>{originLabel(value)}</option>{/each}</select></label>
        <label>{t("localInventory.authority")}<select bind:value={authorityFilter}><option value="">{t("localInventory.all")}</option>{#each authorityChoices as value}<option value={value}>{t("localInventory.authorities."+value)}</option>{/each}</select></label>
        <label class="review-filter"><input type="checkbox" bind:checked={reviewOnly}/>{t("localInventory.reviewOnly")}</label>
      </div>
      {#if selection.size}
        <div class="batch">
          <strong>{t("localInventory.selected",{count:selection.size})}</strong>
          <div class="filters"><label>{t("localInventory.origin")}<select bind:value={origin}><option value="keep">{t("localInventory.keep")}</option><option value="">{t("localInventory.detected")}</option>{#each originChoices as value}<option value={value}>{originLabel(value)}</option>{/each}</select></label><label>{t("localInventory.authority")}<select bind:value={authority}><option value="keep">{t("localInventory.keep")}</option><option value="">{t("localInventory.detected")}</option>{#each authorityChoices as value}<option value={value}>{t("localInventory.authorities."+value)}</option>{/each}</select></label></div>
          <div class="actions"><button type="button" disabled={busy||(origin==="keep"&&authority==="keep")} onclick={()=>classify()}>{t("localInventory.classify")}</button><button type="button" disabled={busy} onclick={()=>classify(true)}>{t("localInventory.reset")}</button><button type="button" disabled={busy} onclick={forget}>{t("localInventory.forget")}</button></div>
        </div>
      {/if}
      {#if linkRow}
        <section class="batch"><strong>{t("localInventory.linkReview",{name:linkRow.name})}</strong><p>{t("localInventory.linkHint")}</p>
          {#if linkTargets.length}<label>{t("localInventory.linkTarget")}<select bind:value={linkTarget}><option value="">{t("nativeManagers.choose")}</option>{#each linkTargets as source}<option value={source.id}>{source.repo}</option>{/each}</select></label>{:else}<p>{t("localInventory.noLinkTargets")}</p>{/if}
          <div class="actions"><button type="button" disabled={busy||!linkTarget} onclick={reviewLink}>{t("localInventory.reviewLink")}</button><button type="button" onclick={()=>{linkId="";linkTarget="";}}>{t("actions.cancel")}</button></div>
        </section>
      {/if}
      {#if !filtered.length}<p>{t("localInventory.empty")}</p>{/if}
      {#each filtered.slice((page-1)*50,page*50) as row (row.id)}
        {@const association=trackedAssociation(row,getSettings().sources)}
        {@const review=reconciliation.byId.get(row.id)}
        <article class="entry">
          <input type="checkbox" aria-label={t("localInventory.select",{name:row.name})} checked={selection.has(row.id)} disabled={busy||(!selection.has(row.id)&&selection.size>=100)} onchange={()=>toggle(row.id)}/>
          <div class="entry-content"><strong>{row.name}</strong><small>{row.adapter} · {row.nativeId} · {row.scope}</small>{#if association.kind!=="none"}<small>{t(association.kind==="exact"?"localInventory.trackedAssociation":"localInventory.conflictingAssociation")}</small>{#if association.kind==="exact"&&association.sourceId}<a href={inventoryReviewUrl(association.sourceId)}>{t("localInventory.openTracked")}</a>{/if}{/if}{#if row.path}<small>{row.path}</small>{/if}{#if row.evidence}<small>{evidenceName(row.evidence)}</small>{/if}{#if review?.sameInstallation}<small>{t("localInventory.overlap",{count:review.sameInstallation})}</small>{/if}{#if review?.sharedPath}<small>{t("localInventory.sharedPath",{count:review.sharedPath})}</small>{/if}{#if review?.conflictingBuild}<small>{t("localInventory.buildConflict")}</small>{/if}{#if review?.stale}<small>{t("localInventory.stale")}</small>{/if}{#if row.build}<small>{t("localInventory.reportedBuild",{build:row.build})}</small>{/if}<small>{t("localInventory.observed",{date:new Date(row.observedAt).toLocaleString()})}</small><div class="metadata"><span>{t("localInventory.origin")}: {originLabel(originOf(row))} ({t(row.originOverride!==undefined?"localInventory.assigned":"localInventory.detected")})</span><span>{t("localInventory.authority")}: {t("localInventory.authorities."+authorityOf(row))} ({t(row.authorityOverride!==undefined?"localInventory.assigned":"localInventory.detected")})</span></div>{#if row.originOverride!==undefined}<small>{t("localInventory.evidence",{origin:originLabel(detectedOrigin(row))})}</small>{/if}{#if linkableObservation(row,platform)}<button type="button" disabled={busy} onclick={()=>selectLink(row)}>{t("localInventory.reviewLink")}</button>{/if}</div>
        </article>
      {/each}
      {#if filtered.length>50}<div class="actions"><button type="button" disabled={page<=1} onclick={()=>page--} aria-label={t("storeInventory.previous")}>←</button><span>{page} / {Math.ceil(filtered.length/50)}</span><button type="button" disabled={page*50>=filtered.length} onclick={()=>page++} aria-label={t("storeInventory.next")}>→</button></div>{/if}
    </section>
  {/if}
</main>
<style>
  .inventory-page{max-width:980px;margin:0 auto;padding:24px;display:grid;gap:24px;color:var(--text);overflow-wrap:anywhere}
  header{position:sticky;top:0;z-index:2;display:grid;gap:6px;padding:10px 0;background:var(--page);border-bottom:1px solid var(--border)}header a{color:var(--accent);width:fit-content;text-decoration:none}h1,h2,p{margin:0}p,small{color:var(--muted)}h2{font-size:18px}
  .discovery,.catalog{display:grid;gap:14px}details,.batch{padding:14px;border:1px solid var(--border);border-radius:10px;background:var(--surface-raised)}summary{cursor:pointer;font-weight:600}
  .filters,.actions{display:flex;align-items:end;gap:10px;flex-wrap:wrap}.actions{align-items:center}label{display:grid;gap:5px;color:var(--muted);font-size:13px}
  input[type=search],select,button{font:inherit;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text);padding:8px 10px;max-width:100%}button:disabled{opacity:.5}button:not(:disabled){cursor:pointer}button:focus-visible,input:focus-visible,select:focus-visible,summary:focus-visible,a:focus-visible{outline:2px solid var(--accent);outline-offset:2px}input[type=checkbox]{width:16px;height:16px;flex:none;accent-color:var(--accent)}
  .review-filter{display:flex;align-items:center;gap:6px}.batch{display:grid;gap:10px}.entry{display:flex;gap:12px;align-items:start;padding:12px 0;border-top:1px solid var(--border)}.entry-content{display:grid;gap:5px;min-width:0}.metadata{display:flex;gap:8px 16px;flex-wrap:wrap;font-size:13px}
</style>
