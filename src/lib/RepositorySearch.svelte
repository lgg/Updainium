<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getSetting, setSetting } from "./settings.svelte";
  import { t } from "./i18n";
  import { searchMode, searchEnabled, parseRepositorySearch, type ProviderPage, type RepositorySearchMode } from "./releaseHistory";
  let { onSelect }: { onSelect: (url: string) => void } = $props();
  let mode = $state<RepositorySearchMode>("auto");
  let token = $state(false);
  let ready = $state(false);
  let opened = $state(false);
  let busy = $state(false);
  let query = $state("");
  let activeQuery = $state("");
  let page = $state(1);
  let result = $state<ReturnType<typeof parseRepositorySearch> | undefined>(undefined);
  let error = $state("");
  let generation = 0;
  let disposed = false;

  onMount(() => {
    mode = searchMode(getSetting("plugins.repositorySearch.mode"));
    void invoke<boolean>("github_api_token_status").then(value => {
      if (!disposed) token = value;
    }).catch(() => {
      if (!disposed) error = t("repositorySearch.tokenStatusError");
    }).finally(() => { if (!disposed) ready = true; });
    return () => { disposed = true; generation++; };
  });

  async function changeMode(value: string) {
    const next = searchMode(value);
    busy = true;
    try {
      await setSetting("plugins.repositorySearch.mode", next);
      if (disposed) return;
      mode = next;
      generation++;
      result = undefined;
      activeQuery = "";
      error = "";
    } catch (e) { if (!disposed) error = e instanceof Error ? e.message : String(e); }
    finally { if (!disposed) busy = false; }
  }

  async function search(requested: string, requestedPage: number) {
    const value = requested.trim();
    if (busy || !ready || !searchEnabled(mode, token) || !value || requestedPage < 1 || requestedPage > 50) return;
    if (new TextEncoder().encode(value).length > 256) { error = t("repositorySearch.queryTooLong"); return; }
    const request = ++generation;
    busy = true; error = "";
    if (requestedPage === 1) result = undefined;
    try {
      const response = await invoke<ProviderPage>("search_github_repositories",{query:value,page:requestedPage,allowAnonymous:mode === "anonymous"});
      if (disposed || generation !== request) return;
      result = parseRepositorySearch(response); activeQuery = value; page = requestedPage;
    } catch (e) { if (!disposed && generation === request) error = e instanceof Error ? e.message : String(e); }
    finally { if (!disposed && generation === request) busy = false; }
  }

  function close() {
    generation++; opened = false; busy = false; result = undefined; activeQuery = ""; error = "";
  }
</script>

<section class="repository-search">
  <button type="button" class="link" aria-expanded={opened} onclick={() => opened ? close() : (opened = true)}>
    {t("repositorySearch.heading")}
  </button>
  {#if opened}
    <label>
      {t("repositorySearch.mode")}
      <select value={mode} disabled={!ready || busy} onchange={(e) => void changeMode(e.currentTarget.value)}>
        <option value="auto">{t("repositorySearch.tokenOnly")}</option>
        <option value="anonymous">{t("repositorySearch.allowAnonymous")}</option>
        <option value="disabled">{t("repositorySearch.disabled")}</option>
      </select>
    </label>
    {#if ready && !searchEnabled(mode,token)}
      <p>{t(mode === "disabled" ? "repositorySearch.disabled" : "repositorySearch.tokenRequired")}</p>
    {:else if ready}
      <form class="search-fields" onsubmit={(e) => { e.preventDefault(); void search(query,1); }}>
        <label class="query">{t("repositorySearch.query")}
          <input bind:value={query} maxlength="256" placeholder={t("repositorySearch.placeholder")} />
        </label>
        <button type="submit" disabled={busy || !query.trim()}>{t("repositorySearch.search")}</button>
      </form>
    {/if}
    {#if busy}<p role="status">{t("repositorySearch.loading")}</p>{/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if result}
      {#if error}<p>{t("repositorySearch.previousResults")}</p>{/if}
      {#if result.incomplete}<p role="status">{t("repositorySearch.incomplete")}</p>{/if}
      {#if !result.items.length}<p>{t("repositorySearch.noResults")}</p>{/if}
      <ul>
        {#each result.items as item (item.url)}
          <li><button type="button" class="result" onclick={() => { onSelect(item.url); close(); }} disabled={busy}>
            <strong>{item.name}</strong>{#if item.description}<span>{item.description}</span>{/if}
          </button></li>
        {/each}
      </ul>
      <div class="pager">
        <button type="button" disabled={busy || page <= 1} onclick={() => void search(activeQuery,page-1)}>{t("repositorySearch.previous")}</button>
        <span>{t("repositorySearch.page",{page})}</span>
        <button type="button" disabled={busy || !result.hasNext || page >= 50} onclick={() => void search(activeQuery,page+1)}>{t("repositorySearch.next")}</button>
      </div>
      {#if result.cached}<p>{t("repositorySearch.cached",{date:new Date(result.fetchedAt*1000).toLocaleString()})}</p>{/if}
    {/if}
  {/if}
</section>
<style>
  .repository-search { display:grid; gap:0.65rem; margin:0 0 1rem; }
  .repository-search label { display:grid; gap:0.25rem; }
  .search-fields,.pager { display:flex; gap:0.5rem; align-items:end; flex-wrap:wrap; }
  .query { flex:1 1 12rem; }
  button,input,select { color:inherit; font:inherit; background:transparent; border:1px solid currentColor; border-radius:0.4rem; padding:0.45rem 0.6rem; }
  button:not(:disabled) { cursor:pointer; }
  button:disabled { opacity:0.5; }
  .link { justify-self:start; }
  ul { list-style:none; margin:0; padding:0; display:grid; gap:0.4rem; }
  .result { display:grid; gap:0.3rem; text-align:left; width:100%; overflow-wrap:anywhere; }
  .result span,p { font-size:0.85rem; margin:0; }
  .error { color:var(--mdc-theme-error,#b00020); overflow-wrap:anywhere; }
</style>
