import test from "node:test";
import assert from "node:assert/strict";
import { privateAssetUrl, privateArgs, privateRepositoryUrl } from "../src/lib/privateAccess.ts";
import { createBackup } from "../src/lib/backup.ts";
import { resolveProvider } from "../src/lib/providers/registry.ts";

test("private GitHub assets must use the exact repository's numeric API asset URL",()=>{
  const source={url:"https://github.com/Owner/Repo",privateProvider:"github"};
  const asset={browser_download_url:"https://github.com/Owner/Repo/releases/download/v1/app.zip",apiUrl:"https://api.github.com/repos/owner/repo/releases/assets/123"};
  assert.equal(privateAssetUrl(source,asset),asset.apiUrl);
  assert.equal(privateAssetUrl(source,{...asset,apiUrl:"https://api.github.com/repos/owner/other/releases/assets/123"}),undefined);
  assert.equal(privateAssetUrl(source,{...asset,apiUrl:asset.apiUrl+"?token=secret"}),undefined);
  assert.deepEqual(privateArgs({url:source.url}),{});
});
test("private GitLab and Gitea match exact origin, repository and binary paths",()=>{
  const source={url:"https://git.example:8443/group/sub/repo",privateProvider:"gitlab"};
  const url=source.url+"/-/releases/v1/downloads/app.zip";
  assert.equal(privateAssetUrl(source,{browser_download_url:url}),url);
  assert.equal(privateAssetUrl(source,{browser_download_url:url.replace(":8443","")}),undefined);
  assert.equal(resolveProvider(source.url,"gitlab").reference.repositoryPath,"group/sub/repo");
  const forge={url:"https://forge.example/owner/repo",privateProvider:"gitea"};
  assert.equal(resolveProvider(forge.url,"gitea").provider.releaseApiUrls(resolveProvider(forge.url,"gitea").reference).length,1);
});
test("backup preserves private source type but not credential fields",()=>{
  const backup=createBackup({sources:[{id:"a",repo:"a/b",url:"https://github.com/a/b",privateProvider:"github",token:"secret"}],backgroundEnabled:false});
  assert.equal(backup.sources[0].privateProvider,"github");assert.ok(!JSON.stringify(backup).includes("secret"));
});

test("public assets must be valid HTTPS URLs without embedded credentials",()=>{
  const source={url:"https://github.com/a/b"};
  for(const url of ["http://example.com/a.exe","https://user:pass@example.com/a.exe","https://example.com/a.exe?token=secret","https://example.com/a.exe#fragment","not-a-url"])assert.equal(privateAssetUrl(source,{browser_download_url:url}),undefined);
  assert.equal(privateAssetUrl(source,{browser_download_url:"https://example.com/a.exe?download=1"}),"https://example.com/a.exe?download=1");
});

test("private Gitea assets prefer exact scoped metadata endpoints and reject global attachment URLs",()=>{
  const source={url:"https://forge.example/owner/repo",privateProvider:"gitea"};
  const asset={browser_download_url:"https://forge.example/owner/repo/releases/download/v1/app.zip",apiUrl:"https://forge.example/api/v1/repos/owner/repo/releases/7/assets/2"};
  assert.equal(privateAssetUrl(source,asset),asset.apiUrl);
  assert.equal(privateAssetUrl(source,{browser_download_url:asset.browser_download_url}),asset.browser_download_url);
  for(const apiUrl of ["https://forge.example/api/v1/repos/owner/other/releases/7/assets/2","https://forge.example/api/v1/repos/owner/repo/releases/0/assets/2","https://forge.example/api/v1/repos/owner/repo/releases/9223372036854775808/assets/2","https://forge.example/attachments/550e8400-e29b-41d4-a716-446655440000",asset.apiUrl+"?token=secret"]){
    assert.equal(privateAssetUrl(source,{...asset,apiUrl}),undefined);
  }
});


test("private credentials cannot be associated with an incompatible provider host or empty URL delimiters",()=>{
 assert.ok(privateRepositoryUrl("https://github.com/owner/project","github"));
 assert.ok(privateRepositoryUrl("https://git.example/group/subgroup/project","gitlab"));
 assert.ok(privateRepositoryUrl("https://git.example:8443/user/project","gitea"));
 for(const provider of ["gitlab","gitea"]){
  for(const host of ["github.com","api.github.com"]){
   assert.equal(privateRepositoryUrl("https://"+host+"/owner/project",provider),undefined);
   assert.throws(()=>privateArgs({url:"https://"+host+"/owner/project",privateProvider:provider}));
  }
 }
 for(const suffix of ["?","#","?token=synthetic","#fragment"]){
  assert.equal(privateRepositoryUrl("https://github.com/owner/project"+suffix,"github"),undefined);
 }
});
