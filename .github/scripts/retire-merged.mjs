import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {resolve} from "node:path";
import {pathToFileURL} from "node:url";
const repo="lgg/Updainium",root="/repos/"+repo;
const initialMaster="4567f6b71061f0aee6ac2a880915dd81b11a4ccf";
const historical={
 "develop/v1.8.0-core-management":"33fb76e9f9f1684bd7e6dc180108b17c9c474a8b",
 "develop/v1.9.0-package-integrations":"cf72ae3cafcc9012938e7e89fec4e4a9720c8ce6",
 "gh-pages":"b0256641454168bf993d11eaabffcbb3de97415d"
};
const sha=/^[a-f0-9]{40}$/;
const releaseBranch=/^release\/v(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/;
const allowed=branch=>Object.hasOwn(historical,branch)||releaseBranch.test(branch);
export async function retireRef(api,branch,expected,master){
 assert.ok(allowed(branch)&&branch!=="master"&&sha.test(expected)&&sha.test(master),"Ref retirement requires an authorized exact branch and commit");
 const refPath=root+"/git/ref/heads/"+branch;
 const first=await api(refPath,{optional:true});
 if(!first)return "absent";
 if(first.object?.sha!==expected)return "moved";
 const compare=await api(root+"/compare/"+master+"..."+expected+"?per_page=1");
 if(compare.ahead_by!==0||compare.merge_base_commit?.sha!==expected||compare.base_commit?.sha!==master)return "not-ancestor";
 const prs=await api(root+"/pulls?state=open&head="+encodeURIComponent("lgg:"+branch)+"&per_page=100");
 if(!Array.isArray(prs)||prs.length)return "open-pr";
 const final=await api(refPath,{optional:true});
 if(!final)return "absent";
 if(final.object?.sha!==expected)return "moved";
 await api(root+"/git/refs/heads/"+branch,{method:"DELETE"});
 return "deleted";
}
async function api(path,{method="GET",optional=false}={}){
 assert.ok(path.startsWith(root+"/"));
 const response=await fetch("https://api.github.com"+path,{method,headers:{Authorization:"Bearer "+process.env.GH_TOKEN,Accept:"application/vnd.github+json","X-GitHub-Api-Version":"2022-11-28"},redirect:"error",signal:AbortSignal.timeout(30000)});
 if(optional&&response.status===404)return null;
 if(!response.ok)throw Error("GitHub ref API "+response.status+": "+path);
 return response.status===204?null:response.json();
}
async function main(){
 assert.equal(process.env.GITHUB_REPOSITORY,repo);
 assert.equal(process.env.GITHUB_REF,"refs/heads/master");
 assert.ok(process.env.GH_TOKEN);
 const event=JSON.parse(await readFile(process.env.GITHUB_EVENT_PATH,"utf8"));
 const master=(await api(root+"/git/ref/heads/master")).object.sha;
 const mode=process.argv[2];
 const retire=async(branch,expected)=>console.log(branch+": "+await retireRef(api,branch,expected,master));
 if(mode==="merged"){
  if(process.env.GITHUB_EVENT_NAME==="push"){
   assert.equal(event.before,initialMaster,"Unexpected migration push");
   const merged=await api(root+"/git/commits/"+event.after);
   assert.equal(merged.parents.length,2);
   assert.equal(merged.parents[0].sha,initialMaster);
   await retire("develop/v1.8.0-core-management",historical["develop/v1.8.0-core-management"]);
   await retire("develop/v1.9.0-package-integrations",historical["develop/v1.9.0-package-integrations"]);
   await retire("release/v2.0.2",merged.parents[1].sha);
  }else if(process.env.GITHUB_EVENT_NAME==="workflow_run"){
   const run=event.workflow_run;
   assert.equal(run.name,"Publish existing verified Windows portable");
   assert.equal(run.conclusion,"success");assert.equal(run.head_repository.full_name,repo);
   if(releaseBranch.test(run.head_branch))await retire(run.head_branch,run.head_sha);
  }else throw Error("Unexpected branch retirement event");
 }else if(mode==="pages"){
  const ref=await api(root+"/git/ref/heads/gh-pages",{optional:true});
  if(!ref){console.log("gh-pages: absent");return;}
  if(ref.object.sha!==historical["gh-pages"]){console.log("gh-pages: moved; preserve");return;}
  const pages=await api(root+"/pages");
  assert.equal(pages.build_type,"workflow","Pages still uses a branch");
  const source=process.env.PUBLISHED_DOC_REF;assert.match(source??"",sha);
  const routes=["","guide/","developers/","catalogs/"];
  let verified=false;
  for(let attempt=0;attempt<5;attempt++){
   try{
    const html=await Promise.all(routes.map(async route=>{
     const url="https://lgg.github.io/Updainium/"+route+"?publication="+source;
     const response=await fetch(url,{redirect:"error",cache:"no-store",signal:AbortSignal.timeout(15000)});
     assert.ok(response.ok,"Pages route not live: "+route);
     return response.text();
    }));
    verified=html.every(body=>/<html\b/i.test(body))&&html.some(body=>body.includes("/blob/"+source+"/")||body.includes("/tree/"+source+"/"));
    if(verified)break;
   }catch(error){console.log("Live Pages verification: "+String(error));}
   if(attempt<4)await new Promise(resolve=>setTimeout(resolve,3000));
  }
  assert.ok(verified,"New master-based Pages output not live; preserving gh-pages");
  await retire("gh-pages",historical["gh-pages"]);
 }else throw Error("Unknown retirement mode");
}
if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url)await main();
