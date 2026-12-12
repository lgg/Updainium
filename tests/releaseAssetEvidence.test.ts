import {test} from "node:test";
import assert from "node:assert/strict";
import {publishedIntegrity,safeReleaseAssets} from "../src/lib/releaseAssetEvidence.ts";
const digest="a".repeat(64);
const source={url:"https://github.com/a/b"};
const binary={name:"app.exe",browser_download_url:"https://example.com/app.exe"};
test("published integrity distinguishes unavailable, exact, malformed and conflicting evidence",()=>{
 assert.deepEqual(publishedIntegrity({}),{});
 assert.deepEqual(publishedIntegrity({digest:null,sha256:null}),{});
 assert.deepEqual(publishedIntegrity({digest:"sha256:"+digest.toUpperCase(),sha256:digest}),{sha256:digest});
 for(const v of [{digest:""},{sha256:123},{digest:digest+"\n"},{digest:"sha256:bad"},{digest,sha256:"b".repeat(64)}]){
  assert.deepEqual(publishedIntegrity(v),{integrityInvalid:true});
 }
});
test("unsafe checksum or duplicate identities cannot publish an install candidate",()=>{
 assert.deepEqual(safeReleaseAssets(source,[binary]),[binary]);
 assert.deepEqual(safeReleaseAssets(source,[{...binary,integrityInvalid:true}]),[]);
 assert.deepEqual(safeReleaseAssets(source,[{...binary,sha256:"bad"}]),[]);
 assert.deepEqual(safeReleaseAssets(source,[{...binary,name:"dir/app.exe"}]),[]);
 assert.deepEqual(safeReleaseAssets(source,[binary,{...binary,name:"APP.EXE",browser_download_url:"https://example.com/other.exe",integrityInvalid:true}]),[]);
 assert.deepEqual(safeReleaseAssets(source,[binary,{...binary,name:"other.exe",browser_download_url:"https://example.com:443/app.exe"}]),[]);
});
test("private endpoint and canonical browser aliases remain independently unambiguous",()=>{
 const privateSource={...source,privateProvider:"github" as const};
 const first={...binary,apiUrl:"https://api.github.com/repos/a/b/releases/assets/1"};
 const second={...first,name:"other.exe",browser_download_url:"https://example.com:443/app.exe",apiUrl:"https://api.github.com/repos/a/b/releases/assets/2"};
 assert.deepEqual(safeReleaseAssets(privateSource,[first]),[first]);
 assert.deepEqual(safeReleaseAssets(privateSource,[first,second]),[]);
});

test("missing or unscoped sibling identities cannot hide duplicate names or endpoints",()=>{
  assert.deepEqual(safeReleaseAssets(source,[binary,{name:"APP.EXE",browser_download_url:""}]),[]);
  assert.deepEqual(safeReleaseAssets(source,[binary,{name:"",browser_download_url:binary.browser_download_url}]),[]);
  assert.deepEqual(safeReleaseAssets(source,[binary,{name:"APP.EXE",browser_download_url:"http://example.com/other.exe"}]),[]);
  const privateSource={...source,privateProvider:"github" as const};
  const asset={...binary,apiUrl:"https://api.github.com/repos/a/b/releases/assets/1"};
  assert.deepEqual(safeReleaseAssets(privateSource,[asset,{...binary,apiUrl:"https://api.github.com/repos/a/other/releases/assets/2"}]),[]);
  assert.deepEqual(safeReleaseAssets(privateSource,[asset,{name:"other.exe",browser_download_url:"",apiUrl:asset.apiUrl}]),[]);
  assert.deepEqual(safeReleaseAssets(source,Array.from({length:1001},(_,i)=>({...binary,name:i+".exe",browser_download_url:"https://example.com/"+i}))),[]);
});
