import test from "node:test";
import assert from "node:assert/strict";
import {mkdtemp,writeFile,mkdir,rm,readFile} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import {stageRaw,readExact,verifyRaw,sealPackage,verifyPackage,packageName,readArtifact} from "../scripts/release-artifacts.mjs";
const tree="a".repeat(40);
async function fixture(fn){
 const dir=await mkdtemp(join(tmpdir(),"updainium-proof-"));
 try{await fn(dir);}finally{await rm(dir,{recursive:true,force:true});}
}
test("binary checkpoint retains exact bytes and rejects corruption, extra or missing files",()=>fixture(async dir=>{
 const source=join(dir,"source"),dest=join(dir,"raw");await mkdir(source);
 await writeFile(join(source,"updainium.exe"),"gui");await writeFile(join(source,"updainium-cli.exe"),"cli");await writeFile(join(source,"unrelated.dll"),"not included");
 const proof=await stageRaw(source,dest);
 const env={GUI_SHA256:proof.gui_sha256,CLI_SHA256:proof.cli_sha256};
 const names=["updainium.exe","updainium-cli.exe"];
 verifyRaw(await readExact(dest,names),env);
 await assert.rejects(stageRaw(source,dest));
 await writeFile(join(dest,"updainium.exe"),"tampered");
 assert.throws(()=>verifyRaw(new Map(),env));
 const bad=await readExact(dest,names);assert.throws(()=>verifyRaw(bad,env));
 await writeFile(join(dest,"extra"),"extra");await assert.rejects(readExact(dest,names));
 await assert.rejects(readArtifact(dest,"../source/updainium.exe"));
}));
test("package checkpoint independently binds ZIP and SHA256SUMS",()=>fixture(async dir=>{
 const zip=packageName("3.4.5");
 assert.equal(zip,"Updainium_x64_portable.zip");assert.equal(packageName("2.0.1"),zip);
 await writeFile(join(dir,zip),"zip fixture");
 const proof=await sealPackage(dir,zip);
 const env={VERIFIED_TREE:tree,VERIFIED_ZIP_SHA256:proof.zip_sha256,VERIFIED_CHECKSUMS_SHA256:proof.checksums_sha256};
 const names=[zip,"SHA256SUMS"];
 verifyPackage(await readExact(dir,names),zip,env);
 assert.equal(await readFile(join(dir,"SHA256SUMS"),"utf8"),proof.zip_sha256+"  "+zip+"\n");
 await assert.rejects(sealPackage(dir,zip));
 await writeFile(join(dir,"SHA256SUMS"),"forged");
 const forged=await readExact(dir,names);assert.throws(()=>verifyPackage(forged,zip,env));
 assert.throws(()=>verifyPackage(forged,zip,{...env,VERIFIED_CHECKSUMS_SHA256:forged.get("SHA256SUMS").digest}));
 assert.throws(()=>packageName("3.4.5-beta"));
 assert.throws(()=>packageName("3.4.5\n"));
}));
