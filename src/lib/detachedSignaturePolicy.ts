import type {TrackedSource} from "./catalog.ts";
import {validSourceId} from "./sourceId.ts";
export type DetachedSignatureRule={sourceUrl:string;version:string;assetUrl:string;assetName:string;fingerprint:string;signaturePath:string;keyringPath:string};
const record=(v:unknown):v is Record<string,unknown>=>!!v&&typeof v==="object"&&!Array.isArray(v);
const path=(v:unknown):v is string=>typeof v==="string"&&v.startsWith("/")&&v.length<=4096&&!/[\x00-\x1f\x7f-\x9f]/.test(v);
export function detachedRule(plugins:Record<string,unknown>,id:string):unknown{
 const rules=plugins.detachedSignatures;
 return record(rules)&&Object.hasOwn(rules,id)?rules[id]:undefined;
}
export function detachedRuleMatches(value:unknown,source:TrackedSource):value is DetachedSignatureRule{
 return record(value)&&value.sourceUrl===source.url&&value.version===source.version&&value.assetUrl===source.assetUrl&&value.assetName===source.assetName&&
  typeof value.fingerprint==="string"&&[40,64].includes(value.fingerprint.length)&&/^[a-f0-9]+$/i.test(value.fingerprint)&&path(value.signaturePath)&&path(value.keyringPath)&&value.signaturePath!==value.keyringPath;
}
export function createDetachedRule(source:TrackedSource,fingerprint:string,signaturePath:string,keyringPath:string):DetachedSignatureRule{
 const rule={sourceUrl:source.url,version:source.version,assetUrl:source.assetUrl,assetName:source.assetName,fingerprint:fingerprint.trim().toUpperCase(),signaturePath,keyringPath};
 if(!source.version||!source.assetUrl||!source.assetName||source.releaseCheckSucceeded!==true||source.packageIdentity||!detachedRuleMatches(rule,source))throw Error("Select an exact checked release, two different local files and a complete primary fingerprint.");
 return rule;
}
export function withDetachedRule(plugins:Record<string,unknown>,id:string,rule:DetachedSignatureRule|undefined):Record<string,unknown>{
 if(!validSourceId(id))throw Error("Invalid signature source identity.");
 const current=plugins.detachedSignatures;
 if(current!==undefined&&current!==null&&!record(current))throw Error("Invalid local OpenPGP policy.");
 const rules={...(record(current)?current:{})};
 if(rule===undefined)delete rules[id];else rules[id]={...rule};
 return {...plugins,detachedSignatures:rules};
}
