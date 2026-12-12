export function portablePathKey(raw:string,os:string):string{
  const path=raw.trim();
  if(os==="windows")return path.replace(/\//g,"\\").replace(/\\+$/,"").toLowerCase();
  const normalized=path.replace(/\/+$/,"");
  return os==="macos"?normalized.toLowerCase():normalized;
}
export function sameOrNestedPortablePath(path:string,parent:string,os:string):boolean{
  const target=portablePathKey(path,os),root=portablePathKey(parent,os),separator=os==="windows"?"\\":"/";
  return target===root||target.startsWith(root+separator);
}
