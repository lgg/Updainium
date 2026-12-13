import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {execFileSync,spawnSync} from "node:child_process";
import {readFile,mkdir,mkdtemp,writeFile,rm,readdir} from "node:fs/promises";
import {join,resolve} from "node:path";
import {tmpdir} from "node:os";
import {pathToFileURL} from "node:url";

export const repository="lgg/Updainium",workflowId=451685459;
export const workflowPath=".github/workflows/audit-candidate.yml";
export const legacyWorkflow="baf5c256d8ca9aea671f0d10bb411fc45a8f55d4";
const migrationWorkflow="b1089297014189bb3134b6c46c8c5f4759021958";
const sha=/^[a-f0-9]{40}$/,digest=/^[a-f0-9]{64}$/;
export const suites=["portable","cli","ghost","reclaim"];
export const testGroups=["app","contracts","site"];
const contractTests=new Set(["tests/releaseArtifacts.test.mjs","tests/releaseGate.test.mjs","tests/releaseWorkflow.test.mjs","tests/ciEvidence.test.mjs","tests/dependencyReview.test.mjs"]);
const siteTests=new Set(["tests/site.test.mjs","tests/site-source.test.mjs"]);
const integrationTests=new Set(["tests/portable-windows.ps1","tests/external-cli-windows.ps1","tests/ghost-zip-integration.ps1"]);
const ciScripts=new Set(["scripts/ci-evidence.mjs","scripts/release-artifacts.mjs","scripts/release-gate.mjs","scripts/publish-windows-release.mjs","scripts/verify-cli.mjs","scripts/native-coverage.ps1","scripts/check-windows-runner.ps1","scripts/package-windows-portable.ps1","scripts/compile-windows-portable.ps1","scripts/dependency-review.mjs","scripts/distribution-notices.mjs","scripts/distribution-notices-data.json","scripts/package-unix-cli.sh"]);
const siteScripts=new Set(["scripts/build-site.mjs","scripts/site-source.mjs"]);
const isRequest=p=>/^\.github\/(?:audit-ci|release|ci)-request\.json$/.test(p);
const isDoc=p=>p.startsWith("docs/")||/^[^/]+\.md$/i.test(p)||p==="SECURITY_CONTACTS";
const isGithub=p=>p.startsWith(".github/");
const isSite=p=>p.startsWith("site/")||siteScripts.has(p);
const isTest=p=>/^(?:src|tests)\/.*\.(?:test|spec)\.(?:js|mjs|cjs|ts|mts|cts)$/.test(p);
const isTests=p=>p.startsWith("tests/")||isTest(p);
const isRuntime=p=>!isDoc(p)&&!isGithub(p)&&!isSite(p)&&!isTests(p)&&!ciScripts.has(p);
export function testGroup(path){
 if(!isTest(path))return undefined;
 return contractTests.has(path)?"contracts":siteTests.has(path)?"site":"app";
}
export function inputIncludes(stage,p){
 if(isRequest(p))return false;
 const runtime=isRuntime(p)||p==="LEGAL.md";
 switch(stage){
 case "security": return ["package.json","package-lock.json","src-tauri/Cargo.toml","src-tauri/Cargo.lock","scripts/dependency-review.mjs"].includes(p);
 case "app": return runtime||testGroup(p)==="app"||p.startsWith("tests/")&&!isTest(p)&&!integrationTests.has(p);
 case "native": return runtime&&(!p.startsWith("src/")||!/[.](?:ts|tsx|js|jsx|svelte|css|html)$/i.test(p))||p.startsWith("tests/")&&!isTest(p)&&!integrationTests.has(p)||p==="scripts/native-coverage.ps1"||p==="scripts/check-windows-runner.ps1";
 case "build": return runtime||p==="scripts/distribution-notices.mjs"||p==="scripts/distribution-notices-data.json"||p==="scripts/compile-windows-portable.ps1"||p==="scripts/check-windows-runner.ps1";
 case "package": return inputIncludes("build",p)||p==="scripts/package-windows-portable.ps1"||p==="scripts/release-artifacts.mjs";
 case "contracts": return isGithub(p)||ciScripts.has(p)||contractTests.has(p)||["package.json","package-lock.json","src-tauri/Cargo.toml","src-tauri/Cargo.lock","src-tauri/tauri.conf.json"].includes(p);
 case "site": return isDoc(p)||isSite(p)||siteTests.has(p)||p.startsWith("static/")||p==="package.json"||p==="package-lock.json";
 case "portable":case "reclaim":case "cli":case "ghost":
   return inputIncludes("build",p)||p===({portable:"tests/portable-windows.ps1",reclaim:"tests/portable-windows.ps1",cli:"tests/external-cli-windows.ps1",ghost:"tests/ghost-zip-integration.ps1"}[stage])||p.startsWith("tests/")&&!isTest(p)&&!integrationTests.has(p);
 default: throw Error("Unknown CI stage: "+stage);
 }
}
export function fingerprint(entries,stage){
 const rows=entries.filter(e=>e.type!=="tree"&&inputIncludes(stage,e.path)).map(e=>{
  assert.match(e.sha,sha);assert.ok(typeof e.path==="string"&&typeof e.mode==="string");
  return [e.path,e.mode,e.sha];
 }).sort((a,b)=>a[0]<b[0]?-1:a[0]>b[0]?1:0);
 assert.ok(rows.length,"Missing inputs for "+stage);
 assert.equal(new Set(rows.map(r=>r[0])).size,rows.length,"Duplicate tree paths");
 return createHash("sha256").update(JSON.stringify(["windows-2022","x86_64-pc-windows-msvc","stable",stage,rows])).digest("hex");
}
export function localEntries(){
 const rows=execFileSync("git",["ls-tree","-r","-z","HEAD"],{encoding:"utf8",maxBuffer:16*1024*1024}).split("\0").filter(Boolean);
 return rows.map(row=>{
  const m=row.match(/^(\d+) (\w+) ([a-f0-9]{40})\t([\s\S]+)$/);assert.ok(m,"Invalid Git entry");
  return {mode:m[1],type:m[2],sha:m[3],path:m[4]};
 });
}
const fileSha=(entries,path)=>entries.find(e=>e.path===path)?.sha;
function recipe(source,name){
 if(typeof source!=="string")return null;
 const text=source.replaceAll("\r\n","\n"),start=text.indexOf("\njobs:\n");
 if(start<0)return null;
 const head=text.slice(0,start);
 const env=head.match(/^env:\n([\s\S]*?)(?=^\S|(?![\s\S]))/m)?.[0]??"";
 const body=text.slice(start);
 const match=[...body.matchAll(/^  ([a-z]+):\n([\s\S]*?)(?=^  [a-z]+:\n|(?![\s\S]))/gm)].find(m=>m[1]===name);
 return match?JSON.stringify([env,match[0]]):null;
}
export function sameRecipe(current,old,name){
 const a=recipe(current,name),b=recipe(old,name);
 return a!==null&&a===b;
}
export function latestJobs(rows){
 const latest=new Map();
 for(const row of rows){
  if(typeof row.name!=="string"||!Number.isSafeInteger(row.id))continue;
  const previous=latest.get(row.name);
  if(!previous||(row.run_attempt??0)>(previous.run_attempt??0)||((row.run_attempt??0)===(previous.run_attempt??0)&&row.id>previous.id))latest.set(row.name,row);
 }
 return [...latest.values()];
}
const job=(jobs,name)=>jobs.find(j=>j.name===name&&j.conclusion==="success");
const passed=(j,name)=>j?.steps?.some(s=>s.name===name&&s.conclusion==="success")===true;
const artifactName={raw:"updainium-windows-binaries-",package:"updainium-windows-release-"};
export function artifactFor(run,j,artifacts,kind){
 if(!j)return null;
 const attempt=j.run_attempt??run.run_attempt;
 if(!Number.isSafeInteger(attempt)||attempt<1)return null;
 const matches=artifacts.filter(a=>a.name===artifactName[kind]+attempt&&!a.expired&&Number.isSafeInteger(a.id)&&a.id>0&&Number.isSafeInteger(a.size_in_bytes)&&a.size_in_bytes>0&&a.size_in_bytes<=512*1024*1024&&/^sha256:[a-f0-9]{64}$/.test(a.digest??""));
 if(matches.length!==1)return null;
 const a=matches[0];
 if(a.workflow_run&&(a.workflow_run.id!==run.id||a.workflow_run.head_sha!==run.head_sha))return null;
 return {run:run.id,id:a.id,digest:a.digest,size:a.size_in_bytes,head:run.head_sha};
}
export function eligibleRun(run){
 return run.workflow_id===workflowId&&run.path===workflowPath&&run.event==="push"&&run.status==="completed"&&run.actor?.login==="lgg"&&(!run.triggering_actor||run.triggering_actor.login==="lgg")&&run.head_repository?.full_name===repository&&
  (run.head_branch==="audit/fix-29"||/^release\/v\d+\.\d+\.\d+$/.test(run.head_branch??""))&&sha.test(run.head_sha??"")&&Number.isSafeInteger(run.id)&&run.id>0;
}
export function makePlan(current,history,currentSource,legacyReferenceSource,now=Date.now()){
 const keys=Object.fromEntries(["app","native","build","package","contracts","site","security",...suites].map(s=>[s,fingerprint(current,s)]));
 const result={app:null,native:null,contracts:null,site:null,security:null,securityCheckedAt:null,raw:null,package:null,suites:[],keys};
 const currentWorkflow=fileSha(current,workflowPath),currentPlanner=fileSha(current,"scripts/ci-evidence.mjs");
 let best=-1;
 for(const {run,entries,jobs,artifacts,workflowSource} of history){
  if(!eligibleRun(run))continue;
  const legacy=fileSha(entries,workflowPath)===legacyWorkflow;
  const equalWorkflow=fileSha(entries,workflowPath)===currentWorkflow;
  const legacyCompatible=name=>legacy&&(currentWorkflow===legacyWorkflow||currentWorkflow===migrationWorkflow||sameRecipe(currentSource,legacyReferenceSource,name));
  const compatible=name=>legacyCompatible(name)||equalWorkflow||sameRecipe(currentSource,workflowSource,name);
  const trustedReuse=compatible("preflight")&&!!currentPlanner&&fileSha(entries,"scripts/ci-evidence.mjs")===currentPlanner;
  if(!legacy&&!equalWorkflow&&!workflowSource)continue;
  const same=s=>fingerprint(entries,s)===keys[s];
  if(!job(jobs,"Verify exact authorized audit candidate"))continue;
  const security=job(jobs,"Locked dependency advisory and license evidence");
  const checked=Date.parse(security?.completed_at??"");
  if(!result.security&&same("security")&&compatible("security")&&passed(security,"Review complete locked dependency graph")&&passed(security,"Retain dependency evidence")&&Number.isFinite(checked)&&checked<=now&&now-checked<=24*60*60*1000){result.security=run.id;result.securityCheckedAt=checked;}
  const front=jobs.find(j=>j.name==="Frontend typecheck and tests"&&["success","failure"].includes(j.conclusion));
  for(const [stage,actual,reused] of [["app","Run application JavaScript tests","Reuse application checks"],["contracts","Run release contract tests","Reuse release contracts"],["site","Run website contract tests","Reuse website contracts"]]){
   const legacyProof=legacyCompatible("frontend")&&passed(front,"Typecheck frontend")&&passed(front,"Run JavaScript tests once with coverage");
   const modernProof=compatible("frontend")&&(passed(front,actual)||trustedReuse&&passed(front,reused))&&(stage!=="app"||passed(front,"Typecheck frontend")||trustedReuse&&passed(front,reused));
   if(!result[stage]&&same(stage)&&(legacyProof||modernProof))result[stage]=run.id;
  }
  const native=job(jobs,"Native Windows tests and safety probes");
  if(!result.native&&same("native")&&compatible("native")&&passed(native,"Execute native tests once with coverage"))result.native=run.id;
  const build=job(jobs,"Compile once and retain exact binaries");
  const buildProof=compatible("build")&&(passed(build,"Compile Windows x64 only")||trustedReuse&&passed(build,"Restore previously compiled binaries"))&&passed(build,"Preserve compiled binaries before packaging");
  if(!result.raw&&same("build")&&buildProof){
   result.raw=artifactFor(run,build,artifacts,"raw");
  }
  const pack=job(jobs,"Package and retain verified portable ZIP");
  if(!same("package")||!compatible("package")||!(buildProof&&passed(pack,"Package verified binaries without compilation")||trustedReuse&&passed(pack,"Restore previously verified ZIP"))||!passed(pack,"Preserve ZIP before integration tests"))continue;
  const candidate=artifactFor(run,pack,artifacts,"package");if(!candidate)continue;
  const verified=suites.filter(s=>{
   const j=job(jobs,"Integration ("+s+")");
   return !!(pack.completed_at&&j?.started_at&&j.started_at>=pack.completed_at)&&same(s)&&compatible("integration")&&(passed(j,"Verify and test exact downloadable ZIP")||trustedReuse&&passed(j,"Reuse integration result"));
  });
  if(verified.length>best){best=verified.length;result.package=candidate;result.suites=verified;}
 }
 result.packageComplete=!!result.package&&suites.every(s=>result.suites.includes(s));
 return result;
}
export function publicationReady(plan,now=Date.now()){
 const checked=plan.securityCheckedAt;
 return !!(plan.app&&plan.native&&plan.contracts&&plan.security&&Number.isFinite(checked)&&checked<=now&&now-checked<=24*60*60*1000&&plan.package&&suites.every(s=>plan.suites.includes(s)));
}
async function request(path){
 const token=process.env.GH_TOKEN;assert.ok(token,"Missing Actions read token");
 assert.ok(path.startsWith("/repos/"+repository+"/"),"Unexpected API path");
 const response=await fetch("https://api.github.com"+path,{redirect:"error",signal:AbortSignal.timeout(60000),headers:{Authorization:"Bearer "+token,Accept:"application/vnd.github+json","X-GitHub-Api-Version":"2022-11-28","User-Agent":"Updainium-ci-evidence"}});
 if(!response.ok)throw Error("GitHub evidence API "+response.status+": "+path);
 return response.json();
}
const root="/repos/"+repository;
async function entriesAt(head){
 assert.match(head,sha);
 const commit=await request(root+"/git/commits/"+head);
 const result=await request(root+"/git/trees/"+commit.tree.sha+"?recursive=1");
 assert.equal(result.truncated,false,"Incomplete source tree");
 return result.tree;
}
async function historyRecord(run,currentWorkflow){
 const [entries,first,artifacts]=await Promise.all([entriesAt(run.head_sha),request(root+"/actions/runs/"+run.id+"/jobs?filter=all&per_page=100&page=1"),request(root+"/actions/runs/"+run.id+"/artifacts?per_page=100")]);
 assert.ok(first.total_count<=300&&artifacts.total_count<=100,"Incomplete CI evidence");
 const all=[...first.jobs];
 for(let page=2;page<=Math.ceil(first.total_count/100);page++){
  const more=await request(root+"/actions/runs/"+run.id+"/jobs?filter=all&per_page=100&page="+page);all.push(...more.jobs);
 }
 let workflowSource;
 const old=fileSha(entries,workflowPath);
 if(old&&old!==currentWorkflow&&old!==legacyWorkflow){
  const blob=await request(root+"/git/blobs/"+old);
  assert.equal(blob.encoding,"base64");assert.ok(blob.size<256*1024);
  workflowSource=Buffer.from(blob.content,"base64").toString("utf8");
 }
 return {run,entries,jobs:latestJobs(all),artifacts:artifacts.artifacts,workflowSource};
}
async function validateNativeDependencies(entries){
 // Rust's embedded cross-language inputs must be covered by the native key.
 // New literal include paths outside the classified scope fail closed.
 for(const row of entries.filter(e=>e.path.startsWith("src-tauri/")&&e.path.endsWith(".rs"))){
  const source=await readFile(row.path,"utf8");
  for(const match of source.matchAll(/include_(?:str|bytes)!\s*\(\s*"([^"]+)"\s*\)/g)){
   const parent=row.path.slice(0,row.path.lastIndexOf("/"));
   const path=join(parent,match[1]).replaceAll("\\","/");
   if(path.startsWith("../")||!inputIncludes("native",path))throw Error("Unclassified Rust include dependency: "+row.path+" -> "+path);
  }
 }
}
async function planCurrent(){
 assert.equal(process.env.GITHUB_REPOSITORY,repository);
 const current=localEntries(),history=[],seen=new Set(),currentSource=await readFile(workflowPath,"utf8");
 const currentWorkflow=fileSha(current,workflowPath);
 let legacyReferenceSource;
 if(currentWorkflow!==legacyWorkflow&&currentWorkflow!==migrationWorkflow){
  const blob=await request(root+"/git/blobs/"+migrationWorkflow);
  assert.equal(blob.encoding,"base64");assert.ok(blob.size<256*1024);
  legacyReferenceSource=Buffer.from(blob.content,"base64").toString("utf8");
 }
 await validateNativeDependencies(current);
 const read=async run=>{
  if(seen.has(run.id)||run.id===Number(process.env.GITHUB_RUN_ID)||!eligibleRun(run))return;
  seen.add(run.id);history.push(await historyRecord(run,currentWorkflow));
 };
 if(process.env.VERIFICATION_RUN){
  assert.match(process.env.VERIFICATION_RUN,/^[1-9]\d*$/);
  await read(await request(root+"/actions/runs/"+process.env.VERIFICATION_RUN));
 }
 for(let page=1;page<=3;page++){
  const list=await request(root+"/actions/workflows/"+workflowId+"/runs?event=push&status=completed&per_page=30&page="+page);
  for(const run of list.workflow_runs){
   await read(run);
   const p=makePlan(current,history,currentSource,legacyReferenceSource);
   if(publicationReady(p)&&p.contracts&&p.site)return p;
  }
  if(list.workflow_runs.length<30)break;
 }
 return makePlan(current,history,currentSource,legacyReferenceSource);
}
async function emit(fields){
 const path=process.env.GITHUB_OUTPUT;assert.ok(path);
 const data=Object.entries(fields).map(([k,v])=>k+"="+String(v)+"\n").join("");
 const {appendFile}=await import("node:fs/promises");await appendFile(path,data,"utf8");
}
export function verifyArchive(bytes,proof){
 assert.equal(bytes.length,proof.size,"Artifact archive size changed");
 assert.equal("sha256:"+createHash("sha256").update(bytes).digest("hex"),proof.digest,"Artifact archive digest changed");
}
async function restore(kind,dest,proof){
 assert.ok(["raw","package"].includes(kind)&&proof&&Number.isSafeInteger(proof.id)&&proof.id>0&&Number.isSafeInteger(proof.run)&&proof.run>0);
 const fresh=await request(root+"/actions/artifacts/"+proof.id);
 assert.equal(fresh.id,proof.id);assert.equal(fresh.expired,false);assert.equal(fresh.digest,proof.digest);assert.equal(fresh.size_in_bytes,proof.size);
 if(fresh.workflow_run){assert.equal(fresh.workflow_run.id,proof.run);assert.equal(fresh.workflow_run.head_sha,proof.head);}
 const token=process.env.GH_TOKEN;
 const response=await fetch("https://api.github.com"+root+"/actions/artifacts/"+proof.id+"/zip",{redirect:"manual",signal:AbortSignal.timeout(60000),headers:{Authorization:"Bearer "+token,Accept:"application/vnd.github+json","User-Agent":"Updainium-ci-evidence"}});
 assert.equal(response.status,302,"Expected signed artifact download URL");
 const url=new URL(response.headers.get("location"));assert.equal(url.protocol,"https:");
 assert.equal(url.username+url.password,"");
 const download=await fetch(url,{redirect:"error",signal:AbortSignal.timeout(120000)});
 assert.ok(download.ok,"Artifact download failed");
 const bytes=Buffer.from(await download.arrayBuffer());verifyArchive(bytes,proof);
 const dir=await mkdtemp(join(tmpdir(),"updainium-evidence-"));
 try{
  const archive=join(dir,"artifact.zip");await writeFile(archive,bytes);
  const names=kind==="raw"?["updainium.exe","updainium-cli.exe"]:["Updainium_x64_portable.zip","SHA256SUMS"];
  await mkdir(dest,{recursive:false});
  const script="Add-Type -AssemblyName System.IO.Compression.FileSystem; $ErrorActionPreference='Stop'; $z=[IO.Compression.ZipFile]::OpenRead($env:CI_ARCHIVE); try { $expected=@($env:CI_NAMES.Split(',')); $actual=@($z.Entries | ForEach-Object {$_.FullName}); if ($actual.Count -ne $expected.Count -or @(Compare-Object $actual $expected -CaseSensitive).Count -ne 0) { throw 'Unexpected evidence artifact entries' }; foreach($entry in $z.Entries){ [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,(Join-Path $env:CI_DEST $entry.FullName),$false) } } finally {$z.Dispose()}";
  execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command",script],{stdio:"inherit",env:{...process.env,CI_ARCHIVE:archive,CI_NAMES:names.join(","),CI_DEST:resolve(dest)}});
  assert.deepEqual((await readdir(dest)).sort(),names.sort());
 }finally{await rm(dir,{recursive:true,force:true});}
}
async function runTests(group){
 assert.ok(testGroups.includes(group));
 const files=localEntries().map(e=>e.path).filter(p=>testGroup(p)===group);
 assert.ok(files.length,"No tests for "+group);
 // Explicit arguments avoid glob differences between shells and preserve Node's per-file process isolation.
 const result=spawnSync(process.execPath,["--test","--experimental-test-coverage","--test-timeout=60000","--test-concurrency=4",...files],{stdio:"inherit"});
 if(result.error)throw result.error;
 assert.equal(result.status,0,"Test group failed: "+group);
}
async function main(){
 const [command,arg,dest]=process.argv.slice(2);
 switch(command){
 case "plan":{
  const plan=await planCurrent();console.log(JSON.stringify(plan,null,2));
  await emit({plan:JSON.stringify(plan)});break;
 }
 case "require-published-proof":{
  const plan=await planCurrent();
  assert.ok(publicationReady(plan),"No compatible successfully tested portable ZIP. Run verification for changed inputs only, then publish the existing artifact.");
  console.log("Reuse verified ZIP from run "+plan.package.run+", artifact "+plan.package.id);
  await emit({plan:JSON.stringify(plan)});break;
 }
 case "restore":{const plan=JSON.parse(process.env.CI_PLAN??"null");await restore(arg,dest,plan[arg]);break;}
 case "adopt-package":{
  const {readExact,packageName}=await import("./release-artifacts.mjs");
  const {verifyCheckout}=await import("./release-gate.mjs");
  const git=(...args)=>execFileSync("git",args,{encoding:"utf8"}).trim();
  const tree=verifyCheckout(git,process.env.GITHUB_SHA,process.env.EXPECTED_TREE);
  const version=JSON.parse(await readFile("package.json","utf8")).version,zip=packageName(version);
  const files=await readExact(arg,[zip,"SHA256SUMS"]);
  const zipHash=files.get(zip).digest,checksums=files.get("SHA256SUMS");
  assert.equal(checksums.bytes.toString("utf8"),zipHash+"  "+zip+"\n","Reused ZIP checksum mismatch");
  const attempt=process.env.GITHUB_RUN_ATTEMPT;assert.match(attempt??"",/^[1-9]\d*$/);
  await emit({zip_sha256:zipHash,checksums_sha256:checksums.digest,tree,artifact_name:"updainium-windows-release-"+attempt});break;
 }
 case "test":await runTests(arg);break;
 default:throw Error("Unknown evidence command");
 }
}
if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url)await main();
