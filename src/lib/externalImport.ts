import type {ExternalAction} from "./externalActions.ts";

const MAX_PAYLOAD_BYTES=2*1024*1024;
const MAX_URL_BYTES=4096;
const MAX_ENTRIES=1000;
const control=/[\x00-\x1f\x7f-\x9f]/;
const encoder=new TextEncoder();

export function externalImportUrls(action: ExternalAction): string[] {
  if(action.kind!=="app"&&action.kind!=="apps")throw Error("Not an import action.");
  const payload=action.payload;
  if(typeof payload!=="string"||encoder.encode(payload).length>MAX_PAYLOAD_BYTES)throw Error("Invalid or oversized import payload.");
  const data:unknown=JSON.parse(payload);
  const entries=action.kind==="app"?[data]:data;
  if(!Array.isArray(entries)||!entries.length||entries.length>MAX_ENTRIES)throw Error("Import must contain 1–1000 repositories.");
  return entries.map(item=>{
    if(!item||typeof item!=="object"||Array.isArray(item)||typeof item.url!=="string")throw Error("Every imported application must include a repository URL.");
    const raw:string=item.url;
    if(encoder.encode(raw).length>MAX_URL_BYTES||control.test(raw))throw Error("Invalid imported repository URL.");
    // Reject malformed Unicode before WHATWG URL silently replaces unpaired surrogates.
    encodeURIComponent(raw);
    const url=new URL(raw);
    if(url.protocol!=="https:"||!url.hostname||url.username||url.password||url.href.includes("?")||url.href.includes("#")||
      url.pathname.split("/").filter(Boolean).length<2)throw Error("Invalid imported repository URL.");
    // Import only the URL, never device bindings, credentials or launch parameters.
    return url.href;
  });
}
