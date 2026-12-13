import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {readFileSync,readdirSync,lstatSync,existsSync,writeFileSync} from "node:fs";
import {resolve,dirname,join} from "node:path";
const [output,target,repository,fxSource]=process.argv.slice(2);
if(!output||!["x86_64-pc-windows-msvc","aarch64-pc-windows-msvc"].includes(target)||!/^[-\w.]+\/[-\w.]+$/.test(repository??"")||!fxSource)throw Error("Invalid distribution notice arguments");
const hash=bytes=>createHash("sha256").update(bytes).digest("hex");
if(hash(readFileSync("static/wasm/fxtranslate_wasm_bg.wasm"))!=="46f36fa4450b94a0cd96d1f4501ac162a55b2e7ed58df9735fc90822d77323a0")throw Error("Unexpected vendored WASM identity");
const revision=execFileSync("git",["-C",fxSource,"rev-parse","HEAD"],{encoding:"utf8"}).trim();
if(revision!=="f2f77cd302bf616367aaf836c034af23dff6266f")throw Error("Unexpected fxtranslate source revision");
const version=JSON.parse(readFileSync("package.json","utf8")).version;
const chunks=["UPDAINIUM-RELEASE-NOTICES-V1","Corresponding source: https://github.com/"+repository+"/tree/v"+version];
const seen=new Set(),missing=[];
let total=0;
function add(path,label){
 const stat=lstatSync(path);if(!stat.isFile()||stat.size>2*1024*1024)throw Error("Invalid notice file: "+path);
 const bytes=readFileSync(path),digest=hash(bytes);
 if(seen.has(digest)){chunks.push(label+" — text SHA-256 "+digest+" (included previously)");return;}
 seen.add(digest);total+=bytes.length;if(total>32*1024*1024)throw Error("Notice bundle exceeds limit");
 chunks.push(label+" — SHA-256 "+digest,bytes.toString("utf8"));
}
function noticeFiles(root){
 const names=readdirSync(root,{withFileTypes:true}),files=[];
 for(const item of names){
  if(item.isFile()&&/^(?:licen[cs]e|copying|copyright|notice|authors|ofl|unlicense)(?:$|[._-])/i.test(item.name))files.push(join(root,item.name));
  if(item.isDirectory()&&/^licen[cs]es$/i.test(item.name))for(const child of readdirSync(join(root,item.name),{withFileTypes:true}))if(child.isFile())files.push(join(root,item.name,child.name));
 }
 return files.sort();
}
for(const path of ["LICENSE","LEGAL.md","third-party/README.md","third-party/fxtranslate/LICENSE","third-party/material-symbols/LICENSE"])add(path,path);
for(const entry of readdirSync("src/assets/fonts",{withFileTypes:true}))if(entry.isDirectory())for(const path of noticeFiles(join("src/assets/fonts",entry.name)))add(path,"Font: "+entry.name);
function cargo(manifest,platform,rootName){
 const metadata=JSON.parse(execFileSync("cargo",["metadata","--locked","--format-version","1","--filter-platform",platform,"--manifest-path",manifest],{encoding:"utf8",maxBuffer:64*1024*1024,timeout:300000}));
 const byId=new Map(metadata.packages.map(p=>[p.id,p])),nodes=new Map(metadata.resolve.nodes.map(n=>[n.id,n]));
 const root=metadata.resolve.root??metadata.workspace_members.find(id=>byId.get(id)?.name===rootName);
 if(!root)throw Error("No package root: "+rootName);
 const visited=new Set(),queue=[root];
 while(queue.length){const id=queue.pop();if(visited.has(id))continue;visited.add(id);
  const p=byId.get(id),n=nodes.get(id);if(!p||!n)throw Error("Incomplete resolved graph");
  const label=p.name+" "+p.version+" ("+(p.license??"license-file")+")";
  chunks.push("Cargo: "+label+" — "+(p.repository??p.source??"workspace source"));
  if(p.name!==rootName||rootName==="fxtranslate-wasm"){
   const dir=dirname(p.manifest_path),files=noticeFiles(dir);
   if(p.license_file){const file=resolve(dir,p.license_file);if(!files.includes(file))files.push(file);}
   if(!files.length&&p.source===null&&p.license==="MPL-2.0"&&rootName==="fxtranslate-wasm")files.push(resolve("third-party/fxtranslate/LICENSE"));
   if(!files.length)missing.push(label);else for(const file of files)add(file,label);
  }
  for(const d of n.deps)if(d.dep_kinds.some(k=>k.kind!=="dev"))queue.push(d.pkg);
 }
}
cargo("src-tauri/Cargo.toml",target,"updainium");
cargo(join(fxSource,"inference-rs/crates/fxtranslate-wasm/Cargo.toml"),"wasm32-unknown-unknown","fxtranslate-wasm");
const lock=JSON.parse(readFileSync("package-lock.json","utf8"));
for(const [path,p] of Object.entries(lock.packages??{})){
 if(!path)continue;
 if(!path.startsWith("node_modules/")||path.split("/").includes(".."))throw Error("Invalid npm lock entry");
 if(!existsSync(path)){if(p.optional)continue;throw Error("Missing npm package "+path);}
 const installed=JSON.parse(readFileSync(join(path,"package.json"),"utf8"));
 if(installed.version!==p.version)throw Error("npm version mismatch: "+path);
 const label=installed.name+" "+installed.version+" ("+(installed.license??p.license??"unknown")+")";
 chunks.push("npm: "+label+" — "+(p.resolved??"lockfile source"));
 const files=noticeFiles(path);if(!files.length)missing.push(label);else for(const file of files)add(file,label);
}
if(missing.length)throw Error("Unresolved dependency notice texts: "+[...new Set(missing)].sort().join("; "));
chunks.push("END UPDAINIUM-RELEASE-NOTICES-V1");
writeFileSync(output,chunks.join("\n\n")+"\n",{flag:"wx"});
