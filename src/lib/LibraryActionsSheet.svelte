<script lang="ts">
  import LibrarySheet from "./LibrarySheet.svelte";
  import TrackedClassification from "./TrackedClassification.svelte";
  import type {ClassificationPatch} from "./trackedAuthority.ts";
  import { t } from "./i18n.ts";
  let {count,busy,onClose,batchDelete,batchCheckRelease,batchInstallOrUpdate,batchPin,batchUnpin,batchFavorite,batchUnfavorite,batchClassify}:{
    count:number;busy:boolean;onClose:()=>void;
    batchDelete:()=>void;batchCheckRelease:()=>void;batchInstallOrUpdate:()=>void;
    batchPin:()=>void;batchUnpin:()=>void;batchFavorite:()=>void;batchUnfavorite:()=>void;batchClassify:(patch:ClassificationPatch)=>Promise<void>;
  }=$props();
</script>

<LibrarySheet title={t("dialogs.actionsTitle",{count})} id="actions-title" closeLabel={t("dialogs.closeActions")} overlayLabel={t("dialogs.closeActionsSheet")} onClose={onClose}>
        <div class="action-list">
          <button class="action-item destructive" type="button" disabled={busy} onclick={batchDelete}>
            <svg xmlns="http://www.w3.org/2000/svg" height="20px" viewBox="0 -960 960 960" width="20px" fill="currentColor" aria-hidden="true"><path d="M280-120q-33 0-56.5-23.5T200-200v-520h-40v-80h200v-40h240v40h200v80h-40v520q0 33-23.5 56.5T680-120H280Zm400-600H280v520h400v-520ZM360-280h80v-360h-80v360Zm160 0h80v-360h-80v360ZM280-720v520-520Z"/></svg>
            <span>{t("cards.delete")}</span>
          </button>
          <button class="action-item" type="button" disabled={busy} onclick={batchCheckRelease}>
            <svg xmlns="http://www.w3.org/2000/svg" height="20px" viewBox="0 -960 960 960" width="20px" fill="currentColor" aria-hidden="true"><path d="M204-318q-22-38-33-78t-11-82q0-134 93-228t227-94h7l-64-64 56-56 160 160-160 160-56-56 64-64h-7q-100 0-170 70.5T240-478q0 26 6 51t18 49l-60 60ZM481-40 321-200l160-160 56 56-64 64h7q100 0 170-70.5T720-482q0-26-6-51t-18-49l60-60q22 38 33 78t11 82q0 134-93 228t-227 94h-7l64 64-56 56Z"/></svg>
            <span>{t("cards.recheckRelease")}</span>
          </button>
          <button class="action-item" type="button" disabled={busy} onclick={batchInstallOrUpdate}>
            <svg xmlns="http://www.w3.org/2000/svg" height="20px" viewBox="0 -960 960 960" width="20px" fill="currentColor" aria-hidden="true"><path d="M480-320 280-520l56-58 104 104v-326h80v326l104-104 56 58-200 200ZM240-160q-33 0-56.5-23.5T160-240v-120h80v120h480v-120h80v120q0 33-23.5 56.5T720-160H240Z"/></svg>
            <span>{t("cards.installOrUpdate")}</span>
          </button>
          <button class="action-item" type="button" disabled={busy} onclick={batchPin}>
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M16,12l2,2v2H13v6l-1,1l-1-1V16H6V14l2-2V5H7V3H17V5H16v7ZM8.85,14h6.3L14,12.85V5H10v7.85L8.85,14ZM12,14Z"/></svg>
            <span>{t("cards.pinToTop")}</span>
          </button>
          <button class="action-item" type="button" disabled={busy} onclick={batchUnpin}>
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M17,3V5H16v8.17l-2-2V5H10V7.18L7.83,5L7,4.17V3H17ZM12,23l-1-1V16H6V14l2-2V10.85L1.4,4.2L2.8,2.8L21.2,21.2l-1.45,1.4L13.15,16H13v6l-1,1ZM8.85,14h2.3l-1.1-1.1L10,12.85L8.85,14ZM12,9.17ZM10.05,12.9Z"/></svg>
            <span>{t("cards.unpin")}</span>
          </button>
          <button class="action-item" type="button" disabled={busy} onclick={batchFavorite}>
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M11,11.48ZM11,21L7.83,18.15q-1.8-1.63-3.09-2.9t-2.12-2.4T1.39,10.68Q1,9.63 1,8.48Q1,6.13 2.58,4.56T6.5,3Q7.8,3 8.98,3.55T11,5.1q0.85-1 2.03-1.55T15.5,3q2.03,0 3.4,1.14T20.78,7q0,0-0.34,0T19.71,7T18.99,7T18.65,7Q18.2,6 17.33,5.5T15.5,5q-1.27,0-2.2,0.69T11.58,7.5H10.43Q9.65,6.38 8.66,5.69Q7.68,5 6.5,5Q5.08,5 4.04,5.99Q3,6.97 3,8.48Q3,9.3 3.35,10.15T4.6,12.11q0.9,1.11 2.45,2.6T11,18.3q0.65-0.57 1.53-1.32t1.4-1.32t1.4-1.25q0,0 0.22,0.22q0.22,0.23 0.49,0.49t0.49,0.49t0.23,0.22q-0.55,0.5-1.4,1.24t-1.5,1.31L11,21Zm7-4V14H15V12h3V9h2v3h3v2H20v3H18Z"/></svg>
            <span>{t("cards.markFavorite")}</span>
          </button>
          <button class="action-item" type="button" disabled={busy} onclick={batchUnfavorite}>
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M11,11.48ZM11,21L7.83,18.15q-1.8-1.63-3.09-2.9t-2.12-2.4T1.39,10.68Q1,9.63 1,8.48Q1,6.13 2.58,4.56T6.5,3Q7.8,3 8.98,3.55T11,5.1q0.85-1 2.03-1.55T15.5,3q2.1,0 3.83,1.47t1.72,4q0,0.35-0.05,0.74T20.85,10q0,0-0.34,0t-0.73,0t-0.73,0q-0.34,0-0.34,0q0.13-0.45 0.2-0.85T19,8.4q0-1.88-1.25-2.64T15.5,5q-1.27,0-2.2,0.69T11.58,7.5H10.43Q9.65,6.38 8.66,5.69Q7.68,5 6.5,5Q5.08,5 4.04,5.99Q3,6.97 3,8.48Q3,6.97 3,8.48Q3,9.3 3.35,10.15T4.6,12.11q0.9,1.11 2.45,2.6T11,18.3q0.65-0.57 1.53-1.32t1.4-1.32t1.4-1.25q0,0 0.22,0.22q0.22,0.23 0.49,0.49t0.49,0.49t0.23,0.22q-0.55,0.5-1.4,1.24t-1.5,1.31L11,21Zm4-7V12h8v2H15Z"/></svg>
            <span>{t("cards.removeFavorite")}</span>
          </button>
        </div>
        <details><summary>{t("localInventory.classify")}</summary><TrackedClassification disabled={busy||count>100} onApply={batchClassify}/></details>
</LibrarySheet>

<style>
  .action-list {
    display: grid;
    gap: 4px;
  }
  .action-item {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 14px 16px;
    border: 0;
    border-radius: 10px;
    background: transparent;
    color: var(--text, #24212a);
    font-size: 14px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition: background 0.16s ease;
  }
  .action-item:hover {
    background: var(--surface-muted, #eee7f0);
  }
  .action-item.destructive {
    color: var(--danger,#a12e31);
  }
  .action-item.destructive:hover {
    background: color-mix(in srgb, var(--danger,#a12e31) 10%, transparent);
  }
  .action-item svg {
    flex: 0 0 auto;
    color: var(--muted, #56515d);
  }
  .action-item.destructive svg {
    color: var(--danger,#a12e31);
  }

  .action-item:disabled {opacity:.5;cursor:wait;}
</style>
