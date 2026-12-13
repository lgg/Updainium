import test from "node:test";
import assert from "node:assert/strict";
import {readFile,rm,mkdtemp,mkdir,cp,writeFile,access} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {resolveLocale,localLink,selectPackage,suggestPlatform,localeMetadata,siteRoutes,uiText,parseSearchRows,searchRows} from "../site/site-model.js";
import {buildSite,checkPublishedRelease,checkPublishedMaster,renderPublishedPage,renderSharedChrome,markdownAnchors,documentationTag} from "../scripts/build-site.mjs";
const tag=documentationTag;
const asset=name=>({name,browser_download_url:"https://github.com/lgg/Updainium/releases/download/"+tag+"/"+name,digest:"sha256:"+"a".repeat(64)});
const release=()=>({draft:false,prerelease:false,tag_name:tag,assets:[asset("Updainium_x64_portable.zip"),asset("SHA256SUMS")]});
test("explicit English overrides stored Russian and preserves deep links",()=>{assert.equal(resolveLocale("en","ru"),"en");assert.equal(resolveLocale("invalid","ru"),"en");assert.equal(resolveLocale(null,"ru"),"ru");assert.equal(localLink("https://lgg.github.io/Updainium/guide/#themes","en"),"https://lgg.github.io/Updainium/guide/?lang=en#themes");});
test("only exact stable Windows x64 assets with digests are selectable",()=>{assert.ok(selectPackage(release(),"windows","x64"));for(const [os,arch] of [["windows","arm64"],["macos","x64"],["linux","x64"],["other","x64"]])assert.equal(selectPackage(release(),os,arch),null);for(const mutate of [r=>r.draft=true,r=>r.prerelease=true,r=>r.assets[0].digest=null,r=>r.assets[0].browser_download_url="https://evil.example/zip",r=>r.assets.push(r.assets[0]),r=>r.assets.pop(),r=>r.tag_name="v2.0.5"]){const r=release();mutate(r);assert.equal(selectPackage(r,"windows","x64"),null);}});
test("mobile and ambiguous architecture do not select a desktop package",()=>{assert.equal(suggestPlatform("Mozilla Android Linux aarch64").os,"other");assert.equal(suggestPlatform("Mozilla Macintosh Intel Mac OS X",5).os,"other");assert.equal(suggestPlatform("Mozilla Windows NT 10.0").arch,"unknown");});
test("static output has valid local assets, routes and synchronized search",async()=>{const {out,links,sections}=await buildSite();try{assert.ok(links>=50);assert.ok(sections>=20);const index=await readFile(join(out,"search.json"),"utf8");assert.equal(index,await readFile(new URL("../site/search.json",import.meta.url),"utf8"));assert.ok(JSON.parse(index).some(x=>x.path==="guide/#themes"));await readFile(join(out,".nojekyll"));for(const path of ["index.html","guide/index.html","developers/index.html","catalogs/index.html"]){const html=await readFile(join(out,path),"utf8");assert.match(html,/<main id="main" tabindex="-1"/);assert.match(html,/<a class="skip" href="#main">/);}}finally{await rm(out,{recursive:true,force:true});}});

test("static publication excludes unlisted source files",async()=>{
 const source=await mkdtemp(join(tmpdir(),"updainium-site-fixture-"));
 let out;
 try{
  for(const directory of ["site","examples/theme","docs"]){const target=join(source,directory);await mkdir(target,{recursive:true});await cp(new URL("../"+directory+"/",import.meta.url),target,{recursive:true});}
  await cp(new URL("../RELEASE.md",import.meta.url),join(source,"RELEASE.md"));
  await mkdir(join(source,"static"));
  for(const name of ["1.png","1-dark.png","2.png","2-dark.png","3.png","3-dark.png"])await cp(new URL("../static/"+name,import.meta.url),join(source,"static",name));
  await writeFile(join(source,"site",".env"),"SYNTHETIC_SECRET=not-public");
  ({out}=await buildSite(source));
  await assert.rejects(access(join(out,".env")));
  const guide=join(source,"site/guide/index.html");
  const original=await readFile(guide,"utf8");
  await writeFile(guide,original.replace("docs/themes.md","docs/not-a-real-doc.md"));
  await assert.rejects(buildSite(source),/not-a-real-doc/);
  await writeFile(guide,original);
  const developer=join(source,"site/developers/index.html"),dev=await readFile(developer,"utf8");
  await writeFile(developer,dev.replace("#user-plugins","#missing-plugin-heading"));
  await assert.rejects(buildSite(source),/Missing repository documentation anchor/);
  await writeFile(developer,dev);
  await writeFile(guide,original.replace("https://github.com/lgg/Updainium/","https://user:secret@github.com/lgg/Updainium/"));
  await assert.rejects(buildSite(source),/Unsafe external link/);
 }finally{if(out)await rm(out,{recursive:true,force:true});await rm(source,{recursive:true,force:true});}
});

test("published rendering requires release identity and removes candidate wording and mutable links",async()=>{
 const sha="a".repeat(40);
 assert.equal(checkPublishedRelease("2.0.4",release(),sha,sha),tag);
 assert.throws(()=>checkPublishedRelease("2.0.0",release(),sha,sha));
 assert.throws(()=>checkPublishedRelease("2.0.4",release(),sha,"b".repeat(40)));
 const draft=release();draft.draft=true;assert.throws(()=>checkPublishedRelease("2.0.4",draft,sha,sha));
 assert.throws(()=>renderPublishedPage("New unreviewed candidate wording",tag));
 assert.throws(()=>renderPublishedPage("Documentation","v2.0.1"));
 const {out}=await buildSite(undefined,{releaseTag:tag});
 try{
  for(const path of ["index.html","guide/index.html","developers/index.html","catalogs/index.html"]){
   const html=await readFile(join(out,path),"utf8");
   assert.doesNotMatch(html,/candidate|v2\.0\.[0123]|\/(?:blob|tree)\/(?:master|develop\/v1\.8\.0-core-management)\//i);
  }
  assert.match(await readFile(join(out,"guide/index.html"),"utf8"),/blob\/v2\.0\.4\/docs\/themes\.md/);
  assert.doesNotMatch(await readFile(join(out,"search.json"),"utf8"),/candidate|v2\.0\.[0123]/i);
 }finally{await rm(out,{recursive:true,force:true});}
});

test("all shared routes use the same accessible chrome and full locale metadata",()=>{
 assert.equal(localeMetadata.length,15);
 assert.equal(localeMetadata.find(row=>row.id==="ur").dir,"rtl");
 assert.equal(uiText("ru","home"),"Home");
 assert.match(uiText("ru","missingTranslation",{value:"ru"}),/English content/);
 for(const route of siteRoutes){
  const html=renderSharedChrome('<html lang="en"><body data-base="'+(route.path?"../":"./")+'"><header data-site-chrome></header><footer data-site-chrome></footer></body></html>',route.path+"index.html");
  assert.equal((html.match(/aria-current="page"/g)??[]).length,1);
  assert.equal((html.match(/<option value="/g)??[]).length,18);
  assert.equal((html.match(/<a\b[^>]*\bdata-local\s+href="/g)??[]).length,siteRoutes.length+1);
  for(const entry of siteRoutes)assert.ok(html.includes(`data-local href="${route.path?"../":"./"}${entry.path}"`));
  assert.match(html,/<html lang="en">/);
  assert.doesNotMatch(html,/data-site-chrome/);
 }
});

test("stable portable name works for all versions; matching legacy alias is accepted but conflicts fail closed",()=>{
 const canonical="Updainium_x64_portable.zip",legacy="Updainium_2.0.4_x64_portable.zip";
 const r=release();r.assets[0]=asset(canonical);assert.equal(selectPackage(r,"windows","x64")?.asset.name,canonical);
 r.assets.push(asset(legacy));assert.equal(selectPackage(r,"windows","x64")?.asset.name,canonical);
 r.assets[2].digest="sha256:"+"b".repeat(64);assert.equal(selectPackage(r,"windows","x64"),null);
 r.assets[2]=asset(legacy);r.assets[0].digest=null;assert.equal(selectPackage(r,"windows","x64"),null);
 const next={...release(),tag_name:"v3.4.5",assets:[canonical,"SHA256SUMS"].map(name=>({...asset(name),browser_download_url:"https://github.com/lgg/Updainium/releases/download/v3.4.5/"+name}))};assert.equal(selectPackage(next,"windows","x64")?.asset.name,canonical);
});

test("search index only admits unique known route anchors and bounds results",()=>{
 const valid={title:"Guide",path:"guide/#themes",text:"A theme"};
 const rows=parseSearchRows([valid,{title:"Home",path:"#download-panel",text:"Download"}]);
 assert.deepEqual(searchRows(rows," THEME "),[valid]);
 assert.deepEqual(searchRows(rows," ".repeat(2)),[]);
 for(const path of ["https://evil.example/#x","../#x","guide/#x?token=secret","guide/#%2e","guide/#themes\n","unknown/#x","guide/#"]){
  assert.throws(()=>parseSearchRows([{...valid,path}]));
 }
 assert.throws(()=>parseSearchRows([valid,valid]));
 assert.throws(()=>parseSearchRows([{...valid,text:"x".repeat(16385)}]));
});
test("repository markdown anchor checking excludes fenced examples and handles duplicate headings",()=>{
 const md=["# Providers","## User plugins","```md","## hidden","```","## User plugins","## User plugins #","### One (example)"].join("\n");
 assert.deepEqual([...markdownAnchors(md)],["providers","user-plugins","user-plugins-1","user-plugins-2","one-example"]);
});


test("reviewed site version matches the release manifests without accepting a different tag",async()=>{
 const pkg=JSON.parse(await readFile(new URL("../package.json",import.meta.url),"utf8"));
 assert.equal(documentationTag,"v"+pkg.version);
 assert.throws(()=>renderPublishedPage("Documentation","v2.0.1"));
 assert.throws(()=>renderPublishedPage("Documentation","v2.0.5"));
 assert.throws(()=>renderPublishedPage('<a href="https://github.com/lgg/Updainium/blob/develop/v1.8.0-core-management/docs/themes.md">old</a>',documentationTag));
});

test("master publication admits only a matching stable release ancestor and pins current documentation",async()=>{
 const head="b".repeat(40),releaseHead="a".repeat(40);
 assert.deepEqual(checkPublishedMaster("2.0.4",release(),head,releaseHead,true),{releaseTag:tag,docRef:head});
 assert.throws(()=>checkPublishedMaster("2.0.4",release(),head,releaseHead,false));
 assert.throws(()=>checkPublishedMaster("2.0.4",release(),"master",releaseHead,true));
 assert.throws(()=>checkPublishedMaster("2.0.4",release(),head,"bad",true));
 const draft=release();draft.draft=true;assert.throws(()=>checkPublishedMaster("2.0.4",draft,head,releaseHead,true));
 assert.throws(()=>renderPublishedPage("Documentation",tag,"master"));
 const {out}=await buildSite(undefined,{releaseTag:tag,docRef:head});
 try{
  const html=await readFile(join(out,"guide/index.html"),"utf8");
  assert.ok(html.includes("/blob/"+head+"/docs/themes.md"));
  assert.doesNotMatch(html,/candidate|not yet released|\/blob\/master\//i);
 }finally{await rm(out,{recursive:true,force:true});}
});


test("catalog documentation describes the reviewed persistent private cache instead of obsolete session-only storage",async()=>{
 for(const path of ["guide/index.html","catalogs/index.html"]){
  const html=await readFile(new URL("../site/"+path,import.meta.url),"utf8");
  assert.match(html,/device-local cache/);
  assert.doesNotMatch(html,/session-only|current session|session cache/i);
 }
 const index=await readFile(new URL("../site/search.json",import.meta.url),"utf8");
 assert.doesNotMatch(index,/session-only|current session|session cache/i);
 const guide=await readFile(new URL("../docs/catalogs-and-pages.md",import.meta.url),"utf8");
 assert.match(guide,/user-bound DPAPI/);
 assert.doesNotMatch(guide,/memory-only|Deploy from a branch/i);
});
