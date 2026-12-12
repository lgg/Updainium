import {test} from "node:test";
import assert from "node:assert/strict";
import {createDetachedRule,detachedRule,detachedRuleMatches,withDetachedRule} from "../src/lib/detachedSignaturePolicy.ts";
const source={id:"app",repo:"github.com/a/b",url:"https://github.com/a/b",version:"v1",assetUrl:"https://example.com/a",assetName:"a",checkedAt:"",error:"",releaseCheckSucceeded:true};
const pin="a".repeat(40);
test("detached trust binds exact source, release and selected local files",()=>{
 const rule=createDetachedRule(source,pin,"/tmp/a.sig","/tmp/key.gpg");
 assert.equal(rule.fingerprint,pin.toUpperCase());
 assert.equal(detachedRuleMatches(rule,source),true);
 for(const changed of [{version:"v2"},{assetUrl:"https://example.com/b"},{url:"https://github.com/a/c"},{assetName:"other"}])assert.equal(detachedRuleMatches(rule,{...source,...changed}),false);
 for(const invalid of ["1234","g".repeat(40)])assert.throws(()=>createDetachedRule(source,invalid,"/tmp/a.sig","/tmp/key.gpg"));
 assert.throws(()=>createDetachedRule(source,pin,"relative.sig","/tmp/key.gpg"));
 assert.throws(()=>createDetachedRule(source,pin,"/tmp/a.sig","/tmp/a.sig"));
});
test("local rules replace and remove only the chosen source",()=>{
 const rule=createDetachedRule(source,pin,"/tmp/a.sig","/tmp/key.gpg");
 const original={other:1,detachedSignatures:{other:rule}};
 const next=withDetachedRule(original,"app",rule);
 assert.deepEqual(detachedRule(next,"app"),rule);
 assert.equal(detachedRule(original,"app"),undefined);
 assert.deepEqual(withDetachedRule(next,"app",undefined),original);
 assert.throws(()=>withDetachedRule({}, "__proto__",rule));
});

test("published digest and credential scope are part of exact signature consent",()=>{
 const scoped={...source,privateProvider:"github" as const,sha256:"a".repeat(64)};
 const rule=createDetachedRule(scoped,pin,"/tmp/a.sig","/tmp/key.gpg");
 assert.equal(rule.publishedSha256,scoped.sha256);
 assert.equal(detachedRuleMatches(rule,scoped),true);
 assert.equal(detachedRuleMatches(rule,{...scoped,sha256:"b".repeat(64)}),false);
 assert.equal(detachedRuleMatches(rule,{...scoped,privateProvider:undefined}),false);
 assert.equal(detachedRuleMatches(rule,{...scoped,sha256:undefined}),false);
 assert.throws(()=>createDetachedRule({...source,sha256:"invalid"},pin,"/tmp/a.sig","/tmp/key.gpg"));
});

test("malformed checksum types fail closed rather than throwing from signature match",()=>{
 const rule=createDetachedRule(source,pin,"/tmp/a.sig","/tmp/key.gpg");
 for(const sha256 of [42,{},false,[]]){
  const malformed={...source,sha256} as unknown as typeof source;
  assert.equal(detachedRuleMatches(rule,malformed),false);
  assert.throws(()=>createDetachedRule(malformed,pin,"/tmp/a.sig","/tmp/key.gpg"),/Invalid published SHA-256/);
 }
});
