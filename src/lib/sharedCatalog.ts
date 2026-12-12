import {parseNotificationIntent,type NotificationIntent} from "./catalogNotifications.ts";
import {packageIdentity,packageIdentityKey,packageUrl,type PackageIdentity} from "./packageIdentity.ts";
import {sourceKey} from "./sourceIdentity.ts";
import type {TrackedSource} from "./catalog.ts";
import {privateRepositoryUrl,type PrivateProvider} from "./privateAccess.ts";

export const MAX_CATALOG_BYTES=512*1024;
export const MAX_SUBSCRIPTIONS=16;
export const MAX_PUBLIC_SNAPSHOT_BYTES=MAX_CATALOG_BYTES*MAX_SUBSCRIPTIONS;
type Obj=Record<string,unknown>;
export type Variant={id:string;platform:string;arch:string;provider:"github"|"gitlab"|"gitea"|"native"|"metadata";auth?:"public"|"private";url?:string;packageIdentity?:PackageIdentity;extension?:string;asset?:string;channel?:"stable"|"pre-release"};
export type CatalogApp={id:string;name:string;description:string;tags:string[];variants:Variant[]};
export type Collection={id:string;name:string;apps:string[];groups:string[]};
export type Catalog={format:"updainium-catalog";version:1;id:string;name:string;description:string;author:string;website?:string;icon?:string;apps:CatalogApp[];collections:Collection[]};
export type Location={kind:"public";url:string}|{kind:"github";repo:string;ref:string;path:string};
export type CatalogCredentialRef="global"|"dedicated";
export type Subscription={credentialRef?:CatalogCredentialRef;allowOffline?:boolean;notifyNew?:boolean;notifiedRevision?:string;notificationIntent?:NotificationIntent;location:Location;paused:boolean;intervalHours:number;catalog?:Catalog;catalogId?:string;credentialScope?:string;checkedAt?:number;attemptAt?:number;error?:string;changes?:{added:number;removed:number;changed:number}};
function object(v:unknown):Obj{if(!v||typeof v!=="object"||Array.isArray(v))throw Error("Invalid catalog object.");return v as Obj;}
function fields(v:Obj,allowed:string[]){if(Object.keys(v).some(k=>!allowed.includes(k)))throw Error("Unsupported catalog field.");}
function str(v:unknown,max:number,empty=false):string{if(typeof v!=="string"||(!empty&&!v.trim())||v.length>max||/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/.test(v))throw Error("Invalid catalog text.");return v;}
function id(v:unknown):string{const s=str(v,80);if(!/^[a-zA-Z0-9][a-zA-Z0-9._-]*$/.test(s)||["__proto__","constructor","prototype"].includes(s))throw Error("Invalid catalog ID.");return s;}
function array(v:unknown,max:number):unknown[]{if(!Array.isArray(v)||v.length>max)throw Error("Invalid catalog list.");return v;}
function unique<T>(values:T[]):T[]{if(new Set(values).size!==values.length)throw Error("Duplicate catalog identity.");return values;}
export function httpsUrl(v:unknown):string{const s=str(v,2048);if(/[\x00-\x20\x7f]/.test(s))throw Error("Invalid URL characters.");const u=new URL(s);if(u.protocol!=="https:"||u.username||u.password||u.port||u.search||u.hash||u.hostname.endsWith(".")||u.hostname.startsWith("[")||!u.hostname.includes(".")||!/[a-z]/i.test(u.hostname)||u.hostname==="localhost"||/\.(local|localhost|internal|test|invalid)$/.test(u.hostname))throw Error("Use a public HTTPS URL without credentials or query.");return u.href;}
function repoUrl(v:unknown,p:Variant["provider"]):string{const u=new URL(httpsUrl(v));const host=p==="github"?"github.com":p==="gitlab"?"gitlab.com":p==="gitea"?"codeberg.org":"";const parts=u.pathname.replace(/\/$/,"").split("/").slice(1);if(u.hostname!==host||parts.length<2||parts.length>(p==="gitlab"?12:2)||parts.some(s=>!s||s==="."||s===".."||!/^[a-zA-Z0-9_.-]+$/.test(s))||parts.includes("-"))throw Error("Unsupported public repository identity.");return u.origin+"/"+parts.join("/");}
export function catalogLocation(v:unknown):Location{const row=object(v);if(row.kind==="public"){fields(row,["kind","url"]);return {kind:"public",url:httpsUrl(row.url)};}if(row.kind==="github"){fields(row,["kind","repo","ref","path"]);const repo=str(row.repo,200),ref=str(row.ref,200),path=str(row.path,512);if(!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repo)||repo.split("/").some(s=>s==="."||s==="..")||! /^[A-Za-z0-9._/-]+$/.test(ref)||! /^[A-Za-z0-9._/-]+\.json$/i.test(path)||[ref,path].some(s=>s.split("/").some(p=>!p||p==="."||p==="..")))throw Error("Invalid GitHub repository, ref or JSON path.");return {kind:"github",repo:repo.toLowerCase(),ref,path};}throw Error("Unsupported catalog location.");}
export function parsePrivateCatalogReference(text:string):Location{
  if(new TextEncoder().encode(text).length>4096)throw Error("Private catalog reference exceeds its limit.");
  const location=catalogLocation(JSON.parse(text));
  if(location.kind!=="github")throw Error("Expected a private GitHub catalog reference.");
  return location;
}
export function locationKey(location:Location):string{return JSON.stringify(catalogLocation(location));}
function variant(v:unknown):Variant{const r=object(v);fields(r,["id","platform","arch","provider","url","packageIdentity","extension","asset","channel","auth"]);const provider=r.provider as Variant["provider"];if(!["github","gitlab","gitea","native","metadata"].includes(provider))throw Error("Unknown catalog provider.");const result:Variant={id:id(r.id),platform:id(r.platform).toLowerCase(),arch:id(r.arch).toLowerCase(),provider};if(r.auth!==undefined){if((r.auth!=="public"&&r.auth!=="private")||provider==="native"||provider==="metadata")throw Error("Invalid variant authentication mode.");result.auth=r.auth;}if(provider==="native"){const identity=packageIdentity(r.packageIdentity);if(!identity||r.url!==undefined||r.extension!==undefined||r.asset!==undefined||r.channel!==undefined)throw Error("Invalid native catalog package.");result.packageIdentity=identity;}else{if(r.packageIdentity!==undefined)throw Error("Unexpected native identity.");if(result.auth==="private"){const safe=httpsUrl(r.url);const parsed=privateRepositoryUrl(safe,provider);if(!parsed)throw Error("Invalid private release repository.");result.url=parsed.href.replace(/\/$/,"");}else{result.url=provider==="metadata"?httpsUrl(r.url):repoUrl(r.url,provider);}if(r.extension!==undefined){const ext=str(r.extension,24);if(!/^[A-Za-z0-9.]+$/.test(ext))throw Error("Invalid asset extension.");result.extension=ext;}if(r.asset!==undefined){const asset=str(r.asset,255);if(/[\\/:\x00-\x1f]/.test(asset)||asset==="."||asset==="..")throw Error("Invalid asset name.");result.asset=asset;}if(r.channel!==undefined){if(r.channel!=="stable"&&r.channel!=="pre-release")throw Error("Invalid release channel.");result.channel=r.channel;}}return result;}
export function parseCatalog(text:string):Catalog{if(new TextEncoder().encode(text).length>MAX_CATALOG_BYTES)throw Error("Catalog exceeds 512 KiB.");const r=object(JSON.parse(text));fields(r,["format","version","id","name","description","author","website","icon","apps","collections"]);if(r.format!=="updainium-catalog"||r.version!==1)throw Error("Unsupported catalog format.");let count=0;const apps=array(r.apps,500).map(v=>{const a=object(v);fields(a,["id","name","description","tags","variants"]);const variants=array(a.variants,12).map(variant);count+=variants.length;if(!variants.length||count>1000)throw Error("Invalid variant count.");unique(variants.map(v=>v.id));return {id:id(a.id),name:str(a.name,120),description:str(a.description??"",1000,true),tags:unique(array(a.tags??[],16).map(s=>str(s,60))),variants};});const ids=new Set(unique(apps.map(a=>a.id)));const collections=array(r.collections,100).map(v=>{const c=object(v);fields(c,["id","name","apps","groups"]);return {id:id(c.id),name:str(c.name,120),apps:unique(array(c.apps??[],500).map(id)),groups:unique(array(c.groups??[],100).map(id))};});const groups=new Map(collections.map(c=>[c.id,c]));unique(collections.map(c=>c.id));for(const c of collections){if(c.apps.some(a=>!ids.has(a))||c.groups.some(g=>!groups.has(g)))throw Error("Unknown collection reference.");}const heights=new Map<string,number>(),visiting=new Set<string>();function visit(key:string):number{if(visiting.has(key))throw Error("Cyclic collection.");const known=heights.get(key);if(known!==undefined)return known;if(visiting.size>=8)throw Error("Too deeply nested collection.");visiting.add(key);const height=1+Math.max(0,...groups.get(key)!.groups.map(visit));visiting.delete(key);if(height>8)throw Error("Too deeply nested collection.");heights.set(key,height);return height;}for(const c of collections)visit(c.id);return {format:"updainium-catalog",version:1,id:id(r.id),name:str(r.name,120),description:str(r.description??"",2000,true),author:str(r.author,120),...(r.website!==undefined?{website:httpsUrl(r.website)}:{}),...(r.icon!==undefined?{icon:httpsUrl(r.icon)}:{}),apps,collections};}
export function collectionApps(c:Catalog,key:string):Set<string>{if(!key)return new Set(c.apps.map(a=>a.id));const found=new Set<string>(),seen=new Set<string>(),groups=new Map(c.collections.map(g=>[g.id,g]));function walk(k:string){if(seen.has(k))return;seen.add(k);const g=groups.get(k);if(!g)throw Error("Unknown collection.");g.apps.forEach(a=>found.add(a));g.groups.forEach(walk);}walk(key);return found;}
export function variantAuthentication(v:Variant,privateFeed:boolean):"public"|"private"|"none"{
  if(v.provider==="native"||v.provider==="metadata")return "none";
  return v.auth??(privateFeed?"private":"public");
}
export function variantKey(v:Variant):string{return v.packageIdentity?packageIdentityKey(v.packageIdentity):sourceKey(v.url!);}
const platformManagers:Record<string,string[]>={windows:["winget","scoop","chocolatey"],macos:["homebrew","macports"],linux:["flatpak","snap","apt","dnf","pacman","aur"]};
export function compatible(v:Variant,os:string,arch:string,enabled:readonly string[]):boolean{return ["windows","macos","linux"].includes(os)&&v.provider!=="metadata"&&(v.platform===os||v.platform==="any")&&(v.arch===arch||v.arch==="any")&&(!v.packageIdentity||(enabled.includes(v.packageIdentity.manager)&&(platformManagers[os]??[]).includes(v.packageIdentity.manager)));}
export function variantsFor(c:Catalog,group:string){const ids=collectionApps(c,group);return c.apps.filter(a=>ids.has(a.id)).flatMap(app=>app.variants.map(variant=>({app,variant,key:app.id+"/"+variant.id})));}
export function selectedSources(c:Catalog,keys:ReadonlySet<string>,os:string,arch:string,enabled:readonly string[],nextId:()=>string,privateFeed=false):TrackedSource[]{const rows=variantsFor(c,"").filter(row=>keys.has(row.key));if(rows.length!==keys.size||rows.length>100)throw Error("Review at most 100 current entries.");const seen=new Set<string>(),logical=new Set<string>();return rows.flatMap(({app,variant:v}):TrackedSource[]=>{if(logical.has(app.id))throw Error("Choose one variant per logical application.");logical.add(app.id);if(!compatible(v,os,arch,enabled))throw Error("Selected package is unavailable on this device.");const key=variantKey(v);if(seen.has(key))return [];seen.add(key);const base={...(privateFeed?{privateCatalogOrigin:true as const}:{}),id:nextId(),repo:v.packageIdentity?v.packageIdentity.manager+"/"+v.packageIdentity.id:new URL(v.url!).hostname+new URL(v.url!).pathname,url:v.packageIdentity?packageUrl(v.packageIdentity):v.url!,version:"",assetName:"",assetUrl:"",checkedAt:"",error:""};if(v.packageIdentity)return [{...base,packageIdentity:v.packageIdentity}];const auth=variantAuthentication(v,privateFeed);return [{...base,...(auth==="private"?{privateProvider:v.provider as PrivateProvider}:{}),assetExtension:v.extension,assetPattern:v.asset,assetPatternMode:v.asset?"exact" as const:undefined,updateChannel:v.channel,assetArchitecture:["x86_64","aarch64","x86","arm"].includes(v.arch)?v.arch as TrackedSource["assetArchitecture"]:undefined}];});}
export function diffCatalog(old:Catalog,next:Catalog){
  if(old.id!==next.id)throw Error("Publisher changed catalog identity; review a new subscription.");
  const snapshot=(c:Catalog)=>{
    const memberships=new Map<string,string[]>();
    for(const group of c.collections){
      for(const appId of collectionApps(c,group.id)){
        const ids=memberships.get(appId)??[];
        ids.push(group.id);memberships.set(appId,ids);
      }
    }
    return new Map(variantsFor(c,"").map(r=>[r.key,JSON.stringify({variant:r.variant,name:r.app.name,description:r.app.description,tags:r.app.tags,collections:(memberships.get(r.app.id)??[]).sort()})]));
  };
  const a=snapshot(old),b=snapshot(next);
  return {added:[...b.keys()].filter(k=>!a.has(k)),removed:[...a.keys()].filter(k=>!b.has(k)),changed:[...b.keys()].filter(k=>a.has(k)&&a.get(k)!==b.get(k)),metadata:JSON.stringify(old)!==JSON.stringify(next)};
}
function parseChanges(value:unknown):Subscription["changes"]{
  if(!value||typeof value!=="object")return;
  const r=value as Obj;
  if(["added","removed","changed"].every(k=>typeof r[k]==="number"&&Number.isInteger(r[k])&&(r[k] as number)>=0&&(r[k] as number)<=1000))return {added:r.added as number,removed:r.removed as number,changed:r.changed as number};
}
export function nextRefresh(row:Subscription,now=Date.now()):number{
  if(row.paused||row.location.kind==="github"&&!row.credentialScope)return Infinity;
  const last=Math.max(row.checkedAt??0,row.attemptAt??0);
  return last?last+row.intervalHours*3600000:now;
}
export function localSubscriptions(input:unknown):Subscription[]{if(!Array.isArray(input))return [];const result:Subscription[]=[];let budget=0;for(const value of input.slice(0,MAX_SUBSCRIPTIONS)){try{const r=object(value),location=catalogLocation(r.location);if(result.some(s=>locationKey(s.location)===locationKey(location)))continue;let catalog:Catalog|undefined;if(location.kind==="public"&&r.catalog){const text=JSON.stringify(r.catalog);const bytes=new TextEncoder().encode(text).length;if(bytes<=MAX_CATALOG_BYTES&&budget+bytes<=MAX_PUBLIC_SNAPSHOT_BYTES){catalog=parseCatalog(text);budget+=bytes;}}const credentialScope=location.kind==="github"&&typeof r.credentialScope==="string"&&/^[a-f0-9]{64}$/.test(r.credentialScope)?r.credentialScope:undefined;const credentialRef=location.kind==="github"&&r.credentialRef==="dedicated"?"dedicated" as const:undefined;const validReference=r.credentialRef===undefined||r.credentialRef==="global"||r.credentialRef==="dedicated";const catalogId=typeof r.catalogId==="string"?id(r.catalogId):catalog?.id;result.push({location,notifyNew:r.notifyNew===true?true:undefined,notifiedRevision:typeof r.notifiedRevision==="string"&&/^[a-f0-9]{64}$/.test(r.notifiedRevision)?r.notifiedRevision:undefined,notificationIntent:r.notifyNew===true&&(location.kind==="public"||!!credentialScope&&validReference)?parseNotificationIntent(r.notificationIntent):undefined,credentialRef,allowOffline:location.kind==="github"&&r.allowOffline===true?true:undefined,credentialScope:validReference?credentialScope:undefined,catalogId,paused:r.paused!==false||location.kind==="github"&&(!credentialScope||!validReference),intervalHours:typeof r.intervalHours==="number"&&Number.isInteger(r.intervalHours)&&r.intervalHours>=1&&r.intervalHours<=720?r.intervalHours:24,catalog,checkedAt:typeof r.checkedAt==="number"&&Number.isSafeInteger(r.checkedAt)?r.checkedAt:undefined,attemptAt:typeof r.attemptAt==="number"&&Number.isSafeInteger(r.attemptAt)?r.attemptAt:undefined,changes:parseChanges(r.changes),error:typeof r.error==="string"?r.error.slice(0,300):undefined});}catch{/* Corrupt subscription records cannot grant access or start refresh. */}}return result;}
export function publicSubscriptions(input:unknown):Subscription[]{return localSubscriptions(input).filter(row=>row.location.kind==="public");}
export function portableSubscriptions(input:unknown){return publicSubscriptions(input).map(({location,intervalHours,catalogId})=>({location,intervalHours,paused:true,...(catalogId?{catalogId}:{})}));}

export function publicExport(sources:readonly TrackedSource[],name:string,makeId:()=>string):Catalog{
  const apps:CatalogApp[]=[];
  for(const source of sources){
    if(source.privateProvider||source.privateCatalogOrigin||source.trackingOnly||source.updateAuthority&&source.updateAuthority!=="updainium"&&!(source.packageIdentity&&source.updateAuthority==="manager"))continue;
    let v:Variant;
    if(source.packageIdentity){
      const identity=packageIdentity(source.packageIdentity);
      if(!identity)continue;
      const os=Object.entries(platformManagers).find(([,ids])=>ids.includes(identity.manager))?.[0];
      if(!os)continue;
      v={id:"native",platform:os,arch:"any",provider:"native",packageIdentity:identity};
    }else{
      let url:URL;try{url=new URL(source.url);}catch{continue;}
      const provider=url.hostname==="github.com"?"github":url.hostname==="gitlab.com"?"gitlab":url.hostname==="codeberg.org"?"gitea":null;
      if(!provider)continue;
      try{v={id:"release",platform:"any",arch:"any",provider,url:repoUrl(source.url,provider)};}catch{continue;}
      // Do not export machine-specific installation format, asset path,
      // private credential references, or saved execution preferences.
    }
    apps.push({id:makeId(),name:source.repo.slice(0,120),description:"",tags:[],variants:[v]});
    if(apps.length>500)throw Error("Export at most 500 eligible apps per catalog.");
  }
  return parseCatalog(JSON.stringify({format:"updainium-catalog",version:1,id:makeId(),name,author:"Local collection",description:"",apps,collections:[{id:"apps",name,apps:apps.map(a=>a.id),groups:[]}]}));
}
export function mergeCatalogSelection(current:readonly TrackedSource[],incoming:readonly TrackedSource[]):{sources:TrackedSource[];added:number;skipped:number}{
  const keys=new Set<string>(),ids=new Set(current.map(s=>s.id));
  for(const row of current){try{keys.add(row.packageIdentity?packageIdentityKey(row.packageIdentity):sourceKey(row.url));}catch{/* Existing legacy invalid identity is not a match. */}}
  const added:TrackedSource[]=[];
  for(const source of incoming){
    const key=source.packageIdentity?packageIdentityKey(source.packageIdentity):sourceKey(source.url);
    if(keys.has(key))continue;
    if(ids.has(source.id))throw Error("Duplicate local source ID.");
    ids.add(source.id);keys.add(key);added.push(source);
  }
  if(current.length+added.length>1000)throw Error("The catalog limit of 1000 applications has been reached.");
  return {sources:[...current,...added],added:added.length,skipped:incoming.length-added.length};
}
