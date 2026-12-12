import {packageUrlKey} from "./packageIdentity.ts";

export function sourceKey(url: string): string {
  const parsed = new URL(url);
  if(parsed.protocol==="pkg:")return packageUrlKey(url);
  const key = parsed.href.replace(/\/$/, "");
  return parsed.hostname === "github.com" ? key.toLowerCase() : key;
}

export function sameSourceUrl(a:string,b:string):boolean{
  try{return sourceKey(a)===sourceKey(b);}catch{return a===b;}
}
