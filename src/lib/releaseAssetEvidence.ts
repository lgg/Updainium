import type {ReleaseAsset} from "./assets.ts";
import {privateAssetUrl,type PrivateSource} from "./privateAccess.ts";

export function publishedIntegrity(value:Record<string,unknown>):{sha256?:string;integrityInvalid?:true}{
  let sha256:string|undefined;
  for(const key of ["digest","sha256"]){
    const raw=value[key];
    if(raw===undefined||raw===null)continue;
    const digest=typeof raw==="string"?raw.replace(/^sha256:/,""):null;
    if(!digest||digest.length!==64||!/^[a-f0-9]{64}$/i.test(digest))return {integrityInvalid:true};
    const normalized=digest.toLowerCase();
    if(sha256!==undefined&&sha256!==normalized)return {integrityInvalid:true};
    sha256=normalized;
  }
  return sha256===undefined?{}:{sha256};
}

/** Count each available identity before excluding malformed rows. An asset
 * missing one identity may still conflict with another by name or endpoint. */
export function safeReleaseAssets(source:PrivateSource,assets:ReleaseAsset[]):ReleaseAsset[]{
  if(!Array.isArray(assets)||assets.length>1000)return [];
  const urls=new Map<string,number>(),browser=new Map<string,number>(),names=new Map<string,number>();
  const increment=(map:Map<string,number>,key:string|undefined)=>{if(key!==undefined)map.set(key,(map.get(key)??0)+1);};
  const candidates=assets.flatMap(asset=>{
    if(!asset||typeof asset!=="object")return [];
    const name=typeof asset.name==="string"&&asset.name.trim()?asset.name.toLowerCase():undefined;
    const browserUrl=typeof asset.browser_download_url==="string"&&asset.browser_download_url?privateAssetUrl({url:source.url},asset):undefined;
    const url=privateAssetUrl(source,asset);
    increment(names,name);increment(browser,browserUrl);increment(urls,url);
    return name&&browserUrl&&url?[{asset,url,name,browserUrl}]:[];
  });
  return candidates.filter(({asset,url,name,browserUrl})=>urls.get(url)===1&&browser.get(browserUrl)===1&&names.get(name)===1&&
    asset.integrityInvalid!==true&&!publishedIntegrity({sha256:asset.sha256}).integrityInvalid&&
    new TextEncoder().encode(asset.name).length<=1024&&!/[\x00-\x1f\x7f-\x9f]/.test(asset.name)&&!/[\\/]/.test(asset.name)).map(({asset})=>asset);
}
