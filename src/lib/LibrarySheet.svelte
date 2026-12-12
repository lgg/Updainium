<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { t } from "./i18n.ts";
  let {title,id,closeLabel,overlayLabel,onClose,children,footer}:{
    title:string; id:string; closeLabel:string; overlayLabel:string; onClose:()=>void; children:Snippet; footer?:Snippet;
  }=$props();
  let dialog=$state<HTMLDialogElement>();
  onMount(()=>{
    const node=dialog;
    if(!node)return;
    const previous=document.activeElement;
    node.showModal();
    const backdrop=(event:MouseEvent)=>{if(event.target===node){const bounds=node.getBoundingClientRect();if(event.clientX<bounds.left||event.clientX>bounds.right||event.clientY<bounds.top||event.clientY>bounds.bottom)onClose();}};
    node.addEventListener("click",backdrop);
    return()=>{node.removeEventListener("click",backdrop);if(node.open)node.close();if(previous instanceof HTMLElement&&previous.isConnected&&document.activeElement===document.body)previous.focus();};
  });
</script>

<dialog class="bottom-sheet" bind:this={dialog} aria-labelledby={id} oncancel={event=>{event.preventDefault();onClose();}}>
  <div class="sheet-header">
    <h2 {id}>{title}</h2>
    <button class="close-button" type="button" onclick={onClose} aria-label={closeLabel} title={overlayLabel} data-tooltip={t("actions.close")}>
      <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="m256-200-56-56 224-224-224-224 56-56 224 224 224-224 56 56-224 224 224 224-56 56-224-224-224 224Z"/></svg>
    </button>
  </div>
  <div class="sheet-content">
    {@render children()}
  </div>
  {#if footer}<div class="sheet-actions">{@render footer()}</div>{/if}
</dialog>

<style>
  .bottom-sheet::backdrop { background:rgba(0,0,0,.3); }
  .bottom-sheet {
    position: fixed;
    inset:auto 0 0;
    padding:0;
    border:0;
    color:var(--text);
    z-index: 101;
    background: var(--surface-raised, #fffaff);
    border-radius: 24px 24px 0 0;
    box-shadow: 0 -4px 20px rgba(0, 0, 0, 0.15);
    animation: slide-up 0.3s ease-out;
    max-height: 85vh;
    flex-direction: column;
  }
  .bottom-sheet { width:100%; max-width:min(560px,100%); margin:0 auto; }
  .bottom-sheet[open]{display:flex}
  .sheet-content{min-height:0;overscroll-behavior:contain}
  .sheet-header,.sheet-actions{flex:none}
  .sheet-actions{flex-wrap:wrap}
  .close-button:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  .sheet-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 20px 24px;
    border-bottom: 1px solid var(--border, #e9e0ec);
  }
  .sheet-header h2 {
    min-width:0;overflow-wrap:anywhere;
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    color: var(--text, #24212a);
  }
  .close-button {
    display: grid;
    width: 40px;
    height: 40px;
    flex:none;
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
  @media(prefers-reduced-motion:reduce){.bottom-sheet{animation:none}}
  @media(max-width:480px){.sheet-header,.sheet-content,.sheet-actions{padding:12px 16px}}
  @keyframes slide-up {
    from { transform: translateY(100%); opacity: 0; }
    to { transform: translateY(0); opacity: 1; }
  }
</style>
