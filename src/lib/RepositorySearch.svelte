<script lang="ts">
  import AurReview from "./AurReview.svelte";
  import {onMount} from "svelte";
  import {invoke} from "@tauri-apps/api/core";
  import {getSetting,setSetting,getSettings} from "./settings.svelte";
  import {t} from "./i18n";
  import {searchMode,searchEnabled,parseRepositorySearch,type ProviderPage,type RepositorySearchMode} from "./releaseHistory";
  import {managerEnabled,type NativeQueryResult,type NativePackage,type PackageIdentity,type NativeOptions,rpmRepositoryValid,identityFromRow,nativeActionSupported} from "./packageIdentity";
  import {searchSelected,nativeSearchPage,resolvedNativeRows,SearchCache,type SearchOutcome} from "./unifiedSearch";
  let {onSelect,onTrack}:{onSelect:(url:string)=>void;onTrack?:(items:PackageIdentity[],options?:NativeOptions)=>Promise<void>}=$props();
  type Manager={id:string;platformSupported:boolean;executableFound:boolean;capabilities:string[]};
  type GithubResult=ReturnType<typeof parseRepositorySearch>;
  type Result={kind:"github";data:GithubResult}|{kind:"native";rows:NativePackage[];partial:boolean};
  let mode=$state<RepositorySearchMode>("auto");
  let token=$state(false),ready=$state(false),opened=$state(false),busy=$state(false),discovering=$state(false);
  let discovery:Promise<[PromiseSettledResult<boolean>,PromiseSettledResult<Manager[]>]>|undefined;
  let managers=$state<Manager[]>([]),chosen=$state<string[]>([]);
  let query=$state(""),activeQuery=$state(""),page=$state(1),error=$state("");
  let results=$state<SearchOutcome<Result>[]>([]);
  let generation=0,disposed=false,discoveryGeneration=0;
  const requests=new Set<string>();
  const githubRequests=new Set<string>();
  let tracking=$state(false);
  const cache=new SearchCache<Result>();
  let nativePages=$state<Record<string,number>>({});
  const nativeSources=$derived(managers.filter(row=>row.platformSupported&&row.executableFound&&row.capabilities.includes("search")&&managerEnabled(getSettings().plugins.nativeManagers,row.id)));
  const available=$derived([...(searchEnabled(mode,token)?["github"]:[]),...nativeSources.map(row=>row.id)]);
  let previousAvailability:string|undefined;
  $effect(()=>{
    const current=JSON.stringify(available);
    if(previousAvailability!==undefined&&previousAvailability!==current){
      cancel();cache.clear();results=[];nativePages={};activeQuery="";page=1;
      chosen=chosen.filter(id=>available.includes(id));
    }
    previousAvailability=current;
  });
  function cancel(){
    generation++;if(!tracking)busy=false;
    for(const requestId of requests)void invoke("cancel_package_query",{requestId}).catch(()=>{});
    requests.clear();
    for(const requestId of githubRequests)void invoke("cancel_github_repository_search",{requestId}).catch(()=>{});
    githubRequests.clear();
  }
  onMount(()=>{
    return()=>{disposed=true;discoveryGeneration++;cancel();cache.clear();};
  });
  async function open(){
    if(disposed||discovering||busy)return;
    opened=true;ready=false;discovering=true;error="";token=false;managers=[];
    mode=searchMode(getSetting("plugins.repositorySearch.mode"));
    const request=++discoveryGeneration;
    if(!discovery){const pending=Promise.allSettled([invoke<boolean>("github_api_token_status"),invoke<Manager[]>("discover_package_managers")] as const);discovery=pending;void pending.then(()=>{if(discovery===pending)discovery=undefined;});}
    const [auth,native]=await discovery;
    if(disposed||!opened||request!==discoveryGeneration)return;
    const failures:string[]=[];
    if(auth.status==="fulfilled")token=auth.value;else failures.push("GitHub: "+t("repositorySearch.tokenStatusError"));
    if(native.status==="fulfilled")managers=native.value;else failures.push(t("nativeManagers.title")+": "+String(native.reason));
    error=failures.join("\n");discovering=false;ready=true;
    chosen=chosen.filter(id=>available.includes(id));
  }
  async function changeMode(value:string){
    cancel();
    try{await setSetting("plugins.repositorySearch.mode",searchMode(value));mode=searchMode(value);chosen=chosen.filter(id=>available.includes(id));results=[];}
    catch(cause){error=String(cause);}
  }
  async function nativeRequest(source:string,value:string):Promise<Result>{
    if(!managerEnabled(getSettings().plugins.nativeManagers,source))throw new Error(t("nativeManagers.disabled"));
    const cached=cache.get(source,value);if(cached)return cached;
    const requestId=crypto.randomUUID();requests.add(requestId);const requestGeneration=generation;
    try{
      const data=await invoke<NativeQueryResult>("query_package_manager",{manager:source,request:{kind:"search",query:value},requestId});
      const result:Result={kind:"native",...nativeSearchPage(data,source)};
      if(!disposed&&generation===requestGeneration&&managerEnabled(getSettings().plugins.nativeManagers,source)&&!result.partial)cache.put(source,value,result);
      return result;
    }finally{requests.delete(requestId);}
  }
  async function githubRequest(value:string,nextPage:number):Promise<Result>{
    if(!searchEnabled(mode,token))throw new Error(t("repositorySearch.tokenRequired"));
    const requestId=crypto.randomUUID();githubRequests.add(requestId);
    try{return {kind:"github",data:parseRepositorySearch(await invoke<ProviderPage>("search_github_repositories",{query:value,page:nextPage,allowAnonymous:mode==="anonymous",requestId}))};}
    finally{githubRequests.delete(requestId);}
  }
  async function search(){
    if(busy||!ready||!query.trim())return;
    const value=query.trim(),sources=chosen.filter(id=>available.includes(id));
    if(!sources.length)return;
    const request=++generation;busy=true;error="";results=[];nativePages={};activeQuery=value;page=1;
    const active=()=>!disposed&&generation===request;
    try{await searchSelected<Result>(sources,value,(source,q)=>source==="github"?githubRequest(q,1):nativeRequest(source,q),active,result=>{if(available.includes(result.source))results=[...results,result];});}
    catch(cause){if(active())error=String(cause);}
    finally{if(active())busy=false;}
  }
  async function githubPage(next:number){
    if(busy||next<1||next>50||!activeQuery||!available.includes("github"))return;
    const request=++generation;busy=true;error="";
    try{const value=await githubRequest(activeQuery,next);if(!disposed&&generation===request){results=results.map(row=>row.source==="github"?{source:"github",value}:row);page=next;}}
    catch(cause){if(!disposed&&generation===request)error=String(cause);}
    finally{if(!disposed&&generation===request)busy=false;}
  }
  function candidates(source:string,row:NativePackage):PackageIdentity[]{
    if(!managerEnabled(getSettings().plugins.nativeManagers,source))return [];
    if(row.scope){const id=identityFromRow(source,row);return id?[id]:[];}
    if(source==="scoop")return ["user","machine"].flatMap(scope=>{const id=identityFromRow(source,{...row,scope});return id&&nativeActionSupported(id,"install")?[id]:[];});
    if(source==="winget"||source==="msstore")return ["user","machine"].flatMap(scope=>{const id=identityFromRow(source,{...row,scope});return id?[id]:[];});
    return [];
  }
  function canResolve(source:string,row:NativePackage):boolean{
    return !!row.source&&nativeSources.some(manager=>manager.id===source&&manager.capabilities.includes("resolve"))&&candidates(source,row).length===0;
  }
  async function resolveRow(source:string,row:NativePackage){
    if(busy||!row.source||!canResolve(source,row))return;
    const requestId=crypto.randomUUID(),requestGeneration=++generation;
    busy=true;error="";requests.add(requestId);
    try{
      const data=await invoke<NativeQueryResult>("query_package_manager",{manager:source,request:{kind:"resolve",id:row.id,source:row.source},requestId});
      if(disposed||generation!==requestGeneration||!available.includes(source))return;
      const verified=resolvedNativeRows(data,source,row);
      if(verified.some(item=>candidates(source,item).length!==1))throw new Error(t("unifiedSearch.identityUnavailable"));
      const same=(item:NativePackage)=>item.id===row.id&&item.source===row.source&&item.scope===row.scope&&item.variant===row.variant;
      results=results.map(outcome=>{
        if(outcome.source!==source||outcome.error!==undefined||outcome.value.kind!=="native")return outcome;
        const rows=outcome.value.rows.flatMap(item=>same(item)?verified:[item]);
        const unique=new Map(rows.map(item=>[JSON.stringify([item.id,item.source,item.scope,item.variant,item.version,item.repository,item.channel]),item]));
        return {...outcome,value:{...outcome.value,rows:[...unique.values()]}};
      });
    }catch(cause){if(!disposed&&generation===requestGeneration)error=String(cause);}
    finally{requests.delete(requestId);if(!disposed&&generation===requestGeneration)busy=false;}
  }
  async function track(identity:PackageIdentity,row:NativePackage){
    if(!onTrack||busy||!managerEnabled(getSettings().plugins.nativeManagers,identity.manager))return;
    busy=true;tracking=true;error="";
    try{await onTrack([identity],identity.manager==="dnf"&&rpmRepositoryValid(row.repository)?{rpmRepository:row.repository}:undefined);}catch(cause){error=String(cause);}finally{tracking=false;busy=false;}
  }
  function close(){if(tracking)return;discoveryGeneration++;discovering=false;cancel();cache.clear();opened=false;ready=false;results=[];nativePages={};activeQuery="";error="";}
</script>
<section class="repository-search">
  <button type="button" class="link" disabled={tracking} aria-expanded={opened} onclick={()=>opened?close():void open()}>{t("unifiedSearch.title")}</button>
  {#if opened}
    <label>{t("repositorySearch.mode")}<select value={mode} disabled={!ready||busy} onchange={event=>changeMode(event.currentTarget.value)}>
      <option value="auto">{t("repositorySearch.tokenOnly")}</option><option value="anonymous">{t("repositorySearch.allowAnonymous")}</option><option value="disabled">{t("repositorySearch.disabled")}</option>
    </select></label>
    {#if discovering}<p role="status">{t("repositorySearch.discovering")}</p><button type="button" onclick={close}>{t("actions.cancel")}</button>{:else if ready&&error}<button type="button" disabled={busy} onclick={open}>{t("settingsPage.refresh")}</button>{/if}
    {#if ready}
      <p>{t("unifiedSearch.chooseSources")}</p>
      {#each available as source}<label class="choice"><input type="checkbox" value={source} bind:group={chosen} disabled={busy}/>{source==="github"?"GitHub":source}</label>{/each}
      {#if !available.length}<p>{t("unifiedSearch.noSources")}</p>{/if}
      <form class="search-fields" onsubmit={event=>{event.preventDefault();void search();}}><label class="query">{t("repositorySearch.query")}<input bind:value={query} maxlength="256" disabled={busy}/></label>
        <button type="submit" disabled={busy||!query.trim()||!chosen.some(id=>available.includes(id))}>{t("repositorySearch.search")}</button></form>
    {/if}
    {#if busy}<p role="status">{t("repositorySearch.loading")}</p>{#if !tracking}<button type="button" onclick={cancel}>{t("nativeManagers.cancelQuery")}</button>{/if}{/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#each results.filter(result=>available.includes(result.source)) as outcome (outcome.source)}
      <section class="search-group"><strong>{outcome.source==="github"?"GitHub":outcome.source}</strong>
      {#if outcome.error!==undefined}<p class="error" role="alert">{outcome.error}</p>
      {:else if outcome.value.kind==="github"}
        {@const data=outcome.value.data}
        {#if data.incomplete}<p>{t("repositorySearch.incomplete")}</p>{/if}
        {#if !data.items.length}<p>{t("repositorySearch.noResults")}</p>{/if}
        <ul>{#each data.items as item (item.url)}<li><button type="button" class="result" disabled={busy} onclick={()=>{onSelect(item.url);close();}}><strong>{item.name}</strong>{#if item.description}<span>{item.description}</span>{/if}</button></li>{/each}</ul>
        <div class="pager"><button type="button" disabled={busy||page<=1} onclick={()=>githubPage(page-1)}>{t("repositorySearch.previous")}</button><span>{t("repositorySearch.page",{page})}</span><button type="button" disabled={busy||!data.hasNext||page>=50} onclick={()=>githubPage(page+1)}>{t("repositorySearch.next")}</button></div>
        {#if data.cached}<p>{t("repositorySearch.cached",{date:new Date(data.fetchedAt*1000).toLocaleString()})}</p>{/if}
      {:else}
        {#if outcome.value.partial}<p>{t("nativeManagers.truncated")}</p>{/if}
        {#if !outcome.value.rows.length}<p>{t("repositorySearch.noResults")}</p>{/if}
        <ul>{#each outcome.value.rows.slice(((nativePages[outcome.source]??1)-1)*50,(nativePages[outcome.source]??1)*50) as row}<li class="result"><strong>{row.id}</strong><span>{[row.version,row.source,row.scope,row.variant,row.channel,row.repository].filter(Boolean).join(" · ")}</span>{#if outcome.source==="aur"&&row.source==="aur"}{#key row.id}<AurReview id={row.id} disabled={busy||!managerEnabled(getSettings().plugins.nativeManagers,"aur")}/>{/key}{/if}{#if onTrack}{#if canResolve(outcome.source,row)}<button type="button" disabled={busy} onclick={()=>resolveRow(outcome.source,row)}>{t("unifiedSearch.resolveIdentity")}</button>{/if}{#each candidates(outcome.source,row) as identity}<button type="button" disabled={busy} onclick={()=>track(identity,row)}>{t(nativeActionSupported(identity,"install")?"unifiedSearch.trackScope":"unifiedSearch.trackReadOnly",{scope:identity.scope})}</button>{/each}{/if}</li>{/each}</ul>
        {#if outcome.value.rows.length>50}<div class="pager"><button type="button" disabled={busy||(nativePages[outcome.source]??1)<=1} onclick={()=>nativePages={...nativePages,[outcome.source]:(nativePages[outcome.source]??1)-1}}>{t("repositorySearch.previous")}</button><span>{t("repositorySearch.page",{page:nativePages[outcome.source]??1})}</span><button type="button" disabled={busy||(nativePages[outcome.source]??1)*50>=outcome.value.rows.length} onclick={()=>nativePages={...nativePages,[outcome.source]:(nativePages[outcome.source]??1)+1}}>{t("repositorySearch.next")}</button></div>{/if}
      {/if}</section>
    {/each}
  {/if}
</section>
<style>
  .repository-search,.search-group{display:grid;gap:.65rem;margin:0 0 1rem}.repository-search label{display:grid;gap:.25rem}.repository-search .choice{display:flex;align-items:center;gap:.5rem}.search-fields,.pager{display:flex;gap:.5rem;align-items:end;flex-wrap:wrap}.query{flex:1 1 12rem}button,input,select{color:inherit;font:inherit;background:var(--surface-raised);border:1px solid var(--border);border-radius:.5rem;padding:.45rem .6rem}button,input,select{min-width:0;max-width:100%}button:focus-visible,input:focus-visible,select:focus-visible{outline:2px solid var(--accent);outline-offset:2px}button:not(:disabled){cursor:pointer}button:disabled{opacity:.5}.link{justify-self:start}ul{list-style:none;margin:0;padding:0;display:grid;gap:.4rem;max-height:300px;overflow:auto}.result{display:grid;gap:.3rem;text-align:left;width:100%;overflow-wrap:anywhere}.result span,p{font-size:.85rem;margin:0}.error{color:var(--mdc-theme-error,#b00020);overflow-wrap:anywhere}
</style>
