import {normalizeOrganization,normalizeLabels} from "./libraryOrganization.ts";
import {appUpdatePreference} from "./updateSchedule.ts";

function record(value:unknown):value is Record<string,unknown>{return Boolean(value && typeof value==="object"&&!Array.isArray(value));}
function plain(value:unknown,max=256):value is string {
  return typeof value==="string"&&value.length<=max&&!/[\u0000-\u001f\u007f]/.test(value)&&!/(?:gh[pousr]_|github_pat_|Bearer\s|(?:token|secret|password)\s*[:=])/i.test(value);
}
export type AppearanceBackup={locale?:string;activeTheme?:string|null;themes?:Record<string,string>;customCss?:string;keymap?:Record<string,string>};
export function validThemeName(value:unknown):value is string{return typeof value==="string"&&/^[a-z0-9][a-z0-9._ -]{0,80}\.css$/i.test(value)&&!value.includes("..")&&!/^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i.test(value)&&!/[. ]\.css$/i.test(value);}
// Conservative offline subset: no CSS escapes, imports, external URLs, or legacy executable syntax.
// Reject rather than rewrite unsupported CSS; a user can install the original locally.
export function safeBackupCss(value:unknown):value is string {
  if(typeof value!=="string"||new TextEncoder().encode(value).length>256*1024)return false;
  const content=value;
  return !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f\\@]/.test(content)&&!/(?:url|src|image|image-set|cross-fade|expression|paint|element)\s*\(|(?:-moz-binding|behavior)\s*:|https?:|file:|data:|(?:gh[pousr]_|github_pat_|Bearer\s|(?:token|secret|password)\s*[:=])/i.test(content);
}
export function normalizeAppearance(value:unknown):AppearanceBackup|undefined{
  if(value===undefined)return undefined;
  if(!record(value))throw new Error("Invalid backup appearance.");
  const output:AppearanceBackup={};
  if(value.locale!==undefined){if(typeof value.locale!=="string"||!/^[a-z]{2,3}(?:[-_][a-z0-9]{2,8}){0,2}$/i.test(value.locale))throw new Error("Invalid backup locale.");output.locale=value.locale;}
  if(value.activeTheme!==undefined){if(value.activeTheme!==null&&!validThemeName(value.activeTheme))throw new Error("Invalid active theme.");output.activeTheme=value.activeTheme;}
  if(value.themes!==undefined){
    if(!record(value.themes)||Object.keys(value.themes).length>32)throw new Error("Invalid backup themes.");
    const entries=Object.entries(value.themes);
    if(entries.some(([name,css])=>!validThemeName(name)||!safeBackupCss(css))||new Set(entries.map(([name])=>name.toLowerCase())).size!==entries.length)throw new Error("Invalid or unsafe theme CSS.");
    output.themes=Object.fromEntries(entries) as Record<string,string>;
  }
  if(value.customCss!==undefined){if(!safeBackupCss(value.customCss))throw new Error("Invalid or unsafe custom CSS.");output.customCss=value.customCss;}
  if(value.keymap!==undefined){
    if(!record(value.keymap)||Object.keys(value.keymap).length>256)throw new Error("Invalid backup keybindings.");
    const entries=Object.entries(value.keymap);
    if(entries.some(([key,binding])=>!/^[a-z0-9][a-z0-9._-]{0,127}$/i.test(key)||["constructor","prototype","__proto__"].includes(key)||typeof binding!=="string"||!/^(?:(?:mod|meta|cmd|command|ctrl|alt|shift)\+){0,5}[a-z0-9_.-]{1,32}$/i.test(binding)))throw new Error("Invalid backup keybinding.");
    output.keymap=Object.fromEntries(entries) as Record<string,string>;
  }
  return output;
}
export function portablePluginPreferences(raw:unknown,ids:string[]):Record<string,unknown>{
  if(!record(raw))return {};
  const out:Record<string,unknown>={};
  for(const key of ["favorites","pinned"]){const list=raw[key];if(Array.isArray(list))out[key]=[...new Set(list.filter((id):id is string=>typeof id==="string"&&ids.includes(id)))];}
  if(raw.libraryOrganization!==undefined)out.libraryOrganization=normalizeOrganization(raw.libraryOrganization,ids);
  if(record(raw.sort)&&["name","author","lastUpdated","updateStatus","pinned","favorites","provider"].includes(String(raw.sort.sortBy))&&["asc","desc"].includes(String(raw.sort.sortDirection)))out.sort={sortBy:raw.sort.sortBy,sortDirection:raw.sort.sortDirection};
  if(typeof raw.applicationView==="string"&&["all","ignored"].includes(raw.applicationView))out.applicationView=raw.applicationView;
  if(record(raw.libraryFilters)){
    const filters=raw.libraryFilters;
    out.libraryFilters=Object.fromEntries(Object.entries(filters).filter(([k,v])=>["name","author","appId","source","category","tag"].includes(k)?plain(v):["updated","notInstalled","intel","discontinued","failures","favorites","recent"].includes(k)&&typeof v==="boolean"));
  }
  if(record(raw.releaseNotes)){
    const n=raw.releaseNotes;out.releaseNotes={...(typeof n.language==="string"&&/^[a-z-]{2,12}$/i.test(n.language)?{language:n.language}:{}),enabled:false};
  }
  // The interval is a portable preference, not permission to start network jobs.
  // Restores explicitly keep local automation switches disabled.
  if(record(raw.updateChecks)){
    const c=raw.updateChecks;
    const apps=record(c.apps)?Object.fromEntries(ids.filter(id=>Object.hasOwn(c.apps as object,id)).map(id=>[id,{...appUpdatePreference((c.apps as Record<string,unknown>)[id]),interval:"disabled",notify:false,prefetch:false}])):{};
    out.updateChecks={interval:"disabled",notifications:false,prefetch:false,apps};
  }
  return out;
}

/** Map imported per-app preferences to the actual catalog identity, not to an arbitrary colliding ID. */
export function remapBackupPreferences(raw:Record<string,unknown>,mapping:ReadonlyMap<string,string>):Record<string,unknown>{
  const output={...raw};
  for(const field of ["favorites","pinned"]){
    const value=raw[field];if(Array.isArray(value))output[field]=[...new Set(value.flatMap(id=>typeof id==="string"&&mapping.has(id)?[mapping.get(id)!]:[]))];
  }
  const remap=(value:unknown)=>record(value)?Object.fromEntries(Object.entries(value).flatMap(([id,entry])=>mapping.has(id)?[[mapping.get(id)!,entry]]:[])):{};
  if(record(raw.libraryOrganization))output.libraryOrganization={...raw.libraryOrganization,assignments:remap(raw.libraryOrganization.assignments),tags:remap(raw.libraryOrganization.tags)};
  if(record(raw.updateChecks))output.updateChecks={...raw.updateChecks,apps:remap(raw.updateChecks.apps)};
  return output;
}

/** Merge only imported app preferences; retain unrelated local entries and local-only settings. */
export function combineRestoredPreferences(current:Record<string,unknown>,incoming:Record<string,unknown>|undefined,ids:string[],importedIds:ReadonlySet<string>,mode:"merge"|"replace"):Record<string,unknown>{
  const output={...current,...incoming};
  const allowed=new Set(ids);
  for(const field of ["favorites","pinned"]){
    const previous=Array.isArray(current[field])?current[field] as unknown[]:[];
    const next=incoming?.[field];
    if(Array.isArray(next))output[field]=[...new Set([...(mode==="merge"?previous.filter(id=>typeof id==="string"&&!importedIds.has(id)):[]),...next].filter(id=>typeof id==="string"&&allowed.has(id)))];
    else if(Array.isArray(current[field]))output[field]=previous.filter(id=>typeof id==="string"&&allowed.has(id));
  }
  if(incoming?.libraryOrganization!==undefined&&mode==="merge"){
    const old=normalizeOrganization(current.libraryOrganization,ids),added=normalizeOrganization(incoming.libraryOrganization,ids);
    const categories=normalizeLabels([...old.categories,...added.categories],100);
    const assignments=Object.fromEntries(ids.map(id=>[id,importedIds.has(id)?(added.assignments[id]??[]).flatMap(name=>categories.filter(category=>category.toLowerCase()===name.toLowerCase())):old.assignments[id]??[]]));
    const tags=Object.fromEntries(ids.map(id=>[id,importedIds.has(id)?added.tags[id]??[]:old.tags[id]??[]]));
    output.libraryOrganization=normalizeOrganization({categories,assignments,tags},ids);
  }else if(output.libraryOrganization!==undefined)output.libraryOrganization=normalizeOrganization(output.libraryOrganization,ids);
  if(record(output.updateChecks)){
    const old=record(current.updateChecks)?current.updateChecks:{};
    const oldApps=record(old.apps)?old.apps:{};
    const added=record(incoming?.updateChecks)?incoming.updateChecks:undefined;
    const addedApps=record(added?.apps)?added.apps:{};
    const apps=added?{...(mode==="merge"?Object.fromEntries(Object.entries(oldApps).filter(([id])=>!importedIds.has(id))):{}),...addedApps}:oldApps;
    output.updateChecks={...output.updateChecks,apps:Object.fromEntries(Object.entries(apps).filter(([id])=>allowed.has(id)))};
  }
  return output;
}
