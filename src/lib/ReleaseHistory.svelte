<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import type { Platform, ReleaseAsset } from "./assets";
  import type { TrackedSource } from "./catalog";
  import type { Release } from "./providers/types";
  import { resolveProvider } from "./providers/registry";
  import { privateArgs } from "./privateAccess";
  import { fetchHistoryPage, fetchHistoryTag, historicalSource, canRepairHistorical, type HistoryPage, type ProviderPage } from "./releaseHistory";
  import { t } from "./i18n";
  import {executionBinding} from "./sourceAuthorization.ts";

  let { source, platform, disabled, onInstall, initialRequest, installedVersion, onRepair }: {
    source: TrackedSource; platform: Platform; disabled: boolean;
    onInstall: (release: Release, asset: ReleaseAsset) => Promise<void>;
    initialRequest?: {tag?:string};
    installedVersion?:string|null;
    onRepair?: (release:Release,asset:ReleaseAsset)=>Promise<void>;
  } = $props();
  let historyRoot:HTMLElement|undefined=$state();
  let opened = $state(false);
  let installing = $state(false);
  let busy = $state(false);
  let page = $state(1);
  let exact = $state<string | undefined>(undefined);
  let requested = $state<{page:number;tag?:string}>({page:1});
  let tagDraft = $state("");
  let result = $state<HistoryPage | undefined>(undefined);
  let resultIdentity=$state("");
  let error = $state("");
  let selected = $state<Record<string,string>>({});
  let generation = 0;
  let disposed = false;
  const supported = $derived.by(() => {
    try { return Boolean(resolveProvider(source.url,source.privateProvider).provider.releasePageApiUrls); } catch { return false; }
  });
  const exactSupported = $derived.by(() => {
    try { return Boolean(resolveProvider(source.url,source.privateProvider).provider.releaseByTagApiUrls); } catch { return false; }
  });
  const identity = $derived(JSON.stringify([source.id,executionBinding(source),source.pinnedVersion,source.skippedVersion,source.skippedVersions,source.ignoredUntil,source.ignoreIndefinitely,platform.os,platform.arch]));
  let activeRequest:string|undefined;
  function cancelRequest(){
    const id=activeRequest;activeRequest=undefined;generation++;busy=false;
    if(id)void invoke("cancel_metadata_request",{requestId:id}).catch(console.error);
  }
  let previousIdentity:string|undefined;
  $effect(()=>{const next=identity;if(previousIdentity!==undefined&&next!==previousIdentity)untrack(()=>{cancelRequest();result=undefined;selected={};error="";});previousIdentity=next;});
  onDestroy(() => { disposed = true; cancelRequest(); });

  async function load(requestedPage: number, tag?:string) {
    if (busy || installing || requestedPage < 1 || requestedPage > 1000) return;
    if(tag===undefined?!supported:!exactSupported){exact=tag;result=undefined;error=t("history.unsupported");return;}
    const request = ++generation;
    const requestId=crypto.randomUUID();activeRequest=requestId;
    const original = identity;
    busy = true; error = "";
    if(source.privateProvider||resultIdentity!==identity){result=undefined;selected={};}
    requested={page:requestedPage,tag};
    try {
      const fetchPage=(apiUrls:string[])=>invoke<ProviderPage>("fetch_provider_page",{apiUrls,...privateArgs(source),requestId});
      const response = tag===undefined?await fetchHistoryPage(source,platform,requestedPage,fetchPage):await fetchHistoryTag(source,platform,tag,fetchPage);
      if (disposed || generation !== request || original !== identity) return;
      result = response; resultIdentity=original; page = requestedPage; exact=tag;
      selected = Object.fromEntries(response.entries.filter(entry => entry.assets.length)
        .map(entry => [entry.release.tag_name!,entry.assets[0].browser_download_url]));
    } catch (e) { if (!disposed && generation === request && original===identity) error = e instanceof Error ? e.message : String(e); }
    finally { if(activeRequest===requestId)activeRequest=undefined; if (!disposed && generation === request) busy = false; }
  }

  onMount(()=>{if(initialRequest){opened=true;tagDraft=initialRequest.tag??"";historyRoot?.scrollIntoView({block:"start"});void load(1,initialRequest.tag);}});
  function toggle() {
    if(installing)return;
    if (opened) { opened = false; cancelRequest(); result = undefined; error = ""; exact=undefined; requested={page:1}; page=1; }
    else { opened = true; tagDraft=""; void load(1); }
  }
  async function install(release: Release, asset: ReleaseAsset, repair=false) {
    if (disabled || busy || installing || error || resultIdentity!==identity||!result?.entries.some(entry=>entry.release===release&&entry.assets.includes(asset))) return;
    installing = true;
    try { if(repair){if(onRepair&&canRepairHistorical(source,release,asset,platform,installedVersion))await onRepair(release,asset);}else if (historicalSource(source,release,asset,platform)) await onInstall(release,asset); }
    catch (e) { if (!disposed) error = e instanceof Error ? e.message : String(e); }
    finally { if (!disposed) installing = false; }
  }
  async function openLink(url: string) {
    try { await openUrl(url); } catch (e) { error = e instanceof Error ? e.message : String(e); }
  }
</script>

<section class="history" bind:this={historyRoot}>
  <button type="button" aria-expanded={opened} onclick={toggle} disabled={(!supported && !exactSupported) || installing}>
    {t("history.heading")}
  </button>
  {#if !supported && !exactSupported}<p>{t("history.unsupported")}</p>{/if}
  {#if opened}
    <p>{t("history.hint")}</p>
    {#if exactSupported}
      <form class="exact-lookup" onsubmit={event=>{event.preventDefault();void load(1,tagDraft);}}>
        <label>{t("history.exactTag")}<input bind:value={tagDraft} maxlength="1024" disabled={busy || installing} required /></label>
        <button type="submit" disabled={busy || installing || !tagDraft.trim()}>{t("history.findExact")}</button>
      </form>
    {/if}
    {#if exactSupported&&onRepair&&source.portableDirectory&&installedVersion}<button type="button" disabled={busy||installing} onclick={()=>{tagDraft=installedVersion!;void load(1,tagDraft);}}>{t("history.findInstalled")}</button>{/if}
    {#if exact!==undefined && supported}<button type="button" disabled={busy || installing} onclick={()=>void load(1)}>{t("history.browse")}</button>{/if}
    {#if busy || installing}<p role="status">{t("repositorySearch.loading")}</p>{/if}
    {#if error}<p class="error" role="alert">{error}</p><button type="button" disabled={busy || installing} onclick={() => void load(requested.page,requested.tag)}>{t("cards.checkAgain")}</button>{#if !result&&supported}<button type="button" disabled={busy||installing} onclick={()=>void load(Math.max(1,requested.page-1))}>{t("repositorySearch.previous")}</button>{/if}{/if}
    {#if resultIdentity!==identity && !busy && !error}
      <button type="button" disabled={installing} onclick={() => void load(requested.page,requested.tag)}>{t("cards.checkAgain")}</button>
    {/if}
    {#if result && resultIdentity===identity}
      {#if error}<p>{t("repositorySearch.previousResults")}</p>{/if}
      {#if result.incomplete}<p role="status">{t("repositorySearch.incomplete")}</p>{/if}
      {#if !result.entries.length&&!result.incomplete}<p>{t("history.noReleases")}</p>{/if}
      {#each result.entries as entry (entry.release.tag_name)}
        {@const tag = entry.release.tag_name!}
        {@const asset = entry.assets.find(item => item.browser_download_url === selected[tag])}
        <article class="release">
          <div class="title">
            {#if entry.url}<a href={entry.url} onclick={(e) => { e.preventDefault(); void openLink(entry.url!); }}>{tag} ↗</a>
            {:else}<strong>{tag}</strong>{/if}
            {#if entry.release.prerelease}<span>{t("addApp.channelPreRelease")}</span>{/if}
          </div>
          {#if entry.release.published_at}<p>{new Date(entry.release.published_at).toLocaleDateString()}</p>{/if}
          {#if entry.assets.length}
            <label>{t("history.asset")}
              <select value={selected[tag]} disabled={busy || installing} onchange={(e) => { selected = {...selected,[tag]:e.currentTarget.value}; }}>
                {#each entry.assets as item (item.browser_download_url)}
                  <option value={item.browser_download_url}>{item.name}</option>
                {/each}
              </select>
            </label>
            {#if asset}
              <button type="button" disabled={disabled || busy || installing || !!error || !historicalSource(source,entry.release,asset,platform)} onclick={() => void install(entry.release,asset)}>
                {t("history.install")}
              </button>
              {#if onRepair&&canRepairHistorical(source,entry.release,asset,platform,installedVersion)}<button type="button" disabled={disabled||busy||installing||!!error} onclick={()=>void install(entry.release,asset,true)}>{t("portable.repairExact")}</button>{/if}
              {#if !historicalSource(source,entry.release,asset,platform)}<p>{t("detail.releaseBlockedHint")}</p>{/if}
            {/if}
          {:else}<p>{t("history.noCompatibleAssets")}</p>{/if}
        </article>
      {/each}
      {#if exact===undefined}<div class="pager">
        <button type="button" disabled={busy || installing || page <= 1} onclick={() => void load(page-1)}>{t("repositorySearch.previous")}</button>
        <span>{t("repositorySearch.page",{page})}</span>
        <button type="button" disabled={busy || installing || !result.hasNext} onclick={() => void load(page+1)}>{t("repositorySearch.next")}</button>
      </div>{/if}
      {#if result.cached}<p>{t("repositorySearch.cached",{date:new Date(result.fetchedAt*1000).toLocaleString()})}</p>{/if}
    {/if}
  {/if}
</section>
<style>
  .history { display:grid; gap:0.65rem; }
  .history > button { justify-self:start; }
  .release { display:grid; gap:0.45rem; border-top:1px solid var(--border); padding-top:0.65rem; min-width:0; }
  .title,.pager { display:flex; align-items:center; gap:0.5rem; flex-wrap:wrap; }
  .title a,.title strong { font-weight:600; color:inherit; overflow-wrap:anywhere; }
  p,.title span { font-size:0.85rem; margin:0; }
  label { display:grid; gap:0.3rem; min-width:0; }
  .exact-lookup { display:flex; flex-wrap:wrap; align-items:end; gap:0.5rem; }
  .exact-lookup label { flex:1 1 12rem; }
  input,select,button { font:inherit; color:inherit; background:var(--surface-raised); border:1px solid var(--border); border-radius:0.55rem; padding:0.4rem 0.55rem; max-width:100%; }
  input:focus-visible,select:focus-visible,button:focus-visible,a:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  button:not(:disabled) { cursor:pointer; }
  button:disabled { opacity:0.5; }
  .error { color:var(--mdc-theme-error,#b00020); overflow-wrap:anywhere; }
</style>
