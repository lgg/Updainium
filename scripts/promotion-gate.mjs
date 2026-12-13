import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {root,repository,baseBranch,shaPattern} from "./release-gate.mjs";
import {inputDigest} from "./verified-windows-inputs.mjs";
const git=(...args)=>execFileSync("git",args,{encoding:"utf8",maxBuffer:32*1024*1024}).trim();
function ensure(ref){assert.match(ref,shaPattern);try{git("cat-file","-e",ref+"^{commit}");}catch{git("fetch","--no-tags","origin",ref);}}
export function requireEquivalent(ref,digest,calculate=inputDigest){
 assert.match(digest??"",/^[a-f0-9]{64}$/);
 assert.equal(calculate(ref),digest,"Verified Windows inputs differ; only genuinely changed inputs need verification");
}
function equivalent(ref,digest){ensure(ref);requireEquivalent(ref,digest);}
function identity(pr,request){
 assert.equal(pr.number,request.pr);assert.equal(pr.head.repo.full_name,repository);assert.equal(pr.head.ref,request.branch);
 assert.equal(pr.base.repo.full_name,repository);assert.equal(pr.base.ref,baseBranch);
}
export async function inspectPromotion(api,request,sha,digest){
 const pr=await api(root+"/pulls/"+request.pr);identity(pr,request);
 const candidate=await api(root+"/git/commits/"+sha);
 assert.deepEqual(candidate.parents.map(row=>row.sha),[request.sourceSha],"Release request must have its authorized parent");
 equivalent(sha,digest);
 if(pr.merged===true){await verifyPromotedMerge(api,request,pr.merge_commit_sha,digest);return {merged:pr.merge_commit_sha};}
 assert.equal(pr.head.sha,sha,"PR head changed; update authorization, not verification");
 assert.equal(pr.state,"open");assert.equal(pr.draft,false,"Mark PR ready only when audit is finished");
 const head=await api(root+"/git/ref/heads/"+request.branch);assert.equal(head.object.sha,sha,"Release branch advanced");
 const master=(await api(root+"/git/ref/heads/"+baseBranch)).object.sha;ensure(master);ensure(sha);
 // A metadata-only base advance can merge without another application run.
 // Simulate the merge first; conflicts require reconciliation, not automatic CI.
 const tree=git("merge-tree","--write-tree",master,sha).split("\n")[0];
 requireEquivalent(tree,digest);
 return {merged:null};
}
export async function verifyPromotedMerge(api,request,mergeSha,digest){
 assert.match(mergeSha??"",shaPattern);
 const pr=await api(root+"/pulls/"+request.pr);identity(pr,request);
 assert.equal(pr.merged,true);assert.equal(pr.state,"closed");assert.equal(pr.merge_commit_sha,mergeSha);
 equivalent(mergeSha,digest);
 const master=(await api(root+"/git/ref/heads/"+baseBranch)).object.sha;ensure(master);
 git("merge-base","--is-ancestor",mergeSha,master);
 equivalent(master,digest);
 return mergeSha;
}
export async function mergePromoted(api,request,sha,digest){
 const current=await inspectPromotion(api,request,sha,digest);
 if(current.merged)return current.merged;
 const merged=await api(root+"/pulls/"+request.pr+"/merge",{method:"PUT",json:{sha,merge_method:"merge",commit_title:"Merge verified Updainium "+request.tag}});
 assert.equal(merged.merged,true,"GitHub refused the merge");
 return verifyPromotedMerge(api,request,merged.sha,digest);
}
