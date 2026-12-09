<script lang="ts">
 import {open,confirm} from "@tauri-apps/plugin-dialog";
 import {invoke} from "@tauri-apps/api/core";
 import type {TrackedSource} from "./catalog";
 import type {ExistingInstallation} from "./installationLink";
 import {validVersionIdentity} from "./versionComparison";
 import {t} from "./i18n";
 let {source,disabled,onLink}:{source:TrackedSource;disabled:boolean;onLink:(preview:ExistingInstallation,version:string)=>Promise<void>}=$props();
 let preview=$state<ExistingInstallation|null>(null),manual=$state(""),busy=$state(false),error=$state("");
 async function inspect(directory:boolean){
  if(disabled||busy)return;busy=true;preview=null;manual="";error="";
  try{const path=await open({directory,multiple:false,title:t("installationLink.choose")});if(typeof path==="string")preview=await invoke<ExistingInstallation>("inspect_existing_installation",{path});}
  catch(e){error=String(e);}finally{busy=false;}
 }
 async function link(){
  if(!preview||disabled||busy||!validVersionIdentity(preview.version??manual.trim()))return;
  const selected=preview;busy=true;error="";
  try{if(!await confirm(t("installationLink.confirm",{repo:source.repo,version:selected.version??manual.trim()}),{title:t("installationLink.title")}))return;await onLink(selected,manual);preview=null;manual="";}
  catch(e){error=String(e);}finally{busy=false;}
 }
</script>
<section class="link-card"><strong>{t("installationLink.title")}</strong><p>{t(source.trackingOnly?"installationLink.active":"installationLink.hint")}</p>
 <div class="actions"><button type="button" disabled={disabled||busy} onclick={()=>inspect(false)}>{t("installationLink.file")}</button><button type="button" disabled={disabled||busy} onclick={()=>inspect(true)}>{t("installationLink.folder")}</button></div>
 {#if preview}<div class="preview"><p>{preview.path}</p><p>{t("installationLink.repository")}: {source.url}</p><p>{t("installationLink.asset")}: {source.assetName||"—"}</p>{#if preview.identifier}<p>{t("installationLink.identifier")}: {preview.identifier} · {preview.version}</p>{:else}<p>{preview.reason}</p><label>{t("installationLink.manual")}<input bind:value={manual} maxlength="256" /></label>{/if}<button type="button" disabled={busy||disabled||!validVersionIdentity(preview.version??manual.trim())} onclick={link}>{t("installationLink.link")}</button></div>{/if}
 {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>.link-card{padding:12px;border:1px solid var(--border);border-radius:10px;display:grid;gap:8px;overflow-wrap:anywhere}p{margin:0}.actions{display:flex;flex-wrap:wrap;gap:6px}.preview{display:grid;gap:6px}label{display:grid;gap:4px}button,input{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;color:var(--text);background:var(--surface)}button:disabled{opacity:.5}</style>
