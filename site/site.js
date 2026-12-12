import {resolveLocale,localLink,suggestPlatform,selectPackage,uiText,parseSearchRows,searchRows} from "./site-model.js";
const root=document.documentElement,base=document.body.dataset.base,theme=document.querySelector("#theme"),lang=document.querySelector("#language");
const read=k=>{try{return localStorage.getItem(k);}catch{return null;}};
const save=(k,v)=>{try{localStorage.setItem(k,v);}catch{}};
const media=matchMedia("(prefers-color-scheme: dark)");
let themeMode=read("updainium-site-theme")||"system";
function applyTheme(v){themeMode=["dark","light"].includes(v)?v:"system";if(themeMode==="system")delete root.dataset.theme;else root.dataset.theme=themeMode;if(theme)theme.value=themeMode;const dark=themeMode==="dark"||(themeMode==="system"&&media.matches);document.querySelectorAll("img[data-dark]").forEach(img=>{img.src=dark?img.dataset.dark:img.dataset.light;});}
applyTheme(themeMode);
theme?.addEventListener("change",()=>{save("updainium-site-theme",theme.value);applyTheme(theme.value);});
media.addEventListener("change",()=>applyTheme(themeMode));
let selectedLocale="en";
const msg=(key,values)=>uiText(selectedLocale,key,values);
function applyLanguage(v){const value=resolveLocale(v,null);selectedLocale=value;if(lang)lang.value=value;const note=document.querySelector("#language-note");if(note){note.hidden=value==="en";note.textContent=value==="en"?"":msg("missingTranslation",{value});}document.querySelectorAll("a[data-local]").forEach(a=>{a.href=localLink(a.href,value);});}
applyLanguage(resolveLocale(new URL(location.href).searchParams.get("lang"),read("updainium-site-language")));
lang?.addEventListener("change",()=>{save("updainium-site-language",lang.value);history.replaceState(null,"",localLink(location.href,lang.value));applyLanguage(lang.value);});
let searchRevision=0,searchIndex;
function loadSearchIndex(){
 if(!searchIndex){
  searchIndex=(async()=>{
   const response=await fetch(base+"search.json",{signal:AbortSignal.timeout(8000),redirect:"error"});
   if(!response.ok)throw Error("Search index unavailable.");
   const raw=await response.text();
   if(raw.length>2*1024*1024)throw Error("Search index exceeds limit.");
   return parseSearchRows(JSON.parse(raw));
  })().catch(error=>{searchIndex=undefined;throw error;});
 }
 return searchIndex;
}
document.querySelector("#search")?.addEventListener("submit",async e=>{
 e.preventDefault();const revision=++searchRevision,result=document.querySelector("#search-results"),q=document.querySelector("#query").value.trim();
 result.replaceChildren();if(!q){result.textContent=msg("emptySearch");return;}
 try{
  const rows=await loadSearchIndex();if(revision!==searchRevision)return;
  const selected=searchRows(rows,q);if(!selected.length){result.textContent=msg("noSearchResults");return;}
  for(const row of selected){const a=document.createElement("a");a.href=base+row.path;a.dataset.local="";a.textContent=row.title;result.append(a);}
  applyLanguage(selectedLocale);
 }catch{if(revision===searchRevision)result.textContent=msg("searchFailed");}
});
const os=document.querySelector("#os"),arch=document.querySelector("#arch"),download=document.querySelector("#download");
if(os&&arch&&download){const suggested=suggestPlatform(navigator.userAgent,navigator.maxTouchPoints);os.value=suggested.os;arch.value=suggested.arch;const result=document.querySelector("#download-result");let generation=0;for(const control of [os,arch])control.addEventListener("change",()=>{generation++;result.replaceChildren();download.disabled=false;});download.addEventListener("click",async()=>{const revision=++generation,selectedOS=os.value,selectedArch=arch.value;download.disabled=true;result.textContent=msg("checkingRelease");try{const response=await fetch("https://api.github.com/repos/lgg/Updainium/releases/latest",{signal:AbortSignal.timeout(12000),headers:{Accept:"application/vnd.github+json"}});if(!response.ok)throw Error();const r=await response.json();if(revision!==generation)return;const selected=selectPackage(r,selectedOS,selectedArch);result.replaceChildren();if(!selected){result.textContent=msg("noPackage");return;}const label=document.createElement("p");label.textContent=msg("stablePackage",{value:r.tag_name});result.append(label);for(const [a,title] of [[selected.asset,msg("download",{value:selected.asset.name})],[selected.checksum,"SHA256SUMS"]]){const link=document.createElement("a");link.href=a.browser_download_url;link.textContent=title;link.className="button";result.append(link,document.createTextNode(" "));}}catch{if(revision===generation)result.textContent=msg("releaseFailed");}finally{if(revision===generation)download.disabled=false;}});}
