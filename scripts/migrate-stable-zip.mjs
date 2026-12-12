import assert from "node:assert/strict";
import {createHash} from "node:crypto";
const repo="lgg/Updainium",tag="v2.0.1",releaseId=479143157,oldId=868505098,oldChecksumId=868505202;
const oldName="Updainium_2.0.1_x64_portable.zip",newName="Updainium_x64_portable.zip";
const zipDigest="bf2643b842500e47a0fc28c629b03231ae70bf1af74b02567c4c471541024163";
const oldChecksumDigest="90941ba648fab2508399c2a8bf5f6f992c899ba81731be6b7e862a0f53198906";
const pending="SHA256SUMS.pending-stable-name",backup="SHA256SUMS.previous-stable-name";
const contents=Buffer.from(zipDigest+"  "+newName+"\n"+zipDigest+"  "+oldName+"\n");
const hash=bytes=>createHash("sha256").update(bytes).digest("hex");
const newChecksumDigest=hash(contents);
const root="/repos/"+repo;
assert.equal(process.env.GITHUB_REPOSITORY,repo);
assert.equal(process.env.GITHUB_REF,"refs/heads/ci/stable-portable-download");
assert.ok(process.env.GH_TOKEN);
async function api(path,{method="GET",json,bytes,upload=false}={}){
 const response=await fetch((upload?"https://uploads.github.com":"https://api.github.com")+path,{
  method,redirect:"error",signal:AbortSignal.timeout(120000),
  headers:{Authorization:"Bearer "+process.env.GH_TOKEN,Accept:"application/vnd.github+json","X-GitHub-Api-Version":"2022-11-28","User-Agent":"Updainium-stable-name-migration",...(bytes?{"Content-Type":"application/octet-stream"}:json?{"Content-Type":"application/json"}:{})},
  body:bytes??(json?JSON.stringify(json):undefined)
 });
 if(!response.ok)throw Error(method+" "+response.status+" "+path);
 return response.status===204?null:response.json();
}
function verify(a,name,digest,size){
 assert.ok(a&&a.name===name&&a.state==="uploaded","Missing uploaded asset: "+name);
 assert.equal(a.digest,"sha256:"+digest);
 assert.equal(a.size,size);
}
async function state(){
 const release=await api(root+"/releases/latest");
 assert.equal(release.id,releaseId);assert.equal(release.tag_name,tag);
 assert.equal(release.draft,false);assert.equal(release.prerelease,false);assert.equal(release.immutable,false);
 assert.equal(release.target_commitish,"7c1744718d21b0c71a63c636a4c96f5a7101da7b");
 const rows=await api(root+"/releases/"+releaseId+"/assets?per_page=100");
 const allowed=[oldName,newName,"SHA256SUMS",pending,backup];
 assert.ok(rows.every(a=>allowed.includes(a.name))&&new Set(rows.map(a=>a.name)).size===rows.length,"Unexpected assets");
 const byName=new Map(rows.map(a=>[a.name,a]));
 const original=byName.get(oldName);verify(original,oldName,zipDigest,14059472);assert.equal(original.id,oldId);
 if(byName.has(newName))verify(byName.get(newName),newName,zipDigest,14059472);
 for(const name of ["SHA256SUMS",pending,backup])if(byName.has(name)){
  const a=byName.get(name);
  if(a.id===oldChecksumId){assert.ok(name!=="SHA256SUMS.pending-stable-name");verify(a,name,oldChecksumDigest,99);}
  else{assert.ok(name!==backup);verify(a,name,newChecksumDigest,contents.length);}
 }
 return byName;
}
async function upload(name,bytes,digest){
 const a=await api(root+"/releases/"+releaseId+"/assets?name="+encodeURIComponent(name),{method:"POST",bytes,upload:true});
 verify(a,name,digest,bytes.length);return a;
}
async function rename(a,name,digest,size){
 const row=await api(root+"/releases/assets/"+a.id,{method:"PATCH",json:{name}});
 verify(row,name,digest,size);
}
let rows=await state();
if(!rows.has(newName)){
 const response=await fetch("https://github.com/"+repo+"/releases/download/"+tag+"/"+oldName,{signal:AbortSignal.timeout(120000)});
 assert.ok(response.ok,"Cannot download original ZIP");
 const bytes=Buffer.from(await response.arrayBuffer());
 assert.equal(bytes.length,14059472);assert.equal(hash(bytes),zipDigest);
 await upload(newName,bytes,zipDigest);
}
rows=await state();
if(rows.get("SHA256SUMS")?.digest!=="sha256:"+newChecksumDigest){
 if(!rows.has(pending))await upload(pending,contents,newChecksumDigest);
 rows=await state();
 if(rows.has("SHA256SUMS")){
  const old=rows.get("SHA256SUMS");assert.equal(old.id,oldChecksumId);assert.ok(!rows.has(backup));
  await rename(old,backup,oldChecksumDigest,99);
 }
 rows=await state();
 assert.ok(rows.has(backup)&&rows.has(pending)&&!rows.has("SHA256SUMS"));
 await rename(rows.get(pending),"SHA256SUMS",newChecksumDigest,contents.length);
}
rows=await state();
verify(rows.get("SHA256SUMS"),"SHA256SUMS",newChecksumDigest,contents.length);
for(const [name,digest,size] of [[newName,zipDigest,14059472],["SHA256SUMS",newChecksumDigest,contents.length]]){
 const response=await fetch("https://github.com/"+repo+"/releases/latest/download/"+name,{signal:AbortSignal.timeout(120000)});
 assert.ok(response.ok,"Permanent download failed: "+name);
 const bytes=Buffer.from(await response.arrayBuffer());
 assert.equal(bytes.length,size);assert.equal(hash(bytes),digest,"Permanent URL hash mismatch");
}
if(rows.has(backup))await api(root+"/releases/assets/"+oldChecksumId,{method:"DELETE"});
rows=await state();
assert.deepEqual([...rows.keys()].sort(),[oldName,newName,"SHA256SUMS"].sort());
console.log("Stable ZIP and checksum download links verified; original ZIP and release tag preserved.");
