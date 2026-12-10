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

/** Count identities before filtering unsafe evidence. An invalid sibling must
 * not make an otherwise ambiguous asset appear uniquely downloadable. */
export function safeReleaseAssets(source:PrivateSource,assets:ReleaseAsset[]):ReleaseAsset[]{
  const candidates=assets.flatMap(asset=>{
    if(!asset||typeof asset!=="object"||typeof asset.name!=="string"||!asset.name.trim()||typeof asset.browser_download_url!=="string")return [];
    const url=privateAssetUrl(source,asset);
    return url?[{asset,url}]:[];
  });
  const urls=new Map<string,number>(),browser=new Map<string,number>(),names=new Map<string,number>();
  const browserKey=(asset:ReleaseAsset)=>{try{return new URL(asset.browser_download_url).href;}catch{return asset.browser_download_url;}};
  for(const {asset,url} of candidates){
    const b=browserKey(asset),n=asset.name.toLowerCase();
    urls.set(url,(urls.get(url)??0)+1);browser.set(b,(browser.get(b)??0)+1);names.set(n,(names.get(n)??0)+1);
  }
  return candidates.filter(({asset,url})=>urls.get(url)===1&&browser.get(browserKey(asset))===1&&names.get(asset.name.toLowerCase())===1&&
    asset.integrityInvalid!==true&&!publishedIntegrity({sha256:asset.sha256}).integrityInvalid&&
    asset.name.length<=1024&&!/[\x00-\x1f\x7f-\x9f]/.test(asset.name)&&!/[\\/]/.test(asset.name)).map(({asset})=>asset);
}
