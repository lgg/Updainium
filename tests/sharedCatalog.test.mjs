import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {parsePrivateCatalogReference,parseCatalog,catalogLocation,collectionApps,variantsFor,compatible,selectedSources,mergeCatalogSelection,diffCatalog,portableSubscriptions,localSubscriptions,nextRefresh,publicExport,MAX_CATALOG_BYTES} from "../src/lib/sharedCatalog.ts";
const text=readFileSync(new URL("../site/example-catalog.json",import.meta.url),"utf8");
const fixture=()=>JSON.parse(text);
const catalog=()=>parseCatalog(text);
test("published fixture supports collections and platform-specific variants",()=>{
  const c=catalog();
  assert.equal(c.collections.length,2);
  assert.deepEqual([...collectionApps(c,"vpn")],["network"]);
  assert.equal(variantsFor(c,"").length,6);
  assert.equal(variantsFor(c,"").filter(r=>compatible(r.variant,"windows","x86_64",[])).length,2);
  assert.equal(variantsFor(c,"").filter(r=>compatible(r.variant,"ios","any",[])).length,0);
});
test("reject unknown fields, cyclic and dangling groups, unsafe URLs and size limits",()=>{
  for(const mutate of [
    c=>c.apps[0].variants[0].launchArguments="--unsafe",
    c=>c.collections[0].groups=["recommended"],
    c=>c.collections[0].apps=["unknown"],
    c=>c.apps[0].variants[0].url="https://github.com/user/repo?token=secret",
    c=>c.apps[0].variants[0].url="https://127.0.0.1/user/repo",
    c=>c.apps.push(c.apps[0]),
  ]){const c=fixture();mutate(c);assert.throws(()=>parseCatalog(JSON.stringify(c)));}
  assert.throws(()=>parseCatalog(" ".repeat(MAX_CATALOG_BYTES+1)));
});
test("nested DAG validation is bounded and references are deduplicated",()=>{
  const c=fixture();c.collections=[{id:"g0",name:"G",apps:["editor"],groups:[]}];
  for(let n=1;n<8;n++)c.collections.push({id:"g"+n,name:"G",apps:["network"],groups:c.collections.map(g=>g.id)});
  assert.equal(collectionApps(parseCatalog(JSON.stringify(c)),"g7").size,2);
  c.collections.push({id:"g8",name:"G",apps:[],groups:["g7"]});assert.throws(()=>parseCatalog(JSON.stringify(c)),/deeply/);
});
test("reviewed batch selection is idempotent and preserves local overrides",()=>{
  let n=0;const c=catalog();
  const sources=selectedSources(c,new Set(["editor/win","network/win"]),"windows","x86_64",[],()=>String(++n));
  assert.equal(sources.length,2);assert.equal(sources[0].version,"");assert.equal(sources[0].assetUrl,"");assert.equal(sources[0].portableDirectory,undefined);
  const local={...sources[0],id:"local",assetPattern:"local-only",launchArguments:"local-only"};
  const result=mergeCatalogSelection([local],sources);
  assert.equal(result.added,1);assert.equal(result.skipped,1);assert.equal(result.sources[0],local);
  assert.equal(mergeCatalogSelection(result.sources,sources).added,0);
  assert.throws(()=>selectedSources(c,new Set(["network/ios"]),"windows","x86_64",[],()=>String(++n)));
});
test("diff records additions/removals/changed variants without mutating tracked library",()=>{
  const old=catalog(),raw=fixture();
  raw.apps[0].variants[0].asset="new.zip";raw.apps[1].variants.pop();
  raw.apps[0].variants.push({id:"other",platform:"windows",arch:"aarch64",provider:"github",url:"https://github.com/a/b"});
  const diff=diffCatalog(old,parseCatalog(JSON.stringify(raw)));
  assert.deepEqual(diff.added,["editor/other"]);assert.deepEqual(diff.removed,["network/ios"]);assert.deepEqual(diff.changed,["editor/win"]);
  assert.equal(old.apps[0].variants[0].asset,undefined);
});
test("private subscription references, cache and consent are excluded from backups",()=>{
  const publicLocation=catalogLocation({kind:"public",url:"https://example.com/feed.json"}),privateLocation=catalogLocation({kind:"github",repo:"Owner/Repo",ref:"feature/catalog",path:"nested/feed.json"});
  const rows=[{location:publicLocation,paused:false,intervalHours:33,catalog:catalog(),checkedAt:100},{location:privateLocation,credentialScope:"a".repeat(64),paused:false,intervalHours:12,catalog:catalog()}];
  assert.deepEqual(portableSubscriptions(rows),[{location:publicLocation,paused:true,intervalHours:33,catalogId:"demo"}]);
  const privateRow=localSubscriptions(rows)[1];assert.equal(privateRow.catalog,undefined);assert.equal(privateRow.credentialScope,"a".repeat(64));
  assert.equal(nextRefresh({...privateRow,paused:true}),Infinity);assert.equal(nextRefresh({...rows[0],attemptAt:100}),100+33*3600000);
  assert.throws(()=>catalogLocation({kind:"github",repo:"a/b",ref:"main",path:"../secret.json"}));
});
test("public export excludes private and local execution details",()=>{
  const [base]=selectedSources(catalog(),new Set(["editor/win"]),"windows","x86_64",[],()=>"source");
  let n=0;const exp=publicExport([{...base,portableDirectory:"C:\\secret",launchArguments:"--secret"},{...base,id:"private",privateProvider:"github",url:"https://github.com/a/private"}],"Public",()=>String(++n));
  assert.equal(exp.apps.length,1);assert.ok(!JSON.stringify(exp).includes("secret"));assert.ok(!JSON.stringify(exp).includes("private"));
});

test("dedicated credential reference and offline consent remain local and invalid references pause access",()=>{
 const location=catalogLocation({kind:"github",repo:"a/b",ref:"main",path:"catalog.json"});
 const row={location,credentialScope:"a".repeat(64),credentialRef:"dedicated",allowOffline:true,paused:false,intervalHours:24};
 const [local]=localSubscriptions([row]);assert.equal(local.credentialRef,"dedicated");assert.equal(local.allowOffline,true);assert.equal(local.paused,false);
 assert.deepEqual(portableSubscriptions([row]),[]);
 const [bad]=localSubscriptions([{...row,credentialRef:"arbitrary"}]);assert.equal(bad.paused,true);assert.equal(bad.credentialScope,undefined);
});

test("publisher website and icon are optional inert HTTPS metadata",()=>{
 const raw=fixture();raw.website="https://example.com/publisher";raw.icon="https://example.com/icon.png";
 const c=parseCatalog(JSON.stringify(raw));assert.equal(c.website,raw.website);assert.equal(c.icon,raw.icon);
 for(const field of ["website","icon"])for(const value of ["javascript:alert(1)","https://127.0.0.1/x","https://example.com/x?token=secret"]){assert.throws(()=>parseCatalog(JSON.stringify({...raw,[field]:value})));}
});

test("catalog update cannot choose multiple variants for one logical app; public restore retains identity but no consent",()=>{
 const raw=fixture();raw.apps[0].variants.push({...raw.apps[0].variants[0],id:"alternate",url:"https://github.com/example/alternate"});
 const c=parseCatalog(JSON.stringify(raw));assert.throws(()=>selectedSources(c,new Set(["editor/win","editor/alternate"]),"windows","x86_64",[],()=>"x"),/one variant/);
 const location=catalogLocation({kind:"public",url:"https://example.com/feed.json"});
 assert.deepEqual(portableSubscriptions([{location,catalogId:"demo",paused:false,notifyNew:true,notifiedRevision:"a".repeat(64),intervalHours:24}]),[{location,catalogId:"demo",paused:true,intervalHours:24}]);
});

test("private reference restores only an inert location and rejects credential fields",()=>{
 const location={kind:"github",repo:"Owner/Repo",ref:"main",path:"catalog.json"};
 assert.deepEqual(parsePrivateCatalogReference(JSON.stringify(location)),{...location,repo:"owner/repo"});
 assert.throws(()=>parsePrivateCatalogReference(JSON.stringify({...location,token:"secret"})));
 assert.throws(()=>parsePrivateCatalogReference(JSON.stringify({kind:"public",url:"https://example.com/feed.json"})));
 assert.throws(()=>parsePrivateCatalogReference(" ".repeat(4097)));
});

test("diff includes effective nested collection memberships without treating reordering as variant changes",()=>{
 const raw=fixture();
 raw.collections.push({id:"parent",name:"Parent",apps:[],groups:["vpn"]});
 const old=parseCatalog(JSON.stringify(raw));
 raw.collections.find(g=>g.id==="parent").groups=["recommended"];
 const next=parseCatalog(JSON.stringify(raw));
 const changed=diffCatalog(old,next);
 assert.deepEqual(changed.changed,["editor/win","editor/mac","editor/linux"]);
 assert.deepEqual(changed.added,[]);assert.deepEqual(changed.removed,[]);
 raw.collections.reverse();
 const reordered=diffCatalog(next,parseCatalog(JSON.stringify(raw)));
 assert.deepEqual(reordered.changed,[]);assert.equal(reordered.metadata,true);
});

test("private feed provenance is independent of explicitly reviewed release authentication",()=>{
  const raw=fixture();
  raw.apps[0].variants[0].auth="public";
  raw.apps[1].variants[0]={id:"win",platform:"windows",arch:"x86_64",provider:"gitlab",auth:"private",url:"https://git.example.com/group/subgroup/private-app"};
  const parsed=parseCatalog(JSON.stringify(raw));
  let n=0;
  const [publicApp,privateApp]=selectedSources(parsed,new Set(["editor/win","network/win"]),"windows","x86_64",[],()=>String(++n),true);
  assert.equal(publicApp.privateProvider,undefined);assert.equal(publicApp.privateCatalogOrigin,true);
  assert.equal(privateApp.privateProvider,"gitlab");assert.equal(privateApp.privateCatalogOrigin,true);
  assert.equal(privateApp.url,"https://git.example.com/group/subgroup/private-app");
  assert.deepEqual(publicExport([publicApp,privateApp],"Public",()=>String(++n)).apps,[]);
  const [legacy]=selectedSources(catalog(),new Set(["editor/win"]),"windows","x86_64",[],()=>String(++n),true);
  assert.equal(legacy.privateProvider,"github");assert.equal(legacy.privateCatalogOrigin,true);
  const [publicLegacy]=selectedSources(catalog(),new Set(["editor/win"]),"windows","x86_64",[],()=>String(++n));
  assert.equal(publicLegacy.privateProvider,undefined);assert.equal(publicLegacy.privateCatalogOrigin,undefined);
  raw.apps[1].variants[0].url="https://git.example.com/group/private?token=secret";
  assert.throws(()=>parseCatalog(JSON.stringify(raw)));
});

test("selected aliases cannot silently choose conflicting release credential modes",()=>{
 const raw=fixture();
 raw.apps[0].variants[0].auth="public";
 raw.apps[1].variants[0]={...raw.apps[0].variants[0],auth:"private"};
 const c=parseCatalog(JSON.stringify(raw));let id=0;
 assert.throws(()=>selectedSources(c,new Set(["editor/win","network/win"]),"windows","x86_64",[],()=>String(++id),true),/disagree on authentication/);
});
