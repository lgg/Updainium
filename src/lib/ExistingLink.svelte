<script lang="ts">
 import {open,confirm} from "@tauri-apps/plugin-dialog";
 import {onDestroy} from "svelte";
 import {invoke} from "@tauri-apps/api/core";
 import type {TrackedSource} from "./catalog";
 import type {ExistingInstallation} from "./installationLink";
 import {validVersionIdentity} from "./versionComparison";
 import {t} from "./i18n";
 let {source,disabled,onLink,platform}:{source:TrackedSource;disabled:boolean;platform?:string;onLink:(preview:ExistingInstallation,version:string)=>Promise<void>}=$props();
 let preview=$state<ExistingInstallation|null>(null),manual=$state(""),busy=$state(false),error=$state("");
 type NativeRow={id:string;name:string;scope:string;source:string;version?:string|null;path?:string|null;canLink:boolean;reason?:string|null};
 type Inventory={rows:NativeRow[];complete:boolean;cancelled:boolean;error?:string|null};
 let inventory=$state<Inventory|null>(null),request=$state<string|null>(null),query=$state(""),page=$state(1);
 const filtered=$derived(inventory?.rows.filter(row=>[row.name,row.id,row.scope,row.source,row.version??""].some(s=>s.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())))??[]);
 let disposed=false;
 async function cancel(){if(request)await invoke("cancel_installed_inventory",{requestId:request}).catch(e=>{if(!disposed)error=String(e);});}
 onDestroy(()=>{disposed=true;void cancel();});
 async function browse(){
  if(disabled||busy||request)return;const id=crypto.randomUUID();request=id;inventory=null;error="";page=1;
  try{const data=await invoke<Inventory>("installed_inventory",{requestId:id});if(!disposed)inventory=data;}catch(e){if(!disposed)error=String(e);}finally{if(request===id)request=null;}
 }
 async function selectNative(row:NativeRow){
  if(disabled||busy||request||!row.canLink||!row.path)return;busy=true;preview=null;manual="";error="";
  try{const data=await invoke<ExistingInstallation>("inspect_existing_installation",{path:row.path});if(data.identifier!==row.id||data.version!==row.version)throw Error(t("installationLink.changed"));if(!disposed)preview=data;}catch(e){if(!disposed)error=String(e);}finally{busy=false;}
 }
 async function inspect(directory:boolean){
  if(disabled||busy||request)return;busy=true;preview=null;manual="";error="";
  try{const path=await open({directory,multiple:false,title:t("installationLink.choose")});if(typeof path==="string"){const data=await invoke<ExistingInstallation>("inspect_existing_installation",{path});if(!disposed)preview=data;}}
  catch(e){error=String(e);}finally{busy=false;}
 }
 async function link(){
  if(!preview||disabled||busy||request||!validVersionIdentity(preview.version??manual.trim()))return;
  const selected=preview;busy=true;error="";
  try{if(!await confirm(t("installationLink.confirm",{repo:source.repo,version:selected.version??manual.trim()}),{title:t("installationLink.title")}))return;if(disposed)return;await onLink(selected,manual);preview=null;manual="";}
  catch(e){error=String(e);}finally{busy=false;}
 }
</script>
<section class="link-card"><strong>{t("installationLink.title")}</strong><p>{t(source.trackingOnly?"installationLink.active":"installationLink.hint")}</p>
 <div class="actions"><button type="button" disabled={disabled||busy||!!request} onclick={()=>inspect(false)}>{t("installationLink.file")}</button><button type="button" disabled={disabled||busy||!!request} onclick={()=>inspect(true)}>{t("installationLink.folder")}</button>{#if platform==="windows"||platform==="macos"}<button type="button" disabled={disabled||busy||!!request} onclick={browse}>{t("installationLink.browse")}</button>{/if}{#if request}<button type="button" onclick={cancel}>{t("actions.cancel")}</button><span role="status">{t("installationLink.scanning")}</span>{/if}</div>
 {#if inventory}<p role="status">{inventory.complete?t("startup.complete"):t("startup.partial")} {inventory.error??""}</p><input aria-label={t("installationLink.filter")} placeholder={t("installationLink.filter")} bind:value={query} oninput={()=>page=1}/><p>{filtered.length} · {page}/{Math.max(1,Math.ceil(filtered.length/50))}</p><div class="actions"><button type="button" disabled={page<=1} onclick={()=>page--}>←</button><button type="button" disabled={page*50>=filtered.length} onclick={()=>page++}>→</button></div>{#each filtered.slice((page-1)*50,page*50) as row}<div class="preview"><p><strong>{row.name}</strong> · {row.version??"—"}</p><p>{row.id} · {row.scope} · {row.source}</p>{#if row.canLink}<button type="button" disabled={disabled||busy||!!request} onclick={()=>selectNative(row)}>{t("installationLink.reviewNative")}</button>{:else}<p>{row.reason??""}</p>{/if}</div>{/each}{/if}
 {#if preview}<div class="preview"><p>{preview.path}</p><p>{t("installationLink.repository")}: {source.url}</p><p>{t("installationLink.asset")}: {source.assetName||"—"}</p>{#if preview.identifier}<p>{t("installationLink.identifier")}: {preview.identifier} · {preview.version}</p>{:else}<p>{preview.reason}</p><label>{t("installationLink.manual")}<input bind:value={manual} maxlength="256" /></label>{/if}<button type="button" disabled={busy||disabled||!validVersionIdentity(preview.version??manual.trim())} onclick={link}>{t("installationLink.link")}</button></div>{/if}
 {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>.link-card{padding:12px;border:1px solid var(--border);border-radius:10px;display:grid;gap:8px;overflow-wrap:anywhere}p{margin:0}.actions{display:flex;flex-wrap:wrap;gap:6px}.preview{display:grid;gap:6px}label{display:grid;gap:4px}button,input{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;color:var(--text);background:var(--surface)}button:disabled{opacity:.5}</style>
