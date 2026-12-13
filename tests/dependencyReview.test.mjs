import test from "node:test";
import assert from "node:assert/strict";
import {cargoInventory,npmInventory,licenseEligible,scanAdvisories,advisoryDisposition,attachCargoMetadata,gtkCommit} from "../scripts/dependency-review.mjs";
const registry="registry+https://github.com/rust-lang/crates.io-index";
const lock='# lock\n[[package]]\nname = "updainium"\nversion = "2.0.4"\n\n[[package]]\nname = "chrono"\nversion = "0.4.45"\nsource = "'+registry+'"\nchecksum = "'+"a".repeat(64)+'"\n';
test("complete locked identities and registry integrity are required",()=>{
 const rows=cargoInventory(lock);assert.equal(rows.length,2);
 assert.throws(()=>cargoInventory(lock.replace("a".repeat(64),"bad")));
 assert.throws(()=>cargoInventory(lock+lock.slice(lock.indexOf("[[package]]"))));
 assert.throws(()=>cargoInventory(lock.replace(registry,"git+https://example.com/unknown")));
 const metadata={workspace_members:["local"],resolve:{},packages:rows.map(row=>({...row,license:"MIT",manifest_path:"x"}))};
 assert.equal(attachCargoMetadata(rows,metadata).length,2);
 assert.throws(()=>attachCargoMetadata(rows,{...metadata,packages:metadata.packages.slice(1)}));
 const pkg={lockfileVersion:3,packages:{"":{},"node_modules/@scope/name":{version:"1.2.3",resolved:"https://registry.npmjs.org/@scope/name/-/name-1.2.3.tgz",integrity:"sha512-YWJjZA==",license:"MIT"}}};
 assert.equal(npmInventory(pkg)[0].name,"@scope/name");pkg.packages["node_modules/@scope/name"].resolved="https://other.example/file";
 assert.throws(()=>npmInventory(pkg));
});
test("license expressions distinguish alternatives, cumulative terms and unknowns",()=>{
 for(const value of ["MIT","MIT OR Proprietary","(MIT OR Apache-2.0)","Apache-2.0 WITH LLVM-exception","MIT/Apache-2.0","MPL-2.0 AND MIT","bzip2-1.0.6","bzip2-1.0.6 AND MIT"])assert.equal(licenseEligible(value),true,value);
 for(const value of [null,"UNKNOWN","MIT AND Proprietary","MIT WITH bogus","MIT OR","(MIT","MIT @ Apache-2.0","bzip2-1.0.6 AND Proprietary","bzip2-unknown"])assert.equal(licenseEligible(value),false,String(value));
});
test("OSV results are complete and only exact unexpired maintenance notices are accepted",async()=>{
 const rows=cargoInventory(lock);const chrono=rows[1],now=Date.parse("2026-12-13");
 assert.equal(advisoryDisposition(chrono,"RUSTSEC-2026-0543",now).status,"reviewed-maintenance");
 assert.equal(advisoryDisposition({...chrono,version:"0.4.46"},"RUSTSEC-2026-0543",now).status,"blocked-unreviewed");
 assert.equal(advisoryDisposition(chrono,"RUSTSEC-2026-0543",Date.parse("2027-01-13")).status,"blocked-unreviewed");
 const git={ecosystem:"crates.io",name:"glib",version:"0.18.5",source:"git+test",commit:gtkCommit};
 const report=await scanAdvisories([...rows,git,{...git,name:"gio"}],async(url,options)=>{
  assert.equal(url,"https://api.osv.dev/v1/querybatch");
  const q=JSON.parse(options.body).queries;assert.equal(q.length,2);assert.equal(q[1].commit,gtkCommit);
  return {status:200,text:async()=>JSON.stringify({results:[{vulns:[{id:"RUSTSEC-2026-0543"},{id:"NEW-SECURITY"}]},{}]})};
 },now);
 assert.equal(report.queryCount,2);assert.deepEqual(report.findings.map(x=>x.status),["reviewed-maintenance","blocked-unreviewed"]);
 await assert.rejects(scanAdvisories(rows,async()=>({status:200,text:async()=>'{"results":[]}'}),now));
 await assert.rejects(scanAdvisories(rows,async()=>({status:503,text:async()=>""}),now));
});
