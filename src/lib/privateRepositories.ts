import type { TrackedSource } from "./catalog.ts";
export const privateProviders=["github","gitlab","gitea"] as const;
export type PrivateProvider=typeof privateProviders[number];
export function validPrivateProvider(value:unknown):value is PrivateProvider{
  return typeof value==="string"&&privateProviders.includes(value as PrivateProvider);
}
export function validPrivateRepository(provider:unknown,value:unknown):value is string{
  if(!validPrivateProvider(provider)||typeof value!=="string")return false;
  try{
    const url=new URL(value);
    if(url.protocol!=="https:"||!url.hostname||url.username||url.password||url.search||url.hash||/[?#]/.test(value))return false;
    const parts=url.pathname.replace(/^\/+|\/+$/g,"").split("/");
    if(parts.length<2||parts.length>16||parts.some(part=>!part||part.length>256||part==="."||part===".."||!/^[A-Za-z0-9._-]+$/.test(part)))return false;
    if(provider!=="gitlab"&&parts.length!==2)return false;
    return provider==="github"?url.hostname==="github.com"&&!url.port:!["github.com","api.github.com"].includes(url.hostname);
  }catch{return false;}
}
export function privateAccess(source:Pick<TrackedSource,"url"|"privateProvider">){
  return source.privateProvider?{provider:source.privateProvider,repository:source.url}:undefined;
}
export function privateEndpoints(source:Pick<TrackedSource,"url"|"privateProvider">,urls:string[]):string[]{
  // Gitea's public fallback probes other providers. Private credentials must only reach the explicitly selected API.
  if(source.privateProvider!=="gitea")return urls;
  return urls.filter(value=>{try{const url=new URL(value);return url.origin===new URL(source.url).origin&&url.pathname.startsWith("/api/v1/repos/");}catch{return false;}});
}
export function metadataRequest(source:Pick<TrackedSource,"url"|"privateProvider">,urls:string[],history=false){
  const access=privateAccess(source);
  return access?{command:"fetch_private_provider_page",args:{...access,apiUrls:privateEndpoints(source,urls)}}:
    {command:history?"fetch_provider_page":"fetch_release_metadata",args:{apiUrls:urls}};
}
