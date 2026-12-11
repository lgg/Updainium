import {test} from "node:test";
import assert from "node:assert/strict";
import {classifyTracked,lifecycleAllowed} from "./trackedAuthority.ts";
import type {TrackedSource} from "./catalog.ts";
const direct:TrackedSource={id:"app",repo:"a/b",url:"https://github.com/a/b",version:"1",assetName:"",assetUrl:"",checkedAt:"",error:""};
test("classification restricts routes, does not infer a new route or mutate installation",()=>{
  assert.equal(lifecycleAllowed(direct),true);
  for(const authority of ["vendor","manual","os","store","launcher","unknown","manager","updainium"] as const)assert.equal(lifecycleAllowed({...direct,updateAuthority:authority}),false);
  const portable={...direct,portableDirectory:"C:/Apps"};
  assert.equal(lifecycleAllowed({...portable,updateAuthority:"updainium"}),true);
  assert.equal(lifecycleAllowed({...portable,updateAuthority:"manager"}),false);
  const native={...direct,packageIdentity:{manager:"winget",source:"winget",id:"Example.App",scope:"user"} as const};
  assert.equal(lifecycleAllowed({...native,updateAuthority:"manager"}),true);
  assert.equal(lifecycleAllowed({...native,updateAuthority:"vendor"}),false);
  assert.equal(lifecycleAllowed({...portable,updateAuthority:"updainium",trackingOnly:true}),false);
  const changed=classifyTracked(direct,{origin:"winget",authority:"vendor"});
  assert.equal(changed.url,direct.url);assert.equal(changed.packageIdentity,undefined);
  assert.equal(changed.installationOrigin,"winget");assert.equal(lifecycleAllowed(changed),false);
  assert.equal(classifyTracked(changed,{origin:"keep",authority:undefined}).installationOrigin,"winget");
  assert.equal(lifecycleAllowed(classifyTracked(changed,{origin:undefined,authority:undefined})),true);
});

test("invalid and conflicting routes cannot grant lifecycle permission even without a classification",()=>{
  const native={manager:"winget",source:"winget",id:"Example.App",scope:"user"} as const;
  const cases:unknown[]=[{packageIdentity:native,portableDirectory:"C:/Apps"},{packageIdentity:native,portableDirectory:"C:/Apps",updateAuthority:"manager"},{trackingOnly:true,packageIdentity:native},{trackingOnly:true,portableDirectory:"C:/Apps"},{packageIdentity:[]},{packageIdentity:"winget"},{portableDirectory:" "},{portableDirectory:false},{trackingOnly:"false"}];
  for(const row of cases)assert.equal(lifecycleAllowed(row as TrackedSource),false,JSON.stringify(row));
  assert.equal(lifecycleAllowed({...direct,trackingOnly:true}),true);
  assert.equal(lifecycleAllowed({trackingOnly:null,updateAuthority:null} as unknown as TrackedSource),true);
});
