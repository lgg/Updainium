import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {readFile,readdir,lstat,mkdir,writeFile,appendFile} from "node:fs/promises";
import {join,resolve} from "node:path";
import {execFileSync} from "node:child_process";
import {pathToFileURL} from "node:url";
import {verifyCheckout,validateArtifactProof,stableVersion,shaPattern} from "./release-gate.mjs";

const rawNames=["updainium.exe","updainium-cli.exe"];
const digestPattern=/^[a-f0-9]{64}$/;
export function packageName(version){
 assert.match(version??"",stableVersion);
 return "Updainium_"+version+"_x64_portable.zip";
}
export async function readArtifact(dir,name){
 assert.ok(typeof name==="string"&&/^[A-Za-z0-9_.-]+$/.test(name)&&name!=="."&&name!=="..","Invalid artifact name");
 const path=join(dir,name);
 const info=await lstat(path);
 assert.ok(info.isFile()&&info.size>0&&info.size<=256*1024*1024,"Invalid artifact: "+name);
 const bytes=await readFile(path);
 assert.equal(bytes.length,info.size,"Artifact size changed: "+name);
 return {bytes,digest:createHash("sha256").update(bytes).digest("hex")};
}
export async function readExact(dir,names){
 assert.deepEqual((await readdir(dir)).sort(),[...names].sort(),"Unexpected artifact contents");
 return new Map(await Promise.all(names.map(async name=>[name,await readArtifact(dir,name)])));
}
export function verifyRaw(files,env){
 for(const [name,expected] of [[rawNames[0],env.GUI_SHA256],[rawNames[1],env.CLI_SHA256]]){
  assert.match(expected??"",digestPattern);
  assert.equal(files.get(name)?.digest,expected,"Binary differs from build: "+name);
 }
}
export function verifyPackage(files,zip,env){
 validateArtifactProof(files,zip,env);
 assert.equal(files.get("SHA256SUMS").bytes.toString("utf8"),files.get(zip).digest+"  "+zip+"\n","Invalid checksum manifest");
}
export async function stageRaw(source,dest){
 await mkdir(dest);
 const files=new Map();
 for(const name of rawNames){
  const file=await readArtifact(source,name);
  await writeFile(join(dest,name),file.bytes,{flag:"wx"});
  files.set(name,file);
 }
 return {gui_sha256:files.get(rawNames[0]).digest,cli_sha256:files.get(rawNames[1]).digest};
}
export async function sealPackage(dir,zip){
 const files=await readExact(dir,[zip]);
 const hash=files.get(zip).digest;
 await writeFile(join(dir,"SHA256SUMS"),hash+"  "+zip+"\n",{flag:"wx"});
 return {zip_sha256:hash,checksums_sha256:(await readArtifact(dir,"SHA256SUMS")).digest};
}
const git=(...args)=>execFileSync("git",args,{encoding:"utf8"}).trim();
function checkout(env){
 if(process.argv[2]!=="preflight-output")assert.match(env.EXPECTED_TREE??"",shaPattern,"Missing independent source tree proof");
 const tree=verifyCheckout(git,env.GITHUB_SHA,env.EXPECTED_TREE||undefined);
 assert.match(tree,shaPattern);
 return tree;
}
async function outputs(fields){
 assert.ok(process.env.GITHUB_OUTPUT,"Missing Actions output file");
 for(const [name,value] of Object.entries(fields)){
  assert.match(name,/^[a-z_0-9]+$/);
  assert.ok(typeof value==="string"&&!/[\r\n]/.test(value),"Invalid job output");
 }
 await appendFile(process.env.GITHUB_OUTPUT,Object.entries(fields).map(([k,v])=>k+"="+v+"\n").join(""),"utf8");
}
function artifactName(prefix){
 const attempt=process.env.GITHUB_RUN_ATTEMPT;
 assert.match(attempt??"",/^[1-9]\d*$/);
 return prefix+"-"+attempt;
}
async function main(){
 const [command,dir,dest]=process.argv.slice(2);
 const env=process.env;
 const tree=checkout(env);
 const version=JSON.parse(await readFile("package.json","utf8")).version;
 const zip=packageName(version);
 switch(command){
  case "checkout":
   console.log("Exact clean checkout: "+tree);break;
  case "preflight-output":
   await outputs({tree,version});break;
  case "stage-raw":
   assert.ok(dir&&dest);
   await outputs({...await stageRaw(resolve(dir),resolve(dest)),tree,artifact_name:artifactName("updainium-windows-binaries")});break;
  case "check-raw":
   verifyRaw(await readExact(dir,rawNames),env);break;
  case "seal-package":
   await outputs({...await sealPackage(dir,zip),tree,artifact_name:artifactName("updainium-windows-release")});break;
  case "check-package":
   verifyPackage(await readExact(dir,[zip,"SHA256SUMS"]),zip,env);
   assert.equal(tree,env.VERIFIED_TREE,"Package proof belongs to another tree");break;
  default:throw Error("Unknown artifact command");
 }
}
if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url)await main();
