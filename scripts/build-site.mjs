import {mkdir,mkdtemp,readFile,stat,writeFile,rm} from "node:fs/promises";
import {checkedSiteSource,readSiteSource} from "./site-source.mjs";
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
async function checkRepositoryDoc(source,raw,docRef){
 const match=raw.match(/^https:\/\/github\.com\/lgg\/Updainium\/(blob|tree)\/([^/]+)\/([^?#]+)(?:#([^?]+))?$/);
 if(!match||!["master",documentationTag,docRef].includes(match[2]))return;
 const relative=decodeURIComponent(match[3]);
 const path=await checkedSiteSource(source,relative,match[1]==="tree"?"directory":"file");
 if(match[4]&&match[1]==="blob"&&path.endsWith(".md")&&!markdownAnchors((await readSiteSource(source,relative,2*1024*1024)).toString("utf8")).has(decodeURIComponent(match[4])))throw Error("Missing repository documentation anchor: "+raw);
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
export const documentationTag="v2.0.4";
const publicationEdits=[
 [
  "Documentation · v2.0.4 candidate (not yet released)",
  "Documentation · v2.0.4"
 ],
 [
  "The v2.0.4 candidate includes reviewed shared catalogs, subscriptions, local CSS and public GitHub themes. The download panel shows only published stable builds.",
  "Updainium v2.0.4 includes reviewed shared catalogs, subscriptions, local CSS and public GitHub themes. The download panel shows only published stable builds."
 ],
 [
  "The v2.0.4 candidate supports reviewed JSON collections.",
  "Updainium v2.0.4 supports reviewed JSON collections."
 ]
];
export function renderPublishedPage(html,tag,docRef=tag){
 if(tag!==documentationTag)throw Error("Documentation must be reviewed for the requested release.");
 if(docRef!==tag&&!/^[a-f0-9]{40}$/.test(docRef))throw Error("Documentation ref must be the release tag or exact master commit.");
 for(const [before,after] of publicationEdits)html=html.replaceAll(before,after);
 html=html.replaceAll("/blob/master/","/blob/"+docRef+"/").replaceAll("/tree/master/","/tree/"+docRef+"/");
 if(/\bcandidate\b|\bv2\.0\.[0123]\b|not yet released|\/(?:blob|tree)\/(?:master|develop\/v1\.8\.0-core-management)\//i.test(html))throw Error("Unreviewed candidate wording or development link in published page.");
 return html;
}
export function checkPublishedRelease(version,release,head,tagCommit){
 if("v"+version!==documentationTag||release?.tag_name!==documentationTag||!selectPackage(release,"windows","x64"))throw Error("Expected public stable release with exact digested ZIP and checksums.");
 if(!/^[a-f0-9]{40}$/.test(head)||head!==tagCommit)throw Error("Checkout does not match the released tag commit.");
 return documentationTag;
}
export function checkPublishedMaster(version,release,head,tagCommit,ancestor){
 if(!/^[a-f0-9]{40}$/.test(head)||ancestor!==true)throw Error("Published release must be an ancestor of the current master checkout.");
 checkPublishedRelease(version,release,tagCommit,tagCommit);
 return {releaseTag:documentationTag,docRef:head};
}
export async function publishedIdentity(source=root,{master=false}={}){

 const git=(...args)=>execFileSync("git",args,{cwd:source,encoding:"utf8"}).trim();
 if(git("status","--porcelain","--untracked-files=all"))throw Error("Published site requires a clean checkout.");
 const head=git("rev-parse","HEAD");
 const version=JSON.parse(await readFile(join(source,"package.json"),"utf8")).version;
 if("v"+version!==documentationTag)throw Error("Wrong documentation version.");
 const get=async path=>{
  const headers={Accept:"application/vnd.github+json"};
  if(process.env.GH_TOKEN)headers.Authorization="Bearer "+process.env.GH_TOKEN;
  const response=await fetch("https://api.github.com/repos/lgg/Updainium/"+path,{headers,redirect:"error",signal:AbortSignal.timeout(15000)});
  if(!response.ok)throw Error("Release verification failed: "+response.status);
  return response.json();
 };
 const release=await get(master?"releases/latest":"releases/tags/"+documentationTag);
 let target=(await get("git/ref/tags/"+documentationTag)).object;
 for(let depth=0;target?.type==="tag"&&depth<4;depth++){
  if(!/^[a-f0-9]{40}$/.test(target.sha))throw Error("Invalid annotated tag.");
  target=(await get("git/tags/"+target.sha)).object;
 }
 if(target?.type!=="commit")throw Error("Release tag does not resolve to a commit.");
 if(master){
  if(git("symbolic-ref","--short","HEAD")!=="master"||git("rev-parse","refs/remotes/origin/master")!==head)throw Error("Pages publication requires the current origin/master checkout.");
  let ancestor=false;
  try{git("merge-base","--is-ancestor",target.sha,head);ancestor=true;}catch{}
  return checkPublishedMaster(version,release,head,target.sha,ancestor);
 }
 return {releaseTag:checkPublishedRelease(version,release,head,target.sha),docRef:documentationTag};
}
export async function buildSite(source=root,{releaseTag=null,docRef=releaseTag}={}){
 source=resolve(source);
 const out=await mkdtemp(join(tmpdir(),"updainium-site-"));
 try{
  // Publish an explicit allowlist, not the entire source directory.
  for(const name of [...pages,"site.css","site.js","site-model.js","catalog-schema.json","example-catalog.json","robots.txt","sitemap.xml"]){
   const dest=join(out,name);
   await mkdir(dirname(dest),{recursive:true});
   await writeFile(dest,await readSiteSource(source,"site/"+name,2*1024*1024),{flag:"wx"});
  }
  await mkdir(join(out,"assets"),{recursive:true});
  for(const name of ["1.png","1-dark.png","2.png","2-dark.png","3.png","3-dark.png"]){
   const bytes=await readSiteSource(source,"static/"+name,32*1024*1024);
   if(bytes.length<24||!bytes.subarray(0,8).equals(Buffer.from([137,80,78,71,13,10,26,10])))throw Error("Invalid screenshot PNG: "+name);
   await writeFile(join(out,"assets",name),bytes,{flag:"wx"});
  }
  await writeFile(join(out,"example-theme.json"),await readSiteSource(source,"examples/theme/updainium-theme.json",2*1024*1024),{flag:"wx"});
  const htmlPages={};let links=0;
  for(const path of pages){
   const from=join(out,path);let html=await readFile(from,"utf8");
   html=renderSharedChrome(html,path);
   if(releaseTag)html=renderPublishedPage(html,releaseTag,docRef);
   await writeFile(from,html);
   htmlPages[path]=html;
   const ids=[...html.matchAll(/\bid=["']([^"']+)["']/g)].map(m=>m[1]);
   if(new Set(ids).size!==ids.length)throw Error("Duplicate ID: "+path);
   for(const m of html.matchAll(/\b(?:href|src|data-light|data-dark)=["']([^"']+)["']/g)){await checkLink(out,from,m[1]);await checkRepositoryDoc(source,m[1],docRef);links++;}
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
 else if(args.length===1&&args[0]==="--published")console.log(await buildSite(root,await publishedIdentity(root)));
 else if(args.length===1&&args[0]==="--published-master")console.log(await buildSite(root,await publishedIdentity(root,{master:true})));
 else throw Error("Usage: node scripts/build-site.mjs [--published|--published-master]");
}
