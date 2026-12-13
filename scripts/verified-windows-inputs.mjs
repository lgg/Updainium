import {createHash} from "node:crypto";
import {execFileSync} from "node:child_process";
import assert from "node:assert/strict";
export const auditPath=".github/workflows/audit-candidate.yml";
const pipelineOnly=new Set([
 "scripts/publish-windows-release.mjs","scripts/verified-windows-inputs.mjs","scripts/reuse-windows-run.mjs","scripts/promotion-gate.mjs",
 "tests/releaseWorkflow.test.mjs","tests/verifiedWindowsInputs.test.mjs","tests/promotionGate.test.mjs"
]);
export function isBuildInput(path){
 // Explicit non-application paths only. Markdown embedded in src/static or
 // referenced by the application is NOT excluded merely by file extension.
 if(pipelineOnly.has(path)||path===auditPath)return false;
 if(path.startsWith("docs/")||path.startsWith("site/"))return false;
 if(/^tests\/site(?:[-.]|$)/.test(path)||path==="scripts/build-site.mjs"||path==="scripts/site-source.mjs")return false;
 if(!path.includes("/")&&(/\.md$/i.test(path)||path==="SECURITY_CONTACTS"))return false;
 if(path.startsWith(".github/")&&!path.startsWith(".github/actions/"))return false;
 return true;
}
export function verificationSteps(workflow){
 const lines=workflow.replaceAll("\r\n","\n").split("\n"),jobsAt=lines.indexOf("jobs:");
 assert.ok(jobsAt>=0,"Missing audit job layout");
 const global=[];let include=false;
 for(const line of lines.slice(0,jobsAt)){if(/^\S/.test(line))include=/^(env|defaults):$/.test(line);if(include)global.push(line);}
 const blocks=new Map();let job;
 for(const line of lines.slice(jobsAt+1)){
  const m=/^  ([a-z_]+):$/.exec(line);
  if(m){job=m[1];assert.ok(!blocks.has(job),"Duplicate job");blocks.set(job,[]);}
  else if(job)blocks.get(job).push(line);
 }
 return [global.join("\n"),...["frontend","native","build","package","integration"].map(name=>{
  assert.ok(blocks.has(name),"Missing required audit job "+name);
  return blocks.get(name).filter(l=>!/^    (if|needs|timeout-minutes|name):/.test(l)&&!/^          retention-days: \d+$/.test(l)).join("\n");
 })].join("\0");
}
export function inputDigest(ref,git=(...args)=>execFileSync("git",args,{encoding:"utf8",maxBuffer:32*1024*1024})){
 assert.match(ref,/^[a-f0-9]{40}$/,"Use an immutable source commit or merge tree");
 const h=createHash("sha256").update("updainium-windows-verification-v1\0");
 h.update(verificationSteps(git("show",ref+":"+auditPath))+"\0");
 for(const entry of git("ls-tree","-r","-z",ref).split("\0").filter(Boolean)){
  const split=entry.indexOf("\t");assert.ok(split>0,"Invalid tree entry");
  if(isBuildInput(entry.slice(split+1)))h.update(entry+"\0");
 }
 return h.digest("hex");
}
