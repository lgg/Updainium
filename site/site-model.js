// Locale IDs match the desktop application. Content availability is independent of selection.
export const localeMetadata=Object.freeze([
 ["en","English","ltr"],["ru","Русский","ltr"],["de","Deutsch","ltr"],["es","Español","ltr"],["fr","Français","ltr"],["pt","Português","ltr"],["ja","日本語","ltr"],["zh-CN","简体中文","ltr"],["ar","العربية","rtl"],["arz","العربية المصرية","rtl"],["bn","বাংলা","ltr"],["hi","हिन्दी","ltr"],["id","Indonesia","ltr"],["pcm","Naijá","ltr"],["ur","اردو","rtl"]
].map(([id,label,dir])=>Object.freeze({id,label,dir})));
export const locales=Object.freeze(localeMetadata.map(row=>row.id));
export const siteRoutes=Object.freeze([
 {id:"home",path:""},{id:"guide",path:"guide/"},{id:"developers",path:"developers/"},{id:"catalogs",path:"catalogs/"}
].map(Object.freeze));
const uiStrings=Object.freeze({en:Object.freeze({
 home:"Home",guide:"User guide",developers:"Developer docs",catalogs:"Catalogs",releases:"Releases",theme:"Theme",system:"System",light:"Light",dark:"Dark",language:"Language",mainNav:"Main",footer:"Updainium fork · English documentation",repository:"Repository",issues:"Issues",changelog:"Changelog & Releases",
 missingTranslation:"English content is shown. Full {value} translation is not yet available (#19).",
 emptySearch:"Enter a search term.",noSearchResults:"No matching sections.",searchFailed:"Search is unavailable. Use the navigation links.",
 checkingRelease:"Checking the latest public release…",noPackage:"No verified package for this selection. See Releases for availability; macOS/Linux builds are deferred.",releaseFailed:"Could not verify the current release. Open GitHub Releases directly.",stablePackage:"Stable {value} · Windows x64 Portable",download:"Download {value}"
})});
export function uiText(locale,key,values={}){
 const template=uiStrings[locale]?.[key]??uiStrings.en[key];
 if(typeof template!=="string")throw Error("Unknown site UI key: "+key);
 return template.replace(/\{([a-zA-Z]+)\}/g,(_,name)=>String(values[name]??""));
}

export function resolveLocale(explicit,stored){const value=explicit??stored??"en";return locales.includes(value)?value:"en";}
export function localLink(href,locale){const url=new URL(href);url.searchParams.set("lang",resolveLocale(locale,null));return url.href;}
export function suggestPlatform(agent,touches=0){const ua=agent.toLowerCase();const mobile=/android|iphone|ipad|ipod/.test(ua)||(/macintosh/.test(ua)&&touches>1);return {os:mobile?"other":/windows/.test(ua)?"windows":/mac/.test(ua)?"macos":/linux/.test(ua)?"linux":"other",arch:/arm64|aarch64/.test(ua)?"arm64":/win64|x86_64/.test(ua)?"x64":"unknown"};}
export function selectPackage(r,os,arch){
 if(os!=="windows"||arch!=="x64"||!r||r.draft!==false||r.prerelease!==false||!/^v\d+\.\d+\.\d+$/.test(r.tag_name)||!Array.isArray(r.assets))return null;
 const prefix="https://github.com/lgg/Updainium/releases/download/"+r.tag_name+"/";
 const find=name=>{const candidates=r.assets.filter(a=>a?.name===name);if(candidates.length!==1)return null;const a=candidates[0];return a.browser_download_url===prefix+encodeURIComponent(name)&&typeof a.digest==="string"&&/^sha256:[a-f0-9]{64}$/i.test(a.digest)?a:null;};
 const canonical="Updainium_x64_portable.zip",legacy="Updainium_"+r.tag_name.slice(1)+"_x64_portable.zip";
 const has=name=>r.assets.some(a=>a?.name===name);
 const asset=find(has(canonical)?canonical:legacy),checksum=find("SHA256SUMS");
 if(has(canonical)&&has(legacy)){
  const old=find(legacy);
  if(!old||!asset||old.digest.toLowerCase()!==asset.digest.toLowerCase())return null;
 }
 return asset&&checksum?{asset,checksum}:null;
}

/** The generated search manifest may only point to known documentation routes
 * and stable in-page anchors. Treat cached/modified JSON as untrusted. */
export function parseSearchRows(value){
 if(!Array.isArray(value)||value.length>512)throw Error("Invalid documentation search index.");
 const paths=new Set(),routes=new Set(siteRoutes.map(row=>row.path));
 return value.map(row=>{
  if(!row||typeof row!=="object"||Array.isArray(row)||typeof row.path!=="string"||
     typeof row.title!=="string"||!row.title.trim()||row.title.length>256||
     typeof row.text!=="string"||row.text.length>16384)throw Error("Invalid documentation search row.");
  const match=/^([^#]*)#([a-z][a-z0-9-]{0,127})$/.exec(row.path);
  if(!match||match[0]!==row.path||!routes.has(match[1])||paths.has(row.path))throw Error("Invalid or duplicate documentation search destination.");
  paths.add(row.path);
  return {title:row.title,path:row.path,text:row.text};
 });
}
export function searchRows(rows,query){
 const q=String(query).trim().toLowerCase();
 if(!q||q.length>256)return [];
 return rows.filter(row=>(row.title+" "+row.text).toLowerCase().includes(q)).slice(0,20);
}
