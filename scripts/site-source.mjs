import {lstat,open} from "node:fs/promises";
import {constants} from "node:fs";
import {join} from "node:path";

// Every source component is checked, including the allowlisted file's parent.
// A leaf-only lstat would follow a linked site/, static/ or examples/ directory.
export async function checkedSiteSource(source,relative,kind="file"){
 const parts=relative.split("/");
 if(parts.some(part=>!part||part==="."||part===".."||/[:\\\x00-\x1f\x7f]/.test(part)||/[. ]$/.test(part)))throw Error("Unsafe static source: "+relative);
 let current=source;
 const rootMeta=await lstat(current);
 if(!rootMeta.isDirectory()||rootMeta.isSymbolicLink())throw Error("Unsafe static source root.");
 for(let i=0;i<parts.length;i++){
  current=join(current,parts[i]);
  let meta;
  try{meta=await lstat(current);}catch(error){throw Error("Missing static source: "+relative,{cause:error});}
  const directory=i<parts.length-1||kind==="directory";
  if(meta.isSymbolicLink()||(directory?!meta.isDirectory():!meta.isFile()))throw Error("Unsafe static source: "+relative);
 }
 return current;
}
export async function readSiteSource(source,relative,limit){
 if(!Number.isSafeInteger(limit)||limit<0||limit>32*1024*1024)throw Error("Invalid static source size budget.");
 const path=await checkedSiteSource(source,relative);
 const handle=await open(path,constants.O_RDONLY|(constants.O_NOFOLLOW??0)|(constants.O_NONBLOCK??0));
 try{
  const before=await handle.stat({bigint:true});
  if(!before.isFile()||before.size>BigInt(limit))throw Error("Unsafe or oversized static source: "+relative);
  // Read only the admitted size plus one byte, even if a concurrent writer appends.
  const bytes=Buffer.alloc(Number(before.size)+1);
  let offset=0;
  while(offset<bytes.length){
   const {bytesRead}=await handle.read(bytes,offset,bytes.length-offset,offset);
   if(!bytesRead)break;offset+=bytesRead;
  }
  const after=await handle.stat({bigint:true});
  const current=await lstat(await checkedSiteSource(source,relative),{bigint:true});
  const same=(a,b)=>a.dev===b.dev&&a.ino===b.ino&&a.size===b.size&&a.mtimeNs===b.mtimeNs&&a.ctimeNs===b.ctimeNs;
  if(BigInt(offset)!==before.size||!same(before,after)||!same(before,current))throw Error("Static source changed while reading: "+relative);
  return bytes.subarray(0,offset);
 }finally{await handle.close();}
}
