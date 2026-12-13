<script lang="ts">
 import {onMount} from "svelte";
 import {confirm} from "@tauri-apps/plugin-dialog";
 import {t} from "./i18n";
 import {refreshThemes,subscribeThemes,installThemeCss,chooseThemeImport,setActiveTheme,uninstallTheme,type ThemeState,type InstalledTheme} from "./themes";
 import {builtinPalettes,bundledThemes,themePreview} from "./themePreview";
 import RemoteThemeManager from "./RemoteThemeManager.svelte";
 let themeState=$state<ThemeState|null>(null),busy=$state(false),error=$state(""),review=$state<{name:string;css:string;revision?:string}|null>(null);
 let disposed=false;
 const palette=$derived(themePreview(review?.css??""));
 onMount(()=>{const stop=subscribeThemes(next=>{if(!disposed)themeState=next;});void refresh();return()=>{disposed=true;stop();};});
 async function run(work:()=>Promise<void>){if(busy)return;busy=true;error="";try{await work();}catch(e){if(!disposed)error=String(e);}finally{busy=false;}}
 async function refresh(){await run(async()=>{themeState=await refreshThemes();});}
 async function choose(){await run(async()=>{const selected=await chooseThemeImport();if(selected&&!disposed)review=selected;});}
 async function apply(){const row=review;if(!row)return;await run(async()=>{
   if(!row.revision){if(!await confirm(t("themes.installConfirm",{name:row.name}),{title:t("themes.managerTitle")})||disposed)return;const next=await installThemeCss(row.name,row.css);const saved=next.themes.find(v=>v.name===row.name);if(!saved)throw Error("Installed theme could not be read back.");review=saved;await setActiveTheme(saved.name,saved.revision);}
   else await setActiveTheme(row.name,row.revision);
   review=null;
 });}
 async function selectBuiltin(row:typeof builtinPalettes[number]){
  await run(async()=>{
   let existing=(await refreshThemes()).themes.find(v=>v.name.toLowerCase()===row.name.toLowerCase());
   if(existing&&(!existing.valid||existing.css!==row.css))throw Error(t("themes.remoteConflict"));
   if(!existing)existing=(await installThemeCss(row.name,row.css)).themes.find(v=>v.name===row.name);
   if(!existing||disposed)throw Error(t("operations.notCompleted"));
   await setActiveTheme(existing.name,existing.revision);review=null;
  });
 }
 async function remove(row:InstalledTheme){await run(async()=>{if(!await confirm(t("themes.uninstallConfirm",{name:row.name}),{title:t("themes.managerTitle")})||disposed)return;await uninstallTheme(row.name,row.revision);if(review?.name===row.name)review=null;});}
</script>
<div class="theme-manager">
 {#if themeState}<p>{t("themes.activeLabel")}: <strong>{themeState.active??t("themes.defaultTheme")}</strong></p>{:else if busy}<p role="status">{t("settingsPage.working")}</p>{/if}
 <div class="actions">
  <button type="button" disabled={busy||!themeState} aria-pressed={themeState?.active===null} onclick={()=>run(async()=>{await setActiveTheme(null);review=null;})}>{t("themes.defaultTheme")}</button>
  {#each builtinPalettes as row}<button type="button" disabled={busy||!themeState} aria-pressed={themeState?.active===row.name} onclick={()=>selectBuiltin(row)}>{row.label}</button>{/each}
 </div>
 {#if error}<p role="alert">{error}</p>{/if}
 {#if themeState?.warning}<p role="alert">{themeState.warning}</p>{/if}
 <div class="actions"><button disabled={busy} onclick={choose}>{t("themes.importCss")}</button><button disabled={busy} onclick={()=>run(async()=>{await setActiveTheme(null);review=null;})}>{t("themes.reset")}</button><button disabled={busy} onclick={refresh}>{t("themes.refresh")}</button></div>
 {#each themeState?.themes??[] as row (row.name)}
 <div class="theme-row"><strong>{row.name}</strong>{#if row.name===themeState?.active}<small>{t("themes.activeSuffix")}</small>{/if}{#if !row.valid}<small>{t("themes.invalidCss")}</small>{/if}<div class="actions"><button disabled={busy||!row.valid} onclick={()=>review=row}>{t("themes.preview")}</button><button disabled={busy} onclick={()=>remove(row)}>{t("themes.remove")}</button></div></div>
 {:else}{#if themeState}<p>{t("themes.noneInstalled")}</p>{/if}{/each}
 <h3>{t("themes.examples")}</h3>
 <div class="actions">{#each bundledThemes as row}<button disabled={busy||!!themeState?.themes.some(v=>v.name.toLowerCase()===row.name.toLowerCase())} onclick={()=>review=row}>{row.name}</button>{/each}</div>
 {#if review}<div class="review">
 <strong>{review.name}</strong>
 {#if Object.keys(palette).length===9}<div class="sample" style:background={palette.bg??"#1e1e2e"} style:color={palette.text??"#cdd6f4"} style:border-color={palette.border??"#585b70"}>
 <div style:background={palette.surface??"#313244"}>{t("themes.sampleTitle")} <span style:color={palette.accent??"#cba6f7"}>●</span></div><p style:color={palette.muted??"#bac2de"}>{t("themes.sampleHint")}</p>
 </div>{/if}<small>{t("themes.previewHint")}</small><div class="actions"><button disabled={busy} onclick={apply}>{t(review.revision?"themes.apply":"themes.installApply")}</button><button disabled={busy} onclick={()=>review=null}>{t("themes.cancel")}</button></div>
 </div>{/if}
 <RemoteThemeManager state={themeState} busy={busy}/>
</div>
<style>
 .theme-manager{display:flex;flex-direction:column;gap:12px;min-width:0}.theme-manager p,.theme-manager h3{margin:0}.actions{display:flex;flex-wrap:wrap;gap:8px}.theme-row,.review{border:1px solid var(--border);border-radius:8px;padding:12px;display:flex;flex-wrap:wrap;align-items:center;gap:10px;overflow-wrap:anywhere}.review{display:grid}.theme-row .actions{margin-left:auto}.sample{border:1px solid;border-radius:8px;padding:12px}.sample div{padding:10px;border-radius:6px;display:flex;justify-content:space-between}.sample p{padding:10px 0 0}.theme-manager button{border:1px solid var(--border);border-radius:6px;padding:7px 12px;color:var(--text);background:var(--surface-raised);cursor:pointer}.theme-manager button:disabled{opacity:.5;cursor:default}
</style>
