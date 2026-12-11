import test from "node:test";
import assert from "node:assert/strict";
import { fetchHistoryPage, fetchHistoryTag, historicalSource, canRepairHistorical, parseRepositorySearch, searchEnabled, searchMode } from "../src/lib/releaseHistory.ts";
const platform={os:"windows",arch:"x86_64"};
const source={id:"app",repo:"github.com/a/b",url:"https://github.com/a/b",version:"v3",assetName:"b-win-x64.exe",assetUrl:"https://github.com/a/b/releases/download/v3/b.exe",checkedAt:"",error:""};
const asset={name:"b-win-x64.exe",browser_download_url:"https://github.com/a/b/releases/download/v2/b.exe"};
const release={tag_name:"v2",assets:[asset,{name:"b-linux-x64.exe",browser_download_url:"https://example.com/linux.exe"},{name:"b-win-arm64.exe",browser_download_url:"https://example.com/arm.exe"}]};
test("history requests only the requested page and excludes drafts and incompatible assets",async()=>{
  let calls=0;
  const page=await fetchHistoryPage(source,platform,3,async urls=>{
    calls++;
    assert.deepEqual(urls,["https://api.github.com/repos/a/b/releases?per_page=20&page=3"]);
    return {payload:[release,{...release,tag_name:"draft",draft:true}],hasNext:true,fetchedAt:10,cached:false};
  });
  assert.equal(calls,1);
  assert.equal(page.entries.length,1);
  assert.deepEqual(page.entries[0].assets.map(x=>x.name),[asset.name]);
  assert.equal(page.entries[0].url,"https://github.com/a/b/releases/tag/v2");
  assert.equal(page.hasNext,true);
  assert.equal(page.incomplete,false);
});
test("historical install isolates verification metadata and respects pin/skip",()=>{
  const candidate=historicalSource({...source,hashVerified:true,downloadPath:"old"},release,asset,platform);
  assert.equal(candidate.version,"v2");
  assert.equal(candidate.downloadPath,undefined);
  assert.equal(candidate.hashVerified,undefined);
  assert.equal(source.version,"v3");
  assert.equal(historicalSource({...source,pinnedVersion:"v3"},release,asset,platform),undefined);
  assert.equal(historicalSource({...source,skippedVersions:["v2"]},release,asset,platform),undefined);
  assert.equal(historicalSource(source,release,release.assets[1],platform),undefined);
});
test("search is opt-in without a token and preserves an explicit disable",()=>{
  assert.equal(searchEnabled(searchMode(undefined),false),false);
  assert.equal(searchEnabled(searchMode(undefined),true),true);
  assert.equal(searchEnabled("disabled",true),false);
  assert.equal(searchEnabled("anonymous",false),true);
  const page=parseRepositorySearch({payload:{incomplete_results:true,items:[
    {full_name:"a/b",html_url:"https://github.com/a/b",private:false},
    {full_name:"a/private",html_url:"https://github.com/a/private",private:true},
    {full_name:"a/b",html_url:"https://evil.example/a/b",private:false},
  ]},hasNext:true,fetchedAt:1,cached:false});
  assert.equal(page.items.length,1);
  assert.equal(page.hasNext,true);
  assert.equal(page.incomplete,true);
});


test("history rejects ambiguous asset URLs and substituted authenticated endpoints",()=>{
  const duplicate={...release,assets:[asset,{...asset,name:"other-win-x64.exe"}]};
  assert.equal(historicalSource(source,duplicate,asset,platform),undefined);
  const privateSource={...source,privateProvider:"github"};
  const original={...asset,apiUrl:"https://api.github.com/repos/a/b/releases/assets/1"};
  const privateRelease={...release,assets:[original]};
  assert.equal(historicalSource(privateSource,privateRelease,original,platform)?.assetUrl,original.apiUrl);
  assert.equal(historicalSource(privateSource,privateRelease,{...original,apiUrl:"https://api.github.com/repos/a/b/releases/assets/2"},platform),undefined);
});

test("historical selection uses the selected release page rather than the current release page",()=>{
  const candidate=historicalSource({...source,releasePageUrl:"https://github.com/a/b/releases/tag/v3"},release,asset,platform);
  assert.equal(candidate?.releasePageUrl,"https://github.com/a/b/releases/tag/v2");
});
test("history rejects different browser URLs sharing one authenticated download endpoint",()=>{
  const privateSource={...source,privateProvider:"github"};
  const first={...asset,apiUrl:"https://api.github.com/repos/a/b/releases/assets/1"};
  const second={...first,name:"other-win-x64.exe",browser_download_url:"https://github.com/a/b/releases/download/v2/other.exe"};
  assert.equal(historicalSource(privateSource,{...release,assets:[first,second]},first,platform),undefined);
});

test("private history also rejects duplicate browser URLs with different API identifiers",()=>{
  const privateSource={...source,privateProvider:"github"};
  const first={...asset,apiUrl:"https://api.github.com/repos/a/b/releases/assets/1"};
  const second={...first,name:"other-win-x64.exe",apiUrl:"https://api.github.com/repos/a/b/releases/assets/2"};
  assert.equal(historicalSource(privateSource,{...release,assets:[first,second]},first,platform),undefined);
});

test("exact release lookup fetches one tag and refuses substituted or ambiguous payloads",async()=>{
  let calls=0;
  const exact={...release,tag_name:"release/v2+test"};
  const result=await fetchHistoryTag(source,platform,exact.tag_name,async urls=>{
    calls++;assert.deepEqual(urls,["https://api.github.com/repos/a/b/releases/tags/release%2Fv2%2Btest"]);
    return {payload:exact,hasNext:true,fetchedAt:42,cached:false};
  });
  assert.equal(calls,1);assert.equal(result.entries[0].release.tag_name,exact.tag_name);assert.equal(result.hasNext,false);
  for(const payload of [release,[exact],{...exact,draft:true}]){
    await assert.rejects(fetchHistoryTag(source,platform,exact.tag_name,async()=>({payload,hasNext:false,fetchedAt:1,cached:false})));
  }
  for(const tag of ["","..",".","v2\n","x".repeat(1025)]){
    await assert.rejects(fetchHistoryTag(source,platform,tag,async()=>{assert.fail("invalid tag must not fetch");}));
  }
});


test("historical release refuses invalid integrity metadata and ambiguous case-insensitive filenames",async()=>{
 const raw={...release,assets:[{...asset,digest:"sha256:bad"}]};
 const result=await fetchHistoryTag(source,platform,"v2",async()=>({payload:raw,hasNext:false,fetchedAt:1,cached:false}));
 assert.deepEqual(result.entries[0].assets,[]);
 assert.equal(historicalSource(source,{...release,assets:[asset,{...asset,name:asset.name.toUpperCase(),browser_download_url:"https://example.com/other.exe",integrityInvalid:true}]},asset,platform),undefined);
});


test("history never offers the first of conflicting exact tags or malformed publication flags",async()=>{
 const response=await fetchHistoryPage(source,platform,1,async()=>({payload:[release,{...release},{...release,tag_name:"v4",draft:"true"},{...release,tag_name:"v1"}],hasNext:false,fetchedAt:1,cached:false}));
 assert.deepEqual(response.entries.map(entry=>entry.release.tag_name),["v1"]);
 assert.equal(response.incomplete,true);
 await assert.rejects(fetchHistoryTag(source,platform,"v2",async()=>({payload:{...release,prerelease:"true"},hasNext:false,fetchedAt:1,cached:false})));
});

test("repository search rejects non-public or contradictory visibility and reports discarded rows",()=>{
  const page=parseRepositorySearch({payload:{incomplete_results:false,items:[
    {full_name:"a/public",html_url:"https://github.com/a/public",private:false,visibility:"public"},
    {full_name:"a/internal",html_url:"https://github.com/a/internal",private:false,visibility:"internal"},
    {full_name:"a/unknown",html_url:"https://github.com/a/unknown",private:false,visibility:null},
    {full_name:"a/public",html_url:"https://github.com/a/public",private:false},
  ]},hasNext:false,fetchedAt:1,cached:false});
  assert.deepEqual(page.items.map(item=>item.name),["a/public"]);
  assert.equal(page.incomplete,true);
});

test("oversized and invalid history pages explicitly report partial evidence",async()=>{
 const rows=Array.from({length:25},(_,i)=>({...release,tag_name:"v"+i}));
 const result=await fetchHistoryPage(source,platform,1,async()=>({payload:rows,hasNext:null,fetchedAt:1,cached:false}));
 assert.equal(result.entries.length,20);
 assert.equal(result.incomplete,true);
 assert.equal(result.hasNext,true);
 const ambiguous=await fetchHistoryPage(source,platform,1,async()=>({payload:[...rows,rows[0]],hasNext:null,fetchedAt:1,cached:false}));
 assert.equal(ambiguous.entries.some(entry=>entry.release.tag_name==="v0"),false);
 assert.equal(ambiguous.incomplete,true);
 const invalid=await fetchHistoryPage(source,platform,1,async()=>({payload:[null,{...release,tag_name:""}],hasNext:false,fetchedAt:1,cached:false}));
 assert.deepEqual(invalid.entries,[]);
 assert.equal(invalid.incomplete,true);
});

test("historical repair requires a managed exact installed tag and published checksum",()=>{
 const row={...source,portableDirectory:"C:/Apps/B",assetExtension:".exe",portableExecutable:"b.exe"};
 const signed={...asset,sha256:"a".repeat(64)};const old={...release,assets:[signed]};
 assert.equal(canRepairHistorical(row,old,signed,platform,"v2"),true);
 for(const installed of [null,undefined,"v3","2"])assert.equal(canRepairHistorical(row,old,signed,platform,installed),false);
 assert.equal(canRepairHistorical(row,{...old,assets:[asset]},asset,platform,"v2"),false);
 assert.equal(canRepairHistorical({...row,pinnedVersion:"v3"},old,signed,platform,"v2"),false);
 assert.equal(canRepairHistorical(source,old,signed,platform,"v2"),false);
});
