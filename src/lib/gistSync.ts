import { parseBackup, sourceKey, type Backup } from "./backup.ts";
import { canonicalPackageIdentity } from "./packageIdentity.ts";
export * from "./gistSyncConfig.ts";
export * from "./gistSyncCycle.ts";

function sorted(value:unknown):unknown{
  if(Array.isArray(value))return value.map(sorted);
  if(value&&typeof value==="object")return Object.fromEntries(Object.entries(value).sort(([a],[b])=>a<b?-1:a>b?1:0).map(([key,v])=>[key,sorted(v)]));
  return value;
}
export function canonicalBackup(backup:Backup):string{
  const ids=new Map(backup.sources.map(source=>[source.id,sourceKey(source.url)]));
  const remapList=(value:unknown)=>Array.isArray(value)?[...new Set(value.flatMap(id=>typeof id==="string"&&ids.has(id)?[ids.get(id)!]:[]))].sort():value;
  const remapRecord=(value:unknown)=>value&&typeof value==="object"&&!Array.isArray(value)?Object.fromEntries(Object.entries(value).flatMap(([id,entry])=>ids.has(id)?[[ids.get(id)!,entry]]:[])):value;
  const plugins={...backup.settings.plugins};
  for(const key of ["favorites","pinned"])if(Object.hasOwn(plugins,key))plugins[key]=remapList(plugins[key]);
  if(plugins.libraryOrganization&&typeof plugins.libraryOrganization==="object"){
    const org=plugins.libraryOrganization as Record<string,unknown>;
    plugins.libraryOrganization={...org,assignments:remapRecord(org.assignments),tags:remapRecord(org.tags)};
  }
  if(plugins.updateChecks&&typeof plugins.updateChecks==="object"){
    const checks=plugins.updateChecks as Record<string,unknown>;
    plugins.updateChecks={...checks,...(Object.hasOwn(checks,"apps")?{apps:remapRecord(checks.apps)}:{})};
  }
  const sources=backup.sources.map(({id,...source})=>{
    const url=ids.get(id)!;
    const native=source.packageIdentity?canonicalPackageIdentity(source.packageIdentity):undefined;
    const parsed=new URL(url);
    const githubRepo=parsed.hostname==="github.com"?parsed.pathname.slice(1):undefined;
    // Keep custom display labels meaningful; only normalize the derived repository name.
    const repo=native?native.manager+"/"+native.id:
      githubRepo&&source.repo.replace(/\/$/,"").toLowerCase()===githubRepo?githubRepo:source.repo;
    return {...source,url,repo,...(native?{packageIdentity:native}:{})};
  }).sort((a,b)=>a.url<b.url?-1:a.url>b.url?1:0);
  return JSON.stringify(sorted({settings:{...backup.settings,plugins},sources}));
}
export async function backupHash(text:string):Promise<string>{
  const data=new TextEncoder().encode(canonicalBackup(parseBackup(text)));
  const digest=await crypto.subtle.digest("SHA-256",data);
  return [...new Uint8Array(digest)].map(byte=>byte.toString(16).padStart(2,"0")).join("");
}
