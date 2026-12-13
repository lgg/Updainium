import test from "node:test";
import assert from "node:assert/strict";
import {backupRepositoryUrl,mergeBackupProvenance} from "../src/lib/backupInput.ts";

test("repository admission retains valid HTTPS identity spelling without normalizing raw controls",()=>{
 for(const bad of ["https://github.com/owner/a\tb"," https://github.com/owner/app","https://github.com/owner/app\u0085","https://github.com/owner/app\n","https://github.com/owner/\ud800","http://github.com/owner/app","https://user:pass@github.com/owner/app","https://github.com/owner/app?token=x","https://github.com/owner/app#x","https://github.com/owner"]){
  assert.throws(()=>backupRepositoryUrl(bad));
 }
 const valid="https://forge.example:8443/group/subgroup/app";
 assert.equal(backupRepositoryUrl(valid).href,valid);
});
test("portable identity limit is measured in UTF-8 bytes",()=>{
 const prefix="https://github.com/owner/";
 const valid=prefix+"a".repeat(4096-prefix.length);
 assert.doesNotThrow(()=>backupRepositoryUrl(valid));
 assert.throws(()=>backupRepositoryUrl(valid+"a"));
 assert.throws(()=>backupRepositoryUrl(prefix+"é".repeat(2048)));
});
test("merge elevates provenance only and preserves exact local execution and credentials",()=>{
 const local={id:"local",url:"https://github.com/Owner/App",privateProvider:"github",portableDirectory:"D:/Apps",version:"v1"};
 const incoming={privateCatalogOrigin:true,privateProvider:"gitlab",portableDirectory:"foreign"};
 const merged=mergeBackupProvenance(local,incoming);
 assert.deepEqual(merged,{...local,privateCatalogOrigin:true});
 assert.equal(Object.hasOwn(local,"privateCatalogOrigin"),false);
 assert.equal(mergeBackupProvenance(merged,{}),merged);
 assert.equal(mergeBackupProvenance(local,{}),local);
});


test("empty query/fragment delimiters and repaired authority syntax are rejected",()=>{
 const root="https://github.com/owner/app";
 for(const value of [root+"?",root+"#",root.replace("/owner/app","/owner\\app"),"https:github.com/owner/app","https:///github.com/owner/app","https://@github.com/owner/app",root+" name"]){assert.throws(()=>backupRepositoryUrl(value),undefined,value);}
 assert.equal(backupRepositoryUrl(root+"%20name").href,root+"%20name");
});
