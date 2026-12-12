import test from "node:test";
import assert from "node:assert/strict";
import {privateAssetUrl,privateArgs} from "../src/lib/privateAccess.ts";

test("private endpoints require an exact canonical HTTPS repository identity",()=>{
 const asset={browser_download_url:"https://github.com/owner/repo/releases/download/v1/app.zip",apiUrl:"https://api.github.com/repos/owner/repo/releases/assets/123"};
 const source={url:"https://github.com/Owner/Repo",privateProvider:"github"};
 assert.equal(privateAssetUrl(source,asset),asset.apiUrl);
 for(const url of ["https://github.com/owner/repo?x=1","https://user@github.com/owner/repo","http://github.com/owner/repo","https://github.com/owner/repo/releases","https://github.com/owner//repo","https://github.com/owner/repo#tag"]){
  assert.equal(privateAssetUrl({...source,url},asset),undefined,url);
 }
 for(const provider of ["",null,"other"]){
  assert.equal(privateAssetUrl({...source,privateProvider:provider},asset),undefined);
  assert.throws(()=>privateArgs({...source,privateProvider:provider}));
 }
 assert.deepEqual(privateArgs({url:source.url}),{});
});
test("private forge paths reject double encoding and path escape sequences",()=>{
 const source={url:"https://git.example/group/sub/repo",privateProvider:"gitlab"};
 const root=source.url+"/-/releases/v1/downloads/";
 assert.equal(privateAssetUrl(source,{browser_download_url:root+"app%20name.zip"}),root+"app%20name.zip");
 for(const tail of ["%252e%252e/app.zip","%5cother.zip","%00app.zip","app.zip?token=secret"]){
  assert.equal(privateAssetUrl(source,{browser_download_url:root+tail}),undefined);
 }
});

test("private GitHub asset identifiers must be positive bounded integers",()=>{
 const source={url:"https://github.com/owner/repo",privateProvider:"github"};
 const browser_download_url=source.url+"/releases/download/v1/app.zip";
 for(const id of ["0","001","9223372036854775808","9".repeat(200)])assert.equal(privateAssetUrl(source,{browser_download_url,apiUrl:"https://api.github.com/repos/owner/repo/releases/assets/"+id}),undefined);
 assert.equal(privateAssetUrl(source,{browser_download_url,apiUrl:"https://api.github.com/repos/owner/repo/releases/assets/9223372036854775807"}),"https://api.github.com/repos/owner/repo/releases/assets/9223372036854775807");
 assert.throws(()=>privateArgs({...source,url:source.url+"/releases"}));
});
