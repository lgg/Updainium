import assert from "node:assert/strict";
export const repository="lgg/Updainium",baseBranch="master";
export const stableVersion=/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?![\s\S])/;
export const root="/repos/"+repository;
export const shaPattern=/^[a-f0-9]{40}$/;
export function verifyCheckout(git,sha,expectedTree){
 assert.match(sha??"",shaPattern);
 assert.equal(git("rev-parse","HEAD"),sha,"Checkout does not match the authorized commit");
 const tree=git("rev-parse","HEAD^{tree}");
 assert.match(tree,shaPattern);
 if(expectedTree!==undefined)assert.equal(tree,expectedTree,"Checkout tree differs from verified tree");
 const dirty=git("status","--porcelain","--untracked-files=all");
 assert.equal(dirty,"","Release checkout contains uncommitted source files: "+dirty);
 return tree;
}
export function cargoPackageVersion(manifest){
 return manifest.match(/(?:^|\n)name = "updainium"\r?\nversion = "([^"\r\n]+)"\r?(?=\n|$)/)?.[1];
}
export function validateRequest(request,version){
 assert.equal(request.schema,4);
 assert.equal(request.profile,"windows-portable");
 assert.ok(Number.isSafeInteger(request.pr)&&request.pr>0,"Invalid PR number");
 assert.match(version??"",stableVersion,"Only stable numeric versions may publish");
 assert.equal(request.tag,"v"+version);
 assert.equal(request.branch,"release/"+request.tag);
 assert.match(request.sourceSha??"",shaPattern);
 assert.match(request.baseSha??"",shaPattern);
}
export function verifyPrIdentity(pr,sha,request){
 assert.equal(pr.number,request.pr);
 assert.equal(pr.head.repo.full_name,repository);
 assert.equal(pr.head.ref,request.branch);
 assert.equal(pr.head.sha,sha,"PR head changed after verification");
 assert.equal(pr.base.repo.full_name,repository);
 assert.equal(pr.base.ref,baseBranch);
}
export async function inspectCandidate(api,request,sha,verifiedTree,{allowMerged=false}={}){
 const pr=await api(root+"/pulls/"+request.pr);
 verifyPrIdentity(pr,sha,request);
 const candidate=await api(root+"/git/commits/"+sha);
 assert.deepEqual(candidate.parents.map(row=>row.sha),[request.sourceSha],"Release request must have exactly the authorized parent");
 const tree=candidate.tree.sha;
 assert.match(tree,shaPattern);
 if(verifiedTree!==undefined)assert.equal(tree,verifiedTree,"Tested tree mismatch");
 const base=await api(root+"/git/ref/heads/"+baseBranch);
 if(pr.merged===true){
  assert.ok(allowMerged,"PR is already merged");
  const merged=await verifyMerged(api,sha,tree,request.baseSha,pr.merge_commit_sha,request);
  return {tree,merged};
 }
 const head=await api(root+"/git/ref/heads/"+request.branch);
 assert.equal(head.object.sha,sha,"Development branch changed");
 assert.equal(pr.state,"open");
 assert.equal(pr.draft,false,"Mark PR ready only when audit is finished");
 assert.equal(pr.base.sha,request.baseSha,"PR base changed");
 assert.equal(base.object.sha,request.baseSha,"Master changed");
 const compare=await api(root+"/compare/"+request.baseSha+"..."+sha+"?per_page=1");
 assert.equal(compare.merge_base_commit.sha,request.baseSha,"Base is not an ancestor; reconcile before final CI");
 assert.equal(compare.behind_by,0,"Candidate does not contain master");
 assert.equal(compare.status,"ahead");
 const settings=await api(root);
 // Repository merge preferences can be omitted from the scoped Actions token response.
 // An explicit prohibition still blocks preflight. The merge API and exact post-merge
 // tree/parent proof remain mandatory even when this advisory field is unavailable.
 if(settings.allow_merge_commit!==undefined)assert.equal(settings.allow_merge_commit,true,"Merge commits are required for exact parent evidence");
 return {tree,merged:null};
}
export async function verifyMerged(api,sha,tree,base,mergeSha,request){
 assert.match(mergeSha??"",shaPattern);
 const pr=await api(root+"/pulls/"+request.pr);
 verifyPrIdentity(pr,sha,request);
 assert.equal(pr.state,"closed");
 assert.equal(pr.merged,true);
 assert.equal(pr.merge_commit_sha,mergeSha);
 const commit=await api(root+"/git/commits/"+mergeSha);
 assert.equal(commit.tree.sha,tree,"Merged tree differs from tested tree; publication prohibited");
 assert.deepEqual(commit.parents.map(row=>row.sha),[base,sha],"Merge parents differ from the authorized base and head");
 const master=await api(root+"/git/ref/heads/"+baseBranch);
 assert.equal(master.object.sha,mergeSha,"Master moved after verified merge");
 return mergeSha;
}
export async function mergeVerified(api,request,sha,tree){
 const current=await inspectCandidate(api,request,sha,tree,{allowMerged:true});
 if(current.merged)return current.merged;
 const merged=await api(root+"/pulls/"+request.pr+"/merge",{method:"PUT",json:{sha,merge_method:"merge",commit_title:"Merge verified Updainium "+request.tag}});
 assert.equal(merged.merged,true,"GitHub refused the merge");
 return verifyMerged(api,sha,tree,request.baseSha,merged.sha,request);
}
export function validateArtifactProof(files,zip,env){
 assert.match(env.VERIFIED_TREE??"",shaPattern);
 for(const [name,expected] of [[zip,env.VERIFIED_ZIP_SHA256],["SHA256SUMS",env.VERIFIED_CHECKSUMS_SHA256]]){
  assert.match(expected??"",/^[a-f0-9]{64}$/);
  assert.equal(files.get(name)?.digest,expected,"Artifact differs from verified job: "+name);
 }
}
