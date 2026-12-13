import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {execFileSync} from "node:child_process";
import {readFile,mkdir,writeFile} from "node:fs/promises";
import {dirname,join,resolve} from "node:path";
import {pathToFileURL} from "node:url";

const sha256=bytes=>createHash("sha256").update(bytes).digest("hex");
const registry="registry+https://github.com/rust-lang/crates.io-index";
export const gtkCommit="ea720152f28e293ef4362ee844ee5cc499f32d2a";
const gtkSource="git+https://github.com/jcfs/gtk-rs-core?rev="+gtkCommit+"#"+gtkCommit;
const hex=/^[a-f0-9]{64}$/;
export function cargoInventory(content){
 const rows=content.replaceAll("\r\n","\n").split(/^\[\[package\]\]\s*$/m).slice(1).map(block=>{
  const field=name=>{const values=[...block.matchAll(new RegExp("^"+name+' = "([^"\\n]+)"$',"gm"))];assert.ok(values.length<=1,"Duplicate Cargo field");return values[0]?.[1];};
  const name=field("name"),version=field("version"),source=field("source"),checksum=field("checksum");
  assert.match(name??"",/^[A-Za-z0-9_-]+$/);assert.match(version??"",/^\d+\.\d+\.\d+(?:[-+][A-Za-z0-9.+-]+)?$/);
  if(!source){assert.equal(name,"updainium");assert.equal(checksum,undefined);return {ecosystem:"crates.io",name,version,source:null};}
  if(source===registry)assert.match(checksum??"",hex);
  else{assert.equal(source,gtkSource,"Unreviewed Git/alternate registry dependency");assert.equal(checksum,undefined);}
  return {ecosystem:"crates.io",name,version,source,...(checksum?{checksum}:{commit:gtkCommit})};
 });
 assert.ok(rows.length>1&&rows.length<=2000,"Invalid Cargo lock inventory");
 assert.equal(rows.filter(row=>!row.source).length,1);
 assert.equal(new Set(rows.map(cargoKey)).size,rows.length,"Duplicate Cargo identity");
 return rows;
}
const cargoKey=row=>JSON.stringify([row.name,row.version,row.source??null]);
export function npmInventory(lock){
 assert.equal(lock.lockfileVersion,3);assert.ok(lock.packages&&typeof lock.packages==="object");
 const rows=Object.entries(lock.packages).filter(([path])=>path!=="").map(([path,value])=>{
  const name=path.slice(path.lastIndexOf("node_modules/")+13);
  assert.match(name,/^(?:@[A-Za-z0-9_.-]+\/)?[A-Za-z0-9_.-]+$/);
  assert.ok(path.startsWith("node_modules/")&&typeof value.version==="string"&&value.version.length<128);
  const url=new URL(value.resolved);
  assert.equal(url.origin,"https://registry.npmjs.org","Unexpected npm registry");assert.ok(!url.username&&!url.password);
  assert.match(value.integrity??"",/^sha(?:512|384|256|1)-[A-Za-z0-9+/]+={0,2}$/);
  return {ecosystem:"npm",name,version:value.version,path,integrity:value.integrity,license:value.license,dev:value.dev===true,optional:value.optional===true};
 });
 assert.ok(rows.length>0&&rows.length<=2000);return rows;
}
// Review categories, not a declaration of full distribution compliance.
// SPDX OR may select a compatible license; AND requires both. Nonstandard
// expressions and license-file-only crates require a specific disposition.
const accepted=new Set(["MIT","MIT-0","Apache-2.0","BSD-2-Clause","BSD-3-Clause","0BSD","ISC","Zlib","BSL-1.0","Unicode-3.0","Unicode-DFS-2016","CC0-1.0","Unlicense","NCSA","MPL-2.0","OFL-1.1","CC-BY-3.0","CC-BY-4.0","GPL-3.0-only","GPL-3.0-or-later","CDLA-Permissive-2.0","OpenSSL","bzip2-1.0.6"]);
export function licenseEligible(expression){
 if(typeof expression!=="string"||expression.length>256)return false;
 const source=expression.replace(/\s*\/\s*/g," OR ").trim();
 const tokens=source.match(/[A-Za-z0-9.+-]+|[()]/g)??[];
 if(tokens.join("")!==source.replace(/\s/g,"")||tokens.length>64)return false;
 let i=0;
 function term(){
  if(tokens[i]==="("){i++;const value=or();if(tokens[i++]!==")")throw Error("parenthesis");return value;}
  const id=tokens[i++];if(!id||["AND","OR","WITH",")"].includes(id))throw Error("term");
  if(tokens[i]==="WITH"){i++;return id==="Apache-2.0"&&tokens[i++]==="LLVM-exception";}
  return accepted.has(id);
 }
 function and(){let value=term();while(tokens[i]==="AND"){i++;const next=term();value=value&&next;}return value;}
 function or(){let value=and();while(tokens[i]==="OR"){i++;const next=and();value=value||next;}return value;}
 try{const value=or();return i===tokens.length&&value;}catch{return false;}
}
const maintenance=[
 ["chrono","0.4.45","RUSTSEC-2026-0543","Direct maintenance migration tracked; no confirmed security impact in the prior advisory review."],
 ["proc-macro-error","1.0.4","RUSTSEC-2024-0370","Transitive proc-macro dependency; maintenance-only upstream constraint."],
 ["zbus_names","3.0.0","RUSTSEC-2026-0371","Transitive platform D-Bus stack; maintenance-only upstream constraint."],
 ["zbus_names","4.3.4","RUSTSEC-2026-0371","Transitive platform D-Bus stack; maintenance-only upstream constraint."],
 ["zvariant","4.2.0","RUSTSEC-2026-0370","Transitive platform D-Bus stack; maintenance-only upstream constraint."],
 ["zvariant","5.15.0","RUSTSEC-2026-0370","Transitive platform D-Bus stack; maintenance-only upstream constraint."],
 ["zvariant_derive","4.2.0","RUSTSEC-2026-0372","Transitive platform D-Bus stack; maintenance-only upstream constraint."],
 ["zvariant_derive","5.15.0","RUSTSEC-2026-0372","Transitive platform D-Bus stack; maintenance-only upstream constraint."],
];
export function advisoryDisposition(row,id,now=Date.now()){
 const match=row.ecosystem==="crates.io"&&row.source===registry&&maintenance.find(([name,version,advisory])=>row.name===name&&row.version===version&&id===advisory);
 const expires="2027-01-13T00:00:00Z";
 return match&&now<Date.parse(expires)?{status:"reviewed-maintenance",reason:match[3],expires}:{status:"blocked-unreviewed"};
}
export async function scanAdvisories(rows,fetcher=fetch,now=Date.now()){
 const selected=rows.filter(row=>row.ecosystem==="npm"||row.source);
 const queryFor=row=>row.commit?{commit:row.commit}:{package:{ecosystem:row.ecosystem,name:row.name},version:row.version};
 const queries=new Map();
 for(const row of selected){const query=queryFor(row),key=JSON.stringify(query);if(!queries.has(key))queries.set(key,{query,rows:[]});queries.get(key).rows.push(row);}
 const all=[...queries.values()],findings=[];
 for(let offset=0;offset<all.length;offset+=128){
  const batch=all.slice(offset,offset+128);
  const response=await fetcher("https://api.osv.dev/v1/querybatch",{method:"POST",redirect:"error",headers:{"Content-Type":"application/json","User-Agent":"Updainium-locked-dependency-review"},body:JSON.stringify({queries:batch.map(x=>x.query)}),signal:AbortSignal.timeout(45000)});
  assert.equal(response.status,200,"OSV query failed");
  const raw=await response.text();assert.ok(raw.length<=8*1024*1024,"OSV response exceeds budget");
  const json=JSON.parse(raw);assert.equal(json.results?.length,batch.length,"Incomplete OSV response");
  json.results.forEach((result,index)=>{
   assert.ok(result&&typeof result==="object"&&!result.next_page_token&&!result.error,"Incomplete OSV result");
   const matches=result.vulns??[];assert.ok(Array.isArray(matches)&&matches.length<=256,"Invalid OSV matches");
   const ids=new Set();
   for(const advisory of matches){assert.match(advisory.id??"",/^[A-Za-z0-9][A-Za-z0-9_.-]{1,127}$/);if(ids.has(advisory.id))continue;ids.add(advisory.id);
    for(const row of batch[index].rows)findings.push({name:row.name,version:row.version,ecosystem:row.ecosystem,source:row.source,id:advisory.id,modified:advisory.modified,...advisoryDisposition(row,advisory.id,now)});
   }
  });
 }
 return {queryCount:all.length,findings};
}
export function attachCargoMetadata(rows,metadata){
 assert.ok(Array.isArray(metadata.packages)&&metadata.resolve&&metadata.workspace_members?.length,"Cargo resolved metadata unavailable");
 const map=new Map();
 for(const p of metadata.packages){const key=cargoKey(p);assert.ok(!map.has(key),"Duplicate Cargo metadata package");map.set(key,p);}
 assert.equal(map.size,rows.length,"Cargo metadata differs from complete lock inventory");
 return rows.map(row=>{
  const p=map.get(cargoKey(row));assert.ok(p,"Missing resolved Cargo metadata: "+row.name+"@"+row.version);
  return {...row,license:p.license??null,licenseFile:p.license_file??null,manifestPath:p.manifest_path};
 });
}
export async function verifyGtkBackport(rows){
 const git=rows.filter(row=>row.commit);
 assert.equal(git.length,6,"Pinned GTK fork graph changed; review its provenance");
 const glib=git.find(row=>row.name==="glib");assert.ok(glib&&glib.manifestPath);
 const text=await readFile(join(dirname(glib.manifestPath),"src/variant_iter.rs"),"utf8");
 const fn=text.match(/fn impl_get\(&self, i: usize\) -> &'a str\s*\{[\s\S]{1,1500}?CStr::from_ptr\(p\)/)?.[0];
 assert.ok(fn&&/let mut p:\s*\*mut libc::c_char/.test(fn)&&/g_variant_get_child\([\s\S]*?&mut p,/.test(fn),"Pinned GTK VariantStrIter backport not verified");
 return {commit:gtkCommit,advisory:"RUSTSEC-2024-0429",verifiedSource:"glib/src/variant_iter.rs"};
}
export async function reviewDependencies(output){
 const [cargo,npm]=await Promise.all([readFile("src-tauri/Cargo.lock","utf8"),readFile("package-lock.json","utf8")]);
 const metadata=JSON.parse(execFileSync(process.platform==="win32"?"cargo.exe":"cargo",["metadata","--locked","--format-version","1","--manifest-path","src-tauri/Cargo.toml"],{encoding:"utf8",maxBuffer:64*1024*1024,timeout:240000}));
 const cargoRows=attachCargoMetadata(cargoInventory(cargo),metadata);
 const npmRows=npmInventory(JSON.parse(npm));
 const gtk=await verifyGtkBackport(cargoRows);
 const licenses=[...cargoRows,...npmRows].map(row=>({name:row.name,version:row.version,ecosystem:row.ecosystem,source:row.source,path:row.path,license:row.license,licenseFile:row.licenseFile,eligible:licenseEligible(row.license)}));
 const osv=await scanAdvisories([...cargoRows,...npmRows]);
 const report={schema:1,reviewedAt:new Date().toISOString(),locks:{cargo:sha256(cargo),npm:sha256(npm)},registryCount:cargoRows.filter(row=>row.source===registry).length,npmCount:npmRows.length,git:gtk,cargo:cargoRows.map(({manifestPath,...row})=>row),npm:npmRows,licenses,...osv};
 await mkdir(dirname(output),{recursive:true});await writeFile(output,JSON.stringify(report,null,2)+"\n",{flag:"wx"});
 const blocked=report.findings.filter(row=>row.status==="blocked-unreviewed");
 const unknown=licenses.filter(row=>!row.eligible);
 console.log(JSON.stringify({lockDigests:report.locks,queries:report.queryCount,maintenance:report.findings.length-blocked.length,blocked,unreviewedLicenses:unknown},null,2));
 assert.equal(blocked.length,0,"Unreviewed locked dependency advisory");
 assert.equal(unknown.length,0,"Unreviewed dependency license");
 return report;
}
if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url){
 assert.equal(process.argv.length,3,"Supply a new dependency review report path");
 await reviewDependencies(resolve(process.argv[2]));
}
