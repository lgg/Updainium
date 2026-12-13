<script lang="ts">
  import {onMount} from "svelte";
  import {getActiveKeymap,onKeymapChanged,getKeymapStatus} from "./keymap";
  import {executeCommand,listCommands,onCommandsChanged} from "./commands";
  import {reviewShortcutBindings} from "./shortcutModel";
  import {showSnackbar} from "./snackbar.svelte";
  import {t} from "./i18n";
  let revision=$state(0);
  let status=$derived.by(()=>{revision;return getKeymapStatus();});
  let rows=$derived.by(()=>{
    revision;
    return reviewShortcutBindings(getActiveKeymap(),new Set(listCommands().map(command=>command.id)),new Set(status.rejected));
  });
  let conflicts=$derived(rows.filter(row=>row.state==="conflict").length);
  let opening=$state(false);
  onMount(()=>{
    const offKeymap=onKeymapChanged(()=>revision++);
    const offCommands=onCommandsChanged(()=>revision++);
    revision++;
    return ()=>{offKeymap();offCommands();};
  });
  async function edit(){
    if(opening)return;opening=true;
    try{await executeCommand("config.openKeymapJson");}
    catch(error){showSnackbar(String(error),6000,"error");}
    finally{opening=false;}
  }
</script>

<div class="keymap-review native-controls">
  <p>{t("keymapReview.hint")}</p>
  {#if status.state==="unavailable"}<p role="alert" class="conflict">{t("keymapReview.unreadable")}</p>
  {:else if status.state==="degraded"}<p role="status" class="conflict">{t("keymapReview.rejected",{count:status.rejected.length})}</p>{/if}
  {#if conflicts}<p role="status" class="conflict">{t("keymapReview.conflicts",{count:conflicts})}</p>{/if}
  {#if rows.length}
    <ul class="bindings" aria-label={t("keymapReview.title")}>
      {#each rows as row (row.id)}
        <li><div class="binding"><span>{row.id}</span>{#if row.binding}<kbd>{row.binding}</kbd>{/if}</div>
          <span class:conflict={row.state==="conflict"||row.state==="invalid"}>{t("keymapReview."+row.state)}</span>
        </li>
      {/each}
    </ul>
  {:else}
    <p>{t("keymapReview.empty")}</p>
  {/if}
  <button type="button" class="native-control" onclick={edit} disabled={opening}>{t("commands.config.openKeymapJson")}</button>
</div>

<style>
  .keymap-review{display:grid;gap:12px}
  p{margin:0;line-height:1.5}
  .bindings{list-style:none;padding:0;margin:0;display:grid;gap:6px}
  li{display:flex;flex-wrap:wrap;justify-content:space-between;align-items:center;gap:8px;padding:8px 0;border-bottom:1px solid var(--border);overflow-wrap:anywhere}
  .binding{display:flex;flex-wrap:wrap;align-items:center;gap:8px;min-width:0}
  kbd{font:inherit;font-size:.85em;border:1px solid var(--border);border-radius:5px;padding:2px 6px}
  .conflict{font-weight:600}
  button{justify-self:start}
</style>
