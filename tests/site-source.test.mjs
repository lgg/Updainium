import test from "node:test";
import assert from "node:assert/strict";
import {rm,mkdtemp,mkdir,writeFile,symlink} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {checkedSiteSource,readSiteSource} from "../scripts/site-source.mjs";


test("static source admission rejects linked parents, linked leaves and oversized inputs",async()=>{
 const source=await mkdtemp(join(tmpdir(),"updainium-site-input-"));
 const outside=await mkdtemp(join(tmpdir(),"updainium-site-outside-"));
 try{
  await mkdir(join(source,"site"));
  await writeFile(join(source,"site","index.html"),"valid");
  assert.equal((await readSiteSource(source,"site/index.html",5)).toString(),"valid");
  await assert.rejects(readSiteSource(source,"site/index.html",4),/oversized/);
  for(const path of ["../outside","site/index.html:stream","site/index.html.","site\\index.html","site/../index.html"]){await assert.rejects(checkedSiteSource(source,path),/Unsafe/);}
  await assert.rejects(readSiteSource(source,"site/index.html",-1),/size budget/);
  await writeFile(join(outside,"index.html"),"not for publication");
  await symlink(outside,join(source,"linked"),process.platform==="win32"?"junction":"dir");
  await assert.rejects(readSiteSource(source,"linked/index.html",100),/Unsafe/);
  // Junction coverage is portable; creating file symlinks requires an extra Windows privilege.
  if(process.platform!=="win32"){
   await symlink(join(outside,"index.html"),join(source,"site","linked.html"));
   await assert.rejects(readSiteSource(source,"site/linked.html",100),/Unsafe/);
  }
  await assert.rejects(readSiteSource(source,"site/missing.html",100),/Missing/);
 }finally{await rm(source,{recursive:true,force:true});await rm(outside,{recursive:true,force:true});}
});
