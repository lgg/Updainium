import {execFileSync} from "node:child_process";
import {mkdirSync,writeFileSync,readFileSync,appendFileSync} from "node:fs";
import {join} from "node:path";
import {createHash} from "node:crypto";
import assert from "node:assert/strict";
import {inputDigest,auditPath} from "./verified-windows-inputs.mjs";
const repo="lgg/Updainium",sha=process.env.GITHUB_SHA;
const mode=process.argv[2],dir=process.argv[3];
assert.ok(["probe","download"].includes(mode));
assert.equal(process.env.GITHUB_REPOSITORY,repo);
assert.match(sha??"",/^[a-f0-9]{40}$/);
const gh=(...args)=>execFileSync("gh",args,{encoding:"utf8",maxBuffer:32*1024*1024});
const api=path=>JSON.parse(gh("api","repos/"+repo+path));
const git=(...args)=>execFileSync("git",args,{encoding:"utf8",maxBuffer:32*1024*1024});
const list=path=>gh("api","repos/"+repo+path,"--paginate","--jq",".workflow_runs[] | @json").trim().split("\n").filter(Boolean).map(JSON.parse);
function rows(path,key){return gh("api","repos/"+repo+path,"--paginate","--jq","."+key+"[] | @json").trim().split("\n").filter(Boolean).map(JSON.parse);}
function ensure(ref){try{git("cat-file","-e",ref+"^{commit}");}catch{git("fetch","--no-tags","origin",ref);}}
const digest=inputDigest(sha);
const request=mode==="download"?JSON.parse(readFileSync(".github/release-request.json","utf8")):{};
const selected=request.verifiedRunId;
if(selected!==undefined)assert.match(String(selected),/^[1-9]\d*$/);
const workflow=api("/actions/workflows/audit-candidate.yml");
const runs=selected?[api("/actions/runs/"+selected)]:list("/actions/workflows/audit-candidate.yml/runs?status=success&event=push&per_page=100");
const required=["Verify exact authorized audit candidate","Frontend typecheck and tests","Native Windows tests and safety probes","Compile once and retain exact binaries","Package and retain verified portable ZIP","Integration (portable)","Integration (cli)","Integration (ghost)","Integration (reclaim)"];
let proof;
for(const run of runs){
 if(run.id===Number(process.env.GITHUB_RUN_ID)||run.workflow_id!==workflow.id||run.path!==auditPath||run.status!=="completed"||run.conclusion!=="success"||run.event!=="push"||run.actor?.login!=="lgg"||run.head_repository?.full_name!==repo||!(/^(audit\/fix-29|release\/v\d+\.\d+\.\d+)$/.test(run.head_branch??"")))continue;
 ensure(run.head_sha);
 if(inputDigest(run.head_sha)!==digest)continue;
 const jobs=rows("/actions/runs/"+run.id+"/jobs?filter=all&per_page=100","jobs");
 if(!required.every(name=>jobs.some(j=>j.name===name&&j.conclusion==="success")))continue;
 const packages=jobs.filter(j=>j.name==="Package and retain verified portable ZIP"&&j.conclusion==="success");
 const artifacts=rows("/actions/runs/"+run.id+"/artifacts?per_page=100","artifacts");
 // A release artifact must come from this successful run. Its package
 // attempt is the one used by the downstream successful integration jobs.
 const matches=artifacts.filter(x=>!x.expired&&/^updainium-windows-release-[1-9]\d*$/.test(x.name)&&x.workflow_run?.head_sha===run.head_sha);
 // Ambiguous multiple package attempts cannot establish which bytes passed.
 if(matches.length!==1||packages.length!==1)continue;
 const artifact=matches[0];
 proof={run:String(run.id),sourceSha:run.head_sha,tree:git("rev-parse",run.head_sha+"^{tree}").trim(),digest,artifact:artifact.name};
 break;
}
if(mode==="probe"){
 assert.ok(process.env.GITHUB_OUTPUT);
 appendFileSync(process.env.GITHUB_OUTPUT,"reuse="+Boolean(proof)+"\n"+(proof?"verified_run="+proof.run+"\n":""));
 console.log(proof?"Existing verified Windows inputs and ZIP: run "+proof.run:"No retained green ZIP for these inputs; final verification required.");
}else{
 assert.ok(proof,"No equivalent retained green Windows ZIP. Run verification once for changed inputs, then promote it; do not rebuild during release.");
 assert.ok(dir&&process.env.GITHUB_ENV);
 mkdirSync(dir,{recursive:true});
 gh("run","download",proof.run,"--repo",repo,"--name",proof.artifact,"--dir",dir);
 const zip="Updainium_x64_portable.zip",hash=file=>createHash("sha256").update(readFileSync(join(dir,file))).digest("hex");
 const zipSha=hash(zip),sumSha=hash("SHA256SUMS");
 assert.equal(readFileSync(join(dir,"SHA256SUMS"),"utf8").trim(),zipSha+"  "+zip,"Retained ZIP checksum mismatch");
 appendFileSync(process.env.GITHUB_ENV,[["VERIFIED_INPUT_DIGEST",proof.digest],["VERIFIED_TREE",proof.tree],["VERIFIED_ZIP_SHA256",zipSha],["VERIFIED_CHECKSUMS_SHA256",sumSha],["VERIFIED_RUN_ID",proof.run]].map(([k,v])=>k+"="+v+"\n").join(""));
 console.log("Reuse exact verified ZIP from run "+proof.run+"; no compile or tests.");
}
