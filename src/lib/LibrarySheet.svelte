<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "./i18n.ts";
  let {title,id,closeLabel,overlayLabel,onClose,children,footer}:{
    title:string; id:string; closeLabel:string; overlayLabel:string; onClose:()=>void; children:Snippet; footer?:Snippet;
  }=$props();
</script>

<button class="bottom-sheet-overlay" type="button" onclick={onClose} aria-label={overlayLabel}></button>
<section class="bottom-sheet" aria-labelledby={id}>
  <div class="sheet-header">
    <h2 {id}>{title}</h2>
    <button class="close-button" type="button" onclick={onClose} aria-label={closeLabel} data-tooltip={t("actions.close")}>
      <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="m256-200-56-56 224-224-224-224 56-56 224 224 224-224 56 56-224 224 224 224-56 56-224-224-224 224Z"/></svg>
    </button>
  </div>
  <div class="sheet-content">
    {@render children()}
  </div>
  {#if footer}<div class="sheet-actions">{@render footer()}</div>{/if}
</section>

<style>
  .bottom-sheet-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.3);
    z-index: 100;
    animation: fade-in 0.2s ease-out;
    border: none;
    padding: 0;
    margin: 0;
    cursor: pointer;
  }
  .bottom-sheet {
    position: fixed;
    bottom: 0;
    left: 0;
    right: 0;
    z-index: 101;
    background: var(--surface-raised, #fffaff);
    border-radius: 24px 24px 0 0;
    box-shadow: 0 -4px 20px rgba(0, 0, 0, 0.15);
    animation: slide-up 0.3s ease-out;
    max-height: 85vh;
    display: flex;
    flex-direction: column;
  }
  .bottom-sheet { width:100%; max-width:480px; margin:0 auto; }
  .sheet-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 20px 24px;
    border-bottom: 1px solid var(--border, #e9e0ec);
  }
  .sheet-header h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    color: var(--text, #24212a);
  }
  .close-button {
    display: grid;
    width: 40px;
    height: 40px;
    place-items: center;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--muted, #56515d);
    cursor: pointer;
    transition: background 0.16s ease, color 0.16s ease;
  }
  .close-button:hover {
    background: var(--surface-muted, #eee7f0);
    color: var(--accent, #705394);
  }
  .sheet-content {
    padding: 20px 24px;
    overflow-y: auto;
    flex: 1;
  }
  .sheet-actions {
    display: flex;
    justify-content: flex-end;
    gap: 12px;
    padding: 16px 24px;
    border-top: 1px solid var(--border, #e9e0ec);
    background: var(--surface, #f7f0f8);
    border-radius: 0 0 24px 24px;
  }
  @keyframes fade-in {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  @keyframes slide-up {
    from { transform: translateY(100%); opacity: 0; }
    to { transform: translateY(0); opacity: 1; }
  }
</style>
