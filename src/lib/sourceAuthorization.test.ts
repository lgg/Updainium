import {test} from "node:test";
import assert from "node:assert/strict";
import {executionBinding,revokeChangedBindings} from "./sourceAuthorization.ts";
import type {TrackedSource} from "./catalog.ts";
const source:TrackedSource={id:"app",repo:"a/b",url:"https://github.com/a/b",portableDirectory:"C:/App",version:"1",assetName:"",assetUrl:"",checkedAt:"",error:""};
const other={...source,id:"other",url:"https://github.com/a/other"};
const plugins={resumeSessions:{app:{targetVersion:"2"},other:{targetVersion:"2"}},automaticUpdates:{enabled:true,apps:{app:{binding:"old"},other:{binding:"other"}}},automationJobs:[{sourceId:"app"},{sourceId:"other"}],updateChecks:{attempts:{app:1,other:2},notified:{app:"1",other:"2"},apps:{app:{notify:false}}},libraryOrganization:{categories:["Tools"]},favorites:["app"]};
test("changing a bound route revokes consent, jobs and stale observations atomically",()=>{
 const previous={sources:[source,other],plugins};
 const next=revokeChangedBindings(previous,{...previous,sources:[{...source,portableDirectory:"D:/App"},other]});
 assert.deepEqual(next.plugins.automaticUpdates.apps,{other:{binding:"other"}});
 assert.deepEqual(next.plugins.automationJobs,[{sourceId:"other"}]);
 assert.deepEqual(next.plugins.resumeSessions,{other:{targetVersion:"2"}});
 assert.deepEqual(next.plugins.updateChecks.attempts,{other:2});
 assert.deepEqual(next.plugins.updateChecks.notified,{other:"2"});
 assert.deepEqual(next.plugins.updateChecks.apps,plugins.updateChecks.apps);
 assert.deepEqual(next.plugins.favorites,["app"]);assert.deepEqual(next.plugins.libraryOrganization,plugins.libraryOrganization);
 const reverted=revokeChangedBindings(next,{...next,sources:previous.sources});
 assert.deepEqual(reverted.plugins.automaticUpdates.apps,{other:{binding:"other"}});
 assert.deepEqual(reverted.plugins.resumeSessions,{other:{targetVersion:"2"}});
 assert.deepEqual(previous.plugins,plugins);
});
test("status-only refresh does not revoke authorization; all route and policy changes do",()=>{
 const previous={sources:[source,other],plugins};
 const next={...previous,sources:[{...source,version:"2",assetUrl:"https://example.test/a.zip",checkedAt:"now",lastKnownInstalledVersion:"1"},other]};
 assert.equal(revokeChangedBindings(previous,next),next);
 for(const patch of [{trackingOnly:true},{updateAuthority:"vendor" as const},{appIdentifier:"Other"},{installerDirectory:"C:/App"},{privateProvider:"github" as const},{launchEnvironment:"A=B"},{assetPattern:"other"},{updateChannel:"beta" as const}])assert.notEqual(executionBinding(source),executionBinding({...source,...patch}));
});
test("removed or newly introduced IDs cannot inherit stale execution consent",()=>{
 const previous={sources:[other],plugins};
 const added=revokeChangedBindings(previous,{...previous,sources:[source,other]});
 assert.deepEqual(added.plugins.automaticUpdates.apps,{other:{binding:"other"}});
 const removed=revokeChangedBindings({...previous,sources:[source,other]},previous);
 assert.deepEqual(removed.plugins.automationJobs,[{sourceId:"other"}]);
});

test("local signature restrictions survive route edits but not removal or ID reuse",()=>{
 const rule={fingerprint:"a".repeat(40)};
 const previous={sources:[source,other],plugins:{...plugins,detachedSignatures:{app:rule,other:rule}}};
 const changed=revokeChangedBindings(previous,{...previous,sources:[{...source,privateProvider:"github" as const},other]});
 assert.deepEqual(changed.plugins.detachedSignatures,previous.plugins.detachedSignatures);
 const removed=revokeChangedBindings(changed,{...changed,sources:[other]});
 assert.deepEqual(removed.plugins.detachedSignatures,{other:rule});
 const added=revokeChangedBindings(removed,{...removed,sources:[source,other],plugins:previous.plugins});
 assert.deepEqual(added.plugins.detachedSignatures,{other:rule});
});

test("route edits preserve interrupted review without resurrecting consent",()=>{
 const pendingAttempt={id:"attempt",from:"1",to:"2"};
 const previous={sources:[source,other],plugins:{...plugins,automaticUpdates:{enabled:true,apps:{app:{binding:"old",allowUnsigned:true,pendingAttempt},other:{binding:"other"}}}}};
 const changed=revokeChangedBindings(previous,{...previous,sources:[{...source,portableDirectory:"D:/App"},other]});
 assert.deepEqual(changed.plugins.automaticUpdates.apps,{app:{pendingAttempt},other:{binding:"other"}});
 const reverted=revokeChangedBindings(changed,{...changed,sources:previous.sources});
 assert.deepEqual(reverted.plugins.automaticUpdates.apps,{app:{pendingAttempt},other:{binding:"other"}});
 const removed=revokeChangedBindings(reverted,{...reverted,sources:[other]});
 assert.deepEqual(removed.plugins.automaticUpdates.apps,{other:{binding:"other"}});
});

test("malformed tracking flags cannot preserve consent across recovery",()=>{
 const previous={sources:[source,other],plugins};
 const malformed={...source,trackingOnly:"false" as unknown as boolean};
 assert.notEqual(executionBinding(source),executionBinding(malformed));
 assert.equal(executionBinding(source),executionBinding({...source,trackingOnly:false}));
 const changed=revokeChangedBindings(previous,{...previous,sources:[malformed,other]});
 assert.deepEqual(changed.plugins.automaticUpdates.apps,{other:{binding:"other"}});
 const restored=revokeChangedBindings(changed,{...changed,sources:previous.sources});
 assert.deepEqual(restored.plugins.resumeSessions,{other:{targetVersion:"2"}});
});
