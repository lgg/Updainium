<script lang="ts">
  import {originChoices,authorityChoices,originName,type Origin,type Authority} from "./localInventory.ts";
  import {t} from "./i18n.ts";
  import type {ClassificationPatch} from "./trackedAuthority.ts";
  let {disabled=false,onApply}:{disabled?:boolean;onApply:(patch:ClassificationPatch)=>Promise<void>}=$props();
  let origin=$state<Origin|"keep"|"">("keep"),authority=$state<Authority|"keep"|"">("keep"),busy=$state(false),error=$state("");
  async function apply(){
    if(disabled||busy||(origin==="keep"&&authority==="keep"))return;
    busy=true;error="";
    try{await onApply({origin:origin||undefined,authority:authority||undefined});origin="keep";authority="keep";}catch(e){error=String(e);}finally{busy=false;}
  }
</script>
<div class="classification">
  <label>{t("localInventory.origin")}<select bind:value={origin} disabled={disabled||busy}><option value="keep">{t("localInventory.keep")}</option><option value="">{t("localInventory.detected")}</option>{#each originChoices as value}<option value={value}>{originName(value)}</option>{/each}</select></label>
  <label>{t("localInventory.authority")}<select bind:value={authority} disabled={disabled||busy}><option value="keep">{t("localInventory.keep")}</option><option value="">{t("trackedAuthority.configured")}</option>{#each authorityChoices as value}<option value={value}>{t("localInventory.authorities."+value)}</option>{/each}</select></label>
  <p>{t("trackedAuthority.hint")}</p>
  <button type="button" disabled={disabled||busy||(origin==="keep"&&authority==="keep")} onclick={apply}>{t("localInventory.classify")}</button>
  {#if error}<p role="alert">{error}</p>{/if}
</div>
<style>
  .classification{display:grid;gap:8px}label{display:grid;gap:4px;font-size:13px;color:var(--muted)}
  select,button{font:inherit;padding:8px;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text);max-width:100%}button:disabled{opacity:.5}p{margin:0;color:var(--muted);font-size:12px}
</style>
