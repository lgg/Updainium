import test from "node:test";
import assert from "node:assert/strict";
import {automationTimeAllowed,effectiveAutomationPolicy,patchAutomationPolicy,readAutomationOverride,windowRetryDue} from "../src/lib/automationPolicy.ts";
const at=(hour,minute=0)=>new Date(2026,0,5,hour,minute).getTime();
test("overnight and daytime windows have exact inclusive/exclusive boundaries",()=>{
  const config={policy:{mode:"window"}};
  for(const [h,m,allowed] of [[22,0,true],[23,59,true],[0,0,true],[5,59,true],[6,0,false],[21,59,false]])assert.equal(automationTimeAllowed(config,"app",at(h,m)),allowed);
  const daytime={policy:{mode:"window",windowStart:"08:00",windowEnd:"09:00"}};
  assert.equal(automationTimeAllowed(daytime,"app",at(8)),true);
  assert.equal(automationTimeAllowed(daytime,"app",at(9)),false);
});
test("local overrides inherit individual constraints and cannot grant consent",()=>{
  const raw={enabled:false,apps:{other:{allowUnsigned:false}},policy:{mode:"manual",requireAc:true}};
  const next=patchAutomationPolicy(raw,"app",{mode:"window",requireAc:false});
  assert.equal(next.enabled,false);assert.deepEqual(next.apps,raw.apps);
  assert.deepEqual(effectiveAutomationPolicy(next,"app"),{mode:"window",windowStart:"22:00",windowEnd:"06:00",requireAc:false});
  assert.equal(automationTimeAllowed(next,"other",at(23)),false);
  assert.deepEqual(readAutomationOverride(patchAutomationPolicy(next,"app",{}),"app"),{});
});
test("malformed rules fail closed, including empty windows",()=>{
  for(const raw of [{policy:null},{policy:{mode:"other"}},{policy:{windowStart:"24:00"}},{policy:{mode:"window",windowStart:"06:00"}},{appPolicies:{app:null}},{appPolicies:[]},{policy:{requireAc:"true"}}]){
    assert.equal(effectiveAutomationPolicy(raw,"app"),undefined);
    assert.equal(automationTimeAllowed(raw,"app",at(23)),false);
  }
  assert.throws(()=>patchAutomationPolicy({},"app",{mode:"window",windowStart:"06:00"}));
  assert.throws(()=>patchAutomationPolicy({},"constructor",{}));
});
test("window retries are bounded, local and never apply to manual mode",()=>{
  const raw={policy:{mode:"window"}},now=at(23);
  assert.equal(windowRetryDue(raw,"app",now-3600000,now),true);
  assert.equal(windowRetryDue(raw,"app",now-3599999,now),false);
  assert.equal(windowRetryDue(raw,"app",now+1,now),false);
  assert.equal(windowRetryDue(raw,"app",undefined,at(12)),false);
  assert.equal(windowRetryDue({policy:{mode:"manual"}},"app",undefined,now),false);
});
