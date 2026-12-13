<script lang="ts">
 import {confirm} from "@tauri-apps/plugin-dialog";
 import {invoke} from "@tauri-apps/api/core";
 import {t} from "./i18n";
 import {discoverThemes,previewRemoteTheme,installRemoteTheme,type ThemeState,type ThemeDiscovery,type RemoteThemePreview} from "./themes";
 import {themePreview,compareThemeVersions} from "./themePreview";
 let {state:themeState,busy:parentBusy=false}:{state:ThemeState|null;busy?:boolean}=$props();
 let source=$state(""),busy=$state(false),error=$state(""),message=$state(""),results=$state<ThemeDiscovery|null>(null),review=$state<RemoteThemePreview|null>(null);
 let generation=0,disposed=false;
 import {onDestroy} from "svelte";
 let activeRequest:string|undefined;
 function cancelRead(){const id=activeRequest;activeRequest=undefined;generation++;if(id)void invoke("cancel_metadata_request",{requestId:id}).catch(console.error);}
 onDestroy(()=>{disposed=true;cancelRead();});
 const palette=$derived(themePreview(review?.css??""));
 const installed=$derived(review?themeState?.themes.find(row=>row.name===review?.filename):undefined);
 const comparison=$derived(review&&installed?.descriptor?compareThemeVersions(review.descriptor.version,installed.descriptor.version):undefined);
 async function discover(value=source){if(busy||parentBusy)return;const request=++generation;const requestId=crypto.randomUUID();activeRequest=requestId;busy=true;error="";message="";results=null;review=null;source=value;try{const data=await discoverThemes(value.trim(),requestId);if(!disposed&&request===generation)results=data;}catch(e){if(!disposed&&request===generation)error=String(e);}finally{if(activeRequest===requestId)activeRequest=undefined;if(!disposed&&request===generation)busy=false;}}
 async function preview(tag:string){if(busy||parentBusy||!results)return;const request=++generation,repository=results.source;const requestId=crypto.randomUUID();activeRequest=requestId;busy=true;error="";review=null;try{const data=await previewRemoteTheme(repository,tag,requestId);if(!disposed&&request===generation)review=data;}catch(e){if(!disposed&&request===generation)error=String(e);}finally{if(activeRequest===requestId)activeRequest=undefined;if(!disposed&&request===generation)busy=false;}}
 async function install(){const selected=review,previous=installed;if(!selected||busy||parentBusy)return;busy=true;error="";message="";
  try{if(previous&&(!previous.descriptor||previous.descriptor.source!==selected.descriptor.source||previous.descriptor.id!==selected.descriptor.id))throw Error(t("themes.remoteConflict"));
   if(!await confirm(t(comparison===-1?"themes.remoteDowngradeConfirm":"themes.remoteConfirm",{name:selected.descriptor.name,version:selected.descriptor.version}),{title:t("themes.remoteTitle"),kind:"warning"})||disposed||review!==selected)return;
   await installRemoteTheme(selected,previous?.revision);message=t("themes.remoteSaved");review=null;
  }catch(e){if(!disposed)error=String(e);}finally{if(!disposed)busy=false;}
 }
</script>
<div class="remote">
 <h3>{t("themes.remoteTitle")}</h3>
 <p>{t("themes.remoteHint")}</p>
 <form onsubmit={event=>{event.preventDefault();void discover();}}><input aria-label={t("themes.remoteUrl")} placeholder="https://github.com/owner/theme" bind:value={source} disabled={busy||parentBusy} oninput={()=>{results=null;review=null;}}/><button disabled={busy||parentBusy||!source.trim()}>{t("themes.remoteDiscover")}</button></form>
 {#each themeState?.themes.filter(row=>row.descriptor)??[] as row (row.name)}<div class="installed"><span>{row.descriptor?.name} · v{row.descriptor?.version}<small>{row.descriptor?.source}</small></span><button disabled={busy||parentBusy} onclick={()=>discover(row.descriptor!.source)}>{t("themes.remoteCheck")}</button><button disabled={busy||parentBusy} onclick={async()=>{if(busy||parentBusy)return;const d=row.descriptor!;await discover(d.source+"/releases/tag/"+d.tag);if(results)await preview(d.tag);}}>{t("themes.remoteReinstall")}</button></div>{/each}
 {#if busy}<p role="status">{t("settingsPage.working")}</p>{/if}
 {#if error}<p role="alert">{error}</p>{/if}{#if message}<p role="status">{message}</p>{/if}
 {#if results}<p>{results.source}</p>{#if results.complete!==true}<p role="status">{t("themes.remoteIncomplete")}</p>{/if}{#each results.choices as choice (choice.tag)}<div class="installed"><strong>{choice.tag}</strong>{#if themeState?.themes.some(row=>row.descriptor&&row.descriptor.source===results?.source&&compareThemeVersions(choice.version,row.descriptor.version)===1)}<small>{t("themes.newerCandidate")}</small>{/if}{#if choice.publishedSha256}<small>{t("themes.publisherDigestAvailable")}</small>{/if}<button disabled={busy||parentBusy} onclick={()=>preview(choice.tag)}>{t("themes.preview")}</button></div>{:else}{#if results.complete===true}<p>{t("themes.remoteNone")}</p>{/if}{/each}{/if}
 {#if review}<div class="review">
 <strong>{review.descriptor.name} · v{review.descriptor.version}</strong><p>{review.descriptor.author} · {review.descriptor.source}</p>
 <p>{t("themes.remoteCompatibility")}: {review.descriptor.minAppVersion} — &lt; {review.descriptor.maxAppVersionExclusive}</p>
 <p>{t(review.publisherVerified?"themes.publisherChecksum":"themes.localChecksum")}</p>
 <div class="sample" style:background={palette.bg??"#1e1e2e"} style:color={palette.text??"#cdd6f4"} style:border-color={palette.border??"#585b70"}><div style:background={palette.surface??"#313244"}>{t("themes.sampleTitle")} <span style:color={palette.accent??"#cba6f7"}>●</span></div><p>{t("themes.sampleHint")}</p></div>
 {#if review.changelog}<details><summary>{t("themes.changelog")}</summary><pre>{review.changelog}</pre></details>{/if}
 <div class="actions"><button disabled={busy||parentBusy} onclick={install}>{t(comparison===1?"themes.remoteUpdate":comparison===0?"themes.remoteReinstall":comparison===-1?"themes.remoteDowngrade":installed?"themes.remoteReplace":"themes.remoteInstall")}</button><button disabled={busy||parentBusy} onclick={()=>review=null}>{t("themes.cancel")}</button></div></div>{/if}
</div>
<style>
 .remote{display:flex;flex-direction:column;gap:12px;border-top:1px solid var(--border);padding-top:12px;min-width:0}.remote p,.remote h3{margin:0;overflow-wrap:anywhere}form,.actions,.installed{display:flex;flex-wrap:wrap;gap:8px;align-items:center}input{flex:1;min-width:160px;padding:8px;background:var(--surface);color:var(--text);border:1px solid var(--border);border-radius:6px}.installed,.review{border:1px solid var(--border);padding:10px;border-radius:8px}.installed span{flex:1;overflow-wrap:anywhere}.installed small{display:block;color:var(--muted)}.review{display:grid;gap:10px}.sample{border:1px solid;border-radius:8px;padding:12px}.sample div{padding:10px;border-radius:6px;display:flex;justify-content:space-between}.sample p{padding:10px 0 0}pre{white-space:pre-wrap;overflow-wrap:anywhere;max-height:200px;overflow:auto}.remote button{border:1px solid var(--border);border-radius:6px;padding:7px 12px;color:var(--text);background:var(--surface-raised);cursor:pointer}.remote button:disabled{opacity:.5;cursor:default}
</style>
