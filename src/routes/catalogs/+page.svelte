<script lang="ts">
  import {onMount,untrack} from "svelte";
  import {beforeNavigate} from "$app/navigation";
  import {page} from "$app/state";
  import {invoke} from "@tauri-apps/api/core";
  import {confirm} from "@tauri-apps/plugin-dialog";
  import {isPermissionGranted,requestPermission} from "@tauri-apps/plugin-notification";
  import {getSettings,loadSettings,isSettingsFileValid,updateSettings} from "#lib/settings.svelte";
  import {enabledManagerIds,packageIdentityKey} from "#lib/packageIdentity";
  import {sourceKey} from "#lib/sourceIdentity";
  import {normalizeOrganization} from "#lib/libraryOrganization";
  import {catalogLocation,parsePrivateCatalogReference,localSubscriptions,locationKey,parseCatalog,variantsFor,compatible,selectedSources,mergeCatalogSelection,variantKey,publicExport,nextRefresh,MAX_CATALOG_BYTES,type Catalog,type Location,type Subscription,type CatalogCredentialRef} from "#lib/sharedCatalog";
  import {fetchCatalog,cancelCatalog,saveSubscription,changeSubscription,refreshSubscription,forgetCatalogDiff,acknowledgeCatalogNotification,type CatalogPreview} from "#lib/sharedCatalogStore";
  let ready=$state(false),busy=$state(false),writing=$state(false),disposed=false,error=$state(""),message=$state("");
  let os=$state(""),arch=$state(""),managers=$state<string[]>([]);
  let mode=$state<"public"|"github">("public"),url=$state(""),repo=$state(""),reference=$state("main"),path=$state("catalog.json");
  let credentialRef=$state<CatalogCredentialRef>("global"),catalogToken=$state(""),allowOffline=$state(false),privateReference=$state("");
  let preview=$state<CatalogPreview|null>(null);
  let previewSubscriptionScope=$state<string|undefined>(undefined);
  let manifest=$state<Catalog|null>(null),previewLocation=$state<Location|null>(null),requestId=$state<string|null>(null);
  let group=$state(""),query=$state(""),allPlatforms=$state(false),pageNumber=$state(1),selected=$state<Set<string>>(new Set());
  let exportName=$state("My applications"),exportScope=$state("all"),exportText=$state(""),exportIds=$state<string[]>([]),interval=$state(24);
  let exportReview=$state(""),exportCount=$state(0),localPreviewName=$state("");
  const organization=$derived(normalizeOrganization(getSettings().plugins.libraryOrganization,getSettings().sources.map(s=>s.id)));
  const subscriptions=$derived(localSubscriptions(getSettings().plugins.sharedCatalogs));
  const enabled=$derived(enabledManagerIds(getSettings().plugins.nativeManagers).filter(id=>managers.includes(id)));
  const existing=$derived(new Set(getSettings().sources.flatMap(s=>{try{return [s.packageIdentity?packageIdentityKey(s.packageIdentity):sourceKey(s.url)];}catch{return [];}})));
  const rows=$derived(manifest?variantsFor(manifest,group).filter(({app,variant})=>(allPlatforms||variant.platform===os||variant.platform==="any")&&(!query.trim()||[app.name,app.description,...app.tags,variant.provider,variant.url??"",variant.packageIdentity?.id??""].some(s=>s.toLowerCase().includes(query.trim().toLowerCase())))):[]);
  const currentSubscription=$derived(previewLocation?subscriptions.find(s=>locationKey(s.location)===locationKey(previewLocation!)):undefined);
  $effect(()=>{group;query;allPlatforms;pageNumber=1;selected=new Set();});
  $effect(()=>{const incoming=page.url.searchParams.get("url");const intent=page.url.searchParams.get("intent");if(incoming&&(intent==="catalog"||intent==="subscribe-catalog")){try{const old=untrack(()=>requestId);if(old){requestId=null;busy=false;void cancelCatalog(old).catch(e=>console.warn("Catalog cancellation failed",e));}resetPreview();url=catalogLocation({kind:"public",url:incoming}).kind==="public"?incoming:"";mode="public";message="Review the linked catalog URL, then choose Preview. No automatic import or subscription.";}catch{error="Invalid catalog link.";}}});
  onMount(()=>{
    void (async()=>{try{await loadSettings();if(!isSettingsFileValid())throw Error("Repair the local catalog before using subscriptions.");const device=await invoke<{os:string;arch:string}>("get_platform");if(!disposed){os=device.os;arch=device.arch;ready=true;}}catch(e){if(!disposed)error=String(e);}})();
    return()=>{disposed=true;if(requestId)void cancelCatalog(requestId).catch(()=>{});};
  });
  beforeNavigate(event=>{if(writing)event.cancel();});
  $effect(()=>{if(previewSubscriptionScope&&previewLocation?.kind==="github"&&currentSubscription?.credentialScope!==previewSubscriptionScope){resetPreview();error="Private catalog access changed. Review access again.";}});
  function resetPreview(){localPreviewName="";previewSubscriptionScope=undefined;preview=null;manifest=null;previewLocation=null;selected=new Set();group="";query="";pageNumber=1;message="";}
  function showLocation(loc:Location,subscription?:Subscription){
    mode=loc.kind;
    if(loc.kind==="public")url=loc.url;
    else{repo=loc.repo;reference=loc.ref;path=loc.path;credentialRef=subscription?.credentialRef??credentialRef;allowOffline=subscription?subscription.allowOffline===true:allowOffline;catalogToken="";}
  }
  function invalidatePreview(){if(!busy&&!writing&&(manifest||previewLocation)){resetPreview();message="Source changed. Preview the new catalog before adding or subscribing.";}}
  function location():Location{return mode==="public"?catalogLocation({kind:"public",url:url.trim()}):catalogLocation({kind:"github",repo:repo.trim(),ref:reference.trim(),path:path.trim()});}
  function githubBlob(){
    try{const u=new URL(url.trim());const parts=u.pathname.split("/").filter(Boolean);if(u.origin!=="https://github.com"||u.search||u.hash||parts.length<5||parts[2]!=="blob")throw Error("Use a GitHub file URL, or enter repository, ref and path explicitly.");
      resetPreview();repo=parts.slice(0,2).join("/");reference=decodeURIComponent(parts[3]);path=parts.slice(4).map(decodeURIComponent).join("/");mode="github";message="Review the ref and path; refs containing slashes must be entered explicitly.";
    }catch(e){error=String(e);}
  }
  async function load(target?:Location,subscription?:Subscription){
    if(!ready||busy||writing)return;
    const id=crypto.randomUUID();requestId=id;busy=true;error="";resetPreview();
    try{
      const loc=target??location();
      if(target)showLocation(loc,subscription);
      previewLocation=loc;
      const result=subscription?await refreshSubscription(subscription,id,()=>!disposed&&requestId===id):await fetchCatalog(loc,id,undefined,loc.kind==="github"?credentialRef:undefined,allowOffline);
      if(!disposed&&requestId===id){preview=result;manifest=result.catalog;previewSubscriptionScope=subscription?.credentialScope;message=result.stale?(result.warning??"Cached catalog contents."):"Catalog reviewed. Select applications to add; nothing is installed.";interval=subscription?.intervalHours??24;}
    }catch(e){
      if(!disposed&&requestId===id){error=String(e);if(subscription?.location.kind==="public"&&subscription.catalog){manifest=subscription.catalog;preview={catalog:subscription.catalog,stale:true};message="Showing last-known-good public contents.";}}
    }finally{if(!disposed&&requestId===id){requestId=null;busy=false;}}
  }
  async function saveCredential(){
    if(!ready||busy||writing||mode!=="github")return;
    writing=true;error="";const token=catalogToken;catalogToken="";
    try{const loc=location();resetPreview();await invoke("save_catalog_credential",{location:loc,accessToken:token});credentialRef="dedicated";message="Credential saved for this exact repository/ref/path. Preview and reauthorize.";}
    catch(e){error=String(e);}finally{writing=false;}
  }
  function importPrivateReference(){if(busy||writing)return;try{const location=parsePrivateCatalogReference(privateReference);if(location.kind!=="github")return;resetPreview();mode="github";repo=location.repo;reference=location.ref;path=location.path;credentialRef="global";allowOffline=false;catalogToken="";privateReference="";message="Reference loaded. Select or configure your own credential, then preview and explicitly subscribe.";}catch(e){error=String(e);}}
  function reviewPublicAddress(row:Subscription){if(busy||writing||row.location.kind!=="public")return;resetPreview();mode="public";url=row.location.url;message="Review the address. A different URL creates a separate subscription; the original remains until you unsubscribe.";} 
  function reviewAccess(row:Subscription){if(busy||writing||row.location.kind!=="github")return;resetPreview();mode="github";repo=row.location.repo;reference=row.location.ref;path=row.location.path;credentialRef=row.credentialRef??"global";allowOffline=row.allowOffline===true;catalogToken="";message="Review the account or token, then Preview and Reauthorize.";}
  async function revokeCredential(row:Subscription){
    if(writing||busy||row.location.kind!=="github")return;
    writing=true;error="";
    try{if(!await confirm("Revoke this catalog's local authorization? Existing tracked applications will not change.",{title:"Revoke catalog access",kind:"warning"}))return;resetPreview();
      await updateSettings(current=>({...current,plugins:{...current.plugins,sharedCatalogs:localSubscriptions(current.plugins.sharedCatalogs).map(s=>locationKey(s.location)===locationKey(row.location)?{...s,credentialScope:undefined,paused:true}:s)}}));
      forgetCatalogDiff(row.location);await invoke("clear_catalog_credential",{location:row.location,deleteDedicated:row.credentialRef==="dedicated"});
      message="Subscription access revoked. Preview and reauthorize before use.";
    }catch(e){error=String(e);}finally{writing=false;}
  }
  async function cancel(){const id=requestId;if(!id)return;requestId=null;busy=false;resetPreview();error="Refresh cancelled.";try{await cancelCatalog(id);}catch(e){error=String(e);}}
  async function localFile(event:Event){
    const target=event.currentTarget as HTMLInputElement;const file=target.files?.[0];target.value="";
    if(!file||busy||writing)return;resetPreview();error="";busy=true;
    try{if(file.size>MAX_CATALOG_BYTES)throw Error("Catalog exceeds 512 KiB.");const text=await file.text();if(!disposed){manifest=parseCatalog(text);localPreviewName=file.name;}}
    catch(e){if(!disposed)error=String(e);}finally{if(!disposed)busy=false;}
  }
  function openCached(row:Subscription){
    if(busy||writing)return;resetPreview();error="";showLocation(row.location,row);previewLocation=row.location;interval=row.intervalHours;
    if(row.location.kind==="public"&&row.catalog){manifest=row.catalog;preview={catalog:row.catalog,stale:true};message="Cached public contents. Refresh to check the publisher.";}
    else void load(row.location,row);
  }
  async function discover(){
    if(busy||writing)return;busy=true;error="";
    try{const list=await invoke<{id:string;platformSupported:boolean;executableFound:boolean}[]>("discover_package_managers");if(!disposed){managers=list.filter(r=>r.platformSupported&&r.executableFound).map(r=>r.id);selected=new Set();message="Native manager availability checked.";}}
    catch(e){if(!disposed)error=String(e);}finally{if(!disposed)busy=false;}
  }
  function allowed(row:typeof rows[number]){return compatible(row.variant,os,arch,enabled)&&!existing.has(variantKey(row.variant));}
  function toggle(key:string,checked:boolean){
    const next=new Set(selected);if(!checked)next.delete(key);
    else{const app=key.split("/")[0];for(const k of next)if(k.split("/")[0]===app)next.delete(k);if(next.size>=100){error="Review at most 100 entries per batch.";return;}next.add(key);}
    selected=next;
  }
  function selectAll(){
    const candidates=rows.filter(allowed),byApp=new Map<string,typeof candidates>();
    for(const row of candidates){const list=byApp.get(row.app.id)??[];list.push(row);byApp.set(row.app.id,list);}
    selected=new Set([...byApp.values()].filter(r=>r.length===1).slice(0,100).map(r=>r[0].key));
    message="Selected unambiguous compatible entries; choose alternatives manually.";
  }
  async function add(){
    if(!manifest||!selected.size||busy||writing)return;
    if(previewLocation?.kind==="github"&&(!preview||preview.stale)){error="Refresh the private catalog before adding entries.";return;}
    const reviewed=manifest,keys=new Set(selected),location=previewLocation,available=[...enabled];
    writing=true;error="";
    try{
      let entries=selectedSources(reviewed,keys,os,arch,available,()=>crypto.randomUUID());
      if(location?.kind==="github")entries=entries.map(s=>{if(s.packageIdentity)return s;const host=new URL(s.url).hostname;return {...s,privateProvider:host==="github.com"?"github" as const:host==="gitlab.com"?"gitlab" as const:"gitea" as const};});
      if(!await confirm("Add "+entries.length+" reviewed sources to the library? No applications will be installed. Existing sources and their settings will remain unchanged. Review source visibility before sharing.",{title:"Add catalog applications",kind:"warning"}))return;
      if(disposed||manifest!==reviewed)throw Error("Catalog preview changed.");
      if(location?.kind==="github"){
        const verified=await fetchCatalog(location,crypto.randomUUID(),preview?.credentialScope,preview?.credentialRef,false);
        if(verified.stale||JSON.stringify(verified.catalog)!==JSON.stringify(reviewed))throw Error("Private catalog changed or access is unavailable. Refresh and review again.");
      }
      if(disposed||manifest!==reviewed)throw Error("Catalog preview changed.");
      let count=0,skipped=0;
      await updateSettings(current=>{
        if(entries.some(s=>s.packageIdentity&&!enabledManagerIds(current.plugins.nativeManagers).includes(s.packageIdentity.manager)))throw Error("A selected native manager is disabled.");
        const result=mergeCatalogSelection(current.sources,entries);count=result.added;skipped=result.skipped;
        return {...current,sources:result.sources};
      });
      selected=new Set();message="Added "+count+"; skipped "+skipped+" already tracked. Open the library to check updates.";
    }catch(e){error=String(e);}finally{writing=false;}
  }
  async function subscribe(){
    if(!manifest||!previewLocation||!preview||preview.stale||busy||writing)return;writing=true;error="";
    try{const loc=previewLocation,review=preview;if(loc.kind==="github"){const verified=await fetchCatalog(loc,crypto.randomUUID(),review.credentialScope,review.credentialRef,false);if(verified.stale||JSON.stringify(verified.catalog)!==JSON.stringify(review.catalog)||disposed||preview!==review)throw Error("Private catalog changed or access is unavailable. Refresh and review again.");}await saveSubscription(loc,review,interval);previewSubscriptionScope=loc.kind==="github"?review.credentialScope:undefined;message="Subscribed. Refresh is manual by default.";}
    catch(e){error=String(e);}finally{writing=false;}
  }
  async function configure(row:Subscription,paused:boolean,hours:number,notifyNew?:boolean){
    if(writing||busy)return;writing=true;error="";
    try{if(notifyNew===true&&!await isPermissionGranted()&&await requestPermission()!=="granted")throw Error("Notification permission was not granted.");await changeSubscription(row.location,{paused,intervalHours:hours,notifyNew});message=paused?"Automatic refresh paused.":"Automatic refresh enabled.";}
    catch(e){error=String(e);}finally{writing=false;}
  }
  async function unsubscribe(row:Subscription){
    if(writing||busy)return;writing=true;error="";
    try{if(await confirm("Unsubscribe? Tracked applications will not be removed.",{title:"Remove subscription",kind:"warning"})){if(previewLocation&&locationKey(previewLocation)===locationKey(row.location))resetPreview();if(row.location.kind==="github"){await changeSubscription(row.location,{paused:true,intervalHours:row.intervalHours});await invoke("clear_catalog_credential",{location:row.location,deleteDedicated:row.credentialRef==="dedicated"});}await changeSubscription(row.location,null);forgetCatalogDiff(row.location);}}
    catch(e){error=String(e);}finally{writing=false;}
  }
  function exportSources(){
    let sources=getSettings().sources;if(exportScope==="favorites"){const favorites=getSettings().plugins.favorites;sources=sources.filter(s=>Array.isArray(favorites)&&favorites.includes(s.id));}else if(exportScope==="selected"){sources=sources.filter(s=>exportIds.includes(s.id));}else if(exportScope.startsWith("category:")){const category=exportScope.slice(9);sources=sources.filter(s=>organization.assignments[s.id]?.includes(category));}
      return sources;
  }
  function exportBinding(){
    let n=0;
    return JSON.stringify([exportScope,[...exportIds].sort(),publicExport(exportSources(),exportName.trim(),()=>"preview-"+(++n))]);
  }
  const exportCurrent=$derived.by(()=>{if(!exportText)return false;try{return exportReview===exportBinding();}catch{return false;}});
  function buildExport(){
    error="";exportText="";exportReview="";exportCount=0;
    try{const catalog=publicExport(exportSources(),exportName.trim(),()=>crypto.randomUUID());exportReview=exportBinding();exportCount=catalog.apps.length;exportText=JSON.stringify(catalog,null,2);message="Review every source URL before sharing. Explicit private sources, local paths and execution preferences are excluded.";}
    catch(e){error=String(e);}
  }
  async function saveExport(){if(!exportText||!exportCurrent||writing||busy)return;const reviewed=exportText;writing=true;error="";try{parseCatalog(reviewed);if(await invoke<boolean>("export_catalog_file",{content:reviewed}))message="Catalog saved.";}catch(e){error=String(e);}finally{writing=false;}}
  async function copyExport(){if(!exportCurrent||busy||writing)return;await copy(exportText);}
  async function copy(value:string){try{await navigator.clipboard.writeText(value);message="Copied.";}catch(e){error=String(e);}}
</script>

<main class="catalog-screen">
  <header><div><a href="/"><span aria-hidden="true">←</span> Library</a><h1>Catalogs</h1></div></header>
  <p>Discover collections without installing or tracking anything automatically.</p>
  {#if error}<p class="notice" role="alert">{error}</p>{/if}
  {#if message}<p class="notice" role="status">{message}</p>{/if}
  <section>
    <h2>Open a catalog</h2>
    <label>Source type <select bind:value={mode} onchange={invalidatePreview} disabled={busy||writing}><option value="public">Public HTTPS</option><option value="github">Private GitHub file</option></select></label>
    {#if mode==="public"}
      <label>HTTPS JSON URL <input bind:value={url} oninput={invalidatePreview} placeholder="https://example.com/catalog.json" disabled={busy||writing}/></label>
      <button onclick={githubBlob} disabled={busy||writing||!url}>Use GitHub file URL</button>
    {:else}
      <p>Choose the shared GitHub API token or a dedicated token for this exact file. Credentials stay in the OS vault. Private offline browsing is optional and memory-only.</p>
      <label>Credential <select bind:value={credentialRef} onchange={invalidatePreview} disabled={busy||writing}><option value="global">GitHub API token from Settings</option><option value="dedicated">Dedicated catalog token</option></select></label>
      {#if credentialRef==="dedicated"}<label>New read-only token <input type="password" autocomplete="off" bind:value={catalogToken} disabled={busy||writing}/></label><button disabled={busy||writing||!catalogToken.trim()} onclick={saveCredential}>Validate and save token</button>{/if}
      <label class="inline"><input type="checkbox" bind:checked={allowOffline} onchange={invalidatePreview} disabled={busy||writing}/> Allow private offline browsing during this session</label>
      <details><summary>Restore a shared private reference</summary><label>Private reference JSON <textarea rows="4" bind:value={privateReference} maxlength="4096" disabled={busy||writing}></textarea></label><button disabled={busy||writing||!privateReference.trim()} onclick={importPrivateReference}>Review reference</button></details>
      <label>Repository <input bind:value={repo} oninput={invalidatePreview} placeholder="owner/repository" disabled={busy||writing}/></label>
      <label>Branch, tag or ref <input bind:value={reference} oninput={invalidatePreview} disabled={busy||writing}/></label>
      <label>JSON path <input bind:value={path} oninput={invalidatePreview} disabled={busy||writing}/></label>
    {/if}
    <div class="actions"><button disabled={!ready||busy||writing} onclick={()=>load()}>Preview</button>{#if requestId}<button onclick={cancel}>Cancel</button>{/if}<label class="file">Import local JSON <input type="file" accept=".json,application/json" onchange={localFile} disabled={!ready||busy||writing}/></label></div>
  </section>
  <section>
    <h2>Subscriptions ({subscriptions.length})</h2>
    {#each subscriptions as row (locationKey(row.location))}
      <article class="subscription">
        <strong>{row.location.kind==="public"?row.catalog?.name??row.location.url:"Private GitHub catalog"}</strong>
        <small>{row.checkedAt?new Date(row.checkedAt).toLocaleString():"Not checked"} · {row.paused?"Manual refresh":"Every "+row.intervalHours+"h"}</small>
        {#if row.error}<small role="status">{row.error}</small>{/if}
        {#if row.notificationIntent}<small role="status">{row.notificationIntent.state==="pending"?"New entries: notification pending":"Notification handoff uncertain. Review entries before acknowledging."}</small>{#if row.notificationIntent.state==="uncertain"}<button disabled={busy||writing} onclick={async()=>{writing=true;try{await acknowledgeCatalogNotification(row.location,row.notificationIntent!.revision);}catch(e){error=String(e);}finally{writing=false;}}}>Acknowledge notification review</button>{/if}{/if}
        {#if row.changes}<small>Last changes: +{row.changes.added} / −{row.changes.removed} / {row.changes.changed} changed</small>{/if}
        {#if Number.isFinite(nextRefresh(row))}<small>Next check: {new Date(nextRefresh(row)).toLocaleString()}</small>{/if}
        <div class="actions"><button disabled={busy||writing} onclick={()=>openCached(row)}>Browse</button><button disabled={busy||writing} onclick={()=>load(row.location,row)}>Refresh</button>{#if row.location.kind==="public"||row.credentialScope}<button disabled={busy||writing} onclick={()=>configure(row,!row.paused,row.intervalHours)}>{row.paused?"Enable automatic":"Pause"}</button>{/if}{#if row.location.kind==="public"}<button disabled={busy||writing} onclick={()=>reviewPublicAddress(row)}>Review address</button>{/if}{#if row.location.kind==="github"}<button disabled={busy||writing} onclick={()=>reviewAccess(row)}>Review access</button><button disabled={busy||writing} onclick={()=>revokeCredential(row)}>Revoke access</button>{/if}<label class="inline"><input type="checkbox" checked={row.notifyNew===true} disabled={busy||writing} onchange={event=>configure(row,row.paused,row.intervalHours,event.currentTarget.checked)}/> Notify about additions</label><button disabled={busy||writing} onclick={()=>unsubscribe(row)}>Unsubscribe</button></div>
      </article>
    {:else}<p>No subscriptions yet.</p>{/each}
  </section>
  {#if manifest}
    <section>
      <h2>{manifest.name}</h2><p>{manifest.author} · {manifest.description}</p><p class="identity">{previewLocation?.kind==="public"?previewLocation.url:previewLocation?.kind==="github"?previewLocation.repo+" @ "+previewLocation.ref+" / "+previewLocation.path:localPreviewName}</p>
      {#if manifest.website}<p class="identity">Publisher website: {manifest.website} <button onclick={()=>copy(manifest?.website??"")}>Copy</button></p>{/if}{#if manifest.icon}<p class="identity">Publisher icon URL: {manifest.icon}</p>{/if}
      {#if preview?.diff?.metadata}<details><summary>Publisher changes: +{preview.diff.added.length} / −{preview.diff.removed.length} / {preview.diff.changed.length} changed</summary>{#each [["Added",preview.diff.added],["Removed",preview.diff.removed],["Changed",preview.diff.changed]] as change}<p>{change[0]}: {Array.isArray(change[1])&&change[1].length?change[1].join(", "):"None"}</p>{/each}<button disabled={busy||writing||preview.stale} onclick={()=>{const added=new Set(preview?.diff?.added??[]);const candidates=rows.filter(row=>added.has(row.key)&&allowed(row));const groups=new Map<string,typeof candidates>();for(const row of candidates){const list=groups.get(row.app.id)??[];list.push(row);groups.set(row.app.id,list);}selected=new Set([...groups.values()].filter(list=>list.length===1).slice(0,100).map(list=>list[0].key));}}>Select compatible new entries for review</button></details>{/if}
      <div class="actions">
        {#if previewLocation&&preview&&!preview.stale&&(!currentSubscription||previewLocation.kind==="github"&&(currentSubscription.credentialScope!==preview.credentialScope||currentSubscription.credentialRef!==preview.credentialRef||!!currentSubscription.allowOffline!==!!preview.allowOffline))}<button disabled={busy||writing} onclick={subscribe}>{currentSubscription?"Reauthorize":"Subscribe"}</button>{/if}
        {#if currentSubscription}<label>Refresh interval (hours) <input type="number" min="1" max="720" bind:value={interval}/></label><button disabled={busy||writing} onclick={()=>currentSubscription&&configure(currentSubscription,currentSubscription.paused,interval)}>Save interval</button>{/if}
        <button disabled={busy||writing} onclick={discover}>Check native managers</button>
        {#if previewLocation?.kind==="public"}<button onclick={()=>previewLocation?.kind==="public"&&copy(previewLocation.url)}>Copy catalog URL</button><button onclick={()=>previewLocation?.kind==="public"&&copy("updainium://action/catalog?url="+encodeURIComponent(previewLocation.url))}>Copy review link</button><button onclick={()=>previewLocation?.kind==="public"&&copy("updainium://action/subscribe-catalog?url="+encodeURIComponent(previewLocation.url))}>Copy subscription link</button>{:else if previewLocation?.kind==="github"}<button disabled={busy||writing} onclick={async()=>{const loc=previewLocation;if(loc?.kind==="github"&&await confirm("Copy this private repository, ref and file path? Share only with authorized recipients. No token is included.",{title:"Share private catalog reference",kind:"warning"}))await copy(JSON.stringify(loc,null,2));}}>Copy private reference</button>{/if}
      </div>
      <div class="filters"><label>Collection <select bind:value={group}><option value="">All applications</option>{#each manifest.collections as c}<option value={c.id}>{c.name}</option>{/each}</select></label><label>Search <input bind:value={query}/></label><label class="inline"><input type="checkbox" bind:checked={allPlatforms}/> All platforms</label></div>
      <div class="actions"><button disabled={busy||writing} onclick={selectAll}>Select compatible</button><button disabled={busy||writing||!selected.size} onclick={add}>Review and add ({selected.size})</button></div>
      {#each rows.slice((pageNumber-1)*50,pageNumber*50) as row (row.key)}
        <article class="app"><label class="inline"><input type="checkbox" checked={selected.has(row.key)} disabled={busy||writing||!allowed(row)} onchange={e=>toggle(row.key,e.currentTarget.checked)}/><strong>{row.app.name}</strong></label><p>{row.app.description}</p><small>{row.variant.platform} · {row.variant.arch} · {row.variant.provider} · {existing.has(variantKey(row.variant))?"Already tracked":allowed(row)?"Available for review":"Unavailable on this device"}</small><small class="identity">{row.variant.url??row.variant.packageIdentity?.id}</small></article>
      {:else}<p>No matching entries.</p>{/each}
      <div class="actions"><button disabled={pageNumber<=1} onclick={()=>pageNumber--}>Previous</button><span>Page {pageNumber} / {Math.max(1,Math.ceil(rows.length/50))}</span><button disabled={pageNumber*50>=rows.length} onclick={()=>pageNumber++}>Next</button></div>
    </section>
  {/if}
  <section><h2>Share a collection</h2><label>Name <input bind:value={exportName} disabled={writing||busy}/></label><label>Scope <select bind:value={exportScope} disabled={writing||busy}><option value="all">Portable library</option><option value="favorites">Favorites</option><option value="selected">Selected applications</option>{#each organization.categories as category}<option value={"category:"+category}>{category}</option>{/each}</select></label>{#if exportScope==="selected"}<label>Applications <select multiple size="6" bind:value={exportIds} disabled={writing||busy}>{#each getSettings().sources as source (source.id)}<option value={source.id}>{source.repo}</option>{/each}</select></label>{/if}<button disabled={!ready||busy||writing} onclick={buildExport}>Preview export</button>
    {#if exportText}{#if exportCurrent}<p>{exportCount} eligible applications · {exportScope}</p><label>Review JSON before sharing <textarea rows="8" readonly value={exportText}></textarea></label><div class="actions"><button disabled={writing||busy} onclick={saveExport}>Save JSON</button><button disabled={writing||busy} onclick={copyExport}>Copy JSON</button></div>{:else}<p role="status">Export inputs changed. Preview again before saving or copying.</p>{/if}{/if}
  </section>
</main>
<style>
  .catalog-screen{max-width:900px;margin:0 auto;padding:24px;display:grid;gap:18px}
  header{position:sticky;top:0;z-index:2;background:var(--page);padding:10px 0;border-bottom:1px solid var(--border)}header a{color:var(--accent);text-decoration:none}header h1{margin:6px 0} h2{margin:0 0 12px;font-size:1.15rem} p{margin:6px 0;line-height:1.45}
  section{padding:18px;border:1px solid color-mix(in srgb,currentColor 18%,transparent);border-radius:12px;display:grid;gap:12px}
  label{display:grid;gap:4px;font-size:.9rem} input:not([type=checkbox]),select,textarea{max-width:100%;min-width:0;padding:8px;border:1px solid color-mix(in srgb,currentColor 30%,transparent);border-radius:6px;color:inherit;background:transparent}
  button{font:inherit;color:var(--text);background:var(--surface-raised);border:1px solid var(--border);border-radius:8px;padding:8px 12px;max-width:100%;cursor:pointer}button:disabled{opacity:.5;cursor:default}button:focus-visible,input:focus-visible,select:focus-visible,textarea:focus-visible,a:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  .actions,.filters{display:flex;align-items:center;gap:8px;flex-wrap:wrap}.inline{display:flex;align-items:center;gap:6px}.actions button{padding:8px 12px} .subscription,.app{display:grid;gap:5px;padding:12px 0;border-bottom:1px solid color-mix(in srgb,currentColor 15%,transparent);overflow-wrap:anywhere}
  small{opacity:.8}.identity{font-family:monospace}.notice{padding:10px;border:1px solid currentColor;border-radius:8px} textarea{font-family:monospace;resize:vertical}.file{max-width:100%} @media(max-width:600px){.catalog-screen{padding:12px}section{padding:12px}}
</style>
