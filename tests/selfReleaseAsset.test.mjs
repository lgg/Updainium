import test from "node:test";
import assert from "node:assert/strict";
import {isSelfAliasSelection,selectSelfAlias} from "../src/lib/selfReleaseAsset.ts";
const repo="https://github.com/lgg/Updainium";
const source={url:repo,portableDirectory:"C:/Updainium",assetPattern:"^Updainium_.*_portable\\.zip$",assetPatternMode:"regex",assetExtension:".zip",assetArchitecture:"auto"};
const platform={os:"windows",arch:"x86_64"};
const digest="bf2643b842500e47a0fc28c629b03231ae70bf1af74b02567c4c471541024163";
const asset=(name,sha256=digest,tag="v2.0.1")=>({name,sha256,browser_download_url:`${repo}/releases/download/${tag}/${name}`});
const old=asset("Updainium_2.0.1_x64_portable.zip"),alias=asset("Updainium_x64_portable.zip");
const release=(assets,tag="v2.0.1")=>({assets,tag_name:tag,draft:false,prerelease:false});
test("actual v2.0.1 published aliases select the versioned filename deterministically",()=>{
 assert.equal(selectSelfAlias(source,release([alias,old]),platform,repo),old);
 assert.equal(selectSelfAlias(source,release([old]),platform,repo),old);
 assert.equal(selectSelfAlias(source,release([alias]),platform,repo),alias);
});
test("only the trusted running managed distribution may use alias selection",()=>{
 for(const bad of [{...source,url:"https://github.com/other/Updainium"},{...source,privateProvider:"github"},{...source,portableDirectory:undefined},{...source,assetPatternMode:"exact"}])assert.equal(isSelfAliasSelection(bad,platform,repo),false);
 assert.equal(isSelfAliasSelection(source,platform,undefined),false);
 assert.equal(isSelfAliasSelection(source,{os:"linux",arch:"x86_64"},repo),false);
});
test("alias digest, endpoint and duplicate ambiguity fail closed",()=>{
 for(const assets of [[old,{...alias,sha256:"a".repeat(64)}],[old,{...alias,sha256:undefined}],[old,alias,{...alias}],[old,{...alias,browser_download_url:old.browser_download_url}],[old,{...alias,integrityInvalid:true}]])assert.throws(()=>selectSelfAlias(source,release(assets),platform,repo));
});
test("new release and architecture use only their exact names and endpoints",()=>{
 const tag="v2.0.2",next=asset("Updainium_2.0.2_arm64_portable.zip",digest,tag),nextAlias=asset("Updainium_arm64_portable.zip",digest,tag);
 assert.equal(selectSelfAlias(source,release([nextAlias,next,old],tag),{os:"windows",arch:"aarch64"},repo),next);
});
