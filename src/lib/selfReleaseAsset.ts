import type {Platform,ReleaseAsset} from "./assets.ts";
import type {TrackedSource} from "./catalog";
import type {Release} from "./providers/types";
import {safeReleaseAssets} from "./releaseAssetEvidence.ts";

type SelfSource=Pick<TrackedSource,"url"|"privateProvider"|"portableDirectory"|"assetPattern"|"assetPatternMode"|"assetExtension"|"assetArchitecture">;
export function isSelfAliasSelection(source:SelfSource,platform:Platform|null|undefined,trustedRepository?:string):boolean{
  return Boolean(trustedRepository&&/^https:\/\/github\.com\/[a-z0-9_.-]+\/[a-z0-9_.-]+$/i.test(trustedRepository)&&
    source.url.toLowerCase()===trustedRepository.toLowerCase()&&!source.privateProvider&&source.portableDirectory&&
    source.assetPattern==="^Updainium_.*_portable\\.zip$"&&source.assetPatternMode==="regex"&&
    (!source.assetExtension||source.assetExtension.toLowerCase()===".zip")&&platform?.os==="windows"&&
    (!source.assetArchitecture||source.assetArchitecture==="auto"||source.assetArchitecture===platform.arch)&&
    ["x86_64","aarch64"].includes(platform.arch));
}
export function selectSelfAlias(source:SelfSource,release:Release,platform:Platform,trustedRepository:string):ReleaseAsset|undefined{
  if(!isSelfAliasSelection(source,platform,trustedRepository))return undefined;
  const tag=release.tag_name??"";
  if(release.draft!==false||release.prerelease!==false||!/^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(tag))return undefined;
  const version=tag.replace(/^v/,""),arch=platform.arch==="x86_64"?"x64":"arm64";
  const versioned=`Updainium_${version}_${arch}_portable.zip`,alias=`Updainium_${arch}_portable.zip`;
  const expected=new Map([versioned,alias].map(name=>[name,`${trustedRepository}/releases/download/${tag}/${name}`]));
  const raw=release.assets??[];
  const candidates=raw.filter(asset=>[...expected.keys()].some(name=>asset.name?.toLowerCase()===name.toLowerCase())||[...expected.values()].includes(asset.browser_download_url));
  if(!candidates.length)return undefined;
  const safe=safeReleaseAssets(source,raw);
  const seen=new Set<string>();
  for(const candidate of candidates){
    if(seen.has(candidate.name)||expected.get(candidate.name)!==candidate.browser_download_url||!safe.includes(candidate)||!/^[a-f0-9]{64}$/i.test(candidate.sha256??""))throw Error("Self-update release aliases have invalid or ambiguous published evidence.");
    seen.add(candidate.name);
  }
  if(new Set(candidates.map(asset=>asset.sha256!.toLowerCase())).size!==1)throw Error("Self-update release aliases have different published SHA-256 digests.");
  return candidates.find(asset=>asset.name===versioned)??candidates[0];
}
