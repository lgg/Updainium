<script lang="ts">
  import {open} from "@tauri-apps/plugin-dialog";
  import {t} from "./i18n.ts";
  import type {TrackedSource} from "./catalog.ts";
  import {createDetachedRule,detachedRuleMatches,type DetachedSignatureRule} from "./detachedSignaturePolicy.ts";
  let {source,rule,disabled,onSave}:{source:TrackedSource;rule:unknown;disabled:boolean;onSave:(source:TrackedSource,rule:DetachedSignatureRule|undefined)=>Promise<void>}=$props();
  let fingerprint=$state("");let signaturePath=$state("");let keyringPath=$state("");
  let busy=$state(false);let error=$state("");
  let matches=$derived(detachedRuleMatches(rule,source));
  async function choose(kind:"signature"|"keyring"){
    if(disabled||busy)return;
    busy=true;error="";
    try{
      const value=await open({title:t("signature.detached."+kind),multiple:false,directory:false});
      if(typeof value==="string"){if(kind==="signature")signaturePath=value;else keyringPath=value;}
    }catch(e){error=e instanceof Error?e.message:String(e);}
    finally{busy=false;}
  }
  async function save(remove=false){
    if(disabled||busy)return;
    busy=true;error="";
    try{await onSave(source,remove?undefined:createDetachedRule(source,fingerprint,signaturePath,keyringPath));}
    catch(e){error=e instanceof Error?e.message:String(e);}
    finally{busy=false;}
  }
</script>

<details class="detached">
  <summary>{t("signature.detached.title")}</summary>
  <p>{t("signature.detached.description")}</p>
  {#if rule!==undefined}
    <p>{t(matches?"signature.detached.active":"signature.detached.stale")}</p>
    {#if detachedRuleMatches(rule,source)}<p class="fingerprint">{rule.fingerprint}</p>{#if rule.publishedSha256}<p class="fingerprint">SHA-256: {rule.publishedSha256}</p>{/if}{/if}
    <button type="button" disabled={disabled||busy} onclick={()=>save(true)}>{t("signature.detached.remove")}</button>
  {/if}
  <label>{t("signature.detached.fingerprint")}<input type="text" maxlength="64" spellcheck="false" bind:value={fingerprint} disabled={disabled||busy}/></label>
  <button type="button" disabled={disabled||busy} onclick={()=>choose("keyring")}>{t("signature.detached.keyring")}</button>
  {#if keyringPath}<span class="path">{keyringPath}</span>{/if}
  <button type="button" disabled={disabled||busy} onclick={()=>choose("signature")}>{t("signature.detached.signature")}</button>
  {#if signaturePath}<span class="path">{signaturePath}</span>{/if}
  <button type="button" disabled={disabled||busy||!fingerprint.trim()||!keyringPath||!signaturePath||source.releaseCheckSucceeded!==true||!source.assetUrl} onclick={()=>save()}>{t("signature.detached.save")}</button>
  {#if error}<p role="alert">{error}</p>{/if}
</details>
<style>
  .detached{display:block;margin-top:.75rem;min-width:0}
  summary{cursor:pointer;font-weight:600}
  label{display:grid;gap:.3rem;margin:.5rem 0}
  input,button{font:inherit;color:inherit;background:var(--surface-raised);border:1px solid var(--border);border-radius:.5rem;padding:.45rem;min-width:0}
  button{display:block;margin:.4rem 0;cursor:pointer}
  input,button{max-width:100%}input:focus-visible,button:focus-visible,summary:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  button:disabled{opacity:.5;cursor:default}
  .path,.fingerprint{overflow-wrap:anywhere;font-size:.85em}
</style>
