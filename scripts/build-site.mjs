import {cp,mkdir,mkdtemp,readFile,stat,lstat,writeFile,rm} from "node:fs/promises";
import {tmpdir} from "node:os";
import {dirname,join,resolve,sep} from "node:path";
import {fileURLToPath} from "node:url";
import {execFileSync} from "node:child_process";
import {selectPackage,localeMetadata,siteRoutes,uiText,parseSearchRows} from "../site/site-model.js";
const root=fileURLToPath(new URL("../",import.meta.url));
const pages=siteRoutes.map(row=>row.path+"index.html");
const htmlEscape=s=>String(s).replace(/[&<>\x22\x27]/g,c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c]));
export function renderSharedChrome(html,path){
 const current=siteRoutes.find(row=>row.path+"index.html"===path);
 if(!current)throw Error("Unknown documentation route: "+path);
 const base=current.path?"../":"./";
 if(!html.includes(`data-base="${base}"`))throw Error("Incorrect page base: "+path);
 const txt=key=>htmlEscape(uiText("en",key));
 const options=localeMetadata.map(row=>`<option value="${htmlEscape(row.id)}">${htmlEscape(row.label)}</option>`).join("");
 const links=siteRoutes.map(row=>`<a data-local href="${base}${row.path}"${row.id===current.id?' aria-current="page"':""}>${txt(row.id)}</a>`).join("");
 const header=`<header><nav class="nav" aria-label="${txt("mainNav")}"><a class="brand" data-local href="${base}">Updainium</a><div class="navlinks">${links}<a href="https://github.com/lgg/Updainium/releases">${txt("releases")}</a></div><div class="controls"><label>${txt("theme")}<select id="theme"><option value="system">${txt("system")}</option><option value="light">${txt("light")}</option><option value="dark">${txt("dark")}</option></select></label><label>${txt("language")}<select id="language">${options}</select></label></div></nav></header>`;
 const footer=`<footer><div><span>${txt("footer")}</span><span><a href="https://github.com/lgg/Updainium">${txt("repository")}</a> · <a href="https://github.com/lgg/Updainium/issues">${txt("issues")}</a> · <a href="https://github.com/lgg/Updainium/releases">${txt("changelog")}</a></span></div></footer>`;
 if(!html.includes("<header data-site-chrome></header>")||!html.includes("<footer data-site-chrome></footer>"))throw Error("Missing shared chrome slots: "+path);
 return html.replace("<header data-site-chrome></header>",header).replace("<footer data-site-chrome></footer>",footer);
}
const strip=x=>x.replace(/<[^>]*>/g," ").replace(/&amp;/g,"&").replace(/&lt;/g,"<").replace(/&gt;/g,">").replace(/\s+/g," ").trim();
export function makeIndex(htmlPages){
 const rows=[];
 for(const [path,html] of Object.entries(htmlPages)){
  const title=strip(html.match(/<h1>([\s\S]*?)<\/h1>/)[1]);
  for(const m of html.matchAll(/<section id="([^"]+)">([\s\S]*?)<\/section>/g)){
   const heading=m[2].match(/<h2>([\s\S]*?)<\/h2>/);
   if(heading)rows.push({title:title+" — "+strip(heading[1]),path:path.replace(/index\.html$/,"")+"#"+m[1],text:strip(m[2])});
  }
 }
 return rows;
}
export function markdownAnchors(markdown){
 const anchors=new Set();let fence=null;
 for(const line of markdown.split(/\r?\n/)){
  const marker=/^ {0,3}(`{3,}|~{3,})/.exec(line)?.[1];
  if(marker){
   if(!fence){fence=marker;continue;}
   if(marker[0]===fence[0]&&marker.length>=fence.length&&/^ {0,3}(?:`{3,}|~{3,})\s*$/.test(line))fence=null;
   continue;
  }
  if(fence)continue;
  const heading=/^ {0,3}#{1,6}\s+(.+?)\s*#*\s*$/.exec(line)?.[1];
  if(!heading)continue;
  const base=heading.toLowerCase().replace(/[^\p{L}\p{N}\p{M}_ -]/gu,"").replace(/ /g,"-");
  if(!base)continue;
  let id=base,n=1;while(anchors.has(id))id=base+"-"+n++;
  anchors.add(id);
 }
 return anchors;
}
async function checkRepositoryDoc(source,raw){
 const match=raw.match(/^https:\/\/github\.com\/lgg\/Updainium\/(blob|tree)\/(?:develop\/v1\.8\.0-core-management|v2\.0\.1)\/([^?#]+)(?:#([^?]+))?$/);
 if(!match)return;
 const relative=decodeURIComponent(match[2]),parts=relative.split("/");
 if(parts.some(part=>!part||part==="."||part===".."||part.includes("\\")))throw Error("Unsafe repository documentation path: "+raw);
 const path=resolve(source,relative);
 if(!path.startsWith(source+sep))throw Error("Repository documentation path escapes source: "+raw);
 let current=source;
 for(const part of parts){current=join(current,part);if((await lstat(current)).isSymbolicLink())throw Error("Unsafe repository documentation: "+raw);}
 const meta=await lstat(path);
 if(match[1]==="blob"?!meta.isFile():!meta.isDirectory())throw Error("Missing or unsafe repository documentation: "+raw);
 if(match[3]&&match[1]==="blob"&&path.endsWith(".md")&&!markdownAnchors(await readFile(path,"utf8")).has(decodeURIComponent(match[3])))throw Error("Missing repository documentation anchor: "+raw);
}
async function checkLink(out,from,raw){
 if(/^https:\/\//.test(raw)){
  const url=new URL(raw);
  if(url.username||url.password||url.port||/[\x00-\x20\x7f]/.test(raw))throw Error("Unsafe external link: "+raw);
  return;
 }
 if(raw.startsWith("updainium:")&&!/[\x00-\x20\x7f]/.test(raw))return;
 if(/^[a-z][a-z0-9+.-]*:/i.test(raw)||raw.startsWith("//"))throw Error("Unsafe link: "+raw);
 const [path,hash]=raw.split("#");
 let target=path?resolve(dirname(from),decodeURIComponent(path.split("?")[0])):from;
 if(target!==out&&!target.startsWith(out+sep))throw Error("Outside site: "+raw);
 if((await stat(target)).isDirectory())target=join(target,"index.html");
 if(!(await stat(target)).isFile())throw Error("Not a file: "+raw);
 if(hash&&target.endsWith(".html")){
  const ids=[...(await readFile(target,"utf8")).matchAll(/\bid=["']([^"']+)["']/g)].map(m=>m[1]);
  if(!ids.includes(decodeURIComponent(hash)))throw Error("Missing anchor: "+raw+" in "+from);
 }
}
const documentationTag="v2.0.1";
const publicationEdits=[
 ["Documentation · v2.0.1 candidate (not yet released)","Documentation · v2.0.1"],
 ["The v2.0.1 candidate supports reviewed shared catalogs, subscriptions, local CSS and public GitHub themes. These features require the follow-up verified release, not the published v2.0.0.","Updainium v2.0.1 supports reviewed shared catalogs, subscriptions, local CSS and public GitHub themes."],
 ["Public and private JSON catalogs. Development feature, not in v2.0.0.","Public and private JSON catalogs."],
 ["existing project screenshot; interface may differ from v2.0.0.","historical project screenshot; interface may differ from the current release."],
 ["Existing project screenshot, not a new screenshot of v2.0.0.","Historical project screenshot; interface may differ from the current release."],
 ["The public v2.0.0 build predates catalog subscriptions. The v2.0.1 candidate supports reviewed JSON collections.","Updainium v2.0.1 supports reviewed JSON collections."],
 ["current development contract and limitations","current contract and limitations"],
 ["Candidate feature: open Settings","Open Settings"],
 ["The dedicated theme manager belongs to this candidate; full localization","The dedicated theme manager is available; full localization"],
 ["The catalog contract is under development; see the","See the"],
 [" Do not advertise catalog installation on the current v2.0.0 release.",""],
 ["Development feature (#22). The public v2.0.0 release does not contain Catalogs yet. The initial implementation is not acceptance-tested.","Available in v2.0.1. Catalog previews and subscriptions never grant automatic installation."],
 ["In the development app, open Catalogs","In Updainium, open Catalogs"],
 ["current development scope","catalog feature scope"]
];
export function renderPublishedPage(html,tag){
 if(tag!==documentationTag)throw Error("Documentation must be reviewed for the requested release.");
 for(const [before,after] of publicationEdits)html=html.replaceAll(before,after);
 html=html.replaceAll("/blob/develop/v1.8.0-core-management/","/blob/"+tag+"/").replaceAll("/tree/develop/v1.8.0-core-management/","/tree/"+tag+"/");
 if(/\bcandidate\b|\bv2\.0\.0\b|not yet released|\/develop\/v1\.8\.0-core-management\//i.test(html))throw Error("Unreviewed candidate wording or development link in published page.");
 return html;
}
export function checkPublishedRelease(version,release,head,tagCommit){
 if("v"+version!==documentationTag||release?.tag_name!==documentationTag||!selectPackage(release,"windows","x64"))throw Error("Expected public stable release with exact digested ZIP and checksums.");
 if(!/^[a-f0-9]{40}$/.test(head)||head!==tagCommit)throw Error("Checkout does not match the released tag commit.");
 return documentationTag;
}
async function publishedTag(source){
 const git=(...args)=>execFileSync("git",args,{cwd:source,encoding:"utf8"}).trim();
 if(git("status","--porcelain","--untracked-files=all"))throw Error("Published site requires a clean release checkout.");
 const head=git("rev-parse","HEAD");
 const version=JSON.parse(await readFile(join(source,"package.json"),"utf8")).version;
 if("v"+version!==documentationTag)throw Error("Wrong documentation version.");
 const get=async path=>{
  const response=await fetch("https://api.github.com/repos/lgg/Updainium/"+path,{headers:{Accept:"application/vnd.github+json"},redirect:"error",signal:AbortSignal.timeout(15000)});
  if(!response.ok)throw Error("Release verification failed: "+response.status);
  return response.json();
 };
 const release=await get("releases/tags/"+documentationTag);
 let target=(await get("git/ref/tags/"+documentationTag)).object;
 for(let depth=0;target?.type==="tag"&&depth<4;depth++){
  if(!/^[a-f0-9]{40}$/.test(target.sha))throw Error("Invalid annotated tag.");
  target=(await get("git/tags/"+target.sha)).object;
 }
 if(target?.type!=="commit")throw Error("Release tag does not resolve to a commit.");
 return checkPublishedRelease(version,release,head,target.sha);
}
export async function buildSite(source=root,{releaseTag=null}={}){
 source=resolve(source);
 const out=await mkdtemp(join(tmpdir(),"updainium-site-"));
 try{
  // Publish an explicit allowlist, not the entire source directory.
  for(const name of [...pages,"site.css","site.js","site-model.js","catalog-schema.json","example-catalog.json","robots.txt","sitemap.xml"]){
   const dest=join(out,name);
   await mkdir(dirname(dest),{recursive:true});
   const input=join(source,"site",name);
   const meta=await lstat(input);
   if(!meta.isFile()||meta.isSymbolicLink())throw Error("Unsafe static source: "+name);
   await cp(input,dest);
  }
  await mkdir(join(out,"assets"),{recursive:true});
  for(const name of ["1.png","1-dark.png","2.png","2-dark.png","3.png","3-dark.png"]){const input=join(source,"static",name);if(!(await lstat(input)).isFile())throw Error("Unsafe screenshot: "+name);await cp(input,join(out,"assets",name));}
  const example=join(source,"examples/theme/updainium-theme.json");if(!(await lstat(example)).isFile())throw Error("Unsafe theme example.");await cp(example,join(out,"example-theme.json"));
  const htmlPages={};let links=0;
  for(const path of pages){
   const from=join(out,path);let html=await readFile(from,"utf8");
   html=renderSharedChrome(html,path);
   if(releaseTag)html=renderPublishedPage(html,releaseTag);
   await writeFile(from,html);
   htmlPages[path]=html;
   const ids=[...html.matchAll(/\bid=["']([^"']+)["']/g)].map(m=>m[1]);
   if(new Set(ids).size!==ids.length)throw Error("Duplicate ID: "+path);
   for(const m of html.matchAll(/\b(?:href|src|data-light|data-dark)=["']([^"']+)["']/g)){await checkLink(out,from,m[1]);await checkRepositoryDoc(source,m[1]);links++;}
  }
  const index=parseSearchRows(makeIndex(htmlPages));
  for(const row of index)await checkLink(out,join(out,"index.html"),row.path);
  await writeFile(join(out,"search.json"),JSON.stringify(index,null,2)+"\n");
  await writeFile(join(out,".nojekyll"),"");
  return {out,links,sections:index.length};
 }catch(error){await rm(out,{recursive:true,force:true});throw error;}
}
if(process.argv[1]&&resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 const args=process.argv.slice(2);
 if(args.length===0)console.log(await buildSite());
 else if(args.length===1&&args[0]==="--published")console.log(await buildSite(root,{releaseTag:await publishedTag(root)}));
 else throw Error("Usage: node scripts/build-site.mjs [--published]");
}
