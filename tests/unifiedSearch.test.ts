import {test} from "node:test";import assert from "node:assert/strict";import {searchSelected} from "../src/lib/unifiedSearch.ts";
test("search only selected unique sources with bounded concurrency and partial errors",async()=>{let peak=0,active=0;const calls:string[]=[],results:any[]=[];await searchSelected(["github","apt","apt","winget"],"curl",async source=>{calls.push(source);peak=Math.max(peak,++active);await Promise.resolve();active--;if(source==="apt")throw Error("offline");return source;},()=>true,r=>results.push(r),2);assert.equal(peak,2);assert.deepEqual(calls,["github","apt","winget"]);assert.equal(results.find(r=>r.source==="apt").error,"offline");assert.equal(results.filter(r=>r.value).length,2);});
test("cancel suppresses stale results and stops queued searches",async()=>{let active=true;const calls:string[]=[],results:any[]=[];await searchSelected(["a","b","c"],"q",async source=>{calls.push(source);active=false;return source;},()=>active,r=>results.push(r),1);assert.deepEqual(calls,["a"]);assert.deepEqual(results,[]);});

import {SearchCache} from "../src/lib/unifiedSearch.ts";
test("native search cache has bounded LRU entries and deterministic expiry",()=>{let now=0;const cache=new SearchCache<string>(2,100,()=>now);cache.put("apt","curl","a");cache.put("winget","curl","b");assert.equal(cache.get("apt","curl"),"a");cache.put("snap","curl","c");assert.equal(cache.get("winget","curl"),undefined);assert.equal(cache.get("snap","curl"),"c");now=100;assert.equal(cache.get("apt","curl"),undefined);cache.clear();assert.equal(cache.get("snap","curl"),undefined);});

import {nativeSearchPage,resolvedNativeRows} from "../src/lib/unifiedSearch.ts";
import type {NativeQueryResult} from "../src/lib/packageIdentity.ts";
test("native search reports malformed and bounded rows as incomplete",()=>{
 const valid={id:"curl",source:"apt"};
 const result={manager:"apt",truncated:false,packages:[valid,{id:"bad\nname"},{id:"bad",scope:12},null]} as unknown as NativeQueryResult;
 assert.deepEqual(nativeSearchPage(result,"apt"),{rows:[valid],partial:true});
 assert.throws(()=>nativeSearchPage(result,"winget"));
 assert.throws(()=>nativeSearchPage({...result,truncated:undefined} as unknown as NativeQueryResult,"apt"));
 assert.deepEqual(nativeSearchPage({manager:"apt",packages:[{id:"curl",source:"apt",scope:null,version:null}] as unknown as NativeQueryResult["packages"],truncated:false},"apt"),{rows:[valid],partial:false});
 const large={manager:"apt",packages:Array.from({length:1001},(_,i)=>({id:"pkg"+i})),truncated:false};
 assert.equal(nativeSearchPage(large,"apt").rows.length,1000);
 assert.equal(nativeSearchPage(large,"apt").partial,true);
});
test("APT resolution only adds exact architectures and rejects mixed or duplicate evidence",()=>{
 const requested={id:"curl",source:"apt"};
 const row={id:"curl:amd64",source:"apt",scope:"system",version:"1"};
 const result={manager:"apt",packages:[row,{...row,id:"curl:arm64"}],truncated:false};
 assert.equal(resolvedNativeRows(result,"apt",requested).length,2);
 for(const packages of [[row,{...row,id:"other:amd64"}],[row,row],[{...row,scope:"user"}],[{...row,version:undefined}],[{...row,source:"other"}]])assert.throws(()=>resolvedNativeRows({...result,packages},"apt",requested));
 assert.throws(()=>resolvedNativeRows({...result,truncated:true},"apt",requested));
});
test("Homebrew resolution verifies a single exact name or qualified tap and source",()=>{
 const row={id:"homebrew/core/curl",source:"formula",scope:"prefix"};
 const result={manager:"homebrew",packages:[row],truncated:false};
 assert.deepEqual(resolvedNativeRows(result,"homebrew",{id:"curl",source:"formula"}),[row]);
 assert.deepEqual(resolvedNativeRows(result,"homebrew",{id:row.id,source:"formula"}),[row]);
 for(const requested of [{id:"other/tools/curl",source:"formula"},{id:"curl",source:"cask"},{id:"git",source:"formula"}])assert.throws(()=>resolvedNativeRows(result,"homebrew",requested));
 assert.throws(()=>resolvedNativeRows({...result,packages:[row,{...row,id:"other/tools/curl"}]},"homebrew",{id:"curl",source:"formula"}));
});

test("search rejects invalid source selections and queries before invoking requests",async()=>{
 const request=async()=>{throw Error("must not request");};
 for(const [sources,query] of [[["constructor","bad/source"],"q"],[Array.from({length:14},(_,i)=>"source"+i),"q"],[["apt"],"q\nnext"]] as const){
  await assert.rejects(searchSelected(sources,query,request,()=>true,()=>{}),/Invalid search/);
 }
});
test("duplicate rows are incomplete without collapsing distinct repository offers",()=>{
 const row={id:"curl.x86_64",source:"rpm",scope:"system",version:"0:1-1",repository:"updates"};
 const data={manager:"dnf",truncated:false,packages:[row,{...row,repository:"fedora"},row]};
 assert.deepEqual(nativeSearchPage(data,"dnf"),{rows:[row,{...row,repository:"fedora"}],partial:true});
});
test("cache expires on backwards or invalid clock and clamps unbounded configuration",()=>{
 let now=100;const cache=new SearchCache<string>(Infinity,Infinity,()=>now);
 cache.put("apt","curl","a");now=99;assert.equal(cache.get("apt","curl"),undefined);
 cache.put("apt","curl","b");now=NaN;assert.equal(cache.get("apt","curl"),undefined);
 cache.put("apt","curl","c");now=100;assert.equal(cache.get("apt","curl"),undefined);
 for(let i=0;i<70;i++)cache.put("apt","q"+i,"a");
 assert.equal(cache.get("apt","q0"),undefined);
});

test("resolution retains the scope provided by the actual search adapters",()=>{
 const apt={id:"curl:amd64",scope:"system",source:"apt",version:"1"};
 const brew={id:"homebrew/core/curl",scope:"prefix",source:"formula"};
 assert.deepEqual(resolvedNativeRows({manager:"apt",packages:[apt],truncated:false},"apt",{id:"curl",source:"apt",scope:"system"}),[apt]);
 assert.deepEqual(resolvedNativeRows({manager:"homebrew",packages:[brew],truncated:false},"homebrew",{id:"curl",source:"formula",scope:"prefix"}),[brew]);
 assert.throws(()=>resolvedNativeRows({manager:"apt",packages:[apt],truncated:false},"apt",{id:"curl",source:"apt",scope:"user"}));
});
