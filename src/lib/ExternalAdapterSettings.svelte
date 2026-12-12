<script lang="ts">
  import {invoke} from "@tauri-apps/api/core";
  import {onMount} from "svelte";
  import {t} from "./i18n.ts";
  import type {NativeQueryResult} from "./packageIdentity.ts";
  type Registration={manifest:{contractVersion:number;id:string;name:string;platform:string;executable:string;inventory:boolean;search:boolean;updateCheck:boolean};fingerprint:string;enabled:boolean};
  type Entry={id:string;registration:Registration|null;invalid:boolean};
  type Review={manifestPath:string;registration:Registration};
  let rows=$state<Entry[]>([]),review=$state<Review|null>(null),busy=$state(false),querying=$state(false),error=$state(""),selected=$state(""),term=$state(""),result=$state<NativeQueryResult|null>(null);
  let page=$state(1),disposed=false,loaded=$state(false),pendingLabel=$state("");
  let discarded=$state(false),cancelPending=$state(false),requestId=$state<string|null>(null);
  async function load(){result=null;page=1;loaded=false;const fresh=await invoke<Entry[]>("package_adapter_list");if(disposed)return;rows=fresh;loaded=true;if(selected&&!rows.some(row=>row.id===selected&&row.registration?.enabled)){selected="";}}
  async function run(action:()=>Promise<void>,label="settingsPage.refresh"){if(busy)return;busy=true;pendingLabel=label;error="";try{await action();}catch(cause){if(!disposed)error=String(cause);}finally{if(!disposed){busy=false;pendingLabel="";}}}
  onMount(()=>{void run(load);return()=>{disposed=true;if(requestId)void invoke("package_adapter_cancel",{requestId}).catch(cause=>console.error("Could not cancel disposed adapter query",cause));};});
  const current=$derived(rows.find(row=>row.id===selected)?.registration);
  async function choose(){await run(async()=>{review=await invoke<Review|null>("package_adapter_preview");},"externalAdapters.choose");}
  async function approve(){const value=review;if(!value)return;await run(async()=>{if(await invoke<boolean>("package_adapter_register",{manifestPath:value.manifestPath,fingerprint:value.registration.fingerprint})){review=null;await load();}},"externalAdapters.approve");}
  async function enable(row:Entry,enabled:boolean){await run(async()=>{await invoke("package_adapter_enable",{id:row.id,enabled});if(selected===row.id)result=null;await load();},enabled?"externalAdapters.enable":"externalAdapters.disable");}
  async function remove(row:Entry){await run(async()=>{await invoke("package_adapter_remove",{id:row.id});await load();},"externalAdapters.remove");}
  async function cancelQuery(){
    if(!querying||cancelPending)return;
    const request=requestId;if(!request)return;discarded=true;cancelPending=true;error="";
    try{await invoke("package_adapter_cancel",{requestId:request});}
    catch(cause){if(!disposed&&querying&&requestId===request)error=String(cause);}
    finally{if(!disposed&&requestId===request)cancelPending=false;}
  }
  async function query(kind:"version"|"installed"|"updates"|"search"){
    const id=selected,registration=current;if(!registration?.enabled||!id||busy)return;
    const fingerprint=registration.fingerprint;
    await run(async()=>{const token=crypto.randomUUID();requestId=token;querying=true;discarded=false;cancelPending=false;result=null;page=1;try{const data=await invoke<NativeQueryResult>("package_adapter_query",{id,requestId:token,request:kind==="search"?{kind,query:term.trim()}:{kind}});if(!disposed&&requestId===token&&selected===id&&!discarded){const fresh=await invoke<Entry[]>("package_adapter_list");if(disposed||requestId!==token||discarded)return;rows=fresh;const confirmed=fresh.find(row=>row.id===id&&!row.invalid)?.registration;if(confirmed?.enabled&&confirmed.fingerprint===fingerprint)result=data;else{selected="";throw Error(t("externalAdapters.changed"));}}}catch(cause){if(!discarded)throw cause;}finally{if(requestId===token){requestId=null;querying=false;cancelPending=false;}}},"externalAdapters."+({version:"version",installed:"inventory",updates:"updates",search:"search"}[kind]));
  }
</script>
<div class="adapter-panel">
  <p>{t("externalAdapters.description")}</p>
  {#if busy}<p role="status">{t("settingsPage.working")} · {t(pendingLabel)}</p>{:else if loaded&&!rows.length}<p role="status">{t("externalAdapters.empty")}</p>{/if}
  <div class="actions"><button type="button" disabled={busy} onclick={choose}>{t("externalAdapters.choose")}</button><button type="button" disabled={busy} onclick={()=>run(load)}>{t("settingsPage.refresh")}</button></div>
  {#if review}
    <section class="review">
      <strong>{review.registration.manifest.name} ({review.registration.manifest.id})</strong>
      <span>{review.registration.manifest.platform} · v{review.registration.manifest.contractVersion}</span>
      <code>{review.registration.manifest.executable}</code><code>{review.registration.fingerprint}</code>
      <p>{t("externalAdapters.warning")}</p>
      <div class="actions"><button type="button" disabled={busy} onclick={approve}>{t("externalAdapters.approve")}</button><button type="button" disabled={busy} onclick={()=>review=null}>{t("externalAdapters.cancel")}</button></div>
    </section>
  {/if}
  {#each rows as row (row.id)}
    <div class="entry"><div><strong>{row.registration?.manifest.name??row.id}</strong><p>{row.id} · {t(row.invalid?"externalAdapters.invalid":row.registration?.enabled?"externalAdapters.enabled":"externalAdapters.disabled")}</p></div>
      <div class="actions">
        {#if row.registration}<button type="button" disabled={busy} onclick={()=>enable(row,!row.registration?.enabled)}>{t(row.registration.enabled?"externalAdapters.disable":"externalAdapters.enable")}</button>{/if}
        <button type="button" disabled={busy||row.registration?.enabled===true} onclick={()=>remove(row)}>{t("externalAdapters.remove")}</button>
      </div>
    </div>
  {/each}
  {#if rows.some(row=>row.registration?.enabled)}
    <label>{t("externalAdapters.select")}<select disabled={busy} value={selected} onchange={event=>{selected=event.currentTarget.value;result=null;page=1;discarded=false;}}><option value="">—</option>{#each rows.filter(row=>row.registration?.enabled) as row}<option value={row.id}>{row.registration?.manifest.name}</option>{/each}</select></label>
  {/if}
  {#if current?.enabled}
    <div class="actions">
      <button type="button" disabled={busy} onclick={()=>query("version")}>{t("externalAdapters.version")}</button>
      {#if current.manifest.inventory}<button type="button" disabled={busy} onclick={()=>query("installed")}>{t("externalAdapters.inventory")}</button>{/if}
      {#if current.manifest.updateCheck}<button type="button" disabled={busy} onclick={()=>query("updates")}>{t("externalAdapters.updates")}</button>{/if}
    </div>
    {#if current.manifest.search}<form class="actions" onsubmit={event=>{event.preventDefault();void query("search");}}><input aria-label={t("externalAdapters.search")} bind:value={term} maxlength="128" disabled={busy}/><button type="submit" disabled={busy||!term.trim()}>{t("externalAdapters.search")}</button></form>{/if}
  {/if}
  {#if querying}<button type="button" disabled={cancelPending} onclick={cancelQuery}>{t("nativeManagers.cancelQuery")}</button>{/if}
  {#if discarded}<p role="status">{t(querying?"nativeManagers.discardingQuery":"nativeManagers.queryDiscarded")}</p>{/if}
  {#if error}<p role="alert" class="error">{error}</p>{/if}
  {#if result&&current?.enabled&&!busy}
    {#if result.truncated}<p role="status">{t("nativeManagers.truncated")}</p>{/if}
    {#if result.version}<p>{result.version}</p>{:else}
      <p>{t("externalAdapters.results",{count:result.packages.length})}</p>
      <ul>{#each result.packages.slice((page-1)*50,page*50) as row}<li><strong>{row.id}</strong><span>{[row.version,row.source,row.scope].filter(Boolean).join(" · ")}</span></li>{/each}</ul>
      {#if result.packages.length>50}<div class="actions"><button type="button" disabled={page<=1} onclick={()=>page--}>{t("repositorySearch.previous")}</button><span>{t("repositorySearch.page",{page})}</span><button type="button" disabled={page*50>=result.packages.length} onclick={()=>page++}>{t("repositorySearch.next")}</button></div>{/if}
    {/if}
  {/if}
</div>
<style>
  .adapter-panel,.review{display:grid;gap:.65rem}.review{border:1px solid var(--border);padding:.75rem;border-radius:.75rem;background:var(--surface-raised)}.entry,.actions{display:flex;align-items:center;gap:.5rem;flex-wrap:wrap}.entry{justify-content:space-between;border-top:1px solid var(--border,#bbb);padding-top:.6rem}label{display:grid;gap:.25rem}button,input,select{font:inherit;color:var(--text);background:var(--surface-raised);border:1px solid var(--border);border-radius:.5rem;padding:.55rem .7rem;max-width:100%;min-width:0}button:focus-visible,input:focus-visible,select:focus-visible{outline:2px solid var(--accent);outline-offset:2px}button:disabled{opacity:.5}button:not(:disabled){cursor:pointer}p,code{overflow-wrap:anywhere;margin:0}code{font-size:.8rem}ul{list-style:none;margin:0;padding:0;max-height:300px;overflow:auto}li{display:grid;gap:.25rem;padding:.3rem 0}.error{color:var(--mdc-theme-error,#b00020)}
</style>
