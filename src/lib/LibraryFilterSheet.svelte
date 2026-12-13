<script lang="ts">
  import Button from "@smui/button";
  import LibrarySheet from "./LibrarySheet.svelte";
  import { t } from "./i18n.ts";
  import type { SystemCategory } from "./systemCategories.ts";
  let {
    filterName=$bindable(""),filterAuthor=$bindable(""),filterAppId=$bindable(""),
    filterUpdatedOnly=$bindable(false),filterNotInstalledOnly=$bindable(false),
    filterSource=$bindable(""),filterCategory=$bindable(""),filterSystemCategory=$bindable(""),filterTag=$bindable(""),
    allSources,allCategories,allTags,systemCategoryOptions,closeFilterSheet,clearFilters,applyFilters,
  }:{
    filterName:string;filterAuthor:string;filterAppId:string;filterUpdatedOnly:boolean;filterNotInstalledOnly:boolean;
    filterSource:string;filterCategory:string;filterSystemCategory:string;filterTag:string;
    allSources:string[];allCategories:string[];allTags:string[];systemCategoryOptions:SystemCategory[];
    closeFilterSheet:()=>void;clearFilters:()=>void;applyFilters:()=>void;
  }=$props();
</script>

<LibrarySheet title={t("dialogs.filterApps")} id="filter-title" closeLabel={t("dialogs.closeFilter")} overlayLabel={t("dialogs.closeFilterSheet")} onClose={closeFilterSheet}>
        <p class="system-category-hint">{t("filters.liveHint")}</p>
        <div class="filter-section">
          <h3>{t("filters.searchBy")}</h3>
          <label class="filter-field">
            <span class="filter-label">{t("filters.appName")}</span>
            <input bind:value={filterName} placeholder={t("filters.byName")} type="text" />
          </label>
          <label class="filter-field">
            <span class="filter-label">{t("filters.author")}</span>
            <input bind:value={filterAuthor} placeholder={t("filters.byAuthor")} type="text" />
          </label>
          <label class="filter-field">
            <span class="filter-label">{t("filters.appId")}</span>
            <input bind:value={filterAppId} placeholder={t("filters.byAppId")} type="text" />
          </label>
        </div>
        <div class="filter-section">
          <h3>{t("filters.status")}</h3>
          <label class="filter-toggle">
            <input type="checkbox" bind:checked={filterUpdatedOnly} />
            <span>{t("filters.updatedApps")}</span>
          </label>
          <label class="filter-toggle">
            <input type="checkbox" bind:checked={filterNotInstalledOnly} />
            <span>{t("filters.notInstalled")}</span>
          </label>
        </div>
        <div class="filter-section">
          <h3>{t("filters.filterBySource")}</h3>
          <label class="filter-field">
            <span class="filter-label">{t("filters.source")}</span>
            <select bind:value={filterSource}>
              <option value="">{t("filters.allSources")}</option>
              {#each allSources as src}
                <option value={src}>{src}</option>
              {/each}
            </select>
          </label>
        </div>
        <div class="filter-section">
          <h3>{t("filters.categoryTag")}</h3>
          <label class="filter-field">
            <span class="filter-label">{t("systemCategories.title")}</span>
            <select bind:value={filterSystemCategory}>
              <option value="">{t("systemCategories.all")}</option>
              {#each systemCategoryOptions as group (group.id)}
                <option value={group.id}>{t(group.labelKey,{manager:group.manager??""})} ({group.count}{#if group.observationCount} · {t("localInventory.observationCount",{count:group.observationCount})}{#if group.distinctObservationCount!==undefined&&group.distinctObservationCount!==group.observationCount} · {t("localInventory.distinctGroupCount",{count:group.distinctObservationCount})}{/if}{/if})</option>
              {/each}
            </select>
          </label>
          <p class="system-category-hint">{t("systemCategories.hint")}</p>
          <label class="filter-field">
            <span class="filter-label">{t("filters.category")}</span>
            <select bind:value={filterCategory}>
              <option value="">{t("filters.allCategories")}</option>
              {#each allCategories as cat}
                <option value={cat}>{cat}</option>
              {/each}
            </select>
          </label>
          <label class="filter-field"><span class="filter-label">{t("organization.tags")}</span><select bind:value={filterTag}><option value="">{t("organization.allTags")}</option>{#each allTags as tag}<option value={tag}>{tag}</option>{/each}</select></label>
          <div class="category-chips">
            {#each allCategories as cat}
              <button class="category-chip" class:active={filterCategory === cat} type="button" onclick={() => { filterCategory = filterCategory === cat ? "" : cat; }}>
                {cat}
              </button>
            {/each}
          </div>
        </div>
  {#snippet footer()}
        <button class="secondary-button" type="button" onclick={clearFilters}>{t("filters.reset")}</button>
        <Button class="primary-button" variant="unelevated" type="button" onclick={applyFilters}>{t("actions.close")}</Button>
  {/snippet}
</LibrarySheet>

<style>
  .system-category-hint { color:var(--muted); font-size:12px; margin:0 0 12px; }
  .filter-section {
    margin-bottom: 24px;
  }
  .filter-section:last-child {
    margin-bottom: 0;
  }
  .filter-section h3 {
    margin: 0 0 12px;
    font-size: 13px;
    font-weight: 600;
    color: var(--subtle, #817b87);
    text-transform: uppercase;
    letter-spacing: 0.5px;
  }
  .filter-field {
    display: grid;
    gap: 6px;
    margin-bottom: 12px;
  }
  .filter-field:last-child {
    margin-bottom: 0;
  }
  .filter-label {
    font-size: 12px;
    color: var(--muted, #56515d);
  }
  .filter-field input,
  .filter-field select {
    min-width:0;max-width:100%;
    padding: 10px 12px;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 10px;
    background: var(--surface, #f7f0f8);
    color: var(--text, #24212a);
    font: inherit;
    font-size: 14px;
  }
  .filter-field input:focus,
  .filter-field select:focus {
    outline: none;
    border-color: var(--accent, #705394);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent, #705394) 20%, transparent);
  }
  .filter-toggle {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 0;
    cursor: pointer;
  }
  .filter-toggle input[type="checkbox"] {
    width: 20px;
    height: 20px;
    accent-color: var(--accent, #705394);
    flex-shrink: 0;
  }
  .filter-toggle span {
    font-size: 14px;
    color: var(--text, #24212a);
  }
  .category-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .category-chip {
    padding: 6px 12px;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 999px;
    background: var(--surface, #f7f0f8);
    color: var(--muted, #56515d);
    font-size: 12px;
    cursor: pointer;
    transition: all 0.16s ease;
  }
  .category-chip:hover {
    border-color: var(--accent, #705394);
    color: var(--accent-strong, #60427f);
  }
  .category-chip.active {
    background: var(--accent, #705394);
    border-color: var(--accent, #705394);
    color: var(--on-accent,#fff);
  }
  .secondary-button {
    padding: 10px 20px;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 10px;
    background: var(--surface-raised, #fffaff);
    color: var(--text, #24212a);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: all 0.16s ease;
  }
  .secondary-button:hover {
    background: var(--surface-muted, #eee7f0);
    border-color: var(--accent, #705394);
  }
</style>
