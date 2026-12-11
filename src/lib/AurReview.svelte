<script lang="ts">
  import {invoke} from "@tauri-apps/api/core";
  import {t} from "./i18n.ts";
  let {id,disabled=false}:{id:string;disabled?:boolean}=$props();
  let busy=$state(false),error=$state(""),review=$state<{program:string;arguments:string[];candidate:string;installed:string|null}|null>(null);
  async function load(){
    if(busy||disabled)return;
    const target=id;busy=true;error="";review=null;
    try{const value=await invoke<typeof review>("review_aur_package",{id:target});if(id===target)review=value;}
    catch(cause){if(id===target)error=String(cause);}finally{busy=false;}
  }
</script>
<div class="aur-review">
  <button type="button" disabled={busy||disabled} onclick={load}>{t("nativeManagers.aurReview")}</button>
  {#if review}
    <p>{t("nativeManagers.aurReviewWarning")}</p>
    <p>{review.candidate}{review.installed?" · "+review.installed:""}</p>
    <pre tabindex="0">{[review.program,...review.arguments].join(" ")}</pre>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</div>
<style>
  .aur-review{display:grid;gap:6px;max-width:100%;min-width:0}
  button{font:inherit;padding:5px 8px;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text)}
  p{margin:0;font-size:12px}
  pre{margin:0;white-space:pre-wrap;overflow-wrap:anywhere;user-select:text;font-size:12px}
</style>
