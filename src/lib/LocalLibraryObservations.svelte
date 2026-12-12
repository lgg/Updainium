<script lang="ts">
  import {t} from "./i18n.ts";
  import {originOf,authorityOf,originName,type LocalEntry} from "./localInventory.ts";
  import {distinctObservationCount,type Reconciliation} from "./inventoryReconciliation.ts";
  let {rows,reviews,disabled,onOpen}:{rows:LocalEntry[];reviews:ReadonlyMap<string,Reconciliation>;disabled:boolean;onOpen:()=>Promise<void>}=$props();
  const pageSize=25;
  let page=$state(1);
  $effect(()=>{rows;page=1;});
  const pages=$derived(Math.max(1,Math.ceil(rows.length/pageSize)));
  const currentPage=$derived(Math.min(page,pages));
</script>
<section class="local-observations" aria-labelledby="library-local-title">
  <header><h2 id="library-local-title">{t("localInventory.saved",{count:rows.length})}</h2><button type="button" {disabled} onclick={onOpen}>{t("localInventory.openInventory")}</button></header>
  <p>{t("localInventory.libraryReadOnly")} · {t("localInventory.distinctGroupCount",{count:distinctObservationCount(rows)})}</p>
  {#each rows.slice((currentPage-1)*pageSize,currentPage*pageSize) as row (row.id)}
    {@const review=reviews.get(row.id)}
    <article><strong>{row.name}</strong><small>{row.adapter} · {originName(originOf(row))} · {t("localInventory.authorities."+authorityOf(row))}</small>
      {#if row.build}<small>{t("localInventory.reportedBuild",{build:row.build})}</small>{/if}
      <small>{t("localInventory.observed",{date:new Date(row.observedAt).toLocaleString()})} · {t("sourceStatus.installationUnknown")}</small>
      {#if review?.stale}<small>{t("localInventory.stale")}</small>{/if}
      {#if review?.sameInstallation}<small>{t("localInventory.overlap",{count:review.sameInstallation})}</small>{/if}
      {#if review?.sharedPath}<small>{t("localInventory.sharedPath",{count:review.sharedPath})}</small>{/if}
      {#if review?.conflictingBuild}<small>{t("localInventory.buildConflict")}</small>{/if}
    </article>
  {/each}
  {#if pages>1}<div class="pages"><button type="button" disabled={currentPage<=1} onclick={()=>page=currentPage-1}>{t("storeInventory.previous")}</button><span>{currentPage} / {pages}</span><button type="button" disabled={currentPage>=pages} onclick={()=>page=currentPage+1}>{t("storeInventory.next")}</button></div>{/if}
</section>
<style>
  .local-observations{display:grid;gap:8px;margin-top:18px;overflow-wrap:anywhere}
  header,.pages{display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap}
  h2{font-size:16px;margin:0}p,small{margin:0;color:var(--muted);font-size:12px}
  article{display:grid;gap:4px;padding:12px;border:1px solid var(--border);border-radius:10px;background:var(--surface)}
  button{font:inherit;color:var(--text);background:var(--surface);border:1px solid var(--border);border-radius:8px;padding:6px 10px}
  button:disabled{opacity:.5}button:focus-visible{outline:2px solid var(--accent)}
</style>
