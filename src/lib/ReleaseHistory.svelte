<script lang="ts">
  import { onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import type { Platform, ReleaseAsset } from "./assets";
  import type { TrackedSource } from "./catalog";
  import type { Release } from "./providers/types";
  import { resolveProvider } from "./providers/registry";
  import { fetchHistoryPage, historicalSource, type HistoryPage, type ProviderPage } from "./releaseHistory";
  import { t } from "./i18n";
  import {metadataRequest} from "./privateRepositories";

  let { source, platform, disabled, onInstall }: {
    source: TrackedSource; platform: Platform; disabled: boolean;
    onInstall: (release: Release, asset: ReleaseAsset) => Promise<void>;
  } = $props();
  let opened = $state(false);
  let busy = $state(false);
  let page = $state(1);
  let result = $state<HistoryPage | undefined>(undefined);
  let error = $state("");
  let selected = $state<Record<string,string>>({});
  let generation = 0;
  let disposed = false;
  const supported = $derived.by(() => {
    try { return Boolean(resolveProvider(source.url,source.privateProvider).provider.releasePageApiUrls); } catch { return false; }
  });
  const identity = $derived(JSON.stringify([source.id,source.url,source.privateProvider,source.portableDirectory,source.assetExtension,source.assetArchitecture,source.assetPattern,source.assetPatternMode]));
  onDestroy(() => { disposed = true; generation++; });

  async function load(requestedPage: number) {
    if (busy || !supported || requestedPage < 1 || requestedPage > 1000) return;
    const request = ++generation;
    const original = identity;
    busy = true; error = "";
    try {
      const response = await fetchHistoryPage(source,platform,requestedPage,apiUrls => {const request=metadataRequest(source,apiUrls,true);return invoke<ProviderPage>(request.command,request.args);});
      if (disposed || generation !== request || original !== identity) return;
      result = response; page = requestedPage;
      selected = Object.fromEntries(response.entries.filter(entry => entry.assets.length)
        .map(entry => [entry.release.tag_name!,entry.assets[0].browser_download_url]));
    } catch (e) { if (!disposed && generation === request) error = e instanceof Error ? e.message : String(e); }
    finally { if (!disposed && generation === request) busy = false; }
  }

  function toggle() {
    if (opened) { opened = false; generation++; busy = false; result = undefined; error = ""; }
    else { opened = true; void load(1); }
  }
  async function install(release: Release, asset: ReleaseAsset) {
    if (disabled || busy) return;
    busy = true; error = "";
    try { if (historicalSource(source,release,asset,platform)) await onInstall(release,asset); }
    catch (e) { if (!disposed) error = e instanceof Error ? e.message : String(e); }
    finally { if (!disposed) busy = false; }
  }
  async function openLink(url: string) {
    try { await openUrl(url); } catch (e) { error = e instanceof Error ? e.message : String(e); }
  }
</script>

<section class="history">
  <button type="button" aria-expanded={opened} onclick={toggle} disabled={!supported || disabled}>
    {t("history.heading")}
  </button>
  {#if !supported}<p>{t("history.unsupported")}</p>{/if}
  {#if opened}
    <p>{t("history.hint")}</p>
    {#if busy}<p role="status">{t("repositorySearch.loading")}</p>{/if}
    {#if error}<p class="error" role="alert">{error}</p><button type="button" disabled={busy || disabled} onclick={() => void load(page)}>{t("cards.checkAgain")}</button>{/if}
    {#if result}
      {#if error}<p>{t("repositorySearch.previousResults")}</p>{/if}
      {#if !result.entries.length}<p>{t("history.noReleases")}</p>{/if}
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
              <select value={selected[tag]} disabled={busy || disabled} onchange={(e) => { selected = {...selected,[tag]:e.currentTarget.value}; }}>
                {#each entry.assets as item (item.browser_download_url)}
                  <option value={item.browser_download_url}>{item.name}</option>
                {/each}
              </select>
            </label>
            {#if asset}
              <button type="button" disabled={disabled || busy || !historicalSource(source,entry.release,asset,platform)} onclick={() => void install(entry.release,asset)}>
                {t("history.install")}
              </button>
              {#if !historicalSource(source,entry.release,asset,platform)}<p>{t("detail.releaseBlockedHint")}</p>{/if}
            {/if}
          {:else}<p>{t("history.noCompatibleAssets")}</p>{/if}
        </article>
      {/each}
      <div class="pager">
        <button type="button" disabled={busy || disabled || page <= 1} onclick={() => void load(page-1)}>{t("repositorySearch.previous")}</button>
        <span>{t("repositorySearch.page",{page})}</span>
        <button type="button" disabled={busy || disabled || !result.hasNext} onclick={() => void load(page+1)}>{t("repositorySearch.next")}</button>
      </div>
      {#if result.cached}<p>{t("repositorySearch.cached",{date:new Date(result.fetchedAt*1000).toLocaleString()})}</p>{/if}
    {/if}
  {/if}
</section>
<style>
  .history { display:grid; gap:0.65rem; }
  .history > button { justify-self:start; }
  .release { display:grid; gap:0.45rem; border-top:1px solid currentColor; padding-top:0.65rem; min-width:0; }
  .title,.pager { display:flex; align-items:center; gap:0.5rem; flex-wrap:wrap; }
  .title a,.title strong { font-weight:600; color:inherit; overflow-wrap:anywhere; }
  p,.title span { font-size:0.85rem; margin:0; }
  label { display:grid; gap:0.3rem; min-width:0; }
  select,button { font:inherit; color:inherit; background:transparent; border:1px solid currentColor; border-radius:0.4rem; padding:0.4rem 0.55rem; max-width:100%; }
  button:not(:disabled) { cursor:pointer; }
  button:disabled { opacity:0.5; }
  .error { color:var(--mdc-theme-error,#b00020); overflow-wrap:anywhere; }
</style>
