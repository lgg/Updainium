<script lang="ts">
  import {onMount,untrack} from "svelte";
  import {t} from "#lib/i18n";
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
  $effect(()=>{const incoming=page.url.searchParams.get("url");const intent=page.url.searchParams.get("intent");if(incoming&&(intent==="catalog"||intent==="subscribe-catalog")){try{const old=untrack(()=>requestId);if(old){requestId=null;busy=false;void cancelCatalog(old).catch(e=>console.warn("Catalog cancellation failed",e));}resetPreview();url=catalogLocation({kind:"public",url:incoming}).kind==="public"?incoming:"";mode="public";message=untrack(()=>t("catalogs.linkedReview"));}catch{error=untrack(()=>t("catalogs.invalidLink"));}}});
  onMount(()=>{
    void (async()=>{try{await loadSettings();if(!isSettingsFileValid())throw Error(t("catalogs.repair"));const device=await invoke<{os:string;arch:string}>("get_platform");if(!disposed){os=device.os;arch=device.arch;ready=true;}}catch(e){if(!disposed)error=String(e);}})();
    return()=>{disposed=true;if(requestId)void cancelCatalog(requestId).catch(()=>{});};
  });
  beforeNavigate(event=>{if(writing)event.cancel();});
  $effect(()=>{if(previewSubscriptionScope&&previewLocation?.kind==="github"&&currentSubscription?.credentialScope!==previewSubscriptionScope){resetPreview();error=untrack(()=>t("catalogs.accessChanged"));}});
  function resetPreview(){localPreviewName="";previewSubscriptionScope=undefined;preview=null;manifest=null;previewLocation=null;selected=new Set();group="";query="";pageNumber=1;message="";}
  function showLocation(loc:Location,subscription?:Subscription){
    mode=loc.kind;
    if(loc.kind==="public")url=loc.url;
    else{repo=loc.repo;reference=loc.ref;path=loc.path;credentialRef=subscription?.credentialRef??credentialRef;allowOffline=subscription?subscription.allowOffline===true:allowOffline;catalogToken="";}
  }
  function invalidatePreview(){if(!busy&&!writing&&(manifest||previewLocation)){resetPreview();message=t("catalogs.sourceChanged");}}
  function location():Location{return mode==="public"?catalogLocation({kind:"public",url:url.trim()}):catalogLocation({kind:"github",repo:repo.trim(),ref:reference.trim(),path:path.trim()});}
  function githubBlob(){
    try{const u=new URL(url.trim());const parts=u.pathname.split("/").filter(Boolean);if(u.origin!=="https://github.com"||u.search||u.hash||parts.length<5||parts[2]!=="blob")throw Error(t("catalogs.githubUrlError"));
      resetPreview();repo=parts.slice(0,2).join("/");reference=decodeURIComponent(parts[3]);path=parts.slice(4).map(decodeURIComponent).join("/");mode="github";message=t("catalogs.refReview");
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
      if(!disposed&&requestId===id){preview=result;manifest=result.catalog;previewSubscriptionScope=subscription?.credentialScope;message=result.stale?(result.warning??t("catalogs.cached")):t("catalogs.reviewed");interval=subscription?.intervalHours??24;}
    }catch(e){
      if(!disposed&&requestId===id){error=String(e);if(subscription?.location.kind==="public"&&subscription.catalog){manifest=subscription.catalog;preview={catalog:subscription.catalog,stale:true};message=t("catalogs.lastGood");}}
    }finally{if(!disposed&&requestId===id){requestId=null;busy=false;}}
  }
  async function saveCredential(){
    if(!ready||busy||writing||mode!=="github")return;
    writing=true;error="";const token=catalogToken;catalogToken="";
    try{const loc=location();resetPreview();await invoke("save_catalog_credential",{location:loc,accessToken:token});credentialRef="dedicated";message=t("catalogs.tokenSaved");}
    catch(e){error=String(e);}finally{writing=false;}
  }
  function importPrivateReference(){if(busy||writing)return;try{const location=parsePrivateCatalogReference(privateReference);if(location.kind!=="github")return;resetPreview();mode="github";repo=location.repo;reference=location.ref;path=location.path;credentialRef="global";allowOffline=false;catalogToken="";privateReference="";message=t("catalogs.privateLoaded");}catch(e){error=String(e);}}
  function reviewPublicAddress(row:Subscription){if(busy||writing||row.location.kind!=="public")return;resetPreview();mode="public";url=row.location.url;message=t("catalogs.addressReview");} 
  function reviewAccess(row:Subscription){if(busy||writing||row.location.kind!=="github")return;resetPreview();mode="github";repo=row.location.repo;reference=row.location.ref;path=row.location.path;credentialRef=row.credentialRef??"global";allowOffline=row.allowOffline===true;catalogToken="";message=t("catalogs.accessReview");}
  async function revokeCredential(row:Subscription){
    if(writing||busy||row.location.kind!=="github")return;
    writing=true;error="";
    try{if(!await confirm(t("catalogs.revokeConfirm"),{title:t("catalogs.revokeTitle"),kind:"warning"}))return;resetPreview();
      await updateSettings(current=>({...current,plugins:{...current.plugins,sharedCatalogs:localSubscriptions(current.plugins.sharedCatalogs).map(s=>locationKey(s.location)===locationKey(row.location)?{...s,credentialScope:undefined,paused:true}:s)}}));
      forgetCatalogDiff(row.location);await invoke("clear_catalog_credential",{location:row.location,deleteDedicated:row.credentialRef==="dedicated"});
      message=t("catalogs.revoked");
    }catch(e){error=String(e);}finally{writing=false;}
  }
  async function cancel(){const id=requestId;if(!id)return;requestId=null;busy=false;resetPreview();error=t("catalogs.cancelled");try{await cancelCatalog(id);}catch(e){error=String(e);}}
  async function localFile(event:Event){
    const target=event.currentTarget as HTMLInputElement;const file=target.files?.[0];target.value="";
    if(!file||busy||writing)return;resetPreview();error="";busy=true;
    try{if(file.size>MAX_CATALOG_BYTES)throw Error(t("catalogs.sizeLimit"));const text=await file.text();if(!disposed){manifest=parseCatalog(text);localPreviewName=file.name;}}
    catch(e){if(!disposed)error=String(e);}finally{if(!disposed)busy=false;}
  }
  function openCached(row:Subscription){
    if(busy||writing)return;resetPreview();error="";showLocation(row.location,row);previewLocation=row.location;interval=row.intervalHours;
    if(row.location.kind==="public"&&row.catalog){manifest=row.catalog;preview={catalog:row.catalog,stale:true};message=t("catalogs.cachedPublic");}
    else void load(row.location,row);
  }
  async function discover(){
    if(busy||writing)return;busy=true;error="";
    try{const list=await invoke<{id:string;platformSupported:boolean;executableFound:boolean}[]>("discover_package_managers");if(!disposed){managers=list.filter(r=>r.platformSupported&&r.executableFound).map(r=>r.id);selected=new Set();message=t("catalogs.managersChecked");}}
    catch(e){if(!disposed)error=String(e);}finally{if(!disposed)busy=false;}
  }
  function allowed(row:typeof rows[number]){return compatible(row.variant,os,arch,enabled)&&!existing.has(variantKey(row.variant));}
  function toggle(key:string,checked:boolean){
    const next=new Set(selected);if(!checked)next.delete(key);
    else{const app=key.split("/")[0];for(const k of next)if(k.split("/")[0]===app)next.delete(k);if(next.size>=100){error=t("catalogs.batchLimit");return;}next.add(key);}
    selected=next;
  }
  function selectAll(){
    const candidates=rows.filter(allowed),byApp=new Map<string,typeof candidates>();
    for(const row of candidates){const list=byApp.get(row.app.id)??[];list.push(row);byApp.set(row.app.id,list);}
    selected=new Set([...byApp.values()].filter(r=>r.length===1).slice(0,100).map(r=>r[0].key));
    message=t("catalogs.selectedCompatible");
  }
  async function add(){
    if(!manifest||!selected.size||busy||writing)return;
    if(previewLocation?.kind==="github"&&(!preview||preview.stale)){error=t("catalogs.refreshPrivate");return;}
    const reviewed=manifest,keys=new Set(selected),location=previewLocation,available=[...enabled];
    writing=true;error="";
    try{
      let entries=selectedSources(reviewed,keys,os,arch,available,()=>crypto.randomUUID());
      if(location?.kind==="github")entries=entries.map(s=>{if(s.packageIdentity)return s;const host=new URL(s.url).hostname;return {...s,privateProvider:host==="github.com"?"github" as const:host==="gitlab.com"?"gitlab" as const:"gitea" as const};});
      if(!await confirm(t("catalogs.addConfirm",{count:entries.length}),{title:t("catalogs.addTitle"),kind:"warning"}))return;
      if(disposed||manifest!==reviewed)throw Error(t("catalogs.previewChanged"));
      if(location?.kind==="github"){
        const verified=await fetchCatalog(location,crypto.randomUUID(),preview?.credentialScope,preview?.credentialRef,false);
        if(verified.stale||JSON.stringify(verified.catalog)!==JSON.stringify(reviewed))throw Error(t("catalogs.privateChanged"));
      }
      if(disposed||manifest!==reviewed)throw Error(t("catalogs.previewChanged"));
      let count=0,skipped=0;
      await updateSettings(current=>{
        if(entries.some(s=>s.packageIdentity&&!enabledManagerIds(current.plugins.nativeManagers).includes(s.packageIdentity.manager)))throw Error(t("catalogs.managerDisabled"));
        const result=mergeCatalogSelection(current.sources,entries);count=result.added;skipped=result.skipped;
        return {...current,sources:result.sources};
      });
      selected=new Set();message=t("catalogs.addResult",{added:count,skipped});
    }catch(e){error=String(e);}finally{writing=false;}
  }
  async function subscribe(){
    if(!manifest||!previewLocation||!preview||preview.stale||busy||writing)return;writing=true;error="";
    try{const loc=previewLocation,review=preview;if(loc.kind==="github"){const verified=await fetchCatalog(loc,crypto.randomUUID(),review.credentialScope,review.credentialRef,false);if(verified.stale||JSON.stringify(verified.catalog)!==JSON.stringify(review.catalog)||disposed||preview!==review)throw Error(t("catalogs.privateChanged"));}await saveSubscription(loc,review,interval);previewSubscriptionScope=loc.kind==="github"?review.credentialScope:undefined;message=t("catalogs.subscribed");}
    catch(e){error=String(e);}finally{writing=false;}
  }
  async function configure(row:Subscription,paused:boolean,hours:number,notifyNew?:boolean){
    if(writing||busy)return;writing=true;error="";
    try{if(notifyNew===true&&!await isPermissionGranted()&&await requestPermission()!=="granted")throw Error(t("catalogs.permissionDenied"));await changeSubscription(row.location,{paused,intervalHours:hours,notifyNew});message=paused?t("catalogs.paused"):t("catalogs.enabled");}
    catch(e){error=String(e);}finally{writing=false;}
  }
  async function unsubscribe(row:Subscription){
    if(writing||busy)return;writing=true;error="";
    try{if(await confirm(t("catalogs.unsubscribeConfirm"),{title:t("catalogs.unsubscribeTitle"),kind:"warning"})){if(previewLocation&&locationKey(previewLocation)===locationKey(row.location))resetPreview();if(row.location.kind==="github"){await changeSubscription(row.location,{paused:true,intervalHours:row.intervalHours});await invoke("clear_catalog_credential",{location:row.location,deleteDedicated:row.credentialRef==="dedicated"});}await changeSubscription(row.location,null);forgetCatalogDiff(row.location);}}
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
    try{const catalog=publicExport(exportSources(),exportName.trim(),()=>crypto.randomUUID());exportReview=exportBinding();exportCount=catalog.apps.length;exportText=JSON.stringify(catalog,null,2);message=t("catalogs.exportReview");}
    catch(e){error=String(e);}
  }
  async function saveExport(){if(!exportText||!exportCurrent||writing||busy)return;const reviewed=exportText;writing=true;error="";try{parseCatalog(reviewed);if(await invoke<boolean>("export_catalog_file",{content:reviewed}))message=t("catalogs.saved");}catch(e){error=String(e);}finally{writing=false;}}
  async function copyExport(){if(!exportCurrent||busy||writing)return;await copy(exportText);}
  async function copy(value:string){try{await navigator.clipboard.writeText(value);message=t("catalogs.copied");}catch(e){error=String(e);}}
</script>

<main class="catalog-screen">
  <header><div><a href="/"><span aria-hidden="true">←</span> {t("catalogs.library")}</a><h1>{t("catalogs.title")}</h1></div></header>
  <p>{t("catalogs.intro")}</p>
  {#if error}<p class="notice" role="alert">{error}</p>{/if}
  {#if message}<p class="notice" role="status">{message}</p>{/if}
  <section>
    <h2>{t("catalogs.open")}</h2>
    <label>{t("catalogs.sourceType")} <select bind:value={mode} onchange={invalidatePreview} disabled={busy||writing}><option value="public">{t("catalogs.publicHttps")}</option><option value="github">{t("catalogs.privateFile")}</option></select></label>
    {#if mode==="public"}
      <label>{t("catalogs.httpsUrl")} <input bind:value={url} oninput={invalidatePreview} placeholder="https://example.com/catalog.json" disabled={busy||writing}/></label>
      <button onclick={githubBlob} disabled={busy||writing||!url}>{t("catalogs.useGithubUrl")}</button>
    {:else}
      <p>{t("catalogs.credentialHint")}</p>
      <label>{t("catalogs.credential")} <select bind:value={credentialRef} onchange={invalidatePreview} disabled={busy||writing}><option value="global">{t("catalogs.globalToken")}</option><option value="dedicated">{t("catalogs.dedicatedToken")}</option></select></label>
      {#if credentialRef==="dedicated"}<label>{t("catalogs.newToken")} <input type="password" autocomplete="off" bind:value={catalogToken} disabled={busy||writing}/></label><button disabled={busy||writing||!catalogToken.trim()} onclick={saveCredential}>{t("catalogs.saveToken")}</button>{/if}
      <label class="inline"><input type="checkbox" bind:checked={allowOffline} onchange={invalidatePreview} disabled={busy||writing}/> {t("catalogs.offline")}</label>
      <details><summary>{t("catalogs.restorePrivate")}</summary><label>{t("catalogs.privateJson")} <textarea rows="4" bind:value={privateReference} maxlength="4096" disabled={busy||writing}></textarea></label><button disabled={busy||writing||!privateReference.trim()} onclick={importPrivateReference}>{t("catalogs.reviewReference")}</button></details>
      <label>{t("catalogs.repository")} <input bind:value={repo} oninput={invalidatePreview} placeholder="owner/repository" disabled={busy||writing}/></label>
      <label>{t("catalogs.ref")} <input bind:value={reference} oninput={invalidatePreview} disabled={busy||writing}/></label>
      <label>{t("catalogs.jsonPath")} <input bind:value={path} oninput={invalidatePreview} disabled={busy||writing}/></label>
    {/if}
    <div class="actions"><button disabled={!ready||busy||writing} onclick={()=>load()}>{t("catalogs.preview")}</button>{#if requestId}<button onclick={cancel}>{t("actions.cancel")}</button>{/if}<label class="file">{t("catalogs.importLocal")} <input type="file" accept=".json,application/json" onchange={localFile} disabled={!ready||busy||writing}/></label></div>
  </section>
  <section>
    <h2>{t("catalogs.subscriptionCount",{count:subscriptions.length})}</h2>
    {#each subscriptions as row (locationKey(row.location))}
      <article class="subscription">
        <strong>{row.location.kind==="public"?row.catalog?.name??row.location.url:t("catalogs.privateCatalog")}</strong>
        <small>{row.checkedAt?new Date(row.checkedAt).toLocaleString():t("catalogs.notChecked")} · {row.paused?t("catalogs.manualRefresh"):t("catalogs.every",{hours:row.intervalHours})}</small>
        {#if row.error}<small role="status">{row.error}</small>{/if}
        {#if row.notificationIntent}<small role="status">{row.notificationIntent.state==="pending"?t("catalogs.pendingNotification"):t("catalogs.uncertainNotification")}</small>{#if row.notificationIntent.state==="uncertain"}<button disabled={busy||writing} onclick={async()=>{writing=true;try{await acknowledgeCatalogNotification(row.location,row.notificationIntent!.revision);}catch(e){error=String(e);}finally{writing=false;}}}>{t("catalogs.acknowledge")}</button>{/if}{/if}
        {#if row.changes}<small>{t("catalogs.lastChanges",{added:row.changes.added,removed:row.changes.removed,changed:row.changes.changed})}</small>{/if}
        {#if Number.isFinite(nextRefresh(row))}<small>{t("catalogs.nextCheck",{date:new Date(nextRefresh(row)).toLocaleString()})}</small>{/if}
        <div class="actions"><button disabled={busy||writing} onclick={()=>openCached(row)}>{t("catalogs.browse")}</button><button disabled={busy||writing} onclick={()=>load(row.location,row)}>{t("actions.refresh")}</button>{#if row.location.kind==="public"||row.credentialScope}<button disabled={busy||writing} onclick={()=>configure(row,!row.paused,row.intervalHours)}>{row.paused?t("catalogs.enableAutomatic"):t("actions.pause")}</button>{/if}{#if row.location.kind==="public"}<button disabled={busy||writing} onclick={()=>reviewPublicAddress(row)}>{t("catalogs.reviewAddress")}</button>{/if}{#if row.location.kind==="github"}<button disabled={busy||writing} onclick={()=>reviewAccess(row)}>{t("catalogs.reviewAccess")}</button><button disabled={busy||writing} onclick={()=>revokeCredential(row)}>{t("catalogs.revokeAccess")}</button>{/if}<label class="inline"><input type="checkbox" checked={row.notifyNew===true} disabled={busy||writing} onchange={event=>configure(row,row.paused,row.intervalHours,event.currentTarget.checked)}/> {t("catalogs.notifyAdditions")}</label><button disabled={busy||writing} onclick={()=>unsubscribe(row)}>{t("catalogs.unsubscribe")}</button></div>
      </article>
    {:else}<p>{t("catalogs.noSubscriptions")}</p>{/each}
  </section>
  {#if manifest}
    <section>
      <h2>{manifest.name}</h2><p>{manifest.author} · {manifest.description}</p><p class="identity">{previewLocation?.kind==="public"?previewLocation.url:previewLocation?.kind==="github"?previewLocation.repo+" @ "+previewLocation.ref+" / "+previewLocation.path:localPreviewName}</p>
      {#if manifest.website}<p class="identity">{t("catalogs.publisherWebsite")}: {manifest.website} <button onclick={()=>copy(manifest?.website??"")}>{t("actions.copy")}</button></p>{/if}{#if manifest.icon}<p class="identity">{t("catalogs.publisherIcon")}: {manifest.icon}</p>{/if}
      {#if preview?.diff?.metadata}<details><summary>{t("catalogs.publisherChanges",{added:preview.diff.added.length,removed:preview.diff.removed.length,changed:preview.diff.changed.length})}</summary>{#each [[t("catalogs.added"),preview.diff.added],[t("catalogs.removed"),preview.diff.removed],[t("catalogs.changed"),preview.diff.changed]] as change}<p>{change[0]}: {Array.isArray(change[1])&&change[1].length?change[1].join(", "):t("catalogs.none")}</p>{/each}<button disabled={busy||writing||preview.stale} onclick={()=>{const added=new Set(preview?.diff?.added??[]);const candidates=rows.filter(row=>added.has(row.key)&&allowed(row));const groups=new Map<string,typeof candidates>();for(const row of candidates){const list=groups.get(row.app.id)??[];list.push(row);groups.set(row.app.id,list);}selected=new Set([...groups.values()].filter(list=>list.length===1).slice(0,100).map(list=>list[0].key));}}>{t("catalogs.selectNew")}</button></details>{/if}
      <div class="actions">
        {#if previewLocation&&preview&&!preview.stale&&(!currentSubscription||previewLocation.kind==="github"&&(currentSubscription.credentialScope!==preview.credentialScope||currentSubscription.credentialRef!==preview.credentialRef||!!currentSubscription.allowOffline!==!!preview.allowOffline))}<button disabled={busy||writing} onclick={subscribe}>{currentSubscription?t("catalogs.reauthorize"):t("catalogs.subscribe")}</button>{/if}
        {#if currentSubscription}<label>{t("catalogs.refreshInterval")} <input type="number" min="1" max="720" bind:value={interval}/></label><button disabled={busy||writing} onclick={()=>currentSubscription&&configure(currentSubscription,currentSubscription.paused,interval)}>{t("catalogs.saveInterval")}</button>{/if}
        <button disabled={busy||writing} onclick={discover}>{t("catalogs.checkManagers")}</button>
        {#if previewLocation?.kind==="public"}<button onclick={()=>previewLocation?.kind==="public"&&copy(previewLocation.url)}>{t("catalogs.copyUrl")}</button><button onclick={()=>previewLocation?.kind==="public"&&copy("updainium://action/catalog?url="+encodeURIComponent(previewLocation.url))}>{t("catalogs.copyReview")}</button><button onclick={()=>previewLocation?.kind==="public"&&copy("updainium://action/subscribe-catalog?url="+encodeURIComponent(previewLocation.url))}>{t("catalogs.copySubscription")}</button>{:else if previewLocation?.kind==="github"}<button disabled={busy||writing} onclick={async()=>{const loc=previewLocation;if(loc?.kind==="github"&&await confirm(t("catalogs.privateShareConfirm"),{title:t("catalogs.privateShareTitle"),kind:"warning"}))await copy(JSON.stringify(loc,null,2));}}>{t("catalogs.copyPrivate")}</button>{/if}
      </div>
      <div class="filters"><label>{t("catalogs.collection")} <select bind:value={group}><option value="">{t("catalogs.allApps")}</option>{#each manifest.collections as c}<option value={c.id}>{c.name}</option>{/each}</select></label><label>{t("catalogs.search")} <input bind:value={query}/></label><label class="inline"><input type="checkbox" bind:checked={allPlatforms}/> {t("catalogs.allPlatforms")}</label></div>
      <div class="actions"><button disabled={busy||writing} onclick={selectAll}>{t("catalogs.selectCompatible")}</button><button disabled={busy||writing||!selected.size} onclick={add}>{t("catalogs.reviewAdd",{count:selected.size})}</button></div>
      {#each rows.slice((pageNumber-1)*50,pageNumber*50) as row (row.key)}
        <article class="app"><label class="inline"><input type="checkbox" checked={selected.has(row.key)} disabled={busy||writing||!allowed(row)} onchange={e=>toggle(row.key,e.currentTarget.checked)}/><strong>{row.app.name}</strong></label><p>{row.app.description}</p><small>{row.variant.platform} · {row.variant.arch} · {row.variant.provider} · {existing.has(variantKey(row.variant))?t("catalogs.alreadyTracked"):allowed(row)?t("catalogs.available"):t("catalogs.unavailable")}</small><small class="identity">{row.variant.url??row.variant.packageIdentity?.id}</small></article>
      {:else}<p>{t("catalogs.noEntries")}</p>{/each}
      <div class="actions"><button disabled={pageNumber<=1} onclick={()=>pageNumber--}>{t("catalogs.previous")}</button><span>{t("catalogs.page",{current:pageNumber,total:Math.max(1,Math.ceil(rows.length/50))})}</span><button disabled={pageNumber*50>=rows.length} onclick={()=>pageNumber++}>{t("catalogs.next")}</button></div>
    </section>
  {/if}
  <section><h2>{t("catalogs.share")}</h2><label>{t("catalogs.name")} <input bind:value={exportName} disabled={writing||busy}/></label><label>{t("catalogs.scope")} <select bind:value={exportScope} disabled={writing||busy}><option value="all">{t("catalogs.portableLibrary")}</option><option value="favorites">{t("catalogs.favorites")}</option><option value="selected">{t("catalogs.selected")}</option>{#each organization.categories as category}<option value={"category:"+category}>{category}</option>{/each}</select></label>{#if exportScope==="selected"}<label>{t("catalogs.applications")} <select multiple size="6" bind:value={exportIds} disabled={writing||busy}>{#each getSettings().sources as source (source.id)}<option value={source.id}>{source.repo}</option>{/each}</select></label>{/if}<button disabled={!ready||busy||writing} onclick={buildExport}>{t("catalogs.previewExport")}</button>
    {#if exportText}{#if exportCurrent}<p>{t("catalogs.eligible",{count:exportCount,scope:exportScope})}</p><label>{t("catalogs.reviewJson")} <textarea rows="8" readonly value={exportText}></textarea></label><div class="actions"><button disabled={writing||busy} onclick={saveExport}>{t("catalogs.saveJson")}</button><button disabled={writing||busy} onclick={copyExport}>{t("catalogs.copyJson")}</button></div>{:else}<p role="status">{t("catalogs.exportChanged")}</p>{/if}{/if}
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
