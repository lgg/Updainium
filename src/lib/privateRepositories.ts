import type { TrackedSource } from "./catalog.ts";
export const privateProviders=["github","gitlab","gitea"] as const;
export type PrivateProvider=typeof privateProviders[number];
export function validPrivateProvider(value:unknown):value is PrivateProvider{
  return typeof value==="string"&&privateProviders.includes(value as PrivateProvider);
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
