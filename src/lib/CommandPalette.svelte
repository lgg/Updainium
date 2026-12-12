<script lang="ts">
  import { onMount } from "svelte";
  import {hasBlockingModal} from "./modalScope.ts";
  import { executeCommand, findCommands, onCommandsChanged, registerCommand, type Command } from "./commands";
  import { showSnackbar } from "./snackbar.svelte";
  import { t } from "./i18n.ts";

  let open = $state(false);
  let query = $state("");
  let selected = $state(0);
  let input = $state<HTMLInputElement>();
  let dialog = $state<HTMLDialogElement>();
  let previousFocus:HTMLElement|null=null;
  let composing=false;

  let registryRevision=$state(0);
  const commands = $derived.by(()=>{
    if(!open)return [];
    registryRevision;
    return findCommands(query);
  });

  function openPalette(): void {
    if(hasBlockingModal())return;
    previousFocus=document.activeElement instanceof HTMLElement?document.activeElement:null;
    query = "";
    selected = 0;
    open = true;
  }

  function closePalette(): void {
    open = false;
    composing=false;
    if(dialog?.open)dialog.close();
    if(previousFocus?.isConnected)previousFocus.focus({preventScroll:true});
    previousFocus=null;
  }

  function togglePalette(): void {
    if (open) closePalette();
    else openPalette();
  }

  async function runCommand(command: Command): Promise<void> {
    if (!command) return;
    closePalette();
    try {
      await executeCommand(command.id,command);
    } catch (cause) {
      showSnackbar(cause instanceof Error ? cause.message : String(cause), 6000, "error");
    }
  }

  function onInput(): void {
    selected = 0;
  }

  function onKeydown(event: KeyboardEvent): void {
    if(composing||event.isComposing||event.keyCode===229)return;
    if(event.repeat&&event.key==="Enter"){event.preventDefault();return;}
    if(event.key==="Tab"){event.preventDefault();input?.focus({preventScroll:true});return;}
    if (event.key === "Escape") {
      event.preventDefault();
      closePalette();
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (commands.length) selected = (selected + 1) % commands.length;
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      if (commands.length) selected = (selected - 1 + commands.length) % commands.length;
      return;
    }
    if (event.key === "Enter") {
      if(event.target!==input)return;
      event.preventDefault();
      const command = commands[selected];
      if (command) void runCommand(command);
    }
  }

  $effect(() => {
    if(!open||!dialog)return;
    try{
      if(!dialog.open){
        if(hasBlockingModal()){closePalette();return;}
        dialog.showModal();
      }
      input?.focus({preventScroll:true});
    }catch(error){
      closePalette();
      showSnackbar(String(error),6000,"error");
    }
  });

  $effect(()=>{if(open&&commands[selected])document.getElementById(`command-${selected}`)?.scrollIntoView({block:"nearest"});});

  onMount(() => {
    const unsubscribe=onCommandsChanged(()=>{registryRevision++;selected=0;});
    const dispose = registerCommand({
      id: "command.palette",
      title: t("commandPalette.toggle"),
      category: t("commandPalette.category"),
      keywords: ["commands", "search"],
      run: togglePalette,
    });
    return ()=>{unsubscribe();dispose();};
  });
</script>

{#if open}
  <dialog
    bind:this={dialog}
    class="palette-backdrop"
    aria-label={t("commandPalette.title")}
    oncancel={(event)=>{event.preventDefault();if(!composing)closePalette();}}
    onkeydown={onKeydown}
    onclick={(event) => {
      if (event.target === event.currentTarget) closePalette();
    }}
  >
    <div class="palette">
      <div class="palette-input-row">
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" aria-hidden="true" width="24" height="24">
          <defs>
            <linearGradient id="background" x1="36" y1="20" x2="476" y2="492" gradientUnits="userSpaceOnUse">
              <stop stop-color="#a78bfa"/>
              <stop offset=".52" stop-color="#6841c8"/>
              <stop offset="1" stop-color="#39218f"/>
            </linearGradient>
          </defs>
          <circle cx="256" cy="256" r="216" fill="url(#background)"/>
          <path d="M256 120v162m-66-66 66 66 66-66M158 319v25a24 24 0 0 0 24 24h148a24 24 0 0 0 24-24v-25" fill="none" stroke="#fff" stroke-linecap="round" stroke-linejoin="round" stroke-width="27"/>
        </svg>
        <input
          bind:this={input}
          bind:value={query}
          oninput={onInput}
          oncompositionstart={()=>{composing=true;}}
          oncompositionend={()=>{composing=false;}}
          placeholder={t("commandPalette.placeholder")}
          aria-label={t("commandPalette.search")}
          role="combobox"
          aria-expanded="true"
          aria-controls="command-list"
          aria-autocomplete="list"
          aria-activedescendant={commands[selected] ? `command-${selected}` : undefined}
          autocomplete="off"
          spellcheck="false"
        />
        <kbd>Esc</kbd>
      </div>
      <div class="palette-list" id="command-list" role="listbox" aria-label={t("commandPalette.commands")}>
        {#each commands as command, index (command.id)}
          <button
            class="palette-item"
            class:selected={index === selected}
            id={`command-${index}`}
            type="button"
            role="option"
            aria-selected={index === selected}
            tabindex="-1"
            onmousedown={(event)=>event.preventDefault()}
            onclick={() => runCommand(command)}
            onmousemove={() => (selected = index)}
          >
            <span class="palette-item-title">{command.title}</span>
            {#if command.category}
              <span class="palette-item-category">{command.category}</span>
            {/if}
          </button>
        {:else}
          <div class="palette-empty">{t("commandPalette.noMatches", { query })}</div>
        {/each}
      </div>
      <div class="palette-footer">
        <span><kbd>↑</kbd><kbd>↓</kbd> {t("commandPalette.navigate")}</span>
        <span><kbd>Enter</kbd> {t("commandPalette.run")}</span>
        <span><kbd>Esc</kbd> {t("commandPalette.close")}</span>
      </div>
    </div>
  </dialog>
{/if}

<style>
  .palette-backdrop {
    position: fixed;
    inset: 0;
    width: 100%;
    height: 100%;
    max-width: none;
    max-height: none;
    margin: 0;
    border: 0;
    box-sizing: border-box;
    padding: 12vh 16px 16px;
    background: transparent;
    overflow: auto;
  }
  .palette-backdrop[open] {
    display: flex;
    align-items: flex-start;
    justify-content: center;
  }
  .palette-backdrop::backdrop {
    background: rgb(20 16 24 / 35%);
    backdrop-filter: blur(3px);
  }

  .palette {
    width: min(620px, 100%);
    overflow: hidden;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 18px;
    background: var(--surface-raised, #fffaff);
    color: var(--text, #24212a);
    box-shadow: 0 24px 80px rgb(20 16 24 / 28%);
  }

  .palette-input-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border, #e9e0ec);
  }

  .palette-input-row svg {
    width: 20px;
    height: 20px;
    flex: 0 0 auto;
    color: var(--muted, #56515d);
  }

  .palette-input-row input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--text, #24212a);
    font: inherit;
    font-size: 16px;
  }

  .palette-input-row input::placeholder {
    color: var(--muted, #56515d);
  }

  .palette kbd {
    padding: 2px 6px;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 6px;
    background: var(--surface-muted, #eee7f0);
    color: var(--muted, #56515d);
    font-family: inherit;
    font-size: 11px;
    line-height: 1.4;
  }

  .palette-list {
    max-height: min(360px, 55vh);
    overflow-y: auto;
    padding: 6px;
  }

  .palette-item {
    display: flex;
    width: 100%;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 12px;
    border: 0;
    border-radius: 10px;
    background: transparent;
    color: var(--text, #24212a);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .palette-item.selected {
    background: var(--surface-muted, #eee7f0);
  }

  .palette-item-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .palette-item-category {
    flex: 0 0 auto;
    color: var(--muted, #56515d);
    font-size: 12px;
  }

  .palette-empty {
    padding: 18px 12px;
    color: var(--muted, #56515d);
    text-align: center;
  }

  .palette-footer {
    display: flex;
    flex-wrap:wrap;
    gap: 16px;
    padding: 9px 16px;
    border-top: 1px solid var(--border, #e9e0ec);
    color: var(--muted, #56515d);
    font-size: 11px;
  }

  .palette-footer span {
    display: flex;
    gap: 5px;
    align-items: center;
  }
</style>