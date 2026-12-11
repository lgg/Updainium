<script lang="ts">
  import {invoke} from "@tauri-apps/api/core";
  import {onDestroy} from "svelte";
  import {t} from "./i18n.ts";
  let {id,disabled=false}:{id:string;disabled?:boolean}=$props();
  type Review={program:string;arguments:string[];candidate:string;installed:string|null};
  let error=$state(""),review=$state<Review|null>(null);
  let requestId=$state<string|null>(null),reviewedId=$state<string|null>(null);
  const busy=$derived(requestId!==null);
  function reset(){
    const request=requestId;
    requestId=null;reviewedId=null;review=null;error="";
    if(request)void invoke("cancel_package_query",{requestId:request}).catch(()=>{});
  }
  onDestroy(reset);
  $effect(()=>{if(disabled||(reviewedId!==null&&reviewedId!==id))reset();});
  async function load(){
    if(busy||disabled)return;
    const target=id,request=crypto.randomUUID();
    requestId=request;reviewedId=target;error="";review=null;
    const current=()=>requestId===request&&id===target&&!disabled;
    try{
      const value=await invoke<Review>("review_aur_package",{id:target,requestId:request});
      if(current())review=value;
    }catch(cause){if(current())error=String(cause);}
    finally{if(requestId===request)requestId=null;}
  }
</script>
<div class="aur-review">
  <button type="button" disabled={busy||disabled} onclick={load}>{t("nativeManagers.aurReview")}</button>
  {#if busy}<button type="button" onclick={reset}>{t("nativeManagers.cancelQuery")}</button>{/if}
  {#if review&&!disabled&&reviewedId===id}
    <p>{t("nativeManagers.aurReviewWarning")}</p>
    <p>{review.candidate}{review.installed?" · "+review.installed:""}</p>
    <pre tabindex="0">{[review.program,...review.arguments].join(" ")}</pre>
  {/if}
  {#if error&&!disabled&&reviewedId===id}<p role="alert">{error}</p>{/if}
</div>
<style>
  .aur-review{display:grid;gap:6px;max-width:100%;min-width:0}
  button{font:inherit;padding:5px 8px;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text)}
  p{margin:0;font-size:12px}
  pre{margin:0;white-space:pre-wrap;overflow-wrap:anywhere;user-select:text;font-size:12px}
</style>
