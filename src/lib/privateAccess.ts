export type PrivateProvider="github"|"gitlab"|"gitea";
export type PrivateAccess={provider:PrivateProvider;repositoryUrl:string};
export type PrivateSource={url:string;privateProvider?:PrivateProvider};
export function isPrivateProvider(value:unknown):value is PrivateProvider{return value==="github"||value==="gitlab"||value==="gitea";}
export function privateRepositoryUrl(value:string,provider:unknown):URL|undefined{
  if(!isPrivateProvider(provider))return undefined;
  try{
    const repo=new URL(value);
    const parts=repo.pathname.replace(/^\//,"").replace(/\/$/,"").split("/");
    if(repo.protocol!=="https:"||repo.username||repo.password||repo.search||repo.hash||/[?#]/.test(value)||parts.length<2||parts.length>16||
      provider!=="gitlab"&&parts.length!==2||parts.some(part=>!/^[A-Za-z0-9._-]{1,256}$/.test(part)||part==="."||part==="..")||
      (provider==="github"?repo.origin!=="https://github.com":["github.com","api.github.com"].includes(repo.hostname)))return undefined;
    return repo;
  }catch{return undefined;}
}
export function privateAccess(source:PrivateSource):PrivateAccess|undefined{
  if(source.privateProvider===undefined)return undefined;
  if(!isPrivateProvider(source.privateProvider)||!privateRepositoryUrl(source.url,source.privateProvider))throw Error("Invalid private provider or repository identity.");
  return {provider:source.privateProvider,repositoryUrl:source.url};
}
export function privateArgs(source:PrivateSource):{privateAccess?:PrivateAccess}{
  const access=privateAccess(source);return access?{privateAccess:access}:{};
}
export function privateAssetUrl(source:PrivateSource,asset:{browser_download_url:string;apiUrl?:string}):string|undefined{
  try{
    if(source.privateProvider===undefined){
      const target=new URL(asset.browser_download_url);
      if(target.protocol!=="https:"||target.username||target.password||target.hash)return undefined;
      // Signed public download links may carry query parameters; reject explicit credentials.
      if([...target.searchParams.keys()].some(key=>/^(token|access_token|private_token|api_key|apikey|password|auth|authorization)$/i.test(key)))return undefined;
      return target.href;
    }
    if(!isPrivateProvider(source.privateProvider))return undefined;
    const repo=privateRepositoryUrl(source.url,source.privateProvider);
    if(!repo)return undefined;
    const target=new URL(source.privateProvider==="github"?asset.apiUrl??"":source.privateProvider==="gitea"?asset.apiUrl??asset.browser_download_url:asset.browser_download_url);
    if(target.protocol!=="https:"||target.username||target.password||target.search||target.hash||/%25|%5c|%00|%2e%2e/i.test(target.pathname))return undefined;
    const path=repo.pathname.replace(/\/$/,"");
    if(source.privateProvider==="github"){
      if(repo.origin!=="https://github.com"||target.origin!=="https://api.github.com")return undefined;
      const base="/repos"+path+"/releases/assets/";
      const id=target.pathname.slice(base.length);
      if(!target.pathname.toLowerCase().startsWith(base.toLowerCase())||!/^[1-9][0-9]{0,18}$/.test(id)||BigInt(id)>9223372036854775807n)return undefined;
    }else{
      if(target.origin!==repo.origin)return undefined;
      if(source.privateProvider==="gitlab"){
        const base=path+"/-/releases/";
        const api="/api/v4/projects/"+encodeURIComponent(path.slice(1))+"/releases/";
        const suffix=target.pathname.startsWith(base)?target.pathname.slice(base.length):target.pathname.replace(/%2f/g,"%2F").startsWith(api)?target.pathname.slice(api.length):"";
        if(!/^[^/]+\/downloads\/.+/.test(suffix))return undefined;
      }else{
        const api="/api/v1/repos"+path+"/releases/";
        const web=path+"/releases/download/";
        if(target.pathname.startsWith(api)){
          const ids=/^([1-9][0-9]{0,18})\/assets\/([1-9][0-9]{0,18})$/.exec(target.pathname.slice(api.length));
          if(!ids||BigInt(ids[1])>9223372036854775807n||BigInt(ids[2])>9223372036854775807n)return undefined;
        }else if(!target.pathname.startsWith(web)||!/^.+\/.+/.test(target.pathname.slice(web.length)))return undefined;
      }
    }
    return target.href;
  }catch{return undefined;}
}
