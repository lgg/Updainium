export const locales=Object.freeze(["en","ar","arz","bn","de","es","fr","hi","id","ja","pcm","pt","ru","ur","zh-CN"]);
export function resolveLocale(explicit,stored){const value=explicit??stored??"en";return locales.includes(value)?value:"en";}
export function localLink(href,locale){const url=new URL(href);url.searchParams.set("lang",resolveLocale(locale,null));return url.href;}
export function suggestPlatform(agent,touches=0){const ua=agent.toLowerCase();const mobile=/android|iphone|ipad|ipod/.test(ua)||(/macintosh/.test(ua)&&touches>1);return {os:mobile?"other":/windows/.test(ua)?"windows":/mac/.test(ua)?"macos":/linux/.test(ua)?"linux":"other",arch:/arm64|aarch64/.test(ua)?"arm64":/win64|x86_64/.test(ua)?"x64":"unknown"};}
export function selectPackage(r,os,arch){
 if(os!=="windows"||arch!=="x64"||!r||r.draft!==false||r.prerelease!==false||!/^v\d+\.\d+\.\d+$/.test(r.tag_name)||!Array.isArray(r.assets))return null;
 const prefix="https://github.com/lgg/Updainium/releases/download/"+r.tag_name+"/";
 const find=name=>{const candidates=r.assets.filter(a=>a?.name===name);if(candidates.length!==1)return null;const a=candidates[0];return a.browser_download_url===prefix+encodeURIComponent(name)&&typeof a.digest==="string"&&/^sha256:[a-f0-9]{64}$/i.test(a.digest)?a:null;};
 const asset=find("Updainium_"+r.tag_name.slice(1)+"_x64_portable.zip"),checksum=find("SHA256SUMS");return asset&&checksum?{asset,checksum}:null;
}
