/** Reject raw URL syntax that the WHATWG parser silently repairs.
 * In particular, URL.search/hash are empty even for a trailing ? or #. */
export function httpsRepositoryUrl(value:unknown,maxBytes=4096):URL|undefined{
 if(typeof value!=="string"||value.trim()!==value||/[\x00-\x20\x7f-\x9f\uFEFF\\?#]/.test(value)||new TextEncoder().encode(value).length>maxBytes)return;
 const authority=/^https:\/\/([^/]+)/i.exec(value)?.[1];
 if(!authority||authority.includes("@"))return;
 try{
  encodeURIComponent(value);
  const url=new URL(value);
  if(url.protocol==="https:"&&url.hostname&&!url.username&&!url.password&&!url.search&&!url.hash&&url.pathname.split("/").filter(Boolean).length>=2)return url;
 }catch{return;}
}
