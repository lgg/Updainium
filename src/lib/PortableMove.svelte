<script lang="ts">
 import {open,confirm} from "@tauri-apps/plugin-dialog";
 import type {TrackedSource} from "./catalog";
 import {t} from "./i18n";
 let {source,platform,disabled,onMove}:{source:TrackedSource;platform:string;disabled:boolean;onMove:(destination:string)=>Promise<void>}=$props();
 let destination=$state(""),busy=$state(false),error=$state("");
 async function choose(){if(disabled||busy)return;try{const parent=await open({directory:true,multiple:false,title:t("relocation.choose")});if(typeof parent==="string")destination=parent.replace(/[\\/]+$/,"")+(platform==="windows"?"\\":"/")+(source.portableDirectory?.split(/[\\/]/).filter(Boolean).at(-1)??"");}catch(e){error=String(e);}}
 async function move(){const path=destination.trim();if(disabled||busy||!path)return;busy=true;error="";try{if(!await confirm(t("relocation.confirm",{from:source.portableDirectory,to:path}),{title:t("relocation.title")}))return;await onMove(path);destination="";}catch(e){error=String(e);}finally{busy=false;}}
</script>
<section class="move-card"><strong>{t("relocation.title")}</strong><p>{t(platform==="linux"?"relocation.linuxHint":platform==="macos"?"relocation.macosHint":"relocation.hint")}</p><label>{t("relocation.destination")}<input bind:value={destination} disabled={busy||disabled} maxlength="1024"/></label><div class="actions"><button type="button" disabled={busy||disabled} onclick={choose}>{t("relocation.choose")}</button><button type="button" disabled={busy||disabled||!destination.trim()} onclick={move}>{t("relocation.apply")}</button></div>{#if busy}<p role="status">{t("relocation.working")}</p>{/if}{#if error}<p role="alert">{error}</p>{/if}</section>
<style>.move-card{padding:12px;border:1px solid var(--border);border-radius:10px;display:grid;gap:8px;overflow-wrap:anywhere}p{margin:0}label{display:grid;gap:4px}.actions{display:flex;gap:6px;flex-wrap:wrap}button,input{font:inherit;padding:6px 8px;border:1px solid var(--border);border-radius:6px;background:var(--surface);color:var(--text)}button:disabled{opacity:.5}</style>
